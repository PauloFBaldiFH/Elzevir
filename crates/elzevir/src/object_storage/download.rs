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
    #[cfg(target_os = "linux")]
    if let Some((directory, mut file)) = anonymous(parent) {
        parts::download(op, digest, &mut file).await?;
        return publish(&directory, &file, output);
    }

    #[cfg(windows)]
    {
        // tempfile's Windows persistence calls use these native paths directly.
        // Keep the extended-length prefix for both sides of the final move.
        let parent = parent.canonicalize().map_err(|e| destination_error(&e))?;
        let output = parent.join(output.file_name().ok_or(FOLDER_UNWRITABLE)?);
        let mut file = transfer_file(&parent)?;
        parts::download(op, digest, &mut file).await?;
        publish_copy(file, digest, &parent, &output).await
    }

    #[cfg(not(windows))]
    {
        let mut stage = partial(parent)?;
        parts::download(op, digest, stage.as_file_mut()).await?;
        persist(stage, parent, output)
    }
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
    mut file: File,
    digest: &str,
    parent: &Path,
    output: &Path,
) -> Result<(), String> {
    use sha2::{Digest as _, Sha256};
    use std::io::{Read as _, Seek as _, Write as _};

    file.rewind().map_err(|_| FOLDER_UNWRITABLE)?;
    let size = file.metadata().map_err(|_| FOLDER_UNWRITABLE)?.len();
    let mut stage = publication_stage(parent, size, fs4::available_space(parent).ok())?;
    let mut sum = Sha256::new();
    let mut buf = vec![0; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|_| FOLDER_UNWRITABLE)?;
        if n == 0 {
            break;
        }
        let bytes = buf.get(..n).ok_or(FOLDER_UNWRITABLE)?;
        stage.write_all(bytes).map_err(|e| destination_error(&e))?;
        sum.update(bytes);
        // Keep the worker's shutdown and progress checks responsive.
        tokio::task::yield_now().await;
    }
    super::check_hash(sum, digest).map_err(|_| FOLDER_UNWRITABLE)?;
    drop(file);
    persist(stage, parent, output)
}

fn persist(stage: tempfile::NamedTempFile, parent: &Path, output: &Path) -> Result<(), String> {
    stage
        .as_file()
        .sync_all()
        .map_err(|e| destination_error(&e))?;
    stage
        .persist_noclobber(output)
        .map_err(|e| destination_error(&e.error))?;
    // The name already exists. Sync failure does not undo publication.
    crate::installation::sync_directory(parent).map_err(|_| super::PUBLICATION_UNCERTAIN.into())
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
    file.sync_all().map_err(|e| destination_error(&e))?;
    let name = output.file_name().ok_or(FOLDER_UNWRITABLE)?;
    linkat(file, "", directory, name, AtFlags::EMPTY_PATH)
        .map_err(|e| destination_error(&e.into()))?;
    directory
        .sync_all()
        .map_err(|_| super::PUBLICATION_UNCERTAIN.into())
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
        let error = persist(stage, &missing, &output).unwrap_err();
        assert_eq!(std::fs::read(&output).unwrap(), b"verified");
        assert_eq!(error, super::super::PUBLICATION_UNCERTAIN);
        let retry = partial(dir.path()).unwrap();
        assert_eq!(
            persist(retry, dir.path(), &output).unwrap_err(),
            super::super::OCCUPIED
        );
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
    async fn cancellation_during_local_copy_drops_the_unpublished_file() {
        use std::io::Write as _;
        let root = tempfile::tempdir().unwrap();
        let parent = root.path();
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
            let folder = root.join("Recuperação");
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
        let parent = root.path();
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
