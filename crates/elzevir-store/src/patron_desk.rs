// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron port on SQLite: commands through the writer, reads through the pool
//! (docs/specs/circulation/patrons.md, items 10 to 14).

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::{
    PatronAccount, PatronAccountError, PatronAccounts, PatronCredentials,
};
use elzevir_app::patrons::{
    MAX_SEARCH_ROWS, Patron, PatronCategory, PatronCommand, PatronDesk, PatronDeskError,
    PatronFields, PatronOutput, PatronQuery, PatronRow, ReadingHistory,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::mobile_number::MobileNumber;
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, SubmitError};

fn unavailable(error: impl std::fmt::Display) -> PatronDeskError {
    PatronDeskError::Unavailable(error.to_string())
}

/// A stored date; a malformed one is a storage failure, never a guess.
fn day(text: &str) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })
}

fn optional_day(text: Option<&str>) -> rusqlite::Result<Option<Date>> {
    text.map(day).transpose()
}

pub(crate) const PATRON: &str =
    "SELECT p.id, p.row_version, p.cardnumber, p.surname, p.first_name, p.cpf,
                             p.date_of_birth, p.email, p.phone, p.address, p.branch_id,
                             p.category_id, p.enrolled, p.expires, p.staff_note,
                             p.reading_history, b.name, c.name,
                             p.password_hash IS NOT NULL, p.auto_renew, p.mobile_number
                      FROM patrons p
                      JOIN branches b ON b.id = p.branch_id
                      JOIN patron_categories c ON c.id = p.category_id
                      WHERE p.id = ?1 AND p.anonymized_at IS NULL";

pub(crate) fn patron_of(row: &Row<'_>) -> rusqlite::Result<Patron> {
    let cpf: Option<String> = row.get(5)?;
    Ok(Patron {
        id: PatronId(row.get(0)?),
        row_version: row.get(1)?,
        fields: PatronFields {
            cardnumber: row.get(2)?,
            surname: row.get(3)?,
            first_name: row.get(4)?,
            // A CPF that no longer parses is shown as absent rather than failing the record.
            cpf: cpf.as_deref().and_then(|digits| Cpf::parse(digits).ok()),
            date_of_birth: optional_day(row.get::<_, Option<String>>(6)?.as_deref())?,
            email: row.get(7)?,
            phone: row.get(8)?,
            // A number that no longer parses is shown as absent, as the CPF is.
            mobile_number: row
                .get::<_, Option<String>>(20)?
                .and_then(|number| MobileNumber::try_from(number).ok()),
            address: row.get(9)?,
            branch: BranchId(row.get(10)?),
            category: PatronCategoryId(row.get(11)?),
            enrolled: day(&row.get::<_, String>(12)?)?,
            expires: Some(day(&row.get::<_, String>(13)?)?),
            staff_note: row.get(14)?,
            reading_history: if row.get::<_, i64>(15)? == 1 {
                ReadingHistory::Kept
            } else {
                ReadingHistory::NotKept
            },
            extra: Vec::new(),
        },
        branch_name: row.get(16)?,
        category_name: row.get(17)?,
        has_password: row.get(18)?,
        extra_lines: Vec::new(),
        guarantors: elzevir_app::guarantors::Guarantors::default(),
        due_notices: DueNotices::default(),
        auto_renew: row.get(19)?,
    })
}

