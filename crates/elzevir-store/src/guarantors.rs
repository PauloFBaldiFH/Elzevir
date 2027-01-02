// SPDX-License-Identifier: GPL-3.0-or-later
//! Guarantors: the library's relationships, the categories' rules and the links between
//! patrons (docs/specs/circulation/guarantors.md, items 1 to 7).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::guarantors::{GuarantorLine, Guarantors, SharedGuarantee};
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::read_mark::ReadMark;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::{FamilyDebt, LimitedDebt};
use elzevir_domain::guarantor::{
    GuaranteeLimits, GuaranteeRule, Guarantor, GuarantorFacts, GuarantorRefusal, GuarantorView,
    check_guarantors, read_relationships,
};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::uncounted_debts::UncountedDebts;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::counts_to_loans;
use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

type Applied = Result<PatronOutput, CommandFailed<WriteRefusal>>;

const fn refusal(refusal: GuarantorRefusal) -> CommandFailed<WriteRefusal> {
    refused(PatronRefusal::Guarantors(refusal))
}

/// Applies `patrons.set_guarantors` and `patrons.set_relationships`; any other command
/// changes nothing.
pub(crate) fn apply(connection: &Connection, command: &PatronCommand) -> Applied {
    match command {
        PatronCommand::SetGuarantors {
            patron,
            guarantors,
            read: as_read,
        } => {
            crate::read_marks::unchanged(
                as_read.as_ref(),
                || read(connection, *patron).map(|stored| Some(stored.mark())),
                PatronRefusal::FormStale,
            )?;
            set(connection, *patron, guarantors)
        }
        PatronCommand::SetRelationships {
            names,
            read: as_read,
        } => {
            crate::read_marks::unchanged(
                as_read.as_ref(),
                || relationships(connection).map(|stored| Some(ReadMark::of(&stored))),
                PatronRefusal::FormStale,
            )?;
            set_relationships(connection, names)
        }
        _ => Err(refused(PatronRefusal::UnknownPatron)),
    }
}

/// The library's list of relationships, in order.
pub(crate) fn relationships(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached("SELECT name FROM patron_relationships ORDER BY position")?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Replaces the list (item 1); links keep a name that leaves it.
pub(crate) fn set_relationships(connection: &Connection, names: &[String]) -> Applied {
    let names = read_relationships(&names.join("\n")).map_err(refusal)?;
    connection
        .execute("DELETE FROM patron_relationships", [])
        .map_err(StoreError::from)?;
    for name in names {
        connection
            .execute(
                "INSERT INTO patron_relationships (name) VALUES (?1)",
                [name],
            )
            .map_err(StoreError::from)?;
    }
    Ok(PatronOutput::RelationshipsSet)
}

/// Sets a category's rules (item 2) and limits (item 10); patrons of a category that says
/// never lose their guarantors (item 5).
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    (rule, may_guarantee): (GuaranteeRule, bool),
    limits: GuaranteeLimits,
) -> Applied {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET guarantee = ?2, may_guarantee = ?3,
                 guarantees_limit = ?4, family_limit = ?5, row_version = row_version + 1
             WHERE id = ?1",
            params![
                category.0,
                rule.number(),
                i64::from(may_guarantee),
                limits.guarantees.map(|limit| limit.0),
                limits.family.map(|limit| limit.0)
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    drop_unallowed(connection).map_err(StoreError::from)?;
    Ok(PatronOutput::CategoryChanged(Some(category)))
}

/// Removes the guarantors of patrons whose category says never.
///
/// Koha: `Koha::Patron::store`, which deletes them when the new category cannot be a
/// guarantee.
pub(crate) fn drop_unallowed(connection: &Connection) -> rusqlite::Result<usize> {
    connection.execute(
        "DELETE FROM patron_guarantors WHERE guarantee_id IN (
             SELECT p.id FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE c.guarantee = 0)",
        [],
    )
}

