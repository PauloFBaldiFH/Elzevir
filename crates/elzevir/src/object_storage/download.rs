// SPDX-License-Identifier: GPL-3.0-or-later
//! Publish a verified download in its original folder without overwriting any entry.
use super::{FOLDER_UNWRITABLE, Operator, Path, destination_error, parts};
#[cfg(target_os = "linux")]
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

    let mut stage = partial(parent)?;
    parts::download(op, digest, stage.as_file_mut()).await?;
    stage.as_file().sync_all().map_err(|_| FOLDER_UNWRITABLE)?;
    stage
        .persist_noclobber(output)
        .map_err(|e| destination_error(&e.error))?;
    crate::installation::sync_directory(parent).map_err(|_| FOLDER_UNWRITABLE.into())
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
    file.sync_all().map_err(|_| FOLDER_UNWRITABLE)?;
    let name = output.file_name().ok_or(FOLDER_UNWRITABLE)?;
    linkat(file, "", directory, name, AtFlags::EMPTY_PATH)
        .map_err(|e| destination_error(&e.into()))?;
    directory.sync_all().map_err(|_| FOLDER_UNWRITABLE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
