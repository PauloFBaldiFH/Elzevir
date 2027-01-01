// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron port on SQLite: commands through the writer, reads through the pool
//! (docs/specs/circulation/patrons.md, items 10 to 14).

use std::collections::BTreeMap;

use elzevir_app::circulation_rules::DueNoticeOwner;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::{
    PatronAccount, PatronAccountError, PatronAccounts, PatronCredentials,
};
use elzevir_app::patrons::{
    MAX_NAME, MAX_SEARCH_ROWS, Patron, PatronCategory, PatronCommand, PatronDesk, PatronDeskError,
    PatronFields, PatronOutput, PatronPage, PatronQuery, PatronRow, PatronSuggestion,
    ReadingHistory,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::enrolment_fee::enrolment_fee;
use elzevir_domain::language::Language;
use elzevir_domain::mobile_number::MobileNumber;
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::opac_policy::SignInWith;
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

fn unavailable(error: impl std::fmt::Display) -> PatronDeskError {
    PatronDeskError::Unavailable(error.to_string())
}

/// A stored date; a malformed one is a storage failure, never a guess.
fn day(text: &str) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })
}

pub(crate) fn optional_day(text: Option<&str>) -> rusqlite::Result<Option<Date>> {
    text.map(day).transpose()
}

pub(crate) const PATRON: &str =
    "SELECT p.id, p.row_version, p.cardnumber, p.surname, p.first_name, p.cpf,
                             p.date_of_birth, p.email, p.phone, p.address, p.branch_id,
                             p.category_id, p.enrolled, p.expires, p.staff_note,
                             p.reading_history, b.name, c.name,
                             p.password_hash IS NOT NULL, p.auto_renew, p.mobile_number,
                             p.external_id, p.preferred_name, p.second_email,
                             (SELECT notice_email FROM circulation_settings WHERE id = 1),
                             p.notice_language, p.last_active_on
                      FROM patrons p
                      JOIN branches b ON b.id = p.branch_id
                      JOIN patron_categories c ON c.id = p.category_id
                      WHERE p.id = ?1 AND p.anonymized_at IS NULL";

/// The address the notices of `patron` go to: their own, or a guarantor's while the library
/// sends them there (docs/specs/circulation/guarantors.md, item 22).
fn notice_address(connection: &Connection, patron: &Patron) -> rusqlite::Result<Option<String>> {
    crate::notice_destinations::notice_email(connection)?.of(
        connection,
        patron.id,
        (
            patron.fields.email.as_deref(),
            patron.fields.second_email.as_deref(),
        ),
    )
}