/// One search step: the row every step shows, for the patrons `$filter` keeps. `?1` the
/// card number, `?2` the CPF digits, `?3` a `LIKE` pattern for names (or `NULL`), `?4` the
/// most rows; a step may leave some of them unused.
// Unit separator between due moments: a zoned date-time never holds it.
macro_rules! search_step {
    ($filter:literal) => {
        concat!(
            "SELECT p.id, p.cardnumber, p.surname, p.first_name, c.name, p.expires,
                    b.name,
                    (SELECT group_concat(l.due, char(31)) FROM loans l
                     WHERE l.patron_id = p.id),
                    (SELECT count(*) FROM holds h WHERE h.patron_id = p.id),
                    (SELECT count(*) FROM holds h
                     WHERE h.patron_id = p.id AND h.found = 'W'),
                    p.enrolled, p.reading_history,
                    (SELECT coalesce(sum(a.outstanding), 0) FROM account_lines a
                     WHERE a.patron_id = p.id AND a.debit_type IS NOT NULL)
             FROM patrons p
             JOIN patron_categories c ON c.id = p.category_id
             JOIN branches b ON b.id = p.branch_id
             WHERE p.anonymized_at IS NULL AND ",
            $filter,
            " ORDER BY p.surname, p.first_name, p.id
             LIMIT ?4"
        )
    };
}

/// The first step (docs/specs/circulation/patrons.md, item 10): only the unique indexes of
/// the card number, the former card numbers and the CPF, so a card scan costs the same in a
/// library of any size. Each branch of the `UNION` is one index lookup.
const SEARCH_EXACT: &str = search_step!(
    "p.id IN (SELECT id FROM patrons WHERE cardnumber = ?1
              UNION SELECT patron_id FROM patron_former_cards WHERE cardnumber = ?1
              UNION SELECT id FROM patrons WHERE cpf = ?2)"
);

/// The second step, when the first found nobody: part of a name, and the values of
/// searchable additional fields, whole or in part (patron-attributes.md, item 14). They
/// have no unique index, so this step reads every patron.
const SEARCH_NAMES: &str = search_step!(
    "((?3 IS NOT NULL
       AND (p.surname || ' ' || coalesce(p.first_name, '') LIKE ?3 ESCAPE '\\'
            OR coalesce(p.first_name, '') || ' ' || p.surname LIKE ?3 ESCAPE '\\'))
      OR EXISTS (SELECT 1 FROM patron_field_values v
                 JOIN patron_fields f ON f.id = v.field_id AND f.searchable = 1
                 LEFT JOIN patron_field_options o ON o.id = v.option_id
                 WHERE v.patron_id = p.id
                   AND (coalesce(o.label, v.text) = ?1 COLLATE NOCASE
                        OR (?3 IS NOT NULL
                            AND coalesce(o.label, v.text) LIKE ?3 ESCAPE '\\'))))"
);

/// The due moments a search step joins with the unit separator.
fn dues(joined: Option<&str>) -> rusqlite::Result<Vec<Zoned>> {
    joined
        .into_iter()
        .flat_map(|text| text.split('\u{1f}'))
        .map(|text| {
            text.parse::<Zoned>().map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    7,
                    rusqlite::types::Type::Text,
                    error.into(),
                )
            })
        })
        .collect()
}

