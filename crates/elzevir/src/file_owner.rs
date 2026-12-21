// SPDX-License-Identifier: GPL-3.0-or-later
//! Private restored files retain the institution owner's access after elevated recovery.
use std::path::Path;
#[cfg(any(windows, test))]
#[path = "windows_acl.rs"]
mod windows_acl;
#[cfg(windows)]
fn icacls() -> Result<std::path::PathBuf, String> {
    Ok(std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or("Windows system directory unavailable")?,
    )
    .join("System32")
    .join("icacls.exe"))
}

pub(crate) fn private_file(file: &std::fs::File, reference: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let owner = std::fs::metadata(reference).map_err(|_| "institution owner unavailable")?;
        let actual = file.metadata().map_err(|_| "private file unavailable")?;
        if actual.uid() != owner.uid() || actual.gid() != owner.gid() {
            rustix::fs::fchown(
                file,
                Some(rustix::process::Uid::from_raw(owner.uid())),
                Some(rustix::process::Gid::from_raw(owner.gid())),
            )
            .map_err(|_| "cannot retain private file owner")?;
        }
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|_| "cannot protect private file")?;
    }
    #[cfg(not(unix))]
    let _ = (file, reference);
    Ok(())
}

#[cfg(unix)]
pub(crate) fn private_tree(path: &Path, reference: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::metadata(reference).map_err(|_| "institution owner unavailable")?;
    visit(path, owner.uid(), owner.gid(), 0, &mut 0)
}
#[cfg(unix)]
fn visit(path: &Path, uid: u32, gid: u32, depth: u8, count: &mut usize) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    *count += 1;
    if depth > 8 || *count > 4096 {
        return Err("restored file tree exceeds limit".to_owned());
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "restored file unavailable")?;
    if metadata.is_symlink() || (!metadata.is_dir() && !metadata.is_file()) {
        return Err("restored path must be regular".to_owned());
    }
    if metadata.uid() != uid || metadata.gid() != gid {
        rustix::fs::chown(
            path,
            Some(rustix::process::Uid::from_raw(uid)),
            Some(rustix::process::Gid::from_raw(gid)),
        )
        .map_err(|_| "restore requires permission to retain the institution owner")?;
    }
    std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(if metadata.is_dir() { 0o700 } else { 0o600 }),
    )
    .map_err(|_| "cannot protect restored file")?;
    if metadata.is_dir() {
        for entry in std::fs::read_dir(path).map_err(|_| "restored directory unavailable")? {
            visit(
                &entry.map_err(|_| "restored directory unavailable")?.path(),
                uid,
                gid,
                depth + 1,
                count,
            )?;
        }
    }
    Ok(())
}
#[cfg(not(unix))]
pub(crate) fn private_tree(_path: &Path, _reference: &Path) -> Result<(), String> {
    // Windows files inherit the protected installation-directory ACL from A9.
    Ok(())
}

/// Whom a restored file belongs to when it replaces nothing: the institution's
/// database, whose owner runs the institution, or else the institution folder.
///
/// The folder alone is not enough: an administrator may own it while the service
/// account owns what is inside, and an elevated restore must not hand new files,
/// such as the rebuilt search index, to the administrator.
pub(crate) fn institution_owner(directory: &Path) -> std::path::PathBuf {
    let database = directory.join("elzevir.db");
    if database.is_file() {
        database
    } else {
        directory.to_path_buf()
    }
}

/// The grants a replaced file had, kept so its replacement receives them.
///
/// Only Windows needs this: a moved file keeps its own DACL there, while on Unix
/// [`private_tree`] and [`configuration`] already gave the staged file its owner and mode.
pub(crate) struct KeptAccess {
    #[cfg(windows)]
    saved: Option<std::path::PathBuf>,
}

impl KeptAccess {
    /// Nothing kept: the published path takes what its folder hands down.
    pub(crate) fn inherited() -> Self {
        Self {
            #[cfg(windows)]
            saved: None,
        }
    }
}

/// Saves the grants of `target`, an explicitly granted file outside the institution
/// folder (the server configuration), into `scratch`, an operator-private folder.
#[cfg_attr(
    not(windows),
    expect(
        clippy::unnecessary_wraps,
        reason = "Windows runs icacls, which can fail"
    )
)]
pub(crate) fn keep_access(target: &Path, scratch: &Path) -> Result<KeptAccess, String> {
    #[cfg(windows)]
    {
        if !target.is_file() {
            return Ok(KeptAccess::inherited());
        }
        let file = scratch.join("replaced-access");
        windows_acl::save(target, &file, &icacls()?, &crate::process_runner::Native)?;
        Ok(KeptAccess { saved: Some(file) })
    }
    #[cfg(not(windows))]
    {
        // Only Windows keeps a moved file's own grants; see `KeptAccess`.
        let _ = (target, scratch);
        Ok(KeptAccess::inherited())
    }
}

/// Gives a file or folder just moved into place the access it must have there:
/// the grants of the file it replaced when they were kept, otherwise what its
/// new folder hands down. Windows only; see [`KeptAccess`].
#[cfg_attr(
    not(windows),
    expect(
        clippy::unnecessary_wraps,
        reason = "Windows runs icacls, which can fail"
    )
)]
pub(crate) fn published(path: &Path, kept: KeptAccess) -> Result<(), String> {
    #[cfg(windows)]
    {
        let program = icacls()?;
        let runner = crate::process_runner::Native;
        match kept.saved {
            Some(file) => windows_acl::restore(
                path.parent().ok_or("restored file needs a folder")?,
                &file,
                &program,
                &runner,
            ),
            None => windows_acl::inherit(path, path.is_dir(), &program, &runner),
        }
    }
    #[cfg(not(windows))]
    {
        // Only Windows keeps a moved file's own grants; see `KeptAccess`.
        let _ = (path, kept);
        Ok(())
    }
}

