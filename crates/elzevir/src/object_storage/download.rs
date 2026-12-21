// SPDX-License-Identifier: GPL-3.0-or-later
//! Publish a verified download in its original folder without overwriting any entry.
use super::{FOLDER_UNWRITABLE, Operator, Path, destination_error, parts};
#[cfg(any(target_os = "linux", windows, test))]
use std::fs::File;

pub(super) async fn verified(
    op: &Operator,
    digest: &str,
    parent: &Path,
    output: &Path,
) -> Result<(), String> {
    #[cfg(unix)]
    let opened = parent.metadata().map_err(|e| destination_error(&e))?;
    #[cfg(windows)]
    let resolved = parent.canonicalize().map_err(|e| destination_error(&e))?;
    let available = || {
        #[cfg(unix)]
        check_directory(parent, &opened)?;
        #[cfg(windows)]
        check_resolved(parent, &resolved)?;
        // Space queries can be unsupported even when writes succeed.
        Ok(fs4::available_space(parent).ok())
    };
    #[cfg(target_os = "linux")]
    if let Some((directory, mut file)) = anonymous(parent) {
        parts::download(op, digest, &mut file, available).await?;
        return publish(&directory, &file, output);
    }

    #[cfg(windows)]
    {
        // tempfile's Windows persistence calls use these native paths directly.
        // Keep the extended-length prefix for both sides of the final move.
        let mut file = transfer_file(&resolved)?;
        parts::download(op, digest, &mut file, available).await?;
        publish_copy(file, digest, &resolved, output).await
    }

    #[cfg(not(windows))]
    {
        let mut stage = partial(parent)?;
        {
            let guard = StagingGuard(&mut stage);
            parts::download(op, digest, guard.0.as_file_mut(), available).await?;
        }
        persist(stage, parent, output, || Ok(()))
    }
}

#[cfg(unix)]
fn check_directory(selected: &Path, opened: &std::fs::Metadata) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let current = selected.metadata().map_err(|e| destination_error(&e))?;
    if (current.dev(), current.ino()) != (opened.dev(), opened.ino()) {
        return Err(super::FOLDER_MISSING.into());
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn check_resolved(selected: &Path, resolved: &Path) -> Result<(), String> {
    if selected.canonicalize().map_err(|e| destination_error(&e))? != resolved {
        return Err(super::FOLDER_MISSING.into());
    }
    Ok(())
}

// On Windows tempfile opens an exclusive handle with FILE_FLAG_DELETE_ON_CLOSE.
// No directory scan or process ID is needed after a worker dies.
#[cfg(any(windows, test))]
fn transfer_file(parent: &Path) -> Result<File, String> {
    tempfile::tempfile_in(parent).map_err(|e| destination_error(&e).into())
}

// Space may change while copying. A failed query must not disable recovery
// on a volume where writes are still possible.
#[cfg(any(windows, test))]
fn publication_stage(
    parent: &Path,
    size: u64,
    available: Option<u64>,
) -> Result<tempfile::NamedTempFile, String> {
    if available.is_some_and(|free| free < size) {
        return Err(super::FOLDER_FULL.into());
    }
    partial(parent)
}

// A delete-on-close handle cannot simply be renamed into a durable backup.
// Delay the named file until the network transfer has passed verification.
#[cfg(any(windows, test))]
async fn publish_copy(
    file: File,
    digest: &str,
    parent: &Path,
    output: &Path,
) -> Result<(), String> {
    publish_with_space(file, digest, parent, output, || {
        fs4::available_space(parent).ok()
    })
    .await
}

#[cfg(any(windows, test))]
async fn publish_with_space(
    mut file: File,
    digest: &str,
    parent: &Path,
    output: &Path,
    mut available: impl FnMut() -> Option<u64>,
) -> Result<(), String> {
    use sha2::{Digest as _, Sha256};
    use std::io::{Read as _, Seek as _, Write as _};

    // The selected path may be a junction. Use the original resolved folder
    // for both files, but refuse to report a copy through a redirected path.
    let check_folder = || check_resolved(super::download_parent(output), parent);
    check_folder()?;
    let target = parent.join(output.file_name().ok_or(FOLDER_UNWRITABLE)?);
    file.rewind().map_err(|e| destination_error(&e))?;
    let size = file.metadata().map_err(|e| destination_error(&e))?.len();
    let mut stage = publication_stage(parent, size, available())?;
    let guard = StagingGuard(&mut stage);
    let mut sum = Sha256::new();
    let mut buf = vec![0; 65536];
    let mut copied = 0_u64;
    let mut next_check = super::PART;
    loop {
        // The transfer file already occupies its space. Only the unwritten
        // portion of the publication copy still needs room.
        if copied >= next_check && copied < size {
            check_folder()?;
            if available().is_some_and(|free| free < size - copied) {
                return Err(super::FOLDER_FULL.into());
            }
            next_check += super::PART;
        }
        let n = file.read(&mut buf).map_err(|e| destination_error(&e))?;
        if n == 0 {
            break;
        }
        let bytes = buf.get(..n).ok_or(FOLDER_UNWRITABLE)?;
        guard
            .0
            .write_all(bytes)
            .map_err(|e| destination_error(&e))?;
        copied += n as u64;
        sum.update(bytes);
        // Keep the worker's shutdown and progress checks responsive.
        tokio::task::yield_now().await;
    }
    super::check_hash(sum, digest).map_err(|_| FOLDER_UNWRITABLE)?;
    drop(file);
    drop(guard);
    persist(stage, parent, &target, check_folder)
}

// Cancellation or an early return drops the temporary file by path.
// Guard both the portable transfer and the Windows publication copy.
struct StagingGuard<'a>(&'a mut tempfile::NamedTempFile);

