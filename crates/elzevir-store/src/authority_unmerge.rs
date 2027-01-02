// SPDX-License-Identifier: GPL-3.0-or-later
//! What a merge of two authorities keeps, and `catalog.undo_authority_merge`
//! (docs/specs/catalog/authority-merge.md, items 55 to 64; ADR 0026, level 3).

use elzevir_app::authority_merge::MergedPair;
use elzevir_app::authority_own_relations::OwnRelation;
use elzevir_app::authority_page::AuthorityNote;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{
    AuthoritiesApart, AuthorityManifest, AuthorityUnmergeRefusal, FORMAT, Joined,
    KeptAuthorityMerge, Names, RecordAside, RemovedAuthority, RemovedSubject, UndoAuthorityMerge,
    WorkLink, links_apart,
};
use elzevir_app::catalog::{AuthorityLink, CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, BatchId, InstanceId, SubjectId, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::edition_contributions;
use crate::{
    CommandFailed, StoreError, WriteTx, authority_notes, authority_own_identifiers,
    authority_own_relations, authority_search_terms,
};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// Its name in the tables of merges.
    name: &'static str,
    linked: fn(i64) -> LinkedAuthority,
    /// `?1` the authority: its row, in the order [`removed`] reads.
    row: &'static str,
    /// `?1` its number, or none for the next one; the rest in the order of `row`.
    bring_back: &'static str,
    /// `?1` kind, `?2` heading, `?3` identity, `?4` thesaurus, `?5` subdivisions.
    taken: &'static str,
    /// `?1` the authority: its heading.
    heading: &'static str,
    /// `?1` the authority: its variant forms, in order.
    variants: &'static str,
    /// `?1` the authority.
    forget_variants: &'static str,
    /// `?1` the authority, `?2` position, `?3` heading.
    add_variant: &'static str,
    /// `?1` the authority.
    bump: &'static str,
    /// `?1` the authority: the Works that name it.
    works: &'static str,
    /// `?1` the authority: its authority record.
    record: &'static str,
    /// `?1` the record, `?2` the authority that has it, `?3` the one that gets it back,
    /// `?4` its version.
    move_record: &'static str,
    /// The links of a Work to authorities of the class.
    of_work: Links,
    /// The links of an Instance to them.
    of_edition: &'static Links,
}

/// The statements of the links of one kind of owner, a Work or an Instance: constants, never
/// built from input.
struct Links {
    /// `?1` the owner: position, authority, relator, relator term, main-entry mark.
    read: &'static str,
    /// `?1` the owner: link, kind and value of the identifiers of its links, in order.
    identifiers: &'static str,
    /// `?1` the owner; the identifiers go by `ON DELETE CASCADE`.
    forget: &'static str,
    /// `?1` the owner, `?2` position, `?3` authority, `?4` relator, `?5` relator term, `?6`
    /// main-entry mark.
    add_link: &'static str,
    /// `?1` the owner, `?2` link, `?3` position, `?4` kind, `?5` value.
    add_identifier: &'static str,
    /// `?1` a merge, `?2` the owner, `?3` its links before, `?4` after.
    keep: &'static str,
    /// `?1` a merge: each owner, with its links before and after.
    kept: &'static str,
}

/// Where the links of the Works a merge changed are.
macro_rules! kept_links {
    ($table:literal, $owner:literal) => {
        [
            concat!(
                "INSERT INTO ",
                $table,
                " (merge_id, ",
                $owner,
                ", before, after) VALUES (?1, ?2, ?3, ?4)"
            ),
            concat!(
                "SELECT ",
                $owner,
                ", before, after FROM ",
                $table,
                " WHERE merge_id = ?1 ORDER BY ",
                $owner
            ),
            concat!("DELETE FROM ", $table, " WHERE merge_id = ?1"),
        ]
    };
}

const WORKS_KEPT: [&str; 3] = kept_links!("authority_merge_works", "work_id");
const EDITIONS_KEPT: [&str; 3] = kept_links!("authority_merge_instances", "instance_id");

/// The links of an Instance to agents; none is a main entry (authorities.md, item 91).
const OF_EDITION: Links = Links {
    read: "SELECT position, agent_id, role, role_term, 0 FROM instance_contributions
            WHERE instance_id = ?1 ORDER BY position",
    identifiers: "SELECT contribution, kind, value FROM instance_contribution_identifiers
                  WHERE instance_id = ?1 ORDER BY contribution, position",
    forget: "DELETE FROM instance_contributions WHERE instance_id = ?1",
    add_link:
        "INSERT INTO instance_contributions (instance_id, position, agent_id, role, role_term)
               SELECT ?1, ?2, ?3, ?4, ?5 WHERE ?6 = 0",
    add_identifier: "INSERT INTO instance_contribution_identifiers
                         (instance_id, contribution, position, kind, value)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
    keep: EDITIONS_KEPT[0],
    kept: EDITIONS_KEPT[1],
};