pub(crate) fn patron_of(row: &Row<'_>) -> rusqlite::Result<Patron> {
    let cpf: Option<String> = row.get(5)?;
    let (email, second_email): (Option<String>, Option<String>) = (row.get(7)?, row.get(23)?);
    let choice = NoticeEmail::saved(row.get::<_, Option<String>>(24)?.as_deref());
    let notice_email = choice.pick(email.as_deref(), second_email.as_deref());
    Ok(Patron {
        id: PatronId(row.get(0)?),
        row_version: row.get(1)?,
        fields: PatronFields {
            cardnumber: row.get(2)?,
            surname: row.get(3)?,
            first_name: row.get(4)?,
            preferred_name: row.get(22)?,
            // A CPF that no longer parses is shown as absent rather than failing the record.
            external_id: row.get(21)?,
            cpf: cpf.as_deref().and_then(|digits| Cpf::parse(digits).ok()),
            date_of_birth: optional_day(row.get::<_, Option<String>>(6)?.as_deref())?,
            email,
            second_email,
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
        covered: Vec::new(),
        notice_email,
        guarantors: elzevir_app::guarantors::Guarantors::default(),
        due_notices: DueNotices::default(),
        auto_renew: row.get(19)?,
        last_active: optional_day(row.get::<_, Option<String>>(26)?.as_deref())?,
        // A language no longer written reads as the library's, as the CPF above.
        notice_language: row
            .get::<_, Option<String>>(25)?
            .and_then(|tag| Language::from_tag(&tag)),
    })
}

/// The row a search shows, for the patrons `$filter` keeps, then `$tail`. The category and
/// branch names are scalar subqueries rather than joins, so a step over one table keeps a
/// plan that does not depend on the planner's statistics: after a bulk import the
/// statistics can still describe an empty library, and a join then scans every patron.
// Unit separator between due moments: a zoned date-time never holds it.
macro_rules! search_row {
    ($filter:expr, $tail:literal) => {
        concat!(
            "SELECT p.id, p.cardnumber, p.surname, coalesce(p.preferred_name, p.first_name),
                    (SELECT c.name FROM patron_categories c WHERE c.id = p.category_id),
                    p.expires,
                    (SELECT b.name FROM branches b WHERE b.id = p.branch_id),
                    (SELECT group_concat(l.due, char(31)) FROM loans l
                     WHERE l.patron_id = p.id),
                    (SELECT count(DISTINCT coalesce(-h.request_id, h.id)) FROM holds h
                     WHERE h.patron_id = p.id),
                    (SELECT count(*) FROM holds h
                     WHERE h.patron_id = p.id AND h.found = 'W'),
                    p.enrolled, p.reading_history,
                    (SELECT coalesce(sum(a.outstanding), 0) FROM account_lines a
                     WHERE a.patron_id = p.id AND a.debit_type IS NOT NULL),
                    iif(p.preferred_name IS NULL, NULL, p.first_name)
             FROM patrons p
             WHERE p.anonymized_at IS NULL AND ",
            $filter,
            $tail
        )
    };
}

/// The first step (docs/specs/circulation/patrons.md, item 10): `?1` the card number, `?2`
/// the CPF digits. Only the unique indexes of the card number, the former card numbers, the
/// CPF and the external identifier, one index lookup per branch of the `UNION`, so a card
/// scan costs the same in a library of any size.
const EXACT_IDS: &str = "SELECT id FROM patrons WHERE cardnumber = ?1
                         UNION SELECT patron_id FROM patron_former_cards WHERE cardnumber = ?1
                         UNION SELECT id FROM patrons WHERE cpf = ?2
                         UNION SELECT id FROM patrons WHERE external_id = ?1";

/// The patrons of the branches the account sees (staff-profiles.md, item 42b): `$branches` a
/// JSON list of them, or null for every branch.
macro_rules! in_sight {
    ($branch:literal, $branches:literal) => {
        concat!(
            "(",
            $branches,
            " IS NULL OR ",
            $branch,
            " IN (SELECT value FROM json_each(",
            $branches,
            ")))"
        )
    };
}

/// One patron the first step found and the account sees, by row id.
const EXACT_ROW: &str = search_row!("p.id = ?1", "");

/// One page of the second step, when the first found nobody: the patrons whose words begin
/// with the typed ones (item 52). `?1` the words for the text index, `?2` the most rows,
/// `?3` the rows skipped, `?4` the branches in sight. The page is chosen on the names alone, so a name half the library
/// has does not count the loans and holds of every patron who has it.
const SEARCH_WORDS: &str = search_row!(
    concat!(
        "p.id IN (SELECT named.id FROM patron_names JOIN patrons named
                     ON named.id = patron_names.rowid
              WHERE patron_names MATCH ?1 AND ",
        in_sight!("named.branch_id", "?4"),
        " ORDER BY named.surname COLLATE NAMES, coalesce(named.preferred_name, named.first_name) COLLATE NAMES,
                       named.id LIMIT ?2 OFFSET ?3)"
    ),
    " ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id"
);

/// How many patrons the second step finds in all; `?1` the words for the text index, `?2`
/// null, for an account that sees every branch: the index alone answers.
const COUNT_WORDS: &str =
    "SELECT count(*) FROM patron_names WHERE patron_names MATCH ?1 AND ?2 IS NULL";