/// The rule of the patron's category and whether they guarantee someone; `None` when
/// there is no such patron.
fn patron_rule(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<(GuaranteeRule, bool)>> {
    connection
        .query_row(
            "SELECT c.guarantee,
                    EXISTS(SELECT 1 FROM patron_guarantors g WHERE g.guarantor_id = p.id)
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE p.id = ?1 AND p.anonymized_at IS NULL",
            [patron.0],
            |row| Ok((GuaranteeRule::from_number(row.get(0)?), row.get(1)?)),
        )
        .optional()
}

/// What the rules need of a patron named as guarantor; `None` for no such patron.
fn facts(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<GuarantorFacts>> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM patron_guarantors g WHERE g.guarantee_id = p.id),
                    c.may_guarantee <> 0
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE p.id = ?1 AND p.anonymized_at IS NULL",
            [patron.0],
            |row| {
                Ok(GuarantorFacts {
                    is_guarantee: row.get(0)?,
                    may_guarantee: row.get(1)?,
                })
            },
        )
        .optional()
}

/// Replaces the patron's guarantors (items 3 and 4).
pub(crate) fn set(connection: &Connection, patron: PatronId, guarantors: &[Guarantor]) -> Applied {
    let (rule, is_guarantor) = patron_rule(connection, patron)
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(PatronRefusal::UnknownPatron))?;
    let listed = relationships(connection).map_err(StoreError::from)?;
    // A relationship already on a link stays valid when it left the list (item 1).
    let mut allowed = listed.clone();
    let kept: Vec<String> = connection
        .prepare("SELECT relationship FROM patron_guarantors WHERE guarantee_id = ?1")
        .and_then(|mut statement| {
            statement
                .query_map([patron.0], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()
        })
        .map_err(StoreError::from)?;
    if !listed.is_empty() {
        allowed.extend(kept.into_iter().filter(|name| !name.is_empty()));
    }
    let mut known = Vec::new();
    for guarantor in guarantors {
        if let Guarantor::Patron { patron: other, .. } = guarantor {
            known.push((*other, facts(connection, *other).map_err(StoreError::from)?));
        }
    }
    let lookup = |id: PatronId| {
        known
            .iter()
            .find(|(other, _)| *other == id)
            .and_then(|(_, facts)| *facts)
    };
    check_guarantors((patron, rule, is_guarantor), guarantors, &allowed, lookup)
        .map_err(refusal)?;
    connection
        .execute(
            "DELETE FROM patron_guarantors WHERE guarantee_id = ?1",
            [patron.0],
        )
        .map_err(StoreError::from)?;
    for guarantor in guarantors {
        let (other, name, relationship) = match guarantor {
            Guarantor::Patron {
                patron: other,
                relationship,
            } => (Some(other.0), None, relationship),
            Guarantor::Outside { name, relationship } => (None, Some(name.trim()), relationship),
        };
        connection
            .execute(
                "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, name, relationship)
                 VALUES (?1, ?2, ?3, ?4)",
                params![patron.0, other, name, relationship],
            )
            .map_err(StoreError::from)?;
    }
    Ok(PatronOutput::GuarantorsSet(patron))
}

