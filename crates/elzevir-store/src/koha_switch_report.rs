// SPDX-License-Identifier: GPL-3.0-or-later
//! The report before the switch from Koha, its acceptance and the report of the switch,
//! read back from the audit log (docs/specs/migration/koha-cutover.md, item 11a;
//! docs/specs/migration/before-the-switch.md).

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_switch_report::preview::{
    AcceptError, AcceptRefusal, AcceptSwitch, Acceptance, DumpId, RecordedPreview, SwitchPreview,
    SwitchPreviews,
};
use elzevir_app::koha_switch_report::{
    RecordedSwitch, SwitchReport, SwitchReportError, SwitchReportReader,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::PolicyId;
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// The kind the switch records its report under.
const REPORTED: &str = "koha.switch_reported";
/// The kind of the report made before the switch.
const PREVIEWED: &str = "koha.switch_previewed";
/// The kind of its acceptance.
const ACCEPTED: &str = "koha.switch_accepted";

/// An entry of the audit log, with the present login of its actor.
struct Entry {
    seq: i64,
    at: Option<String>,
    login: Option<String>,
    command: String,
}

impl ElzevirStore {
    /// The latest entry of one kind.
    fn latest_entry(&self, kind: &str) -> Result<Option<Entry>, SwitchReportError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT l.seq, l.at, s.login, l.command
                     FROM audit_log l INDEXED BY audit_by_kind
                     LEFT JOIN staff_accounts s ON s.id = l.actor
                     WHERE l.kind = ?1
                     ORDER BY l.at DESC, l.seq DESC
                     LIMIT 1",
                )?
                .query_row([kind], |row| {
                    Ok(Entry {
                        seq: row.get(0)?,
                        at: row.get(1)?,
                        login: row.get(2)?,
                        command: row.get(3)?,
                    })
                })
                .optional()
            })
            .map_err(|e: rusqlite::Error| SwitchReportError(e.to_string()))
    }
}

/// The circulation policies of the types Koha lent no Item of, as the last switch recorded
/// (docs/specs/catalog/items.md, item 48). No table keeps them: the report does.
pub(crate) fn not_lent(c: &Connection) -> Result<BTreeSet<PolicyId>, rusqlite::Error> {
    c.prepare_cached(
        "SELECT k.local_id
         FROM json_each(
             (SELECT l.command FROM audit_log l INDEXED BY audit_by_kind
              WHERE l.kind = ?1 ORDER BY l.at DESC, l.seq DESC LIMIT 1),
             '$.KohaSwitchReported.notices') n
         JOIN koha_codes k ON k.kind = 4
              AND k.code = json_extract(n.value, '$.NotForLoanType.code')",
    )?
    .query_map([REPORTED], |row| row.get(0).map(PolicyId))?
    .collect()
}

impl SwitchReportReader for ElzevirStore {
    fn latest_switch_report(&self) -> Result<Option<RecordedSwitch>, SwitchReportError> {
        let Some(entry) = self.latest_entry(REPORTED)? else {
            return Ok(None);
        };
        Ok(Some(RecordedSwitch {
            report: logged::<SwitchReport>(&entry.command, "KohaSwitchReported")?,
            at: entry.at,
            actor: entry.login,
        }))
    }
}

impl SwitchPreviews for ElzevirStore {
    fn latest_switch_preview(&self) -> Result<Option<RecordedPreview>, SwitchReportError> {
        let Some(entry) = self.latest_entry(PREVIEWED)? else {
            return Ok(None);
        };
        let acceptance = match self.latest_entry(ACCEPTED)? {
            // Only the one given to this very report counts (item 14).
            Some(given)
                if logged::<AcceptSwitch>(&given.command, "KohaSwitchAccepted")?.report
                    == entry.seq =>
            {
                Some(Acceptance {
                    at: given.at,
                    by: given.login,
                })
            }
            _ => None,
        };
        Ok(Some(RecordedPreview {
            entry: entry.seq,
            preview: logged::<SwitchPreview>(&entry.command, "KohaSwitchPreviewed")?,
            at: entry.at,
            acceptance,
        }))
    }

    fn accept_switch(&self, actor: StaffId, accepted: AcceptSwitch) -> Result<(), AcceptError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::KohaSwitchAccepted(accepted))
            .map_err(|error| match error {
                SubmitError::Busy => AcceptError::Busy,
                SubmitError::Closed => AcceptError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(_recorded) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::KohaSwitch(refusal))) => {
                Err(AcceptError::Refused(refusal))
            }
            Err(failure) => Err(AcceptError::Unavailable(failure.to_string())),
        }
    }
}

/// The value inside a logged command, `{"<name>": {...}}`.
fn logged<T: DeserializeOwned>(command: &str, name: &str) -> Result<T, SwitchReportError> {
    let mut logged: serde_json::Value =
        serde_json::from_str(command).map_err(|e| SwitchReportError(e.to_string()))?;
    let inner = logged
        .get_mut(name)
        .map(serde_json::Value::take)
        .ok_or_else(|| SwitchReportError("the entry holds no report".to_owned()))?;
    serde_json::from_value(inner).map_err(|e| SwitchReportError(e.to_string()))
}

/// Refuses an acceptance that is not of the latest report, comes again or comes after the
/// switch (item 15). The audit row the writer has just written is the whole effect, and a
/// refusal takes it back.
pub(crate) fn check_acceptance(
    tx: &WriteTx<'_>,
    accepted: &AcceptSwitch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal: AcceptRefusal| CommandFailed::Rejected(refusal.into());
    let connection = tx.connection();
    let exists = |kind: &str, report: Option<i64>| -> Result<bool, StoreError> {
        Ok(connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM audit_log WHERE kind = ?1 AND seq <> ?2
                 AND (?3 IS NULL OR json_extract(command, '$.KohaSwitchAccepted.report') = ?3))",
            rusqlite::params![kind, tx.audit_seq(), report],
            |row| row.get(0),
        )?)
    };
    if exists(REPORTED, None)? {
        return Err(refused(AcceptRefusal::AlreadySwitched));
    }
    let latest: Option<(i64, String)> = connection
        .query_row(
            "SELECT seq, json_extract(command, '$.KohaSwitchPreviewed.dump')
             FROM audit_log WHERE kind = ?1 ORDER BY at DESC, seq DESC LIMIT 1",
            [PREVIEWED],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((seq, dump)) = latest else {
        return Err(refused(AcceptRefusal::NoReport));
    };
    let latest = DumpId::from_hex(&dump).ok_or_else(|| {
        StoreError::from(rusqlite::Error::InvalidColumnType(
            1,
            "dump".to_owned(),
            rusqlite::types::Type::Text,
        ))
    })?;
    if seq != accepted.report || latest != accepted.dump {
        return Err(refused(AcceptRefusal::OtherReport { latest }));
    }
    if exists(ACCEPTED, Some(seq))? {
        return Err(refused(AcceptRefusal::AlreadyAccepted));
    }
    Ok(WriteOutput::KohaSwitchAcceptanceRecorded)
}
