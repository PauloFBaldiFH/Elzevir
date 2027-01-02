// SPDX-License-Identifier: GPL-3.0-or-later
//! Making an authority and writing what the library knows of it
//! (docs/specs/catalog/authorities.md, items 105 to 114).

use elzevir_app::author_facts::{Fact, FactKind};
use elzevir_app::authority_duplicates::folded;
use elzevir_app::authority_page::{
    AuthorityDescription, AuthorityPage, AuthorityText, NewAuthority,
};
use elzevir_app::authority_public::PublicAuthority;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogOutput, CatalogRefusal, SubjectUpdate,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind, Vocabulary};
use rusqlite::{Connection, OptionalExtension, params};

use crate::authority_impact::{AGENT_OWN_WORKS, AGENT_RECORDS, SUBJECT_OWN_WORKS, SUBJECT_RECORDS};
use crate::catalog::{optional_term, refused};
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError, WriteTx, authority_notes, authority_search_terms};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// Its kind, name, version, thesaurus and record.
    row: &'static str,
    works: &'static str,
    /// The authority of the other class in the same authority record.
    pair: &'static str,
    /// Another one of the kind of `?1` named `?2`.
    named: &'static str,
    variants: &'static str,
    clear_variants: &'static str,
    add_variant: &'static str,
    bump: &'static str,
    records: (&'static str, &'static str),
}

const AGENT: Class = Class {
    row: "SELECT a.kind, a.heading, a.row_version, NULL, n.id
          FROM agents a LEFT JOIN authority_nodes n ON n.agent_id = a.id WHERE a.id = ?1",
    works: "SELECT count(DISTINCT work_id) FROM authority_uses WHERE agent_id = ?1",
    pair: "SELECT subject_id FROM authority_nodes WHERE agent_id = ?1",
    named: "SELECT other.id FROM agents other JOIN agents this ON this.id = ?1
            WHERE other.kind = this.kind AND other.heading = ?2 AND other.id <> this.id",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
    clear_variants: "DELETE FROM agent_variants WHERE agent_id = ?1",
    add_variant: "INSERT INTO agent_variants (agent_id, position, heading) VALUES (?1, ?2, ?3)",
    bump: "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
    records: (AGENT_OWN_WORKS, AGENT_RECORDS),
};

const SUBJECT: Class = Class {
    row: "SELECT s.kind, s.heading, s.row_version, t.code, n.id
          FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
          LEFT JOIN authority_nodes n ON n.subject_id = s.id
          WHERE s.id = ?1 AND s.uncontrolled = 0",
    works: "SELECT count(DISTINCT work_id) FROM subject_uses WHERE subject_id = ?1",
    pair: "SELECT agent_id FROM authority_nodes WHERE subject_id = ?1 AND agent_id IS NOT NULL",
    named: "SELECT other.id FROM subjects other JOIN subjects this ON this.id = ?1
            WHERE other.kind = this.kind AND other.heading = ?2
              AND coalesce(other.thesaurus, 0) = coalesce(this.thesaurus, 0)
              AND other.uncontrolled = 0 AND other.id <> this.id",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
    clear_variants: "DELETE FROM subject_variants WHERE subject_id = ?1",
    add_variant: "INSERT INTO subject_variants (subject_id, position, heading)
                  VALUES (?1, ?2, ?3)",
    bump: "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
    records: (SUBJECT_OWN_WORKS, SUBJECT_RECORDS),
};

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

fn texts(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(sql)?
        .query_map([id], |row| row.get(0))?
        .collect()
}

/// The authority and the one of the other class in the same record, if any.
fn same_authority(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<LinkedAuthority>> {
    let (class, id) = class_of(authority);
    let pair: Option<i64> = connection
        .prepare_cached(class.pair)?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let other = |id| match authority {
        LinkedAuthority::Agent(_) => LinkedAuthority::Subject(SubjectId(id)),
        LinkedAuthority::Subject(_) => LinkedAuthority::Agent(AgentId(id)),
    };
    Ok([authority].into_iter().chain(pair.map(other)).collect())
}

/// The variant forms the library and the merges gave `authority`, each once.
fn variants(connection: &Connection, authority: LinkedAuthority) -> rusqlite::Result<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    for one in same_authority(connection, authority)? {
        let (class, id) = class_of(one);
        for variant in texts(connection, class.variants, id)? {
            if !found.contains(&variant) {
                found.push(variant);
            }
        }
    }
    Ok(found)
}