#[cfg(any(unix, windows))]
impl Drop for StagingGuard<'_> {
    fn drop(&mut self) {
        protect_replacement(self.0);
    }
}

#[cfg(any(unix, windows))]
fn protect_replacement(stage: &mut tempfile::NamedTempFile) -> bool {
    if matches!(same_stage(stage), Ok(true)) {
        return false;
    }
    // A missing or unreadable identity gives us no authority to delete.
    stage.disable_cleanup(true);
    true
}

#[cfg(any(unix, windows))]
fn same_stage(stage: &tempfile::NamedTempFile) -> std::io::Result<bool> {
    use cap_fs_ext::MetadataExt as _;
    let open = cap_std::fs::Metadata::from_file(stage.as_file())?;
    #[cfg(unix)]
    let named = stage.path().symlink_metadata()?;
    #[cfg(windows)]
    let named = {
        use std::os::windows::fs::OpenOptionsExt as _;
        // NamedTempFile::reopen uses the original handle. Look up the actual
        // entry without following a replacement link, and compare both handles.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let entry = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(stage.path())?;
        cap_std::fs::Metadata::from_file(&entry)?
    };
    Ok(
        named.is_file()
            && open.ino() != 0
            && (open.dev(), open.ino()) == (named.dev(), named.ino()),
    )
}

fn persist(
    mut stage: tempfile::NamedTempFile,
    parent: &Path,
    output: &Path,
    check_folder: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let prepared = stage
        .as_file()
        .sync_all()
        .map_err(|e| String::from(destination_error(&e)))
        .and_then(|()| check_folder());
    // Check the name last, including when sync or the folder check failed.
    #[cfg(any(unix, windows))]
    if protect_replacement(&mut stage) {
        return Err(super::FOLDER_MISSING.into());
    }
    prepared?;
    if let Err(mut error) = stage.persist_noclobber(output) {
        #[cfg(any(unix, windows))]
        protect_replacement(&mut error.file);
        return Err(destination_error(&error.error).into());
    }
    // Once the final name exists, never remove it or claim a failed move.
    crate::installation::sync_directory(parent).map_err(|_| super::PUBLICATION_UNCERTAIN)?;
    check_folder().map_err(|_| super::PUBLICATION_UNCERTAIN.into())
}

fn partial(parent: &Path) -> Result<tempfile::NamedTempFile, String> {
    tempfile::Builder::new()
        .prefix(".elzevir-download-")
        .suffix(".partial")
        .tempfile_in(parent)
        .map_err(|e| destination_error(&e).into())
}

