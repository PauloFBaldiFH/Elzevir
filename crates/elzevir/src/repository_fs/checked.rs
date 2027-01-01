// SPDX-License-Identifier: GPL-3.0-or-later
//! The objects whose hash was already checked, so a recording is not read whole for each
//! piece a player asks for (docs/specs/repository/deposit.md, "Audio and video on the
//! record", item 4).
use super::verify_bytes;
use elzevir_app::repository::{Integrity, ObjectHash, ObjectInfo};
use std::{collections::HashMap, fs::File, sync::Mutex, time::SystemTime};

/// How many objects are remembered. Past it all are forgotten and checked again.
const REMEMBERED: usize = 256;

/// When each object checked since the program started had last been written.
#[derive(Default)]
pub(crate) struct Checked(Mutex<HashMap<ObjectHash, SystemTime>>);

impl Checked {
    /// `file`, the stored bytes of `info`, at its start. The hash is computed on the first
    /// opening and whenever the file was written since.
    pub(crate) fn open(&self, file: File, info: ObjectInfo) -> Result<File, Integrity> {
        let meta = file.metadata().map_err(|_| Integrity::Corrupt)?;
        // A system without the time of writing has every opening checked.
        let written = meta.modified().ok().filter(|_| meta.len() == info.bytes);
        let known = self
            .0
            .lock()
            .is_ok_and(|seen| written.is_some() && seen.get(&info.hash).copied() == written);
        if known {
            return Ok(file);
        }
        let file = verify_bytes(file, info)?;
        if let (Some(written), Ok(mut seen)) = (written, self.0.lock()) {
            if seen.len() >= REMEMBERED {
                seen.clear();
            }
            seen.insert(info.hash, written);
        }
        Ok(file)
    }
}