/// The links of an Instance to its places of publication (authorities.md, item 101).
const PLACES_OF_EDITION: Links = Links {
    read: "SELECT position, subject_id, NULL, NULL, 0 FROM instance_places
            WHERE instance_id = ?1 ORDER BY position",
    identifiers: "SELECT place, kind, value FROM instance_place_identifiers
                  WHERE instance_id = ?1 ORDER BY place, position",
    forget: "DELETE FROM instance_places WHERE instance_id = ?1",
    add_link: "INSERT INTO instance_places (instance_id, position, subject_id)
               SELECT ?1, ?2, ?3 WHERE ?4 IS NULL AND ?5 IS NULL AND ?6 = 0",
    add_identifier: "INSERT INTO instance_place_identifiers
                         (instance_id, place, position, kind, value)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
    keep: EDITIONS_KEPT[0],
    kept: EDITIONS_KEPT[1],
};

const AGENT: Class = Class {
    name: "agent",
    linked: |id| LinkedAuthority::Agent(AgentId(id)),
    row: "SELECT kind, heading, identity, name_parts, row_version, NULL, '', 0
          FROM agents WHERE id = ?1",
    bring_back: "INSERT INTO agents (id, kind, heading, identity, name_parts, row_version)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE ?7 IS NULL AND ?8 = '' AND ?9 = 0",
    taken: "SELECT id FROM agents
            WHERE kind = ?1 AND heading = ?2 AND identity = ?3 AND ?4 IS NULL AND ?5 = ''",
    heading: "SELECT heading FROM agents WHERE id = ?1",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM agent_variants WHERE agent_id = ?1",
    add_variant: "INSERT INTO agent_variants (agent_id, position, heading) VALUES (?1, ?2, ?3)",
    bump: "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1",
    works: "SELECT DISTINCT work_id FROM contributions WHERE agent_id = ?1",
    record: "SELECT id FROM authority_nodes WHERE agent_id = ?1",
    move_record: "UPDATE authority_nodes SET agent_id = ?3, agent_version = ?4
                  WHERE id = ?1 AND agent_id = ?2",
    of_edition: &OF_EDITION,
    of_work: Links {
        read: "SELECT position, agent_id, role, role_term, is_primary FROM contributions
                WHERE work_id = ?1 ORDER BY position",
        identifiers: "SELECT contribution, kind, value FROM contribution_identifiers
                      WHERE work_id = ?1 ORDER BY contribution, position",
        forget: "DELETE FROM contributions WHERE work_id = ?1",
        add_link:
            "INSERT INTO contributions (work_id, position, agent_id, role, role_term, is_primary)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        add_identifier: "INSERT INTO contribution_identifiers
                             (work_id, contribution, position, kind, value)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
        keep: WORKS_KEPT[0],
        kept: WORKS_KEPT[1],
    },
};

const SUBJECT: Class = Class {
    name: "subject",
    linked: |id| LinkedAuthority::Subject(SubjectId(id)),
    row: "SELECT kind, heading, identity, name_parts, row_version, thesaurus, subdivisions,
                 uncontrolled
          FROM subjects WHERE id = ?1",
    bring_back: "INSERT INTO subjects (id, kind, heading, identity, name_parts, row_version,
                                       thesaurus, subdivisions, uncontrolled)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    taken: "SELECT id FROM subjects
            WHERE kind = ?1 AND heading = ?2 AND identity = ?3
              AND coalesce(thesaurus, 0) = coalesce(?4, 0) AND subdivisions = ?5",
    heading: "SELECT heading FROM subjects WHERE id = ?1",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM subject_variants WHERE subject_id = ?1",
    add_variant: "INSERT INTO subject_variants (subject_id, position, heading)
                  VALUES (?1, ?2, ?3)",
    bump: "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1",
    works: "SELECT DISTINCT work_id FROM work_subjects WHERE subject_id = ?1",
    record: "SELECT id FROM authority_nodes WHERE subject_id = ?1",
    move_record: "UPDATE authority_nodes SET subject_id = ?3, subject_version = ?4
                  WHERE id = ?1 AND subject_id = ?2",
    of_edition: &PLACES_OF_EDITION,
    of_work: Links {
        read: "SELECT position, subject_id, NULL, NULL, 0 FROM work_subjects
                WHERE work_id = ?1 ORDER BY position",
        identifiers: "SELECT subject, kind, value FROM subject_identifiers
                      WHERE work_id = ?1 ORDER BY subject, position",
        forget: "DELETE FROM work_subjects WHERE work_id = ?1",
        add_link: "INSERT INTO work_subjects (work_id, position, subject_id)
                   SELECT ?1, ?2, ?3 WHERE ?4 IS NULL AND ?5 IS NULL AND ?6 = 0",
        add_identifier: "INSERT INTO subject_identifiers (work_id, subject, position, kind, value)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
        keep: WORKS_KEPT[0],
        kept: WORKS_KEPT[1],
    },
};

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// Opens the batch of an entry that merges `asked` pairs (ADR 0026, decision 10).
pub(crate) fn open_batch(
    tx: &WriteTx<'_>,
    change: &serde_json::Value,
    asked: usize,
) -> Result<BatchId, StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO operation_batches
             (domain, change, author_id, started_at, finished_at, asked, changed)
         VALUES ('records', ?1, (SELECT id FROM staff_accounts WHERE id = ?2),
                 unixepoch(), unixepoch(), ?3, ?3)",
        params![
            change.to_string(),
            tx.actor(),
            i64::try_from(asked).unwrap_or(i64::MAX)
        ],
    )?;
    Ok(BatchId(connection.last_insert_rowid()))
}