#[cfg(target_os = "linux")]
fn anonymous(parent: &Path) -> Option<(File, File)> {
    use rustix::fs::{AtFlags, Mode, OFlags, linkat, openat};
    // Either operation may be unsupported. Select the portable path before
    // reading any remote bytes, so a fallback never needs a second download.
    let directory = File::open(parent).ok()?;
    let file = File::from(
        openat(
            &directory,
            ".",
            OFlags::TMPFILE | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .ok()?,
    );
    // Older kernels restrict AT_EMPTY_PATH. The directory itself always
    // exists, so this capability check cannot create a directory entry.
    (linkat(&file, "", &directory, ".", AtFlags::EMPTY_PATH) == Err(rustix::io::Errno::EXIST))
        .then_some((directory, file))
}

#[cfg(target_os = "linux")]
fn publish(directory: &File, file: &File, output: &Path) -> Result<(), String> {
    use rustix::fs::{AtFlags, linkat};

    // linkat follows the directory handle even after its pathname is replaced.
    let opened = directory.metadata().map_err(|e| destination_error(&e))?;
    let still_selected = || check_directory(super::download_parent(output), &opened);
    file.sync_all().map_err(|e| destination_error(&e))?;
    still_selected()?;
    let name = output.file_name().ok_or(FOLDER_UNWRITABLE)?;
    linkat(file, "", directory, name, AtFlags::EMPTY_PATH)
        .map_err(|e| destination_error(&e.into()))?;
    directory
        .sync_all()
        .map_err(|_| super::PUBLICATION_UNCERTAIN)?;
    still_selected().map_err(|_| super::PUBLICATION_UNCERTAIN.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn failed_directory_sync_keeps_the_published_file_and_reports_uncertainty() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("Cópia.elzevir.zst");
        let mut stage = partial(dir.path()).unwrap();
        stage.write_all(b"verified").unwrap();
        // Simulate a directory no longer reachable by its original name at sync.
        let missing = dir.path().join("gone");
        let error = persist(stage, &missing, &output, || Ok(())).unwrap_err();
        assert_eq!(std::fs::read(&output).unwrap(), b"verified");
        assert_eq!(error, super::super::PUBLICATION_UNCERTAIN);
        let retry = partial(dir.path()).unwrap();
        assert_eq!(
            persist(retry, dir.path(), &output, || Ok(())).unwrap_err(),
            super::super::OCCUPIED
        );
        assert_eq!(std::fs::read(output).unwrap(), b"verified");
    }

    #[cfg(unix)]
    #[test]
    fn replacing_a_named_stage_cannot_publish_or_delete_the_other_file() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("selected");
        std::fs::create_dir(&folder).unwrap();
        let mut stage = partial(&folder).unwrap();
        stage.write_all(b"verified").unwrap();
        let path = stage.path().to_owned();
        std::fs::rename(&folder, root.path().join("original")).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&path, b"unrelated").unwrap();
        let output = folder.join("archive.elzevir.zst");
        assert_eq!(
            persist(stage, &folder, &output, || Ok(())).unwrap_err(),
            super::super::FOLDER_MISSING
        );
        assert!(!output.exists());
        assert_eq!(std::fs::read(path).unwrap(), b"unrelated");
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_a_named_download_leaves_a_reused_name_alone() {
        let root = tempfile::tempdir().unwrap();
        let mut stage = partial(root.path()).unwrap();
        let path = stage.path().to_owned();
        {
            let _guard = StagingGuard(&mut stage);
            std::fs::remove_file(&path).unwrap();
            std::fs::write(&path, b"unrelated").unwrap();
        }
        drop(stage);
        assert_eq!(std::fs::read(path).unwrap(), b"unrelated");
    }

    #[test]
    fn losing_the_destination_after_the_move_is_uncertain_and_keeps_the_copy() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let mut stage = partial(root.path()).unwrap();
        stage.write_all(b"verified").unwrap();
        let output = root.path().join("copy.elzevir.zst");
        let error = persist(stage, root.path(), &output, || {
            if output.exists() {
                Err(super::super::FOLDER_MISSING.into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(error, super::super::PUBLICATION_UNCERTAIN);
        assert_eq!(std::fs::read(output).unwrap(), b"verified");
    }

    #[test]
    fn portable_staging_is_recognizable_and_never_claims_another_partial() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join(".elzevir-download-notes.partial");
        std::fs::write(&existing, b"keep").unwrap();
        let stage = partial(dir.path()).unwrap();
        let path = stage.path().to_owned();
        assert_eq!(path.extension().unwrap(), "partial");
        drop(stage);
        assert!(!path.exists());
        assert_eq!(std::fs::read(existing).unwrap(), b"keep");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn anonymous_download_is_invisible_and_cannot_replace_a_racing_file() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let Some((directory, mut file)) = anonymous(dir.path()) else {
            // Not all Linux filesystems support unnamed downloads.
            return;
        };
        file.write_all(b"bytes").unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let path = dir.path().join("backup.elzevir.zst");
        std::fs::write(&path, b"keep").unwrap();
        assert_eq!(
            publish(&directory, &file, &path).unwrap_err(),
            super::super::OCCUPIED
        );
        assert_eq!(std::fs::read(path).unwrap(), b"keep");
    }

    #[test]
    fn killing_a_download_releases_only_its_own_staging_file() {
        use std::io::Write as _;

        const CHILD: &str = "ELZEVIR_TEST_DOWNLOAD_DIRECTORY";
        if let Some(root) = std::env::var_os(CHILD) {
            let root = Path::new(&root);
            let mut transfer = transfer_file(&root.join("Biblioteca São João 日本")).unwrap();
            transfer.write_all(b"unfinished").unwrap();
            signal_and_wait(root);
            return;
        }

        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Biblioteca São João 日本");
        std::fs::create_dir(&folder).unwrap();
        let other = folder.join(".elzevir-download-foreign.partial");
        std::fs::write(&other, b"unrelated").unwrap();
        let mut active = transfer_file(&folder).unwrap();
        active.write_all(b"active").unwrap();
        kill_worker(
            root.path(),
            CHILD,
            "killing_a_download_releases_only_its_own_staging_file",
        );
        active.write_all(b" still active").unwrap();
        drop(active);
        assert_eq!(std::fs::read(other).unwrap(), b"unrelated");
        assert_eq!(folder.read_dir().unwrap().count(), 1);
    }

    fn signal_and_wait(root: &Path) {
        File::create_new(root.join("ready")).unwrap();
        std::thread::sleep(std::time::Duration::from_mins(1));
    }

    fn kill_worker(root: &Path, variable: &str, test: &str) {
        use std::process::Command;
        use std::time::{Duration, Instant};
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(format!("object_storage::download::tests::{test}"))
            .env(variable, root)
            .spawn()
            .unwrap();
        let ready = root.join("ready");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !ready.exists() && Instant::now() < deadline {
            assert!(child.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(20));
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(ready.exists());
    }

    #[tokio::test]
    async fn multipart_recovery_checks_worker_space_before_requesting_any_part() {
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let digest = super::super::hash(b"fixture");
        let marker = format!("{digest}.parts-v1");
        let size = super::super::LIMIT;
        let required = if cfg!(windows) { size * 2 } else { size };
        let mut output = tempfile::tempfile().unwrap();
        op.write(&marker, size.to_string()).await.unwrap();
        // No parts exist. A premature GET would report a missing object instead.
        for (available, expected) in [
            (Some(required - 1), super::super::FOLDER_FULL),
            (Some(required), super::super::MISSING),
            (None, super::super::MISSING),
        ] {
            let result = parts::download(&op, &digest, &mut output, || Ok(available)).await;
            assert_eq!(result.unwrap_err(), expected);
            assert_eq!(output.metadata().unwrap().len(), 0);
        }
        op.write(&marker, (size + 1).to_string()).await.unwrap();
        let invalid = parts::download(&op, &digest, &mut output, || Ok(Some(0))).await;
        assert_eq!(invalid.unwrap_err(), super::super::CORRUPT);
    }

    #[tokio::test]
    async fn multipart_space_tracks_only_unwritten_bytes_and_the_publication_copy() {
        use super::super::{FOLDER_FULL, MISSING, PART};
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let digest = super::super::hash(b"fixture");
        let size = PART + 1;
        op.write(&format!("{digest}.parts-v1"), size.to_string())
            .await
            .unwrap();
        op.write(
            &format!("{digest}.v1.0"),
            vec![0; usize::try_from(PART).unwrap()],
        )
        .await
        .unwrap();
        // The last part is absent. Only insufficient space should prevent its GET.
        let reserve = if cfg!(windows) { size } else { 0 };
        for (free, expected) in [
            (Some(reserve), FOLDER_FULL),
            (Some(reserve + 1), MISSING),
            (None, MISSING),
        ] {
            let mut output = tempfile::tempfile().unwrap();
            let mut space = [Some(size + reserve), free].into_iter();
            let result =
                parts::download(&op, &digest, &mut output, || Ok(space.next().unwrap())).await;
            assert_eq!(result.unwrap_err(), expected);
            assert_eq!(output.metadata().unwrap().len(), PART);
        }
    }

    #[test]
    fn publication_needs_room_for_one_more_copy_only_when_space_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path();
        let error = publication_stage(parent, 1024, Some(1023)).unwrap_err();
        assert_eq!(error, super::super::FOLDER_FULL);
        assert_eq!(parent.read_dir().unwrap().count(), 0);
        for available in [None, Some(1024)] {
            let stage = publication_stage(parent, 1024, available).unwrap();
            assert!(stage.path().is_file());
        }
    }

    #[tokio::test]
    async fn publication_rechecks_unwritten_bytes_and_preserves_unrelated_files() {
        use super::super::{FOLDER_FULL, PART};
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().canonicalize().unwrap();
        let output = folder.join("Cópia local.elzevir.zst");
        let other = folder.join(".elzevir-download-other.partial");
        std::fs::write(&other, b"keep").unwrap();
        let size = PART + 1;
        let bytes = vec![37; usize::try_from(size).unwrap()];
        let digest = super::super::hash(&bytes);
        for free in [Some(0), Some(1), None] {
            let mut file = transfer_file(&folder).unwrap();
            file.write_all(&bytes).unwrap();
            let mut readings = [Some(size), free].into_iter();
            let result =
                publish_with_space(file, &digest, &folder, &output, || readings.next().unwrap())
                    .await;
            if free == Some(0) {
                assert_eq!(result.unwrap_err(), FOLDER_FULL);
                assert!(!output.exists());
            } else {
                result.unwrap();
                assert_eq!(std::fs::read(&output).unwrap(), bytes);
                std::fs::remove_file(&output).unwrap();
            }
            assert_eq!(readings.len(), 0);
            assert_eq!(std::fs::read(&other).unwrap(), b"keep");
            assert_eq!(folder.read_dir().unwrap().count(), 1);
        }
    }

    #[cfg(any(unix, windows))]
    fn link_folder(root: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("original"), root.join("selected")).unwrap();
        #[cfg(windows)]
        {
            // A junction between disposable directories needs no symlink privilege.
            let powershell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let result = std::process::Command::new(powershell)
                .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
                .arg("New-Item -ItemType Junction -Path $env:ELZEVIR_TEST_LINK -Target $env:ELZEVIR_TEST_TARGET -ErrorAction Stop")
                .env_remove("PSModulePath")
                .env("ELZEVIR_TEST_LINK", root.join("selected"))
                .env("ELZEVIR_TEST_TARGET", root.join("original"))
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "could not create test junction: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }

    #[cfg(any(unix, windows))]
    #[tokio::test]
    async fn redirecting_the_folder_during_local_copy_cannot_publish_to_either_location() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("original");
        std::fs::create_dir(&folder).unwrap();
        link_folder(root.path());
        let selected = root.path().join("selected");
        let original = selected.canonicalize().unwrap();
        assert_eq!(original, folder.canonicalize().unwrap());
        let output = selected.join("copy.elzevir.zst");
        let bytes = vec![19; 131_073];
        let digest = super::super::hash(&bytes);
        let mut file = transfer_file(&original).unwrap();
        file.write_all(&bytes).unwrap();
        let mut copy = std::pin::pin!(publish_copy(file, &digest, &original, &output));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(copy.as_mut().poll(&mut cx).is_pending());
        assert!(partial_path(&folder).is_file());

        #[cfg(unix)]
        std::fs::remove_file(&selected).unwrap();
        #[cfg(windows)]
        std::fs::remove_dir(&selected).unwrap();
        std::fs::create_dir(&selected).unwrap();
        std::fs::write(selected.join("existing"), b"keep").unwrap();
        assert_eq!(copy.await.unwrap_err(), super::super::FOLDER_MISSING);
        assert!(!output.exists());
        assert_eq!(std::fs::read(selected.join("existing")).unwrap(), b"keep");
        assert_eq!(folder.read_dir().unwrap().count(), 0);
    }

    #[tokio::test]
    async fn reusing_the_partial_name_during_local_copy_preserves_the_replacement() {
        use std::io::Write as _;
        let bytes = vec![17; 131_073];
        let digest = super::super::hash(&bytes);
        for cancel in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let parent = &root.path().canonicalize().unwrap();
            let output = parent.join("Cópia.elzevir.zst");
            let moved = parent.join("detached");
            let mut file = transfer_file(parent).unwrap();
            file.write_all(&bytes).unwrap();
            let path;
            {
                let mut copy = std::pin::pin!(publish_copy(file, &digest, parent, &output));
                let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
                assert!(copy.as_mut().poll(&mut cx).is_pending());
                path = partial_path(parent);
                std::fs::rename(&path, &moved).unwrap();
                std::fs::write(&path, b"unrelated").unwrap();
                if !cancel {
                    assert_eq!(copy.await.unwrap_err(), super::super::FOLDER_MISSING);
                }
            }
            assert!(!output.exists());
            assert_eq!(std::fs::read(path).unwrap(), b"unrelated");
            assert!(moved.is_file());
        }
    }

    #[test]
    fn a_swap_during_the_final_folder_check_cannot_publish_a_replacement() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let mut stage = partial(root.path()).unwrap();
        stage.write_all(b"verified").unwrap();
        let path = stage.path().to_owned();
        let output = root.path().join("copy.elzevir.zst");
        let result = persist(stage, root.path(), &output, || {
            if !output.exists() {
                std::fs::rename(&path, root.path().join("detached")).unwrap();
                std::fs::write(&path, b"replaced").unwrap();
            }
            Ok(())
        });
        assert_eq!(result.unwrap_err(), super::super::FOLDER_MISSING);
        assert!(!output.exists());
        assert_eq!(std::fs::read(path).unwrap(), b"replaced");
    }

    #[tokio::test]
    async fn running_out_of_space_does_not_remove_a_reused_partial_name() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().canonicalize().unwrap();
        let output = folder.join("copy.elzevir.zst");
        let file = transfer_file(&folder).unwrap();
        let size = super::super::PART + 1;
        file.set_len(size).unwrap();
        let digest = super::super::hash(&vec![0; usize::try_from(size).unwrap()]);
        let mut initial = true;
        let result = publish_with_space(file, &digest, &folder, &output, || {
            if initial {
                initial = false;
                return Some(size);
            }
            let path = partial_path(&folder);
            std::fs::rename(&path, folder.join("detached")).unwrap();
            std::fs::write(&path, b"keep").unwrap();
            Some(0)
        })
        .await;
        assert_eq!(result.unwrap_err(), super::super::FOLDER_FULL);
        assert!(!output.exists());
        assert_eq!(std::fs::read(partial_path(&folder)).unwrap(), b"keep");
    }

    #[tokio::test]
    async fn cancellation_during_local_copy_drops_the_unpublished_file() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let parent = &root.path().canonicalize().unwrap();
        let output = parent.join("archive.elzevir.zst");
        let bytes = vec![17; 131_073];
        let digest = super::super::hash(&bytes);
        let mut file = transfer_file(parent).unwrap();
        file.write_all(&bytes).unwrap();
        {
            let mut copy = std::pin::pin!(publish_copy(file, &digest, parent, &output));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(copy.as_mut().poll(&mut cx).is_pending());
            assert!(partial_path(parent).is_file());
            assert!(!output.exists());
        }
        assert_eq!(parent.read_dir().unwrap().count(), 0);
    }

    fn partial_path(parent: &Path) -> std::path::PathBuf {
        let mut paths = parent
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "partial"));
        let path = paths.next().unwrap();
        assert!(paths.next().is_none());
        path
    }

    #[tokio::test]
    async fn killing_local_publication_leaves_only_a_partial_and_retry_preserves_it() {
        use std::io::Write as _;
        const CHILD: &str = "ELZEVIR_TEST_PUBLICATION_DIRECTORY";
        let bytes = vec![29; 131_073];
        let digest = super::super::hash(&bytes);
        let source = |folder: &Path| {
            let mut file = transfer_file(folder).unwrap();
            file.write_all(&bytes).unwrap();
            file
        };
        let name = "Cópia.elzevir.zst";
        if let Some(root) = std::env::var_os(CHILD) {
            let root = Path::new(&root);
            let folder = root.join("Recuperação").canonicalize().unwrap();
            let output = folder.join(name);
            let mut copy = std::pin::pin!(publish_copy(source(&folder), &digest, &folder, &output));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(copy.as_mut().poll(&mut cx).is_pending());
            signal_and_wait(root);
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Recuperação");
        std::fs::create_dir(&folder).unwrap();
        kill_worker(
            root.path(),
            CHILD,
            "killing_local_publication_leaves_only_a_partial_and_retry_preserves_it",
        );
        let folder = folder.canonicalize().unwrap();
        let output = folder.join(name);
        assert!(!output.exists());
        let partial = partial_path(&folder);
        let leftover = std::fs::read(&partial).unwrap();
        assert!(leftover.len() < bytes.len());
        assert_eq!(folder.read_dir().unwrap().count(), 1);
        publish_copy(source(&folder), &digest, &folder, &output)
            .await
            .unwrap();
        assert_eq!(std::fs::read(output).unwrap(), bytes);
        assert_eq!(std::fs::read(partial).unwrap(), leftover);
        assert_eq!(folder.read_dir().unwrap().count(), 2);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_folder_denies_file_creation_before_remote_read() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Pasta protegida");
        std::fs::create_dir(&folder).unwrap();
        // Deny only FILE_ADD_FILE on this disposable folder, without inheritance.
        let tool = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/icacls.exe");
        let acl = |args: [&str; 2]| {
            assert!(
                std::process::Command::new(&tool)
                    .arg(&folder)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        acl(["/deny", "*S-1-1-0:(WD)"]);
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let output = folder.join("backup.elzevir.zst");
        let digest = super::super::hash(b"fixture");
        let result = super::super::get(&op, &digest, &output).await;
        acl(["/remove:d", "*S-1-1-0"]);
        assert_eq!(result.unwrap_err(), FOLDER_UNWRITABLE);
        assert_eq!(folder.read_dir().unwrap().count(), 0);
        op.write(&digest, b"fixture".to_vec()).await.unwrap();
        super::super::get(&op, &digest, &output).await.unwrap();
        assert_eq!(std::fs::read(output).unwrap(), b"fixture");
    }

    #[tokio::test]
    async fn local_publication_rechecks_digest_and_never_overwrites_a_racing_file() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let parent = &root.path().canonicalize().unwrap();
        let output = parent.join("Cópia recuperada.elzevir.zst");
        let bytes = vec![42; 131_073];
        let digest = super::super::hash(&bytes);
        let source = || {
            let mut file = transfer_file(parent).unwrap();
            file.write_all(&bytes).unwrap();
            file
        };

        assert!(
            publish_copy(source(), &"0".repeat(64), parent, &output)
                .await
                .is_err()
        );
        assert_eq!(parent.read_dir().unwrap().count(), 0);
        let file = source();
        std::fs::write(&output, b"keep").unwrap();
        assert!(publish_copy(file, &digest, parent, &output).await.is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"keep");
        let retry = parent.join("another.elzevir.zst");
        publish_copy(source(), &digest, parent, &retry)
            .await
            .unwrap();
        assert_eq!(std::fs::read(retry).unwrap(), bytes);
        assert_eq!(parent.read_dir().unwrap().count(), 2);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_long_paths_and_locked_output_preserve_the_existing_copy() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let mut folder = root.path().to_owned();
        for _ in 0..12 {
            folder.push("Recuperação de cópias 日本");
        }
        std::fs::create_dir_all(&folder).unwrap();
        let output = folder.join("São João.elzevir.zst");
        let op = Operator::new(opendal::services::Memory::default()).unwrap();
        let bytes = b"verified contents";
        let digest = super::super::hash(bytes);
        op.write(&digest, bytes.to_vec()).await.unwrap();
        super::super::get(&op, &digest, &output).await.unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&output)
            .unwrap();
        assert!(super::super::get(&op, &digest, &output).await.is_err());
        drop(lock);
        assert_eq!(std::fs::read(&output).unwrap(), bytes);
        assert_eq!(folder.read_dir().unwrap().count(), 1);
    }
}