/// `%text%` with the `LIKE` wildcards of `text` escaped.
fn contains(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// The rows of one search step, with its parameters bound by position.
fn search_rows(
    c: &rusqlite::Connection,
    step: &str,
    cardnumber: &str,
    cpf: Option<&str>,
    name: Option<&str>,
    limit: i64,
) -> rusqlite::Result<Vec<PatronRow>> {
    let mut statement = c.prepare_cached(step)?;
    let rows = statement.query_map(params![cardnumber, cpf, name, limit], |row| {
        Ok(PatronRow {
            id: PatronId(row.get(0)?),
            cardnumber: row.get(1)?,
            surname: row.get(2)?,
            first_name: row.get(3)?,
            category_name: row.get(4)?,
            expires: day(&row.get::<_, String>(5)?)?,
            branch_name: row.get(6)?,
            loans_due: dues(row.get::<_, Option<String>>(7)?.as_deref())?,
            holds: row.get(8)?,
            holds_waiting: row.get(9)?,
            enrolled: day(&row.get::<_, String>(10)?)?,
            reading_history: if row.get::<_, i64>(11)? == 1 {
                ReadingHistory::Kept
            } else {
                ReadingHistory::NotKept
            },
            owed: Money(row.get(12)?),
        })
    })?;
    rows.collect()
}

impl PatronDesk for ElzevirStore {
    fn apply(
        &self,
        actor: StaffId,
        command: PatronCommand,
    ) -> Result<PatronOutput, PatronDeskError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Patrons(command))
            .map_err(|error| match error {
                SubmitError::Busy => PatronDeskError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(output)) => Ok(output),
            Ok(_) => Err(unavailable("the writer answered with another result")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => {
                Err(PatronDeskError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }

    fn patron(&self, id: PatronId) -> Result<Option<Patron>, PatronDeskError> {
        self.readers()
            .read(|c| {
                let Some(mut patron) = c.query_row(PATRON, [id.0], patron_of).optional()? else {
                    return Ok::<_, rusqlite::Error>(None);
                };
                patron.fields.extra = crate::patron_fields::values_of(c, id.0)?;
                patron.extra_lines = crate::patron_fields::lines_of(c, id.0, false)?;
                patron.guarantors = crate::guarantors::read(c, id)?;
                patron.due_notices = crate::due_notices::read(c, DueNoticeOwner::Patron(id))?;
                Ok(Some(patron))
            })
            .map_err(unavailable)
    }

    fn export(&self, id: PatronId) -> Result<Option<serde_json::Value>, PatronDeskError> {
        self.readers()
            .read(|c| crate::patron_export::export(c, id))
            .map_err(unavailable)
    }

    fn search(&self, query: &PatronQuery) -> Result<Vec<PatronRow>, PatronDeskError> {
        let cpf = query.cpf.as_ref().map(|cpf| cpf.digits().to_owned());
        let name = query.name.as_deref().map(contains);
        let limit = i64::try_from(MAX_SEARCH_ROWS).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| {
                let exact = search_rows(
                    c,
                    SEARCH_EXACT,
                    &query.cardnumber,
                    cpf.as_deref(),
                    None,
                    limit,
                )?;
                if !exact.is_empty() {
                    return Ok(exact);
                }
                search_rows(
                    c,
                    SEARCH_NAMES,
                    &query.cardnumber,
                    cpf.as_deref(),
                    name.as_deref(),
                    limit,
                )
            })
            .map_err(unavailable)
    }

    fn categories(&self) -> Result<Vec<PatronCategory>, PatronDeskError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT c.id, c.name, c.enrolment_months, c.enrolment_until,
                            (SELECT count(*) FROM patrons p WHERE p.category_id = c.id),
                            c.guarantee, c.may_guarantee, c.guarantees_limit, c.family_limit
                     FROM patron_categories c ORDER BY c.name, c.id",
                )?;
                let rows = statement.query_map([], |row| {
                    let months: Option<u16> = row.get(2)?;
                    let until: Option<String> = row.get(3)?;
                    let enrolment = match (months, until) {
                        (Some(months), _) => Enrolment::Months(months),
                        (None, Some(until)) => Enrolment::Until(day(&until)?),
                        // The table's CHECK keeps one of the two; read a broken row as
                        // a failure rather than inventing a period.
                        (None, None) => return Err(rusqlite::Error::InvalidQuery),
                    };
                    Ok(PatronCategory {
                        id: PatronCategoryId(row.get(0)?),
                        name: row.get(1)?,
                        enrolment,
                        patrons: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
                        guarantee: elzevir_domain::guarantor::GuaranteeRule::from_number(
                            row.get(5)?,
                        ),
                        may_guarantee: row.get::<_, i64>(6)? != 0,
                        limits: elzevir_domain::guarantor::GuaranteeLimits {
                            guarantees: row.get::<_, Option<i64>>(7)?.map(Money),
                            family: row.get::<_, Option<i64>>(8)?.map(Money),
                        },
                    })
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(unavailable)
    }

    fn guarantors(
        &self,
        id: PatronId,
    ) -> Result<elzevir_app::guarantors::Guarantors, PatronDeskError> {
        self.readers()
            .read(|c| crate::guarantors::read(c, id))
            .map_err(unavailable)
    }

    fn relationships(&self) -> Result<Vec<String>, PatronDeskError> {
        self.readers()
            .read(crate::guarantors::relationships)
            .map_err(unavailable)
    }

    fn fields(&self) -> Result<Vec<elzevir_app::patron_fields::PatronFieldLine>, PatronDeskError> {
        self.readers()
            .read(crate::patron_fields::fields)
            .map_err(unavailable)
    }
}

impl PatronAccounts for ElzevirStore {
    fn credentials(
        &self,
        cardnumber: &str,
    ) -> Result<Option<PatronCredentials>, PatronAccountError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT id, coalesce(nullif(first_name, ''), surname), password_hash
                     FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL",
                    params![cardnumber],
                    |row| {
                        Ok(PatronCredentials {
                            id: PatronId(row.get(0)?),
                            greeting: row.get(1)?,
                            password_hash: row.get(2)?,
                        })
                    },
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn account(&self, id: PatronId) -> Result<Option<PatronAccount>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let Some(mut patron) = c.query_row(PATRON, params![id.0], patron_of).optional()?
                else {
                    return Ok(None);
                };
                patron.extra_lines = crate::patron_fields::lines_of(c, id.0, true)?;
                patron.due_notices = crate::due_notices::read(c, DueNoticeOwner::Patron(id))?;
                let view = crate::guarantors::opac_view(c, id)?;
                let shared = crate::guarantors::shared(c, id)?;
                Ok(Some((patron, view, shared)))
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
            .map(|patron| {
                patron.map(|(patron, guarantor_view, shared)| PatronAccount {
                    name: patron.fields.first_name.as_deref().map_or_else(
                        || patron.fields.surname.clone(),
                        |first| format!("{first} {}", patron.fields.surname),
                    ),
                    cardnumber: patron.fields.cardnumber,
                    branch_name: patron.branch_name,
                    category_name: patron.category_name,
                    // A stored patron always has its expiry (`patrons.expires` is NOT NULL).
                    expires: patron.fields.expires.unwrap_or(patron.fields.enrolled),
                    reading_history: patron.fields.reading_history,
                    extra_lines: patron.extra_lines,
                    due_notices: patron.due_notices,
                    auto_renew: patron.auto_renew,
                    guarantor_view,
                    shared,
                    has_email: patron
                        .fields
                        .email
                        .as_deref()
                        .is_some_and(|email| !email.trim().is_empty()),
                })
            })
    }

    fn set_reading_history(
        &self,
        id: PatronId,
        choice: ReadingHistory,
    ) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetReadingHistory {
            patron: id,
            reading_history: choice,
        });
        // No staff member acts: the audit log keeps the patron inside the command.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
    }

    fn set_due_notices(&self, id: PatronId, notices: DueNotices) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: id,
            notices,
        });
        // No staff member acts: the audit log keeps the patron inside the command.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
    }

    fn set_auto_renew(&self, id: PatronId, on: bool) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetAutoRenew { patron: id, on });
        // No staff member acts: the audit log keeps the patron inside the command.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
    }

    fn set_guarantor_view(
        &self,
        id: PatronId,
        view: elzevir_domain::guarantor::GuarantorView,
    ) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetGuarantorView { patron: id, view });
        // No staff member acts: the audit log keeps the patron inside the command.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
    }

    fn upgrade_password(
        &self,
        id: PatronId,
        password_hash: String,
    ) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: id,
            password_hash: Some(password_hash),
        });
        // As for the reading history, the patron acts, not a staff member.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::contains;

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(contains("a_b%c\\"), "%a\\_b\\%c\\\\%");
    }
}
