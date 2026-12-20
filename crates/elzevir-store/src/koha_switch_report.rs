// SPDX-License-Identifier: GPL-3.0-or-later
//! The switch report read back from the audit log (docs/specs/migration/koha-cutover.md,
//! item 11a).

use elzevir_app::koha_switch_report::{
    RecordedSwitch, SwitchReport, SwitchReportError, SwitchReportReader,
};
use rusqlite::OptionalExtension;

use crate::ElzevirStore;

/// The kind the switch records its report under.
const KIND: &str = "koha.switch_reported";

impl SwitchReportReader for ElzevirStore {
    fn latest_switch_report(&self) -> Result<Option<RecordedSwitch>, SwitchReportError> {
        let row = self
            .readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT l.at, s.login, l.command
                     FROM audit_log l INDEXED BY audit_by_kind
                     LEFT JOIN staff_accounts s ON s.id = l.actor
                     WHERE l.kind = ?1
                     ORDER BY l.at DESC, l.seq DESC
                     LIMIT 1",
                )?
                .query_row([KIND], |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .optional()
            })
            .map_err(|e| SwitchReportError(e.to_string()))?;
        let Some((at, actor, command)) = row else {
            return Ok(None);
        };
        Ok(Some(RecordedSwitch {
            at,
            actor,
            report: report(&command)?,
        }))
    }
}

/// The report inside the logged command, `{"KohaSwitchReported": {...}}`.
fn report(command: &str) -> Result<SwitchReport, SwitchReportError> {
    let mut logged: serde_json::Value =
        serde_json::from_str(command).map_err(|e| SwitchReportError(e.to_string()))?;
    let inner = logged
        .get_mut("KohaSwitchReported")
        .map(serde_json::Value::take)
        .ok_or_else(|| SwitchReportError("the entry holds no report".to_owned()))?;
    serde_json::from_value(inner).map_err(|e| SwitchReportError(e.to_string()))
}
