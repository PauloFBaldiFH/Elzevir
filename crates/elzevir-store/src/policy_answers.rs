// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons answer to the library's privacy policy, on SQLite
//! (docs/specs/opac/privacy-policy-consent.md).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::KohaPolicyAnswer;
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::policy_answers::{Answered, PolicyAnswer, PolicyAnswers, PolicyStanding};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy_consent::PolicyConsent;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// When records are merged, the later answer stands on the one kept (item 10).
pub(crate) const MERGED: &str =
    "INSERT INTO patron_policy_answers (patron_id, accepted, answered_at, policy_url, closed_at)
     SELECT ?1, accepted, answered_at, policy_url, closed_at FROM patron_policy_answers
     WHERE patron_id = ?2
     ON CONFLICT (patron_id) DO UPDATE
         SET accepted = excluded.accepted, answered_at = excluded.answered_at,
             policy_url = excluded.policy_url, closed_at = excluded.closed_at
         WHERE excluded.answered_at > patron_policy_answers.answered_at";

/// Keeps the answer inside the writer's transaction; the same answer again keeps its day
/// (item 4).
///
/// Koha: `opac/opac-patron-consent.pl` (`cud-save`)
pub(crate) fn apply(
    connection: &Connection,
    answer: &PolicyAnswer,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let known = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [answer.patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    if known.is_none() {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    let changed = connection
        .execute(
            "INSERT INTO patron_policy_answers (patron_id, accepted, answered_at, policy_url)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (patron_id) DO UPDATE
                 SET accepted = excluded.accepted, answered_at = excluded.answered_at,
                     policy_url = excluded.policy_url, closed_at = NULL
                 WHERE excluded.accepted <> patron_policy_answers.accepted",
            params![
                answer.patron.0,
                answer.accepted,
                answer.at.as_second(),
                answer.policy_url
            ],
        )
        .map_err(StoreError::from)?;
    Ok(PatronOutput::PolicyAnswered(changed > 0))
}

/// Adds the answer the patron gave in Koha, which kept no address (item 13).
pub(crate) fn migrate(
    connection: &Connection,
    patron: PatronId,
    answer: Option<KohaPolicyAnswer>,
) -> Result<usize, StoreError> {
    let Some(answer) = answer else {
        return Ok(0);
    };
    Ok(connection.execute(
        "INSERT INTO patron_policy_answers (patron_id, accepted, answered_at)
         VALUES (?1, ?2, ?3)",
        params![patron.0, answer.accepted, answer.answered_at.as_second()],
    )?)
}

/// The preview of the choice: the patrons who can sign in and have not accepted (item 3).
pub(crate) fn impact(connection: &Connection) -> rusqlite::Result<Impact> {
    let patrons: i64 = connection.query_row(
        "SELECT count(*) FROM patrons p
          WHERE p.anonymized_at IS NULL AND p.password_hash IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM patron_policy_answers a
                             WHERE a.patron_id = p.id AND a.accepted = 1)",
        [],
        |row| row.get(0),
    )?;
    Ok(Impact::PatronsToAccept {
        patrons: u64::try_from(patrons).unwrap_or(0),
    })
}

fn answered(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<Answered>> {
    connection
        .prepare_cached(
            "SELECT accepted, answered_at, closed_at IS NOT NULL FROM patron_policy_answers WHERE patron_id = ?1",
        )?
        .query_row([patron.0], |row| {
            Ok(Answered {
                accepted: row.get(0)?,
                at: Timestamp::from_second(row.get(1)?).unwrap_or(Timestamp::UNIX_EPOCH),
                closed: row.get(2)?,
            })
        })
        .optional()
}

fn unavailable(error: &dyn std::fmt::Display) -> PatronAccountError {
    PatronAccountError(error.to_string())
}

impl ElzevirStore {
    fn asks(&self, connection: &Connection) -> rusqlite::Result<PolicyConsent> {
        let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
        Ok(policy.policy_consent().value)
    }

    fn policy_standing(
        &self,
        connection: &Connection,
        patron: PatronId,
    ) -> rusqlite::Result<PolicyStanding> {
        let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
        Ok(PolicyStanding {
            consent: policy.policy_consent().value,
            answered: answered(connection, patron)?,
            reflection_days: policy.unsubscribe_reflection_days().value,
        })
    }
}

impl PolicyAnswers for ElzevirStore {
    fn consent(&self) -> Result<PolicyConsent, PatronAccountError> {
        self.readers()
            .read(|c| self.asks(c))
            .map_err(|error| unavailable(&error))
    }

    fn standing(&self, patron: PatronId) -> Result<PolicyStanding, PatronAccountError> {
        self.readers()
            .read(|c| self.policy_standing(c, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn answer(
        &self,
        answer: PolicyAnswer,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError> {
        // The patron acts, not a staff member (item 11).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::AnswerPolicy(answer)))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::PolicyAnswered(_))) => Ok(Ok(())),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
