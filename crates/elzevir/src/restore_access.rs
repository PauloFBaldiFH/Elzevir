// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether this process may restore an institution here, and who keeps the private
//! folders of the restore (docs/specs/operations/backup.md, "Security ACLs on Windows").
//!
//! Asked before a restore touches any file: without administrator rights Windows lets a
//! process close a folder to itself and only then refuses the change of owner.

use std::path::Path;

/// The refusal of a restore command that needs administrator rights on Windows.
pub(crate) const NEEDS_ADMINISTRATOR: &str = "this command needs administrator rights on \
    Windows, because this institution runs as a Windows service or the folders with its \
    replaced files belong to Administrators; nothing was changed. Open the Start menu, \
    type PowerShell, choose \"Run as administrator\" and repeat the same command there";

/// Who keeps the private folders of a restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keeper {
    /// The operator of the system: Administrators on Windows, and elsewhere whoever
    /// runs the restore, who owns the folders without any other right.
    Operator,
    /// On Windows, the ordinary account that runs a personal installation.
    Owner,
}

/// Who keeps the private folders of a restore of the institution in `directory`, or
/// [`NEEDS_ADMINISTRATOR`].
#[cfg_attr(
    not(windows),
    expect(
        clippy::unnecessary_wraps,
        reason = "on Unix the operator owns the private folders and needs no other right"
    )
)]
pub(crate) fn keeper(directory: &Path) -> Result<Keeper, String> {
    #[cfg(windows)]
    {
        decide(crate::service::require_operator().is_ok(), || {
            Ok(crate::panel_cli::managed() || crate::file_owner::grants_a_service(directory)?)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = directory;
        Ok(Keeper::Operator)
    }
}

/// Like [`keeper`], for a command that reads or removes what earlier restores left: the
/// previous copy `id`, or every one and the staging folders too. An elevated restore
/// closed its folders to ordinary accounts, so those still need an administrator.
pub(crate) fn keeper_of_earlier(directory: &Path, id: Option<&str>) -> Result<Keeper, String> {
    let keeper = keeper(directory)?;
    if keeper == Keeper::Owner && any_closed(directory, id, closed)? {
        return Err(NEEDS_ADMINISTRATOR.to_owned());
    }
    Ok(keeper)
}

/// An institution that belongs to a service is kept by Administrators. When that cannot
/// be told, it is taken to belong to one.
#[cfg(any(windows, test))]
fn decide(
    elevated: bool,
    service: impl FnOnce() -> Result<bool, String>,
) -> Result<Keeper, String> {
    if elevated {
        return Ok(Keeper::Operator);
    }
    match service() {
        Ok(false) => Ok(Keeper::Owner),
        Ok(true) | Err(_) => Err(NEEDS_ADMINISTRATOR.to_owned()),
    }
}

/// Whether Windows refuses this process the contents of `folder`.
fn closed(folder: &Path) -> bool {
    matches!(
        std::fs::read_dir(folder),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied
    )
}

/// Whether a folder that an earlier restore of this institution made is closed.
fn any_closed(
    directory: &Path,
    id: Option<&str>,
    closed: impl Fn(&Path) -> bool,
) -> Result<bool, String> {
    if let Some(id) = id {
        // An identity that names no folder is refused where the copy is looked up.
        return Ok(
            crate::restore_journal::safety_path(directory, id).is_ok_and(|path| closed(&path))
        );
    }
    let parent = crate::restore_journal::trusted_parent(directory)?;
    let stage = crate::restore_journal::stage_prefix(directory)?;
    let copy = crate::restore_journal::copy_prefix(directory)?;
    for entry in std::fs::read_dir(parent).map_err(|_| "institution parent unavailable")? {
        let entry = entry.map_err(|_| "institution parent unavailable")?;
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&stage) || name.starts_with(&copy));
        if ours && closed(&entry.path()) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_personal_installation_restores_without_an_administrator() {
        let refused = Err(NEEDS_ADMINISTRATOR.to_owned());
        assert_eq!(decide(true, || Ok(true)), Ok(Keeper::Operator));
        assert_eq!(decide(true, || Ok(false)), Ok(Keeper::Operator));
        assert_eq!(decide(false, || Ok(false)), Ok(Keeper::Owner));
        assert_eq!(decide(false, || Ok(true)), refused);
        // What cannot be read is not taken to be personal.
        assert_eq!(decide(false, || Err("unreadable".to_owned())), refused);
    }

    #[test]
    fn the_refusal_says_what_happened_and_the_next_step() {
        assert!(NEEDS_ADMINISTRATOR.contains("nothing was changed"));
        assert!(NEEDS_ADMINISTRATOR.contains("Run as administrator"));
    }

    #[test]
    fn folders_an_elevated_restore_closed_are_found_and_others_ignored() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        std::fs::create_dir(&directory).unwrap();
        let id = "ab".repeat(16);
        let copy = crate::restore_journal::safety_path(&directory, &id).unwrap();
        let other = "cd".repeat(16);
        for folder in [copy.clone(), root.path().join(".elzevir-stage-other-1")] {
            std::fs::create_dir(folder).unwrap();
        }
        let every = |_: &Path| true;
        assert!(any_closed(&directory, None, every).unwrap());
        assert!(any_closed(&directory, Some(&id), |path| path == copy).unwrap());
        assert!(!any_closed(&directory, Some(&other), |path| path == copy).unwrap());
        // Another institution's folder is not this one's to judge.
        std::fs::remove_dir(&copy).unwrap();
        assert!(!any_closed(&directory, None, every).unwrap());
        let stage = crate::restore_journal::stage_prefix(&directory).unwrap();
        std::fs::create_dir(root.path().join(format!("{stage}x1"))).unwrap();
        assert!(any_closed(&directory, None, every).unwrap());
        // An open folder, and one that is not there, are not closed.
        assert!(!closed(&directory));
        assert!(!closed(&copy));
    }
}
