// SPDX-License-Identifier: GPL-3.0-or-later
//! A single selection per institution, committed with its content-free audit event.

use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};
use elzevir_app::ai_settings::{CaptureSettings, Selection, SettingsError};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::{Permission, StaffId};

pub(crate) fn apply(
    tx: &WriteTx<'_>,
    choice: &Selection,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    // check_actor revalidates grants for existing accounts. System and import
    // actors may bypass that check and must never change provider selection.
    let denied = || CommandFailed::Rejected(WriteRefusal::NotPermitted(Permission::Administration));
    let actor = tx.actor().ok_or_else(denied)?;
    let db = tx.connection();
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id=?1)",
            [actor],
            |r| r.get::<_, bool>(0),
        )
        .map_err(StoreError::from)?
    {
        return Err(denied());
    }
    if db.execute(
        "UPDATE capture_settings SET profile=?1, revision=revision+1 WHERE id=1 AND revision=?2",
        (&choice.profile, choice.revision),
    ).map_err(StoreError::from)? != 1 {
        return Err(CommandFailed::Rejected(WriteRefusal::CaptureSettingsConflict));
    }
    Ok(WriteOutput::CaptureSettings)
}

impl CaptureSettings for ElzevirStore {
    fn selection(&self) -> Result<Selection, SettingsError> {
        self.readers()
            .read(|db| {
                db.query_row(
                    "SELECT revision,profile FROM capture_settings WHERE id=1",
                    [],
                    |r| {
                        Ok(Selection {
                            revision: r.get(0)?,
                            profile: r.get(1)?,
                        })
                    },
                )
                .map_err(StoreError::from)
            })
            .map_err(|_| SettingsError::Unavailable)
    }

    fn select(&self, actor: StaffId, choice: Selection) -> Result<(), SettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::SelectCapture(choice))
            .map_err(|_| SettingsError::Unavailable)?;
        match pending.wait() {
            Ok(WriteOutput::CaptureSettings) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(SettingsError::Denied)
            }
            Err(CommandFailed::Rejected(WriteRefusal::CaptureSettingsConflict)) => {
                Err(SettingsError::Stale)
            }
            _ => Err(SettingsError::Unavailable),
        }
    }
}
