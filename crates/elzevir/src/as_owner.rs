// SPDX-License-Identifier: GPL-3.0-or-later
//! A command an administrator runs works in the name of the account the library belongs to
//! (docs/specs/operations/backup.md, "Run by the administrator").
//!
//! `sudo elzevir serve`, or a backup asked with `sudo`, would otherwise leave files of the
//! administrator in the data folder. The service, which runs with its own account, could then
//! neither open its history nor write a backup.

use std::path::Path;

/// What the server and the backups write by themselves in the data folder. The library's
/// configuration and its secrets stay as the administrator left them.
#[cfg(target_os = "linux")]
const WRITTEN_BY_ELZEVIR: &[&str] = &[
    "backup-artifacts.json",
    "backups",
    "cloud-artifacts.json",
    "cloud-downloads",
    "elzevir-runtime.json",
    "elzevir.db",
    "elzevir.db-shm",
    "elzevir.db-wal",
    "elzevir.lock",
    "index",
    "logs",
    "operations-history.json",
    "repository",
];

/// Makes the files this thread, and those it starts, creates from now on belong to the owner
/// of the library in `directory`, and gives back what an earlier command of the administrator
/// left there. Nothing changes unless an administrator runs the library of another account.
///
/// What is left of the administrator's powers is opening low ports and reading, so a library
/// on port 443, or with a secret only the administrator reads, still works.
pub(crate) fn work(directory: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some((uid, gid)) = other_owner(directory) {
        use rustix::thread::{
            CapabilitySet, capabilities, set_capabilities, set_thread_res_gid, set_thread_res_uid,
        };
        give_back(directory)?;
        set_thread_res_gid(None, gid, None)
            .and_then(|()| set_thread_res_uid(None, uid, None))
            .and_then(|()| capabilities(None))
            .and_then(|mut own| {
                // The change of account took every power out of use; the permitted ones remain.
                own.effective = own.permitted
                    & (CapabilitySet::NET_BIND_SERVICE | CapabilitySet::DAC_READ_SEARCH);
                set_capabilities(None, own)
            })
            .map_err(|_| "cannot work in the name of the library's owner".to_owned())?;
    }
    let _ = directory;
    Ok(())
}

/// Gives the owner of the library what an administrator's command left in `directory`.
pub(crate) fn give_back(directory: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if let Some(owner) = other_owner(directory) {
        let folder = cap_std::fs::Dir::open_ambient_dir(directory, cap_std::ambient_authority())
            .map_err(|_| "institution unavailable")?;
        for name in WRITTEN_BY_ELZEVIR {
            give(&folder, Path::new(name), owner, 0)?;
        }
    }
    let _ = directory;
    Ok(())
}

/// The account and group of the library in `directory`, when an administrator runs this and
/// the library is somebody else's.
#[cfg(target_os = "linux")]
fn other_owner(directory: &Path) -> Option<(rustix::process::Uid, rustix::process::Gid)> {
    use std::os::unix::fs::MetadataExt as _;
    if !rustix::process::geteuid().is_root() {
        return None;
    }
    let owner = std::fs::symlink_metadata(crate::file_owner::institution_owner(directory)).ok()?;
    // In a folder that is not the owner's, the owner could create nothing.
    let folder = std::fs::symlink_metadata(directory).ok()?;
    (owner.uid() != 0 && folder.uid() == owner.uid()).then(|| {
        (
            rustix::process::Uid::from_raw(owner.uid()),
            rustix::process::Gid::from_raw(owner.gid()),
        )
    })
}

/// Hands `name` of `folder`, and what is inside, to `owner` where it is the administrator's.
///
/// The library's account may write in the folder, so nothing is followed and a file with a
/// second name is left alone: either could lead to a file of the system.
#[cfg(target_os = "linux")]
fn give(
    folder: &cap_std::fs::Dir,
    name: &Path,
    owner: (rustix::process::Uid, rustix::process::Gid),
    depth: u8,
) -> Result<(), String> {
    use rustix::{fs::OFlags, io::Errno};
    use std::os::unix::fs::MetadataExt as _;
    const REFUSED: &str = "cannot give the library's owner what an administrator's command left";
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match rustix::fs::openat(folder, name, flags, rustix::fs::Mode::empty()) {
        Ok(opened) => std::fs::File::from(opened),
        // Absent, a link, or a socket: nothing the library writes.
        Err(Errno::NOENT | Errno::LOOP | Errno::NXIO) => return Ok(()),
        Err(_) => return Err(REFUSED.to_owned()),
    };
    let found = file.metadata().map_err(|_| REFUSED)?;
    let ours = found.is_dir() || (found.is_file() && found.nlink() == 1);
    if ours && found.uid() == 0 {
        rustix::fs::fchown(&file, Some(owner.0), Some(owner.1)).map_err(|_| REFUSED)?;
    }
    if found.is_dir() && depth < 8 {
        let inner = cap_std::fs::Dir::from_std_file(file);
        for entry in inner.entries().map_err(|_| REFUSED)? {
            let entry = entry.map_err(|_| REFUSED)?;
            give(&inner, Path::new(&entry.file_name()), owner, depth + 1)?;
        }
    }
    Ok(())
}
