// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a record is still as a form had read it, for records whose forms carry a mark of
//! what they showed (docs/specs/interface/interaction-patterns.md, item 1.10).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::read_mark::ReadMark;

use crate::{CommandFailed, StoreError};

/// Refuses with `stale` when what is stored `now` is not what the form had `read`. A command
/// without a mark, as the switch and the tests send it, goes on; one about a record that is
/// gone goes on too, to the refusal that says so.
pub(crate) fn unchanged<E>(
    read: Option<&ReadMark>,
    now: impl FnOnce() -> Result<Option<ReadMark>, E>,
    stale: impl Into<WriteRefusal>,
) -> Result<(), CommandFailed<WriteRefusal>>
where
    StoreError: From<E>,
{
    let Some(read) = read else {
        return Ok(());
    };
    match now().map_err(StoreError::from)? {
        Some(now) if now != *read => Err(CommandFailed::Rejected(stale.into())),
        _ => Ok(()),
    }
}