/// A list of the kept authority as it is before the merge.
const fn joined<T>(before: Vec<T>) -> Joined<T> {
    Joined {
        before,
        after: Vec::new(),
    }
}

/// The merge being written, as it is kept.
pub(crate) struct Keeping {
    class: &'static Class,
    removed: i64,
    kept: i64,
    merge: i64,
    manifest: AuthorityManifest,
}

impl Keeping {
    /// Reads what the merge of `pair` is about to change, but for the Works.
    pub(crate) fn start(
        tx: &WriteTx<'_>,
        pair: MergedPair,
        batch: BatchId,
    ) -> Result<Self, StoreError> {
        let connection = tx.connection();
        let (class, removed) = class_of(pair.from());
        let (_, kept) = class_of(pair.into());
        let numbers = |sql: &str| -> rusqlite::Result<Vec<i64>> {
            connection
                .prepare_cached(sql)?
                .query_map(params![class.name, removed], |row| row.get(0))?
                .collect()
        };
        let had = Lists::of(connection, class, kept)?;
        let mut withdrawn = authority_own_identifiers::withdrawn(connection, pair.from())?;
        withdrawn.extend(authority_own_identifiers::withdrawn(
            connection,
            pair.into(),
        )?);
        let manifest = AuthorityManifest {
            format: FORMAT,
            removed: removed_row(connection, class, removed)?,
            kept_heading: connection
                .query_row_cached(class.heading, params![kept], |row| row.get(0))?,
            variants: joined(had.variants),
            search_terms: joined(had.search_terms),
            identifiers: joined(had.identifiers),
            notes: joined(had.notes),
            relations: joined(had.relations),
            withdrawn,
            record: connection
                .query_row_cached(class.record, params![removed], |row| row.get(0))
                .optional()?,
            aside: None,
            led_here: numbers(
                "SELECT removed FROM authority_merges WHERE class = ?1 AND kept = ?2
                 ORDER BY removed",
            )?,
            distinct: numbers(
                "SELECT iif(low = ?2, high, low) FROM authority_distinct
                 WHERE class = ?1 AND (low = ?2 OR high = ?2) ORDER BY 1",
            )?,
        };
        connection.execute_cached(
            "INSERT INTO authority_merge_undo (batch_id, audit_seq, class, removed, kept)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![batch.0, tx.audit_seq(), class.name, removed, kept],
        )?;
        Ok(Self {
            class,
            removed,
            kept,
            merge: connection.last_insert_rowid(),
            manifest,
        })
    }

    /// The record of the one removed is set aside in `row`, and the same entry merges
    /// `with`, the other authority it describes (authority-merge.md, items 70 and 71).
    pub(crate) fn record_aside(&mut self, row: i64, with: Option<LinkedAuthority>) {
        self.manifest.record = None;
        self.manifest.aside = Some(RecordAside { row, with });
    }

    /// The links of `work` now.
    pub(crate) fn links(
        &self,
        connection: &Connection,
        work: WorkId,
    ) -> Result<Vec<WorkLink>, StoreError> {
        links(
            connection,
            &self.class.of_work,
            work.0,
            (self.removed, self.kept),
        )
    }

    /// The links of the edition `edition` now.
    pub(crate) fn edition_links(
        &self,
        connection: &Connection,
        edition: InstanceId,
    ) -> Result<Vec<WorkLink>, StoreError> {
        links(
            connection,
            self.class.of_edition,
            edition.0,
            (self.removed, self.kept),
        )
    }

    /// Keeps the links `work` had `before`, and those the merge left it.
    pub(crate) fn work(
        &self,
        connection: &Connection,
        work: WorkId,
        before: &[WorkLink],
    ) -> Result<(), StoreError> {
        let after = self.links(connection, work)?;
        self.keep(connection, &self.class.of_work, work.0, [before, &after])
    }

    /// The same for the edition `edition`.
    pub(crate) fn edition(
        &self,
        connection: &Connection,
        edition: InstanceId,
        before: &[WorkLink],
    ) -> Result<(), StoreError> {
        let after = self.edition_links(connection, edition)?;
        self.keep(
            connection,
            self.class.of_edition,
            edition.0,
            [before, &after],
        )
    }

    fn keep(
        &self,
        connection: &Connection,
        sql: &Links,
        owner: i64,
        [before, after]: [&[WorkLink]; 2],
    ) -> Result<(), StoreError> {
        connection.execute_cached(
            sql.keep,
            params![
                self.merge,
                owner,
                serde_json::to_string(before)?,
                serde_json::to_string(after)?
            ],
        )?;
        Ok(())
    }

    /// Keeps the rest, once the kept one has the names and identifiers of both.
    pub(crate) fn finish(mut self, connection: &Connection) -> Result<(), StoreError> {
        let left = Lists::of(connection, self.class, self.kept)?;
        self.manifest.variants.after = left.variants;
        self.manifest.search_terms.after = left.search_terms;
        self.manifest.identifiers.after = left.identifiers;
        self.manifest.notes.after = left.notes;
        self.manifest.relations.after = left.relations;
        write_manifest(connection, self.merge, &self.manifest)
    }
}

