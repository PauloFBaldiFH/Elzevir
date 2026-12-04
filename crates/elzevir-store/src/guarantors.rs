// SPDX-License-Identifier: GPL-3.0-or-later
//! Guarantors: the library's relationships, the categories' rules and the links between
//! patrons (docs/specs/circulation/guarantors.md, items 1 to 7).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::guarantors::{GuarantorLine, Guarantors};
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_domain::guarantor::{
    GuaranteeRule, Guarantor, GuarantorFacts, GuarantorRefusal, check_guarantors,
    read_relationships,
};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use rusqlite::{Connection, OptionalExtension, params};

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
        PatronCommand::SetGuarantors { patron, guarantors } => set(connection, *patron, guarantors),
        PatronCommand::SetRelationships(names) => set_relationships(connection, names),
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

/// Sets a category's rules (item 2); patrons of a category that says never lose their
/// guarantors (item 5).
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    rule: GuaranteeRule,
    may_guarantee: bool,
) -> Applied {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET guarantee = ?2, may_guarantee = ?3,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, rule.number(), i64::from(may_guarantee)],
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
            "SELECT p.id, p.cardnumber, p.first_name, p.surname, g.name, g.relationship
             FROM patron_guarantors g LEFT JOIN patrons p ON p.id = g.guarantor_id
             WHERE g.guarantee_id = ?1
             ORDER BY g.guarantor_id IS NULL, p.surname, p.first_name, g.id",
        )?
        .query_map([patron.0], line)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let guarantees = connection
        .prepare_cached(
            "SELECT p.id, p.cardnumber, p.first_name, p.surname, NULL, g.relationship
             FROM patron_guarantors g JOIN patrons p ON p.id = g.guarantee_id
             WHERE g.guarantor_id = ?1
             ORDER BY p.surname, p.first_name, p.id",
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
    })
}