/// [`COUNT_WORDS`] of the branches in sight, `?2`.
const COUNT_WORDS_IN_SIGHT: &str = concat!(
    "SELECT count(*) FROM patron_names JOIN patrons named ON named.id = patron_names.rowid
     WHERE patron_names MATCH ?1 AND ",
    in_sight!("named.branch_id", "?2")
);
/// The patrons suggested while someone types (bar-suggestions.md, item 16): `?1` the words
/// for the text index, `?2` the most rows, `?3` the branches in sight.
const SUGGEST: &str = concat!(
    "SELECT p.id, p.cardnumber, p.surname, coalesce(p.preferred_name, p.first_name),
            (SELECT c.name FROM patron_categories c WHERE c.id = p.category_id),
            (SELECT b.name FROM branches b
             WHERE b.id = p.branch_id AND (SELECT count(*) FROM branches) > 1)
     FROM patron_names JOIN patrons p ON p.id = patron_names.rowid
     WHERE patron_names MATCH ?1 AND p.anonymized_at IS NULL AND ",
    in_sight!("p.branch_id", "?3"),
    " ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id LIMIT ?2"
);

/// The last step's filter, when no word begins with the typed text: the text inside a name
/// or a searchable additional field. No index holds the middle of a word, so this step
/// reads every patron. `?1` a `LIKE` pattern.
macro_rules! inside_filter {
    () => {
        "(p.surname || ' ' || coalesce(p.first_name, '') LIKE ?1 ESCAPE '\\'
          OR coalesce(p.first_name, '') || ' ' || p.surname LIKE ?1 ESCAPE '\\'
          OR (p.preferred_name IS NOT NULL
              AND (p.surname || ' ' || p.preferred_name LIKE ?1 ESCAPE '\\'
                   OR p.preferred_name || ' ' || p.surname LIKE ?1 ESCAPE '\\'))
          OR EXISTS (SELECT 1 FROM patron_field_values v
                     JOIN patron_fields f ON f.id = v.field_id AND f.searchable = 1
                     LEFT JOIN patron_field_options o ON o.id = v.option_id
                     WHERE v.patron_id = p.id
                       AND coalesce(o.label, v.text) LIKE ?1 ESCAPE '\\'))"
    };
}

/// One page of the last step: `?2` the most rows, `?3` the rows skipped, `?4` the branches in
/// sight.
const SEARCH_INSIDE: &str = search_row!(
    concat!(in_sight!("p.branch_id", "?4"), " AND ", inside_filter!()),
    " ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id LIMIT ?2 OFFSET ?3"
);

/// How many patrons the last step finds in all; `?2` the branches in sight.
const COUNT_INSIDE: &str = concat!(
    "SELECT count(*) FROM patrons p WHERE p.anonymized_at IS NULL AND ",
    in_sight!("p.branch_id", "?2"),
    " AND ",
    inside_filter!()
);

/// The most typed words a search uses: a name has fewer, and each one costs a reading of
/// the index.
const MAX_SEARCH_WORDS: usize = 16;

/// The most characters a surname and a given name have together. A longer text is inside no
/// name and no field, and `LIKE` refuses a pattern of tens of thousands of characters.
const LONGEST_NAMES: usize = 2 * MAX_NAME + 1;

/// What was typed as a question to the text index: every word, in any order, each one the
/// beginning of a word of the name or of a searchable field. Quoted, a word is only text,
/// so the operators of the index's language mean nothing here. Text too short to look for
/// in names finds only a whole word of a searchable field (patron-attributes.md, item 14).
fn typed_words(query: &PatronQuery) -> String {
    match &query.name {
        None => format!("fields : {}", quoted(&query.cardnumber)),
        Some(name) => beginnings(name),
    }
}