fn write_manifest(
    connection: &Connection,
    merge: i64,
    manifest: &AuthorityManifest,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE authority_merge_undo SET manifest = ?2 WHERE id = ?1",
        params![merge, serde_json::to_string(manifest)?],
    )?;
    Ok(())
}

fn removed_row(
    connection: &Connection,
    class: &Class,
    id: i64,
) -> Result<RemovedAuthority, StoreError> {
    let subject = class.name == SUBJECT.name;
    let mut authority = connection.query_row_cached(class.row, params![id], |row| {
        Ok(RemovedAuthority {
            kind: row.get(0)?,
            heading: row.get(1)?,
            identity: row.get(2)?,
            name_parts: row.get(3)?,
            row_version: row.get(4)?,
            variants: Vec::new(),
            search_terms: Vec::new(),
            identifiers: Vec::new(),
            notes: Vec::new(),
            relations: Vec::new(),
            subject: subject
                .then(|| {
                    Ok::<_, rusqlite::Error>(RemovedSubject {
                        thesaurus: row.get(5)?,
                        subdivisions: row.get(6)?,
                        uncontrolled: row.get(7)?,
                    })
                })
                .transpose()?,
        })
    })?;
    let lists = Lists::of(connection, class, id)?;
    authority.variants = lists.variants;
    authority.search_terms = lists.search_terms;
    authority.identifiers = lists.identifiers;
    authority.notes = lists.notes;
    authority.relations = lists.relations;
    Ok(authority)
}