/// The class of an authority, as a subject has it: an agent's is the one of its name.
fn kind(authority: LinkedAuthority, code: u8) -> Option<SubjectKind> {
    match authority {
        LinkedAuthority::Subject(_) => SubjectKind::from_code(code),
        LinkedAuthority::Agent(_) => Some(match AgentKind::from_code(code)? {
            AgentKind::Person => SubjectKind::Person,
            AgentKind::Family => SubjectKind::Family,
            AgentKind::Organization => SubjectKind::Organization,
            AgentKind::Meeting => SubjectKind::Meeting,
        }),
    }
}

/// An authority as its page shows it; `None` when there is none, or when it is a term of no
/// list (item 106).
pub(crate) fn page(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<AuthorityPage>> {
    type Row = (u8, String, i64, Option<String>, Option<i64>);
    let (class, id) = class_of(authority);
    let row: Option<Row> = connection
        .prepare_cached(class.row)?
        .query_row([id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .optional()?;
    let Some((code, heading, version, thesaurus, node)) = row else {
        return Ok(None);
    };
    let works: i64 = connection
        .prepare_cached(class.works)?
        .query_row([id], |row| row.get(0))?;
    let record = node
        .map(|node| {
            Ok::<_, rusqlite::Error>(AuthorityText {
                variants: texts(
                    connection,
                    "SELECT heading FROM authority_variants WHERE node_id = ?1 ORDER BY position",
                    node,
                )?,
                notes: authority_notes::of_record(connection, node)?,
            })
        })
        .transpose()?;
    Ok(Some(AuthorityPage {
        authority,
        kind: kind(authority, code)
            .ok_or_else(|| rusqlite::Error::IntegralValueOutOfRange(0, code.into()))?,
        heading,
        thesaurus,
        version,
        works: usize::try_from(works).unwrap_or(usize::MAX),
        text: AuthorityText {
            variants: variants(connection, authority)?,
            notes: authority_notes::of(connection, authority)?,
        },
        record,
    }))
}

/// What a reader may be told of `authority` (items 125 to 128): a term of no list has its
/// name alone.
pub(crate) fn public(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<PublicAuthority>> {
    let Some(shown) = page(connection, authority)? else {
        return term(connection, authority);
    };
    let halves = same_authority(connection, authority)?;
    let agent = halves.iter().find_map(|half| match half {
        LinkedAuthority::Agent(id) => Some(id.0),
        LinkedAuthority::Subject(_) => None,
    });
    let notes = |kind| {
        let record = shown.record.iter().flat_map(|record| &record.notes);
        record
            .chain(&shown.text.notes)
            .filter(move |note| note.kind == kind)
            .map(|note| note.text.clone())
    };
    let facts = match agent {
        Some(agent) => {
            let node = connection
                .prepare_cached("SELECT id FROM authority_nodes WHERE agent_id = ?1")?
                .query_row([agent], |row| row.get(0))
                .optional()?;
            crate::author_facts::of_agent(connection, agent, node)?
        }
        None => notes(AuthorityNoteKind::Biography)
            .map(|text| Fact {
                kind: FactKind::History,
                text,
                since: None,
                until: None,
                address: None,
            })
            .collect(),
    };
    let scope = notes(AuthorityNoteKind::Scope).collect();
    let mut seen = vec![folded(&shown.heading)];
    let record = shown.record.into_iter().flat_map(|record| record.variants);
    let variants = record
        .chain(shown.text.variants)
        .filter(|variant| {
            let key = folded(variant);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        })
        .collect();
    Ok(Some(PublicAuthority {
        authority,
        kind: shown.kind,
        heading: shown.heading,
        variants,
        scope,
        facts,
    }))
}

/// A term of no list, which has no page of its own for the staff.
fn term(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<PublicAuthority>> {
    let LinkedAuthority::Subject(SubjectId(id)) = authority else {
        return Ok(None);
    };
    let found: Option<(u8, String)> = connection
        .prepare_cached("SELECT kind, heading FROM subjects WHERE id = ?1")?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(found.and_then(|(code, heading)| {
        Some(PublicAuthority {
            authority,
            kind: SubjectKind::from_code(code)?,
            heading,
            variants: Vec::new(),
            scope: Vec::new(),
            facts: Vec::new(),
        })
    }))
}

/// Writes `text` over what the library wrote of the authority `shown`. A line its record
/// already says is dropped (item 111), and a new variant form that is the name of another
/// authority is refused (item 107).
fn write(connection: &Connection, shown: &AuthorityPage, text: &AuthorityText) -> Checked<()> {
    let (class, id) = class_of(shown.authority);
    let empty = AuthorityText::default();
    let record = shown.record.as_ref().unwrap_or(&empty);
    let in_record: Vec<String> = record.variants.iter().map(|v| folded(v)).collect();
    let forms: Vec<&String> = text
        .variants
        .iter()
        .filter(|variant| !in_record.contains(&folded(variant)))
        .collect();
    for form in forms
        .iter()
        .filter(|form| !shown.text.variants.contains(form))
    {
        let other: Option<i64> = connection
            .prepare_cached(class.named)
            .and_then(|mut named| {
                named
                    .query_row(params![id, form], |row| row.get(0))
                    .optional()
            })
            .map_err(StoreError::from)?;
        if let Some(other) = other {
            return Err(refused(CatalogRefusal::VariantIsAnAuthority {
                heading: (*form).clone(),
                other: match shown.authority {
                    LinkedAuthority::Agent(_) => LinkedAuthority::Agent(AgentId(other)),
                    LinkedAuthority::Subject(_) => LinkedAuthority::Subject(SubjectId(other)),
                },
            }));
        }
    }
    let notes: Vec<_> = text
        .notes
        .iter()
        .filter(|note| !record.notes.contains(note))
        .cloned()
        .collect();
    let write = || -> rusqlite::Result<()> {
        for one in same_authority(connection, shown.authority)? {
            let (class, id) = class_of(one);
            connection.execute(class.clear_variants, [id])?;
            let mut add = connection.prepare_cached(class.add_variant)?;
            for (position, form) in (0_i64..).zip(&forms) {
                add.execute(params![id, position, form])?;
            }
        }
        authority_notes::write(connection, shown.authority, &notes)
    };
    write().map_err(StoreError::from)?;
    // A term that became a name is no longer only for the search (item 60).
    authority_search_terms::drop_names(connection, shown.authority)?;
    Ok(())
}

pub(crate) fn read(connection: &Connection, authority: LinkedAuthority) -> Checked<AuthorityPage> {
    page(connection, authority)
        .map_err(StoreError::from)?
        .ok_or_else(|| {
            refused(match authority {
                LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
                LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
            })
        })
}

/// The authority of the class and name of `new`, which a second one would repeat.
fn taken(connection: &Connection, new: &NewAuthority) -> Checked<()> {
    let found: Option<i64> = match new.kind.agent() {
        Some(kind) => connection.query_row(
            "SELECT id FROM agents WHERE kind = ?1 AND heading = ?2 ORDER BY id LIMIT 1",
            params![kind.code(), new.heading],
            |row| row.get(0),
        ),
        None => connection.query_row(
            "SELECT s.id FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
             WHERE s.kind = ?1 AND s.heading = ?2 AND t.code IS ?3 AND s.uncontrolled = 0
             ORDER BY s.id LIMIT 1",
            params![new.kind.code(), new.heading, new.thesaurus],
            |row| row.get(0),
        ),
    }
    .optional()
    .map_err(StoreError::from)?;
    let heading = new.heading.clone();
    match (found, new.kind.agent()) {
        (None, _) => Ok(()),
        (Some(other), Some(_)) => Err(refused(CatalogRefusal::AgentHeadingTaken {
            heading,
            other: AgentId(other),
        })),
        (Some(other), None) => Err(refused(CatalogRefusal::SubjectHeadingTaken {
            heading,
            other: SubjectId(other),
        })),
    }
}

/// `catalog.make_authority`: an authority no Work names yet (item 105).
pub(crate) fn make(tx: &WriteTx<'_>, new: &NewAuthority) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    taken(connection, new)?;
    let authority = if let Some(kind) = new.kind.agent() {
        connection
            .execute(
                concat!(
                    "INSERT INTO agents (id, kind, heading, identity) VALUES (",
                    next_id!(agents),
                    ", ?1, ?2, '')"
                ),
                params![kind.code(), new.heading],
            )
            .map_err(StoreError::from)?;
        LinkedAuthority::Agent(AgentId(connection.last_insert_rowid()))
    } else {
        let thesaurus = optional_term(connection, Vocabulary::Thesaurus, new.thesaurus.as_deref())?;
        connection
            .execute(
                concat!(
                    "INSERT INTO subjects (id, kind, heading, thesaurus, identity)
                         VALUES (",
                    next_id!(subjects),
                    ", ?1, ?2, ?3, '')"
                ),
                params![new.kind.code(), new.heading, thesaurus],
            )
            .map_err(StoreError::from)?;
        LinkedAuthority::Subject(SubjectId(connection.last_insert_rowid()))
    };
    let made = read(connection, authority)?;
    write(connection, &made, &new.text)?;
    Ok(CatalogOutput::AuthorityWritten {
        authority,
        row_version: made.version,
    })
}

/// `catalog.describe_authority`: what the library writes of an authority, replaced whole
/// (items 106 to 111).
pub(crate) fn describe(
    tx: &WriteTx<'_>,
    description: &AuthorityDescription,
) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let authority = description.authority;
    let mut shown = read(connection, authority)?;
    if shown.version != description.version {
        return Err(refused(CatalogRefusal::Stale {
            read: description.version,
            current: shown.version,
        }));
    }
    if let Some(heading) = description
        .heading
        .as_ref()
        .filter(|heading| **heading != shown.heading)
    {
        // One in use is corrected in its block, which says what the correction reaches.
        if shown.works > 0 {
            return Err(refused(CatalogRefusal::AuthorityInUse(shown.heading)));
        }
        rename(tx, &shown, heading)?;
        shown = read(connection, authority)?;
    }
    write(connection, &shown, &description.text)?;
    if read(connection, authority)?.text == shown.text {
        return Ok(CatalogOutput::AuthorityWritten {
            authority,
            row_version: shown.version,
        });
    }
    Ok(CatalogOutput::AuthorityWritten {
        authority,
        row_version: touched(tx, authority)?,
    })
}

/// Counts a change of `authority`, in its record's other class too, and of the records that
/// show it: the version it has now.
pub(crate) fn touched(tx: &WriteTx<'_>, authority: LinkedAuthority) -> Checked<i64> {
    let connection = tx.connection();
    let mut row_version = 0;
    for one in same_authority(connection, authority).map_err(StoreError::from)? {
        let (class, id) = class_of(one);
        let version: i64 = connection
            .query_row(class.bump, [id], |row| row.get(0))
            .map_err(StoreError::from)?;
        if one == authority {
            row_version = version;
        }
        crate::authorities::records_changed(tx, class.records, id)?;
    }
    Ok(row_version)
}

/// Corrects the name of an authority no Work names: nobody saw the old one, so it is no
/// variant form.
fn rename(tx: &WriteTx<'_>, shown: &AuthorityPage, heading: &str) -> Checked<()> {
    let changes = vec![
        AgentChange::Heading(heading.to_owned()),
        AgentChange::DropOldForm(true),
    ];
    match shown.authority {
        LinkedAuthority::Agent(agent) => crate::authorities::update_agent(
            tx,
            &AgentUpdate {
                agent,
                row_version: shown.version,
                changes,
                works: None,
            },
        ),
        LinkedAuthority::Subject(subject) => crate::authorities::update_subject(
            tx,
            &SubjectUpdate {
                subject,
                row_version: shown.version,
                changes,
                works: None,
            },
        ),
    }
    .map(|_| ())
}