/// The patron's guarantors and guarantees (item 6).
pub(crate) fn read(connection: &Connection, patron: PatronId) -> rusqlite::Result<Guarantors> {
    let line = |row: &rusqlite::Row<'_>| -> rusqlite::Result<GuarantorLine> {
        let first: Option<String> = row.get(2)?;
        let surname: Option<String> = row.get(3)?;
        let outside: Option<String> = row.get(4)?;
        let name = match (outside, surname) {
            (Some(outside), _) => outside,
            (None, Some(surname)) => match first {
                Some(first) => format!("{first} {surname}"),
                None => surname,
            },
            (None, None) => String::new(),
        };
        Ok(GuarantorLine {
            patron: row.get::<_, Option<i64>>(0)?.map(PatronId),
            cardnumber: row.get(1)?,
            name,
            relationship: row.get(5)?,
        })
    };
    let guarantors = connection
        .prepare_cached(
            "SELECT p.id, p.cardnumber, coalesce(p.preferred_name, p.first_name), p.surname, g.name, g.relationship
             FROM patron_guarantors g LEFT JOIN patrons p ON p.id = g.guarantor_id
             WHERE g.guarantee_id = ?1
             ORDER BY g.guarantor_id IS NULL, p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, g.id",
        )?
        .query_map([patron.0], line)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let guarantees = connection
        .prepare_cached(
            "SELECT p.id, p.cardnumber, coalesce(p.preferred_name, p.first_name), p.surname, NULL, g.relationship
             FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantee_id
             WHERE g.guarantor_id = ?1
             ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id",
        )?
        .query_map([patron.0], line)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let missing = guarantors.is_empty()
        && patron_rule(connection, patron)?
            .is_some_and(|(rule, _)| rule == GuaranteeRule::Required);
    Ok(Guarantors {
        guarantors,
        guarantees,
        missing,
        may_have_dependents: may_have_dependents(connection, patron)?,
        view: own_view(connection, patron)?.unwrap_or_default(),
    })
}

/// Whether a new patron may be registered with this one as guarantor (item 16): their
/// category lets them, they have no guarantors, and some category has guarantors.
fn may_have_dependents(connection: &Connection, patron: PatronId) -> rusqlite::Result<bool> {
    let allowed =
        facts(connection, patron)?.is_some_and(|facts| facts.may_guarantee && !facts.is_guarantee);
    Ok(allowed
        && connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM patron_categories WHERE guarantee <> 0)",
            [],
            |row| row.get(0),
        )?)
}

/// What the patron lets their guarantors see; `None` for no such patron.
fn own_view(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<GuarantorView>> {
    connection
        .query_row(
            "SELECT guarantor_sees_checkouts, guarantor_sees_fines FROM patrons WHERE id = ?1",
            [patron.0],
            |row| {
                Ok(GuarantorView {
                    checkouts: row.get::<_, i64>(0)? != 0,
                    fines: row.get::<_, i64>(1)? != 0,
                })
            },
        )
        .optional()
}

/// What the patron lets their guarantors see, for the OPAC; `None` when no guarantor is a
/// patron, as only a patron signs in to see it (item 13).
pub(crate) fn opac_view(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<GuarantorView>> {
    let has_guarantor: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM patron_guarantors
                       WHERE guarantee_id = ?1 AND guarantor_id IS NOT NULL)",
        [patron.0],
        |row| row.get(0),
    )?;
    if has_guarantor {
        own_view(connection, patron)
    } else {
        Ok(None)
    }
}

/// The patron's guarantees who let them see something, by surname (item 14).
///
/// Koha: `opac/opac-user.pl` and `opac/opac-account.pl` (`relatives`).
pub(crate) fn shared(
    connection: &Connection,
    guarantor: PatronId,
) -> rusqlite::Result<Vec<SharedGuarantee>> {
    connection
        .prepare_cached(
            "SELECT p.id, coalesce(p.preferred_name, p.first_name), p.surname, p.guarantor_sees_checkouts,
                    p.guarantor_sees_fines
             FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantee_id
             WHERE g.guarantor_id = ?1 AND p.anonymized_at IS NULL
               AND (p.guarantor_sees_checkouts <> 0 OR p.guarantor_sees_fines <> 0)
             ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id",
        )?
        .query_map([guarantor.0], |row| {
            let first: Option<String> = row.get(1)?;
            let surname: String = row.get(2)?;
            Ok(SharedGuarantee {
                patron: PatronId(row.get(0)?),
                name: first.map_or_else(|| surname.clone(), |first| format!("{first} {surname}")),
                view: GuarantorView {
                    checkouts: row.get::<_, i64>(3)? != 0,
                    fines: row.get::<_, i64>(4)? != 0,
                },
            })
        })?
        .collect()
}