fn variants(connection: &Connection, class: &Class, id: i64) -> Result<Vec<String>, StoreError> {
    Ok(connection
        .prepare_cached(class.variants)?
        .query_map(params![id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

fn links(
    connection: &Connection,
    sql: &Links,
    owner: i64,
    (removed, kept): (i64, i64),
) -> Result<Vec<WorkLink>, StoreError> {
    let mut links: Vec<WorkLink> = connection
        .prepare_cached(sql.read)?
        .query_map(params![owner], |row| {
            let authority: i64 = row.get(1)?;
            Ok(WorkLink {
                position: row.get(0)?,
                names: if authority == removed {
                    Names::Removed
                } else if authority == kept {
                    Names::Kept
                } else {
                    Names::Other(authority)
                },
                role: row.get(2)?,
                role_term: row.get(3)?,
                primary: row.get(4)?,
                identifiers: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut statement = connection.prepare_cached(sql.identifiers)?;
    let identifiers = statement.query_map(params![owner], |row| {
        Ok((row.get::<_, i64>(0)?, (row.get(1)?, row.get(2)?)))
    })?;
    for identifier in identifiers {
        let (position, identifier) = identifier?;
        if let Some(link) = links.iter_mut().find(|link| link.position == position) {
            link.identifiers.push(identifier);
        }
    }
    Ok(links)
}

fn write_links(
    connection: &Connection,
    sql: &Links,
    owner: i64,
    links: &[WorkLink],
    (removed, kept): (i64, i64),
) -> Result<(), StoreError> {
    connection.execute_cached(sql.forget, params![owner])?;
    for link in links {
        let authority = match link.names {
            Names::Removed => removed,
            Names::Kept => kept,
            Names::Other(other) => other,
        };
        connection.execute_cached(
            sql.add_link,
            params![
                owner,
                link.position,
                authority,
                link.role,
                link.role_term,
                link.primary
            ],
        )?;
        for ((kind, value), position) in link.identifiers.iter().zip(0_i64..) {
            connection.execute_cached(
                sql.add_identifier,
                params![owner, link.position, position, kind, value],
            )?;
        }
    }
    Ok(())
}

/// A merge that stands, as its row says.
struct Merge {
    id: i64,
    batch: i64,
    kept: i64,
    manifest: AuthorityManifest,
}

fn manifest_of(id: i64, text: &str) -> Result<AuthorityManifest, StoreError> {
    let manifest: AuthorityManifest = serde_json::from_str(text)?;
    if manifest.format > FORMAT {
        return Err(StoreError::Serialize(format!(
            "the manifest of authority merge {id} has the newer format {}",
            manifest.format
        )));
    }
    Ok(manifest)
}

fn read(
    connection: &Connection,
    class: &Class,
    entry: i64,
    removed: i64,
) -> Result<Option<Merge>, StoreError> {
    let found: Option<(i64, i64, i64, String)> = connection
        .query_row_cached(
            "SELECT id, batch_id, kept, manifest FROM authority_merge_undo
             WHERE audit_seq = ?1 AND class = ?2 AND removed = ?3 AND manifest IS NOT NULL",
            params![entry, class.name, removed],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    found
        .map(|(id, batch, kept, manifest)| {
            Ok(Merge {
                id,
                batch,
                kept,
                manifest: manifest_of(id, &manifest)?,
            })
        })
        .transpose()
}

fn stopped(refusal: AuthorityUnmergeRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::AuthorityUnmerge(refusal))
}

/// `catalog.undo_authority_merge` (item 57).
pub(crate) fn undo(tx: &WriteTx<'_>, command: UndoAuthorityMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let asked = Undoing::read(connection, command.merge, command.removed)?;
    let Some(aside) = asked.merge.manifest.aside else {
        // Read before the record goes back, which is where the identifiers are.
        let now = Lists::of(connection, asked.class, asked.merge.kept)?;
        let back = bring_back(connection, asked.class, asked.removed, &asked.merge)?;
        return Ok(CatalogOutput::AuthoritiesApart(
            asked.take_apart(tx, back, &now)?,
        ));
    };
    // The record comes back whole, with both authorities it describes (item 74).
    let mut halves = vec![asked];
    if let Some(with) = aside.with {
        halves.push(Undoing::read(connection, command.merge, with)?);
    }
    let (mut subject, mut agent) = (None, None);
    let mut back = Vec::with_capacity(halves.len());
    for half in &halves {
        let number = bring_back(connection, half.class, half.removed, &half.merge)?;
        let version = half.merge.manifest.removed.row_version + 1;
        match (half.class.linked)(number) {
            LinkedAuthority::Agent(id) => agent = Some((id, version)),
            LinkedAuthority::Subject(id) => subject = Some((id, version)),
        }
        back.push(number);
    }
    let subject = subject.ok_or_else(|| stopped(AuthorityUnmergeRefusal::Unknown))?;
    crate::authority_records_aside::bring_back(connection, aside.row, subject, agent)?;
    let mut done: Option<AuthoritiesApart> = None;
    for (half, back) in halves.into_iter().zip(back) {
        let now = Lists::of(connection, half.class, half.merge.kept)?;
        let apart = half.take_apart(tx, back, &now)?;
        if let Some(done) = &mut done {
            done.left += apart.left;
            for work in apart.works {
                if !done.works.contains(&work) {
                    done.works.push(work);
                }
            }
        } else {
            done = Some(apart);
        }
    }
    done.map(CatalogOutput::AuthoritiesApart)
        .ok_or_else(|| stopped(AuthorityUnmergeRefusal::Unknown))
}

/// A merge about to be undone, which nothing stands in the way of.
struct Undoing {
    class: &'static Class,
    removed: i64,
    merge: Merge,
}

impl Undoing {
    fn read(connection: &Connection, entry: i64, authority: LinkedAuthority) -> Checked<Self> {
        let (class, removed) = class_of(authority);
        let merge = read(connection, class, entry, removed)?
            .ok_or_else(|| stopped(AuthorityUnmergeRefusal::Unknown))?;
        if let Some(refusal) = in_the_way(connection, class, &merge)? {
            return Err(stopped(refusal));
        }
        Ok(Self {
            class,
            removed,
            merge,
        })
    }

    /// Each of the two has its own again: the one that came back as `back`, and the one
    /// kept, whose lists are `now`.
    fn take_apart(
        self,
        tx: &WriteTx<'_>,
        back: i64,
        now: &Lists,
    ) -> Result<AuthoritiesApart, StoreError> {
        let connection = tx.connection();
        let Self {
            class,
            removed,
            merge,
        } = self;
        give_back_lists(connection, class, back, &merge, now)?;
        let (works, mut left) = give_back_links(connection, &class.of_work, back, &merge)?;
        let mut works: Vec<WorkId> = works.into_iter().map(WorkId).collect();
        let (editions, editions_left) =
            give_back_links(connection, class.of_edition, back, &merge)?;
        left += editions_left;
        lead_back(connection, class, removed, back, &merge)?;
        close(tx, back, &merge)?;

        let mut touched = named_in(connection, class, back)?;
        touched.extend(named_in(connection, class, merge.kept)?);
        touched.sort_by_key(|work| work.0);
        touched.dedup();
        crate::authority_merge::works_changed(tx, &touched)?;
        let mut named = edition_contributions::naming(connection, (class.linked)(back))?;
        named.extend(edition_contributions::naming(
            connection,
            (class.linked)(merge.kept),
        )?);
        edition_contributions::changed(tx, named.iter(), &touched)?;
        for edition in editions {
            let work = edition_contributions::work_of(connection, InstanceId(edition))?;
            if !works.contains(&work) {
                works.push(work);
            }
        }
        Ok(AuthoritiesApart {
            back: (class.linked)(back),
            kept: (class.linked)(merge.kept),
            works,
            left,
        })
    }
}

/// Why the merge stays, when it does (item 60).
fn in_the_way(
    connection: &Connection,
    class: &Class,
    merge: &Merge,
) -> Result<Option<AuthorityUnmergeRefusal>, StoreError> {
    let went: Option<String> = connection
        .query_row_cached(
            "SELECT manifest ->> '$.kept_heading' FROM authority_merge_undo
             WHERE class = ?1 AND removed = ?2 AND id > ?3 AND manifest IS NOT NULL",
            params![class.name, merge.kept, merge.id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(heading) = went {
        return Ok(Some(AuthorityUnmergeRefusal::KeptMerged(heading)));
    }
    if heading_of(connection, class, merge.kept)?.is_none() {
        return Ok(Some(AuthorityUnmergeRefusal::Unknown));
    }
    let later: Option<String> = connection
        .query_row_cached(
            "SELECT later.manifest ->> '$.removed.heading' FROM authority_merge_undo later
             WHERE later.class = ?1 AND later.kept = ?2 AND later.id > ?3
               AND later.manifest IS NOT NULL
               AND (EXISTS (SELECT 1 FROM authority_merge_works mine
                            JOIN authority_merge_works theirs ON theirs.merge_id = later.id
                                                             AND theirs.work_id = mine.work_id
                            WHERE mine.merge_id = ?3
                              AND json_array_length(theirs.after)
                                  < json_array_length(theirs.before))
                    OR EXISTS (SELECT 1 FROM authority_merge_instances mine
                               JOIN authority_merge_instances theirs
                                 ON theirs.merge_id = later.id
                                AND theirs.instance_id = mine.instance_id
                               WHERE mine.merge_id = ?3
                                 AND json_array_length(theirs.after)
                                     < json_array_length(theirs.before)))
             ORDER BY later.id DESC LIMIT 1",
            params![class.name, merge.kept, merge.id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(heading) = later {
        return Ok(Some(AuthorityUnmergeRefusal::Later(heading)));
    }
    let was = &merge.manifest.removed;
    let subject = was.subject.as_ref();
    let other: Option<i64> = connection
        .query_row_cached(
            class.taken,
            params![
                was.kind,
                was.heading,
                was.identity,
                subject.and_then(|subject| subject.thesaurus),
                subject.map_or("", |subject| subject.subdivisions.as_str())
            ],
            |row| row.get(0),
        )
        .optional()?;
    Ok(other.map(|other| AuthorityUnmergeRefusal::HeadingTaken {
        heading: was.heading.clone(),
        other: (class.linked)(other),
    }))
}

fn heading_of(
    connection: &Connection,
    class: &Class,
    id: i64,
) -> Result<Option<String>, StoreError> {
    Ok(connection
        .query_row_cached(class.heading, params![id], |row| row.get(0))
        .optional()?)
}

/// The authority is in the catalog again, by its number unless another has it now.
fn bring_back(
    connection: &Connection,
    class: &Class,
    removed: i64,
    merge: &Merge,
) -> Result<i64, StoreError> {
    let was = &merge.manifest.removed;
    let subject = was.subject.as_ref();
    let number = heading_of(connection, class, removed)?
        .is_none()
        .then_some(removed);
    let version = was.row_version + 1;
    connection.execute_cached(
        class.bring_back,
        params![
            number,
            was.kind,
            was.heading,
            was.identity,
            was.name_parts,
            version,
            subject.and_then(|subject| subject.thesaurus),
            subject.map_or("", |subject| subject.subdivisions.as_str()),
            subject.is_some_and(|subject| subject.uncontrolled)
        ],
    )?;
    let back = connection.last_insert_rowid();
    write_variants(connection, class, back, &was.variants)?;
    if let Some(record) = merge.manifest.record {
        connection.execute_cached(
            class.move_record,
            params![record, merge.kept, back, version],
        )?;
    }
    Ok(back)
}

fn write_variants(
    connection: &Connection,
    class: &Class,
    id: i64,
    forms: &[String],
) -> Result<(), StoreError> {
    connection.execute_cached(class.forget_variants, params![id])?;
    for (form, position) in forms.iter().zip(0_i64..) {
        connection.execute_cached(class.add_variant, params![id, position, form])?;
    }
    Ok(())
}

/// The lists of the authority kept as they are before the undoing writes.
struct Lists {
    variants: Vec<String>,
    search_terms: Vec<String>,
    identifiers: Vec<AuthorityLink>,
    notes: Vec<AuthorityNote>,
    relations: Vec<OwnRelation>,
}

impl Lists {
    fn of(connection: &Connection, class: &Class, id: i64) -> Result<Self, StoreError> {
        let authority = (class.linked)(id);
        Ok(Self {
            variants: variants(connection, class, id)?,
            search_terms: authority_search_terms::of(connection, authority)?,
            identifiers: authority_own_identifiers::of(connection, authority)?,
            notes: authority_notes::of(connection, authority)?,
            relations: authority_own_relations::of(connection, authority)?,
        })
    }
}

/// The other merges into the same authority that stand, by their number.
fn others(
    connection: &Connection,
    class: &Class,
    merge: &Merge,
) -> Result<Vec<(i64, AuthorityManifest)>, StoreError> {
    connection
        .prepare_cached(
            "SELECT id, manifest FROM authority_merge_undo
             WHERE class = ?1 AND kept = ?2 AND id <> ?3 AND manifest IS NOT NULL",
        )?
        .query_map(params![class.name, merge.kept, merge.id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?
        .into_iter()
        .map(|(id, manifest)| Ok((id, manifest_of(id, &manifest)?)))
        .collect()
}

/// Each of the two has its variant forms, search-only terms and identifiers again: the kept
/// one, those it is with `now` but for what came with the merge, unless another merge
/// standing brought it too.
fn give_back_lists(
    connection: &Connection,
    class: &Class,
    back: i64,
    merge: &Merge,
    now: &Lists,
) -> Result<(), StoreError> {
    let manifest = &merge.manifest;
    let was = &manifest.removed;
    let mut others = others(connection, class, merge)?;
    let mut brought = Lists {
        variants: Vec::new(),
        search_terms: Vec::new(),
        identifiers: Vec::new(),
        notes: Vec::new(),
        relations: Vec::new(),
    };
    for (_, AuthorityManifest { removed, .. }) in &others {
        brought.variants.push(removed.heading.clone());
        brought.variants.extend_from_slice(&removed.variants);
        brought
            .search_terms
            .extend_from_slice(&removed.search_terms);
        brought.identifiers.extend_from_slice(&removed.identifiers);
        brought.notes.extend_from_slice(&removed.notes);
        brought.relations.extend_from_slice(&removed.relations);
    }
    let forms = manifest.variants.apart(&now.variants, &brought.variants);
    write_variants(connection, class, merge.kept, &forms)?;

    let (removed, kept) = ((class.linked)(back), (class.linked)(merge.kept));
    // After the forms: a term is not also a name.
    let terms = &manifest.search_terms;
    let terms = terms.apart(&now.search_terms, &brought.search_terms);
    authority_search_terms::give_back(connection, removed, was.search_terms.clone())?;
    authority_search_terms::give_back(connection, kept, terms)?;

    let notes = manifest.notes.apart(&now.notes, &brought.notes);
    authority_notes::write(connection, removed, &was.notes)?;
    authority_notes::write(connection, kept, &notes)?;

    let relations = (manifest.relations).apart(&now.relations, &brought.relations);
    authority_own_relations::write(connection, kept, &relations)?;
    authority_own_relations::write(connection, removed, &was.relations)?;

    let own = &manifest.identifiers;
    let links = own.apart(&now.identifiers, &brought.identifiers);
    authority_own_identifiers::write(connection, removed, &was.identifiers)?;
    authority_own_identifiers::write(connection, kept, &links)?;
    // What left a record because it was the other's is not something taken from it.
    let mut others_own = authority_own_identifiers::withdrawn(connection, removed)?;
    others_own.extend(own.added());
    others_own.retain(|link| !manifest.withdrawn.contains(link));
    for authority in [removed, kept] {
        authority_own_identifiers::never_withdrawn(connection, authority, &others_own)?;
    }
    let in_step = crate::authority_records_aside::in_step(connection, kept)?.unwrap_or_default();
    connection.execute_cached(class.bump, params![merge.kept])?;
    if in_step {
        crate::authority_records_aside::keep_in_step(connection, kept)?;
    }

    // To the later merges, what this one had added was the kept one's own.
    for (id, manifest) in others.iter_mut().filter(|(id, _)| *id > merge.id) {
        let undone = &merge.manifest;
        manifest.variants.forget(&undone.variants.added());
        manifest.search_terms.forget(&undone.search_terms.added());
        manifest.identifiers.forget(&own.added());
        manifest.notes.forget(&undone.notes.added());
        manifest.relations.forget(&undone.relations.added());
        manifest.withdrawn.extend_from_slice(&undone.withdrawn);
        write_manifest(connection, *id, manifest)?;
    }
    Ok(())
}

/// Each Work and each edition names again the one that came back (item 58): those that do,
/// and how many stay.
fn give_back_links(
    connection: &Connection,
    sql: &Links,
    back: i64,
    merge: &Merge,
) -> Result<(Vec<i64>, usize), StoreError> {
    let mut statement = connection.prepare_cached(sql.kept)?;
    let mut rows = statement.query(params![merge.id])?;
    let mut owners = Vec::new();
    let mut left = 0;
    while let Some(row) = rows.next()? {
        let owner: i64 = row.get(0)?;
        let before: Vec<WorkLink> = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let after: Vec<WorkLink> = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let now = links(connection, sql, owner, (back, merge.kept))?;
        if let Some(links) = links_apart(&before, &after, &now) {
            write_links(connection, sql, owner, &links, (back, merge.kept))?;
            owners.push(owner);
        } else {
            left += 1;
        }
    }
    Ok((owners, left))
}

/// The addresses, the marks and the earlier merges that led to the authority do again.
fn lead_back(
    connection: &Connection,
    class: &Class,
    removed: i64,
    back: i64,
    merge: &Merge,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "DELETE FROM authority_merges WHERE class = ?1 AND removed = ?2 AND kept = ?3",
        params![class.name, removed, merge.kept],
    )?;
    for earlier in &merge.manifest.led_here {
        connection.execute_cached(
            "UPDATE authority_merges SET kept = ?3
             WHERE class = ?1 AND removed = ?2 AND kept = ?4",
            params![class.name, earlier, back, merge.kept],
        )?;
    }
    for other in &merge.manifest.distinct {
        if heading_of(connection, class, *other)?.is_some() {
            connection.execute_cached(
                "INSERT OR IGNORE INTO authority_distinct (class, low, high) VALUES (?1, ?2, ?3)",
                params![class.name, back.min(*other), back.max(*other)],
            )?;
        } else {
            // One that was merged since gets the mark back when it comes back.
            connection.execute_cached(
                "UPDATE authority_merge_undo
                 SET manifest = json_insert(manifest, '$.distinct[#]', ?3)
                 WHERE class = ?1 AND removed = ?2 AND manifest IS NOT NULL",
                params![class.name, other, back],
            )?;
        }
    }
    connection.execute_cached(
        "UPDATE authority_merge_undo SET kept = ?3
         WHERE class = ?1 AND kept = ?2 AND id < ?4 AND manifest IS NOT NULL",
        params![class.name, removed, back, merge.id],
    )?;
    Ok(())
}

/// The merge is undone, and its batch with the last of its merges.
fn close(tx: &WriteTx<'_>, back: i64, merge: &Merge) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "UPDATE authority_merge_undo SET manifest = NULL, returned_as = ?2 WHERE id = ?1",
        params![merge.id, back],
    )?;
    for forget_kept in [WORKS_KEPT[2], EDITIONS_KEPT[2]] {
        connection.execute_cached(forget_kept, params![merge.id])?;
    }
    connection.execute_cached(
        "UPDATE operation_batches
         SET undone_at = unixepoch(), undone_by = (SELECT id FROM staff_accounts WHERE id = ?2)
         WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM authority_merge_undo
                                       WHERE batch_id = ?1 AND returned_as IS NULL)",
        params![merge.batch, tx.actor()],
    )?;
    Ok(())
}

fn named_in(connection: &Connection, class: &Class, id: i64) -> Result<Vec<WorkId>, StoreError> {
    Ok(connection
        .prepare_cached(class.works)?
        .query_map(params![id], |row| row.get(0).map(WorkId))?
        .collect::<Result<_, _>>()?)
}

/// Deleting `authority` leaves nothing for the merges into it, or into those that went into
/// it, to give back (item 60).
pub(crate) fn forget(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<(), StoreError> {
    const INTO_IT: &str = "WITH RECURSIVE gone (id, removed) AS (
             SELECT id, removed FROM authority_merge_undo
             WHERE class = ?1 AND kept = ?2 AND manifest IS NOT NULL
             UNION
             SELECT m.id, m.removed FROM authority_merge_undo m
             JOIN gone ON m.class = ?1 AND m.kept = gone.removed AND m.id < gone.id
             WHERE m.manifest IS NOT NULL)
         SELECT id FROM gone";
    let (class, id) = class_of(authority);
    let merges: Vec<i64> = connection
        .prepare_cached(INTO_IT)?
        .query_map(params![class.name, id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for merge in merges {
        connection.execute_cached(
            "UPDATE authority_merge_undo SET manifest = NULL WHERE id = ?1",
            params![merge],
        )?;
        for forget_kept in [WORKS_KEPT[2], EDITIONS_KEPT[2]] {
            connection.execute_cached(forget_kept, params![merge])?;
        }
    }
    Ok(())
}

/// The merge `undo` names, when it stands (item 61).
pub(crate) fn kept_merge(
    connection: &Connection,
    undo: UndoAuthorityMerge,
) -> Result<Option<KeptAuthorityMerge>, StoreError> {
    let (class, removed) = class_of(undo.removed);
    let mut found = described(
        connection,
        class,
        "SELECT m.audit_seq, l.at, s.login, m.removed, m.kept, m.manifest, m.id
         FROM authority_merge_undo m JOIN audit_log l ON l.seq = m.audit_seq
         LEFT JOIN staff_accounts s ON s.id = l.actor
         WHERE m.class = ?1 AND m.removed = ?2 AND m.audit_seq = ?3 AND m.manifest IS NOT NULL",
        removed,
        undo.merge,
    )?;
    Ok(found.pop())
}

/// The merges into `kept` that stand, newest first.
pub(crate) fn merges_into(
    connection: &Connection,
    kept: LinkedAuthority,
) -> Result<Vec<KeptAuthorityMerge>, StoreError> {
    let (class, kept) = class_of(kept);
    if heading_of(connection, class, kept)?.is_none() {
        return Ok(Vec::new());
    }
    described(
        connection,
        class,
        "SELECT m.audit_seq, l.at, s.login, m.removed, m.kept, m.manifest, m.id
         FROM authority_merge_undo m JOIN audit_log l ON l.seq = m.audit_seq
         LEFT JOIN staff_accounts s ON s.id = l.actor
         WHERE m.class = ?1 AND m.kept = ?2 AND m.audit_seq > ?3 AND m.manifest IS NOT NULL
         ORDER BY m.id DESC",
        kept,
        0,
    )
}

fn described(
    connection: &Connection,
    class: &Class,
    sql: &str,
    authority: i64,
    entry: i64,
) -> Result<Vec<KeptAuthorityMerge>, StoreError> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(params![class.name, authority, entry])?;
    let mut merges = Vec::new();
    while let Some(row) = rows.next()? {
        let (kept, id): (i64, i64) = (row.get(4)?, row.get(6)?);
        let manifest = manifest_of(id, &row.get::<_, String>(5)?)?;
        let works: i64 = connection.query_row_cached(
            "SELECT count(*) FROM (
                 SELECT work_id FROM authority_merge_works WHERE merge_id = ?1
                 UNION SELECT i.work_id FROM authority_merge_instances m
                       JOIN instances i ON i.id = m.instance_id WHERE m.merge_id = ?1)",
            params![id],
            |row| row.get(0),
        )?;
        let now = heading_of(connection, class, kept)?;
        merges.push(KeptAuthorityMerge {
            merge: row.get(0)?,
            at: row.get(1)?,
            by: row.get(2)?,
            removed: ((class.linked)(row.get(3)?), manifest.removed.heading),
            kept: ((class.linked)(kept), now.unwrap_or(manifest.kept_heading)),
            works: usize::try_from(works).unwrap_or_default(),
        });
    }
    Ok(merges)
}