/// Every word of `text`, quoted, as the beginning of a word.
fn beginnings(text: &str) -> String {
    // The index reads a zero byte as the end of the question.
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .take(MAX_SEARCH_WORDS)
        .map(|word| format!("{}*", quoted(word)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `word` as text alone in the language of the index.
fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('"', "\"\""))
}

/// One page of a step of the search by name, with the total it finds.
fn named_page(
    c: &Connection,
    (page, count): (&str, &str),
    text: &str,
    sight: Option<&str>,
    offset: usize,
) -> rusqlite::Result<PatronPage> {
    let limit = i64::try_from(MAX_SEARCH_ROWS).unwrap_or(i64::MAX);
    let skipped = i64::try_from(offset).unwrap_or(i64::MAX);
    let rows = search_rows(c, page, params![text, limit, skipped, sight])?;
    // A first page that is not full holds every match: no count to run.
    let total = if offset == 0 && rows.len() < MAX_SEARCH_ROWS {
        rows.len() as u64
    } else {
        c.prepare_cached(count)?
            .query_row(params![text, sight], |row| row.get::<_, i64>(0))?
            // A count is never negative.
            .unsigned_abs()
    };
    Ok(PatronPage { rows, total })
}

/// The due moments a search step joins with the unit separator.
fn dues(joined: Option<&str>) -> rusqlite::Result<Vec<Zoned>> {
    joined
        .into_iter()
        .flat_map(|text| text.split('\u{1f}'))
        .map(|text| {
            elzevir_domain::moment::stored(text).map_err(|error| {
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

/// The rows of one search statement, with its parameters bound by position.
fn search_rows(
    c: &Connection,
    step: &str,
    bound: impl rusqlite::Params,
) -> rusqlite::Result<Vec<PatronRow>> {
    let mut statement = c.prepare_cached(step)?;
    let rows = statement.query_map(bound, |row| {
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
            other_first_name: row.get(13)?,
        })
    })?;
    rows.collect()
}

/// Every patron category, by name.
pub(crate) fn categories(c: &Connection) -> Result<Vec<PatronCategory>, StoreError> {
    let fees = crate::enrolment_fees::rules(c)?;
    let mut statement = c.prepare_cached(
        "SELECT c.id, c.name, c.enrolment_months, c.enrolment_until,
                (SELECT count(*) FROM patrons p WHERE p.category_id = c.id),
                c.guarantee, c.may_guarantee, c.guarantees_limit, c.family_limit,
                c.tell_enrolment_end, c.self_renewal, c.self_renewal_before,
                c.self_renewal_after, c.self_renewal_debt,
                c.self_renewal_questions, c.self_renewal_refusal,
                c.age_from, c.age_to, c.next_category_id,
                c.long_overdue_spared,
                c.shelf_pickup_allowed, c.registration_waits,
                c.may_suggest, c.sends_works
         FROM patron_categories c ORDER BY c.name COLLATE NAMES, c.id",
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
        let id = PatronCategoryId(row.get(0)?);
        Ok(PatronCategory {
            id,
            name: row.get(1)?,
            enrolment,
            patrons: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
            guarantee: elzevir_domain::guarantor::GuaranteeRule::from_number(row.get(5)?),
            may_guarantee: row.get::<_, i64>(6)? != 0,
            limits: elzevir_domain::guarantor::GuaranteeLimits {
                guarantees: row.get::<_, Option<i64>>(7)?.map(Money),
                family: row.get::<_, Option<i64>>(8)?.map(Money),
            },
            expiry_notice: row.get(9)?,
            self_renewal: crate::self_renewal::rule(row, 10)?,
            ages: crate::category_ages::ages(row, 16)?,
            fee: enrolment_fee(&fees, id),
            long_overdue_spared: row.get(19)?,
            shelf_pickup_allowed: row.get("shelf_pickup_allowed")?,
            registration_waits: row.get("registration_waits")?,
            may_suggest: row.get("may_suggest")?,
            sends_works: row.get("sends_works")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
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
            Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(branch))) => Err(
                PatronDeskError::Refused(elzevir_app::patrons::PatronRefusal::OtherBranch(branch)),
            ),
            Err(failure) => Err(unavailable(failure)),
        }
    }

    fn patron(&self, id: PatronId) -> Result<Option<Patron>, PatronDeskError> {
        self.readers()
            .read(|c| {
                let Some(mut patron) = c.query_row(PATRON, [id.0], patron_of).optional()? else {
                    return Ok::<_, rusqlite::Error>(None);
                };
                patron.notice_email = notice_address(c, &patron)?;
                patron.fields.extra = crate::patron_fields::values_of(c, id.0)?;
                patron.extra_lines = crate::patron_fields::lines_of(c, id.0, false)?;
                patron.covered = crate::patron_fields::covered_of(c, id.0)?;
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

    fn movement(
        &self,
        id: PatronId,
    ) -> Result<Vec<elzevir_data::personal_data::Movement>, PatronDeskError> {
        self.readers()
            .read(|c| crate::patron_deletion::movement(c, id))
            .map_err(unavailable)
    }

    fn out_of_sight(
        &self,
        actor: StaffId,
        id: PatronId,
    ) -> Result<Option<BranchId>, PatronDeskError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::sight(c, actor.0)?;
                crate::patron_sight::out_of_sight(c, &sight, id)
            })
            .map_err(unavailable)
    }

    fn elsewhere(
        &self,
        actor: StaffId,
        patrons: &[PatronId],
    ) -> Result<BTreeMap<PatronId, BranchId>, PatronDeskError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::sight(c, actor.0)?;
                let mut found = BTreeMap::new();
                for patron in patrons {
                    if let Some(home) = crate::patron_sight::out_of_sight(c, &sight, *patron)? {
                        found.insert(*patron, home);
                    }
                }
                Ok(found)
            })
            .map_err(|error: StoreError| unavailable(error))
    }

    fn search_page(
        &self,
        actor: StaffId,
        query: &PatronQuery,
        offset: usize,
    ) -> Result<PatronPage, PatronDeskError> {
        let cpf = query.cpf.as_ref().map(|cpf| cpf.digits().to_owned());
        let words = typed_words(query);
        let inside = query
            .name
            .as_deref()
            .filter(|name| name.chars().count() <= LONGEST_NAMES)
            .map(contains);
        self.readers()
            .read(|c| {
                let reach = crate::patron_sight::sight(c, actor.0)?;
                let sight = crate::patron_sight::branches(&reach);
                let sight = sight.as_deref();
                let ids = c
                    .prepare_cached(EXACT_IDS)?
                    .query_map(params![query.cardnumber, cpf], |row| row.get::<_, i64>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut exact = Vec::with_capacity(ids.len());
                for id in ids {
                    if crate::patron_sight::out_of_sight(c, &reach, PatronId(id))?.is_none() {
                        exact.extend(search_rows(c, EXACT_ROW, params![id])?);
                    }
                }
                if !exact.is_empty() {
                    // The order the second step's `ORDER BY` gives: byte order of the
                    // surname, then the given name with none first, then the id.
                    exact.sort_by(|left, right| {
                        (&left.surname, &left.first_name, left.id.0).cmp(&(
                            &right.surname,
                            &right.first_name,
                            right.id.0,
                        ))
                    });
                    let total = exact.len() as u64;
                    let rows = exact
                        .into_iter()
                        .skip(offset)
                        .take(MAX_SEARCH_ROWS)
                        .collect();
                    return Ok::<_, StoreError>(PatronPage { rows, total });
                }
                let count = sight.map_or(COUNT_WORDS, |_| COUNT_WORDS_IN_SIGHT);
                let named = named_page(c, (SEARCH_WORDS, count), &words, sight, offset)?;
                match &inside {
                    Some(inside) if named.total == 0 => {
                        named_page(c, (SEARCH_INSIDE, COUNT_INSIDE), inside, sight, offset)
                            .map_err(StoreError::from)
                    }
                    _ => Ok(named),
                }
            })
            .map_err(unavailable)
    }

    fn suggest(
        &self,
        actor: StaffId,
        text: &str,
        limit: usize,
    ) -> Result<Vec<PatronSuggestion>, PatronDeskError> {
        let words = beginnings(text);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        // The searchable fields stay out: a name would show without the word that found it.
        let asked = format!("name : ({words})");
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                let mut statement = c.prepare_cached(SUGGEST)?;
                let rows = statement.query_map(params![asked, limit, sight], |row| {
                    Ok(PatronSuggestion {
                        id: PatronId(row.get(0)?),
                        cardnumber: row.get(1)?,
                        surname: row.get(2)?,
                        first_name: row.get(3)?,
                        category_name: row.get(4)?,
                        branch_name: row.get(5)?,
                    })
                })?;
                Ok::<_, StoreError>(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .map_err(unavailable)
    }

    fn categories(&self) -> Result<Vec<PatronCategory>, PatronDeskError> {
        self.readers().read(categories).map_err(unavailable)
    }

    fn guarantors(
        &self,
        id: PatronId,
    ) -> Result<elzevir_app::guarantors::Guarantors, PatronDeskError> {
        self.readers()
            .read(|c| crate::guarantors::read(c, id))
            .map_err(unavailable)
    }

    fn possible_duplicates(
        &self,
        actor: StaffId,
        typed: &elzevir_app::patrons::TypedPerson,
    ) -> Result<elzevir_app::patrons::PossibleDuplicates, PatronDeskError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::sight(c, actor.0)?;
                crate::self_registration::desk_duplicates(c, typed, &sight)
                    .map_err(StoreError::from)
            })
            .map_err(unavailable)
    }

    fn relationships(&self) -> Result<Vec<String>, PatronDeskError> {
        self.readers()
            .read(crate::guarantors::relationships)
            .map_err(unavailable)
    }

    fn sensitive_values(
        &self,
        patron: PatronId,
    ) -> Result<Vec<elzevir_app::patron_fields::PatronExtra>, PatronDeskError> {
        self.readers()
            .read(|c| crate::patron_fields::sensitive_of(c, patron.0))
            .map_err(unavailable)
    }

    fn fields(&self) -> Result<Vec<elzevir_app::patron_fields::PatronFieldLine>, PatronDeskError> {
        self.readers()
            .read(crate::patron_fields::fields)
            .map_err(unavailable)
    }

    fn values_outside_format(
        &self,
    ) -> Result<Vec<(elzevir_domain::patron::PatronFieldId, u64)>, PatronDeskError> {
        self.readers()
            .read(crate::patron_fields::outside_format)
            .map_err(unavailable)
    }

    fn form_template(
        &self,
        category: Option<PatronCategoryId>,
    ) -> Result<elzevir_app::patron_template::KeptPatronTemplate, PatronDeskError> {
        self.readers()
            .read(|connection| crate::patron_template::kept(connection, category))
            .map_err(unavailable)
    }

    fn categories_with_template(&self) -> Result<Vec<PatronCategoryId>, PatronDeskError> {
        self.readers()
            .read(crate::patron_template::categories)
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
                    "SELECT id, coalesce(preferred_name, nullif(first_name, ''), surname), password_hash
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

    fn savings(&self, id: PatronId, kept_from: Option<Date>) -> Result<Money, PatronAccountError> {
        self.readers()
            .read(|c| crate::patron_reading_history::savings(c, id, kept_from))
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn home_branch(&self, id: PatronId) -> Result<Option<BranchId>, PatronAccountError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT branch_id FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
                    params![id.0],
                    |row| row.get(0).map(BranchId),
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn card_behind(
        &self,
        typed: &str,
        with: SignInWith,
    ) -> Result<Option<String>, PatronAccountError> {
        self.readers()
            .read(|c| crate::patron_sign_in::card_behind(c, typed, with))
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn own_data(&self, id: PatronId) -> Result<Option<serde_json::Value>, PatronAccountError> {
        self.readers()
            .read(|c| crate::patron_export::export(c, id))
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn account(&self, id: PatronId) -> Result<Option<PatronAccount>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let Some(mut patron) = c.query_row(PATRON, params![id.0], patron_of).optional()?
                else {
                    return Ok(None);
                };
                patron.notice_email = notice_address(c, &patron)?;
                patron.extra_lines = crate::patron_fields::lines_of(c, id.0, true)?;
                patron.due_notices = crate::due_notices::read(c, DueNoticeOwner::Patron(id))?;
                let view = crate::guarantors::opac_view(c, id)?;
                let shared = crate::guarantors::shared(c, id)?;
                Ok(Some((patron, view, shared)))
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
            .map(|patron| {
                patron.map(|(patron, guarantor_view, shared)| PatronAccount {
                    name: patron.fields.called().map_or_else(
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
                    notice_language: patron.notice_language,
                    guarantor_view,
                    shared,
                    has_email: patron.notice_email.is_some(),
                })
            })
    }

    fn reading_history(
        &self,
        id: PatronId,
        ask: elzevir_app::patron_account::HistoryAsk,
    ) -> Result<Option<elzevir_app::patron_account::ReadingHistoryPage>, PatronAccountError> {
        self.readers()
            .read(|c| crate::patron_reading_history::page(c, id, &ask))
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn whole_reading_history(
        &self,
        id: PatronId,
        kept_from: Option<Date>,
    ) -> Result<Option<Vec<elzevir_app::patron_account::ReadLoan>>, PatronAccountError> {
        self.readers()
            .read(|c| {
                crate::patron_reading_history::all(
                    c,
                    id,
                    elzevir_app::patron_account::HistoryOrder::Returned,
                    kept_from,
                )
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn ended_holds(
        &self,
        id: PatronId,
        page: usize,
        kept_from: Option<Date>,
    ) -> Result<Option<elzevir_app::patron_account::EndedHoldsPage>, PatronAccountError> {
        self.readers()
            .read(|c| crate::patron_ended_holds::page(c, id, page, kept_from))
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn forget_history(
        &self,
        id: PatronId,
        part: elzevir_app::patrons::HistoryPart,
    ) -> Result<(usize, usize), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::ForgetOwnHistory { patron: id, part });
        // No staff member acts: the audit log keeps the patron inside the command.
        let pending = self
            .submit(command)
            .map_err(|error| PatronAccountError(error.to_string()))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::HistoryForgotten { loans, holds })) => {
                Ok((loans, holds))
            }
            Ok(other) => Err(PatronAccountError(format!("unexpected output {other:?}"))),
            Err(failure) => Err(PatronAccountError(failure.to_string())),
        }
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
            read: None,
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

    fn set_notice_language(
        &self,
        id: PatronId,
        language: Option<Language>,
    ) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetNoticeLanguage {
            patron: id,
            language,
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

    fn set_guarantor_view(
        &self,
        id: PatronId,
        view: elzevir_domain::guarantor::GuarantorView,
    ) -> Result<(), PatronAccountError> {
        let command = WriteCommand::Patrons(PatronCommand::SetGuarantorView {
            patron: id,
            view,
            read: None,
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

    fn note_activity(
        &self,
        id: PatronId,
        activity: Activity,
        day: Date,
    ) -> Result<(), PatronAccountError> {
        let news = self
            .readers()
            .read(|connection| {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                crate::patron_activity::news(connection, &policy, (id, activity, day))
            })
            .map_err(|error| PatronAccountError(error.to_string()))?;
        if !news {
            return Ok(());
        }
        // Nobody waits for it, as for the count below.
        self.submit(WriteCommand::Patrons(PatronCommand::NoteActivity {
            patron: id,
            activity,
            day,
        }))
        .map(|_unread| ())
        .map_err(|error| PatronAccountError(error.to_string()))
    }

    fn count_sign_in(&self, id: PatronId, day: Date) -> Result<(), PatronAccountError> {
        // Nobody waits for a count: the patron is in already.
        self.submit(WriteCommand::Patrons(PatronCommand::CountSignIn {
            patron: id,
            day,
        }))
        .map(|_unread| ())
        .map_err(|error| PatronAccountError(error.to_string()))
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
    use super::{EXACT_IDS, EXACT_ROW, PATRON, contains};
    use crate::{ElzevirHandler, ElzevirStore, StoreConfig};

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(contains("a_b%c\\"), "%a\\_b\\%c\\\\%");
    }

    /// Statistics gathered while the library had one patron, then a bulk import: the plan
    /// of the first step must still look patrons up by index, never scan them (W1-20).
    #[test]
    fn the_exact_step_never_scans_patrons_even_with_stale_statistics() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plan.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let c = rusqlite::Connection::open(&path).unwrap();
        crate::names::teach_order(&c).unwrap();
        c.execute_batch(
            "INSERT INTO branches (name) VALUES ('Synthetic');
             INSERT INTO patron_categories (name, enrolment_months) VALUES ('Synthetic', 12);
             INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES ('V0', 'Volume', 1, 1, '2026-01-01', '2027-01-01');
             ANALYZE;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
             INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 'V' || i, 'Volume', 1, 1, '2026-01-01', '2027-01-01' FROM n;",
        )
        .unwrap();
        let plan = |statement: &str, bound: &[&dyn rusqlite::ToSql]| -> Vec<String> {
            c.prepare(&format!("EXPLAIN QUERY PLAN {statement}"))
                .unwrap()
                .query_map(bound, |row| row.get(3))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        for steps in [plan(EXACT_IDS, &[&"V1", &"V1"]), plan(EXACT_ROW, &[&1])] {
            assert!(
                steps.iter().all(|step| !step.starts_with("SCAN")),
                "{steps:?}"
            );
        }
    }

    /// Statistics gathered while the library had one patron, then a bulk load while the
    /// store was closed: opening the store gathers them again, so the record's reads look
    /// the patron up by id instead of scanning every patron (T-MED-03).
    #[test]
    fn opening_the_store_refreshes_statistics_left_by_a_tiny_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plan.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let load = rusqlite::Connection::open(&path).unwrap();
        load.execute_batch(
            "INSERT INTO branches (name) VALUES ('Synthetic');
             INSERT INTO patron_categories (name, enrolment_months) VALUES ('Synthetic', 12);
             INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
             VALUES ('V0', 'Volume', 1, 1, '2026-01-01', '2027-01-01');
             ANALYZE;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
             INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 'V' || i, 'Volume', 1, 1, '2026-01-01', '2027-01-01' FROM n;",
        )
        .unwrap();
        drop(load);
        let plans = || {
            let c = rusqlite::Connection::open(&path).unwrap();
            crate::names::teach_order(&c).unwrap();
            [PATRON, GUARANTEES]
                .map(|statement| {
                    c.prepare(&format!("EXPLAIN QUERY PLAN {statement}"))
                        .unwrap()
                        .query_map([1], |row| row.get::<_, String>(3))
                        .unwrap()
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap()
                })
                .concat()
        };
        let scans = |steps: &[String]| steps.iter().any(|step| step.starts_with("SCAN p"));
        // The failure this guards against, as it is before the store opens.
        assert!(scans(&plans()), "{:?}", plans());
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let steps = plans();
        assert!(!scans(&steps), "{steps:?}");
        store.shutdown().unwrap();
    }

    /// The guarantees half of the record (`crate::guarantors::read`), which joins patrons.
    const GUARANTEES: &str = "SELECT p.id, p.cardnumber,
                                     coalesce(p.preferred_name, p.first_name), p.surname, NULL,
                                     g.relationship
                              FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantee_id
                              WHERE g.guarantor_id = ?1
                              ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES,
                                       p.id";
}