/// Retains an existing configuration's group-read grant for a separate service account.
pub(crate) fn configuration(path: &Path, reference: &Path) -> Result<(), String> {
    private_tree(path, reference)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(reference)
            .map_err(|_| "configuration owner unavailable")?
            .permissions()
            .mode();
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(0o600 | (mode & 0o040)),
        )
        .map_err(|_| "cannot retain service configuration access")?;
    }
    Ok(())
}
/// The refusal of a restore command run without administrator rights on Windows.
pub(crate) const NEEDS_ADMINISTRATOR: &str = "this command needs administrator rights on \
    Windows, because the folders that keep the replaced files belong to Administrators; \
    nothing was changed. Open the Start menu, type PowerShell, choose \"Run as \
    administrator\" and repeat the same command there";

/// Whether this process may make and read [`operator_private`] folders. Asked before a
/// restore touches any file: without administrator rights Windows lets the process close
/// a folder to itself and only then refuses the change of owner.
#[cfg_attr(
    not(windows),
    expect(
        clippy::unnecessary_wraps,
        reason = "on Unix the operator owns the private folders and needs no other right"
    )
)]
pub(crate) fn operator_access() -> Result<(), String> {
    #[cfg(windows)]
    {
        administrator(crate::service::require_operator())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// The explained refusal, in place of the service manager's own.
#[cfg(any(windows, test))]
fn administrator(checked: Result<(), String>) -> Result<(), String> {
    checked.map_err(|_| NEEDS_ADMINISTRATOR.to_owned())
}

/// Protects a management credential from the institution's service identity.
pub(crate) fn operator_private(path: &Path) -> Result<(), String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "operator-private path unavailable")?;
    if metadata.is_symlink() || (!metadata.is_file() && !metadata.is_dir()) {
        return Err("operator-private path must be regular".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(if metadata.is_dir() { 0o700 } else { 0o600 }),
        )
        .map_err(|_| "cannot protect operator credential")?;
    }
    #[cfg(windows)]
    windows_acl::protect(
        path,
        metadata.is_dir(),
        windows_acl::Scope::Operator,
        &icacls()?,
        &crate::process_runner::Native,
    )?;

    Ok(())
}

pub(crate) fn program_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|_| "cannot grant limited service access to tool directory")?;
    }
    #[cfg(windows)]
    windows_acl::protect(
        path,
        true,
        windows_acl::Scope::SharedTools,
        &icacls()?,
        &crate::process_runner::Native,
    )?;

    Ok(())
}

pub(crate) fn program(path: &Path, reference: &Path, service: &str) -> Result<(), String> {
    if !crate::service::valid_name(service) {
        return Err("invalid executable service account".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let metadata =
            std::fs::metadata(reference).map_err(|_| "installed executable unavailable")?;
        let file = std::fs::File::open(path).map_err(|_| "staged executable unavailable")?;
        rustix::fs::fchown(
            &file,
            Some(rustix::process::Uid::from_raw(metadata.uid())),
            Some(rustix::process::Gid::from_raw(metadata.gid())),
        )
        .map_err(|_| "cannot retain executable ownership")?;
        file.set_permissions(std::fs::Permissions::from_mode(metadata.mode() & 0o777))
            .map_err(|_| "cannot retain executable permissions")?;
    }
    #[cfg(windows)]
    {
        use crate::process_runner::{Native, Request, Runner as _};
        let program = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").ok_or("Windows directory unavailable")?,
        )
        .join("System32/icacls.exe");
        let output = Native.run(Request {
            environment: None,
            progress: None,
            program,
            args: vec![
                path.as_os_str().to_owned(),
                "/inheritance:e".into(),
                "/grant:r".into(),
                format!("NT SERVICE\\{service}:RX").into(),
            ],
            input: None,
            timeout: std::time::Duration::from_secs(10),
            limit: 4096,
        })?;
        if !output.success {
            return Err("cannot retain service executable access".to_owned());
        }
        let _ = reference;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn a_missing_right_is_explained_with_the_next_step() {
        assert_eq!(administrator(Ok(())), Ok(()));
        let refusal = administrator(Err("Windows service operation failed".to_owned()));
        let refusal = refusal.unwrap_err();
        assert!(refusal.contains("nothing was changed"));
        assert!(refusal.contains("Run as administrator"));
        assert!(!refusal.contains("service"));
        // The folders belong to whoever restores here, so an ordinary account restores.
        assert_eq!(operator_access(), Ok(()));
    }
    #[test]
    fn new_restored_files_belong_to_whoever_owns_the_database() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(institution_owner(directory.path()), directory.path());
        std::fs::write(directory.path().join("elzevir.db"), "fictional").unwrap();
        assert_eq!(
            institution_owner(directory.path()),
            directory.path().join("elzevir.db")
        );
    }
    #[test]
    fn restored_root_owned_configs_keep_their_service_group_read_grant() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("original");
        let staged = directory.path().join("staged");
        std::fs::write(&original, "config").unwrap();
        std::fs::write(&staged, "replacement").unwrap();
        std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o640)).unwrap();
        configuration(&staged, &original).unwrap();
        assert_eq!(
            std::fs::metadata(staged).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}