/// Records what the patron lets their guarantors see (item 13).
pub(crate) fn set_view(
    connection: &Connection,
    patron: PatronId,
    view: GuarantorView,
    as_read: Option<&ReadMark>,
) -> Applied {
    crate::read_marks::unchanged(
        as_read,
        || read(connection, patron).map(|stored| Some(ReadMark::of(&stored.view))),
        PatronRefusal::FormStale,
    )?;
    let changed = connection
        .execute(
            "UPDATE patrons SET guarantor_sees_checkouts = ?2, guarantor_sees_fines = ?3
             WHERE id = ?1 AND anonymized_at IS NULL",
            params![patron.0, i64::from(view.checkouts), i64::from(view.fines)],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    Ok(PatronOutput::GuarantorViewSet(patron))
}

/// What the patron's guarantees owe that counts to the limit of loans.
const GUARANTEES_OWE: &str = concat!(
    "SELECT coalesce(sum(outstanding), 0) FROM account_lines
     WHERE patron_id IN (SELECT guarantee_id FROM patron_guarantors WHERE guarantor_id = ?1)
       AND ",
    counts_to_loans!()
);

/// What the patron's guarantees owe together, whether the category limits it or not
/// (docs/specs/circulation/discharge.md, item 5).
pub(crate) fn guarantees_owe(connection: &Connection, patron: PatronId) -> rusqlite::Result<Money> {
    connection
        .prepare_cached(
            "SELECT coalesce(sum(outstanding), 0) FROM account_lines
             WHERE debit_type IS NOT NULL AND patron_id IN (
                 SELECT guarantee_id FROM patron_guarantors WHERE guarantor_id = ?1)",
        )?
        .query_row([patron.0], |row| row.get(0))
        .map(Money)
}

/// What the family owes: the patron's guarantors, or for a patron without any the
/// guarantors of their guarantees, and all those guarantors' guarantees, each once. Only what
/// counts to the limit of loans.
const FAMILY_OWES: &str = concat!(
    "WITH mine AS (
         SELECT guarantor_id AS id FROM patron_guarantors
         WHERE guarantee_id = ?1 AND guarantor_id IS NOT NULL),
     guarantors AS (
         SELECT id FROM mine
         UNION SELECT other.guarantor_id FROM patron_guarantors own
             JOIN patron_guarantors other ON other.guarantee_id = own.guarantee_id
         WHERE own.guarantor_id = ?1 AND other.guarantor_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM mine)),
     family AS (
         SELECT id FROM guarantors
         UNION SELECT guarantee_id FROM patron_guarantors
         WHERE guarantor_id IN (SELECT id FROM guarantors))
     SELECT coalesce(sum(outstanding), 0) FROM account_lines
     WHERE patron_id IN (SELECT id FROM family) AND ",
    counts_to_loans!()
);

/// What the patron's family owes, for each limit the patron's category sets (item 10), but the
/// debts of the kinds `spared`.
///
/// Koha: `Koha::Patron::is_patron_inside_charge_limits` and `relationships_debt`, with
/// the guarantors and this patron included.
pub(crate) fn family_debt(
    connection: &Connection,
    patron: PatronId,
    spared: UncountedDebts,
) -> rusqlite::Result<FamilyDebt> {
    let limits: Option<(Option<i64>, Option<i64>)> = connection
        .query_row(
            "SELECT c.guarantees_limit, c.family_limit
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id WHERE p.id = ?1",
            [patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (guarantees, family) = limits.unwrap_or_default();
    let debt = |limit: Option<i64>, sql: &str| -> rusqlite::Result<Option<LimitedDebt>> {
        // A zero limit is off, as Koha's `||` falls through a category's zero.
        let Some(limit) = limit.filter(|limit| *limit != 0) else {
            return Ok(None);
        };
        let owed =
            connection.query_row(sql, params![patron.0, spared.between_commas()], |row| {
                row.get(0)
            })?;
        Ok(Some(LimitedDebt {
            owed: Money(owed),
            limit: Money(limit),
        }))
    };
    Ok(FamilyDebt {
        guarantees: debt(guarantees, GUARANTEES_OWE)?,
        family: debt(family, FAMILY_OWES)?,
    })
}
