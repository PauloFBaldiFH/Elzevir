// SPDX-License-Identifier: GPL-3.0-or-later
use std::{io::Write as _, path::Path};
pub(crate) fn publish(directory: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.exists() {
        crate::backup_archive::regular(path)?;
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("private file needs parent")?)
            .map_err(|_| "cannot prepare private configuration")?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| "cannot save private configuration")?;
    crate::file_owner::private_tree(file.path(), directory)?;
    file.persist(path)
        .map_err(|_| "cannot publish private configuration")?;
    Ok(())
}
