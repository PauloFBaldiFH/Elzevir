// SPDX-License-Identifier: GPL-3.0-or-later
//! What a merge of two authorities keeps, and `catalog.undo_authority_merge`
//! (docs/specs/catalog/authority-merge.md, items 55 to 64; ADR 0026, level 3).

use elzevir_app::authority_merge::MergedPair;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{
    AuthoritiesApart, AuthorityManifest, AuthorityUnmergeRefusal, FORMAT, Joined,
    KeptAuthorityMerge, Names, RemovedAuthority, RemovedSubject, UndoAuthorityMerge, WorkLink,
    links_apart,
};
use elzevir_app::catalog::{AuthorityLink, CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, BatchId, SubjectId, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::{
    CommandFailed, StoreError, WriteTx, authority_own_identifiers, authority_search_terms,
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
    /// `?1` a Work: position, authority, relator, relator term, main-entry mark.
    links: &'static str,
    /// `?1` a Work: link, kind and value of the identifiers of its links, in order.
    identifiers: &'static str,
    /// `?1` a Work; the identifiers go by `ON DELETE CASCADE`.
    forget_links: &'static str,
    /// `?1` a Work, `?2` position, `?3` authority, `?4` relator, `?5` relator term, `?6`
    /// main-entry mark.
    add_link: &'static str,
    /// `?1` a Work, `?2` link, `?3` position, `?4` kind, `?5` value.
    add_identifier: &'static str,
}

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
    links: "SELECT position, agent_id, role, role_term, is_primary FROM contributions
            WHERE work_id = ?1 ORDER BY position",
    identifiers: "SELECT contribution, kind, value FROM contribution_identifiers
                  WHERE work_id = ?1 ORDER BY contribution, position",
    forget_links: "DELETE FROM contributions WHERE work_id = ?1",
    add_link: "INSERT INTO contributions (work_id, position, agent_id, role, role_term, is_primary)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    add_identifier: "INSERT INTO contribution_identifiers
                         (work_id, contribution, position, kind, value)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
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
    links: "SELECT position, subject_id, NULL, NULL, 0 FROM work_subjects
            WHERE work_id = ?1 ORDER BY position",
    identifiers: "SELECT subject, kind, value FROM subject_identifiers
                  WHERE work_id = ?1 ORDER BY subject, position",
    forget_links: "DELETE FROM work_subjects WHERE work_id = ?1",
    add_link: "INSERT INTO work_subjects (work_id, position, subject_id)
               SELECT ?1, ?2, ?3 WHERE ?4 IS NULL AND ?5 IS NULL AND ?6 = 0",
    add_identifier: "INSERT INTO subject_identifiers (work_id, subject, position, kind, value)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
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
            withdrawn,
            record: connection
                .query_row_cached(class.record, params![removed], |row| row.get(0))
                .optional()?,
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

    /// The links of `work` now.
    pub(crate) fn links(
        &self,
        connection: &Connection,
        work: WorkId,
    ) -> Result<Vec<WorkLink>, StoreError> {
        links(connection, self.class, work, self.removed, self.kept)
    }

    /// Keeps the links `work` had `before`, and those the merge left it.
    pub(crate) fn work(
        &self,
        connection: &Connection,
        work: WorkId,
        before: &[WorkLink],
    ) -> Result<(), StoreError> {
        let after = self.links(connection, work)?;
        connection.execute_cached(
            "INSERT INTO authority_merge_works (merge_id, work_id, before, after)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                self.merge,
                work.0,
                serde_json::to_string(before)?,
                serde_json::to_string(&after)?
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
    class: &Class,
    work: WorkId,
    removed: i64,
    kept: i64,
) -> Result<Vec<WorkLink>, StoreError> {
    let mut links: Vec<WorkLink> = connection
        .prepare_cached(class.links)?
        .query_map(params![work.0], |row| {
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
    let mut statement = connection.prepare_cached(class.identifiers)?;
    let identifiers = statement.query_map(params![work.0], |row| {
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
    class: &Class,
    work: WorkId,
    links: &[WorkLink],
    (removed, kept): (i64, i64),
) -> Result<(), StoreError> {
    connection.execute_cached(class.forget_links, params![work.0])?;
    for link in links {
        let authority = match link.names {
            Names::Removed => removed,
            Names::Kept => kept,
            Names::Other(other) => other,
        };
        connection.execute_cached(
            class.add_link,
            params![
                work.0,
                link.position,
                authority,
                link.role,
                link.role_term,
                link.primary
            ],
        )?;
        for ((kind, value), position) in link.identifiers.iter().zip(0_i64..) {
            connection.execute_cached(
                class.add_identifier,
                params![work.0, link.position, position, kind, value],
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
    let (class, removed) = class_of(command.removed);
    let merge = read(connection, class, command.merge, removed)?
        .ok_or_else(|| stopped(AuthorityUnmergeRefusal::Unknown))?;
    if let Some(refusal) = in_the_way(connection, class, &merge)? {
        return Err(stopped(refusal));
    }
    // Read before the record goes back, which is where the identifiers are.
    let now = Lists::of(connection, class, merge.kept)?;
    let back = bring_back(connection, class, removed, &merge)?;
    give_back_lists(connection, class, back, &merge, &now)?;
    let (works, left) = give_back_links(connection, class, back, &merge)?;
    lead_back(connection, class, removed, back, &merge)?;
    close(tx, back, &merge)?;

    let mut touched = named_in(connection, class, back)?;
    touched.extend(named_in(connection, class, merge.kept)?);
    touched.sort_by_key(|work| work.0);
    touched.dedup();
    crate::authority_merge::works_changed(tx, &touched)?;
    Ok(CatalogOutput::AuthoritiesApart(AuthoritiesApart {
        back: (class.linked)(back),
        kept: (class.linked)(merge.kept),
        works,
        left,
    }))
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
               AND EXISTS (SELECT 1 FROM authority_merge_works mine
                           JOIN authority_merge_works theirs ON theirs.merge_id = later.id
                                                            AND theirs.work_id = mine.work_id
                           WHERE mine.merge_id = ?3
                             AND json_array_length(theirs.after)
                                 < json_array_length(theirs.before))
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
}

impl Lists {
    fn of(connection: &Connection, class: &Class, id: i64) -> Result<Self, StoreError> {
        let authority = (class.linked)(id);
        Ok(Self {
            variants: variants(connection, class, id)?,
            search_terms: authority_search_terms::of(connection, authority)?,
            identifiers: authority_own_identifiers::of(connection, authority)?,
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
    };
    for (_, AuthorityManifest { removed, .. }) in &others {
        brought.variants.push(removed.heading.clone());
        brought.variants.extend_from_slice(&removed.variants);
        brought
            .search_terms
            .extend_from_slice(&removed.search_terms);
        brought.identifiers.extend_from_slice(&removed.identifiers);
    }
    let forms = manifest.variants.apart(&now.variants, &brought.variants);
    write_variants(connection, class, merge.kept, &forms)?;

    let (removed, kept) = ((class.linked)(back), (class.linked)(merge.kept));
    // After the forms: a term is not also a name.
    let terms = &manifest.search_terms;
    let terms = terms.apart(&now.search_terms, &brought.search_terms);
    authority_search_terms::give_back(connection, removed, was.search_terms.clone())?;
    authority_search_terms::give_back(connection, kept, terms)?;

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
    connection.execute_cached(class.bump, params![merge.kept])?;

    // To the later merges, what this one had added was the kept one's own.
    for (id, manifest) in others.iter_mut().filter(|(id, _)| *id > merge.id) {
        let undone = &merge.manifest;
        manifest.variants.forget(&undone.variants.added());
        manifest.search_terms.forget(&undone.search_terms.added());
        manifest.identifiers.forget(&own.added());
        manifest.withdrawn.extend_from_slice(&undone.withdrawn);
        write_manifest(connection, *id, manifest)?;
    }
    Ok(())
}

/// Each Work names again the one that came back (item 58): the Works that do, and how many
/// stay.
fn give_back_links(
    connection: &Connection,
    class: &Class,
    back: i64,
    merge: &Merge,
) -> Result<(Vec<WorkId>, usize), StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT work_id, before, after FROM authority_merge_works WHERE merge_id = ?1
         ORDER BY work_id",
    )?;
    let mut rows = statement.query(params![merge.id])?;
    let mut works = Vec::new();
    let mut left = 0;
    while let Some(row) = rows.next()? {
        let work = WorkId(row.get(0)?);
        let before: Vec<WorkLink> = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let after: Vec<WorkLink> = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let now = links(connection, class, work, back, merge.kept)?;
        if let Some(links) = links_apart(&before, &after, &now) {
            write_links(connection, class, work, &links, (back, merge.kept))?;
            works.push(work);
        } else {
            left += 1;
        }
    }
    Ok((works, left))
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
    connection.execute_cached(
        "DELETE FROM authority_merge_works WHERE merge_id = ?1",
        params![merge.id],
    )?;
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
        connection.execute_cached(
            "DELETE FROM authority_merge_works WHERE merge_id = ?1",
            params![merge],
        )?;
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
            "SELECT count(*) FROM authority_merge_works WHERE merge_id = ?1",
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
