// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities as their export reads them (docs/specs/catalog/authority-export.md,
//! items 7 to 13).

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use elzevir_app::authorities::MAX_IDENTIFIERS;
use elzevir_app::authority_export::{
    AuthorityLinkOut, AuthorityPosition, AuthorityRecordSource, AuthoritySelection, DEFAULT_AGENCY,
    Original, StoredAuthority,
};
use elzevir_app::authority_page::AuthorityNote;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{AuthorityLink, CatalogReadError, NewSubject};
use elzevir_app::import::authority::{ControlKey, original_record};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AgentId, AgentKind, AuthorityLinkKind, SubjectId, SubjectKind};
use elzevir_marc::{Field, Record};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::catalog::{ReadFailure, name_parts_of_column, subdivisions_of_column};
use crate::{ElzevirStore, StoreError};
use crate::{authority_notes, authority_own_relations};

/// The kind a subject has when it names an agent of the kind before it (the stable codes
/// of `AgentKind` and `SubjectKind`).
const SUBJECT_KIND_OF_AGENT: &str = "CASE a.kind WHEN 1 THEN 3 WHEN 2 THEN 7 WHEN 3 THEN 8 \
     WHEN 4 THEN 9 END";
/// A subject without a record that is only a name: a controlled one, with no subdivision
/// and no title of the agent's (`8@`, the stable code of the title part).
const NAME_ONLY: &str = "uncontrolled = 0 AND subdivisions = '' AND instr(heading, ' -- ') = 0 \
     AND instr(',' || name_parts, ',8@') = 0";

/// The query of the agent that the subject `s`, which has no record, goes out with
/// (item 8).
fn agent_of_subject() -> String {
    format!(
        "SELECT a.id FROM agents a
         WHERE {SUBJECT_KIND_OF_AGENT} = s.kind AND a.heading = s.heading
           AND a.identity = s.identity
           AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)
           AND s.id = (
               SELECT min(id) FROM subjects
               WHERE kind = s.kind AND heading = s.heading
                 AND identity = s.identity AND {NAME_ONLY}
                 AND id NOT IN (SELECT subject_id FROM authority_nodes))"
    )
}

impl AuthorityRecordSource for ElzevirStore {
    fn agency(&self) -> Result<String, CatalogReadError> {
        self.readers()
            .read(|c| crate::policy::organization_code(c).map_err(ReadFailure::from))
            .map(|code| code.known().unwrap_or(DEFAULT_AGENCY).to_owned())
            .map_err(|e: ReadFailure| CatalogReadError(e.to_string()))
    }

    fn authorities_after(
        &self,
        selection: &AuthoritySelection,
        after: Option<AuthorityPosition>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| {
                // One snapshot: a batch reads each authority with several statements.
                let tx = c.unchecked_transaction()?;
                Batch::new(&tx, selection)?.read(after, limit.get())
            })
            .map_err(|e: ReadFailure| CatalogReadError(e.to_string()))
    }

    fn authorities_of(
        &self,
        selection: &AuthoritySelection,
        wanted: &[LinkedAuthority],
    ) -> Result<Vec<StoredAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let tx = c.unchecked_transaction()?;
                let mut batch = Batch::new(&tx, selection)?;
                // Named one by one: their class does not matter.
                batch.kinds = None;
                let mut found = Vec::with_capacity(wanted.len());
                for authority in wanted {
                    if let Some(position) = batch.position(*authority)? {
                        batch.one(position, &mut found)?;
                    }
                }
                Ok(found)
            })
            .map_err(|e: ReadFailure| CatalogReadError(e.to_string()))
    }
}

/// One batch being read.
struct Batch<'c> {
    c: &'c Connection,
    selection: &'c AuthoritySelection,
    /// The classes wanted as a JSON list of subject kinds, and of agent kinds; `None` for
    /// all.
    kinds: Option<(String, String)>,
    /// The installations that have records, in order.
    origins: Vec<String>,
    /// The agencies of an installation's records, once asked for.
    agencies: BTreeMap<String, Vec<String>>,
    /// The last document read: records that came together are read together.
    document: Option<(String, Vec<u8>)>,
}

/// An authority as its own row has it.
struct Named {
    kind: SubjectKind,
    heading: String,
    name_parts: String,
}

impl Named {
    fn form(
        self,
        thesaurus: Option<String>,
        subdivisions: &str,
    ) -> Result<NewSubject, ReadFailure> {
        Ok(NewSubject {
            name_parts: name_parts_of_column(&self.name_parts)?,
            subdivisions: subdivisions_of_column(subdivisions)?,
            thesaurus,
            ..plain(self.kind, self.heading)
        })
    }
}

/// A heading with nothing else known of it.
fn plain(kind: SubjectKind, heading: String) -> NewSubject {
    NewSubject {
        kind,
        heading,
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn subject_kind(code: u8) -> Result<SubjectKind, ReadFailure> {
    SubjectKind::from_code(code).ok_or(ReadFailure::UnknownCode {
        what: "subject kind",
        code,
    })
}

/// The kind of the subject that names an agent of the kind `code`.
fn kind_of_agent(code: u8) -> Result<SubjectKind, ReadFailure> {
    AgentKind::from_code(code)
        .map(|kind| match kind {
            AgentKind::Person => SubjectKind::Person,
            AgentKind::Organization => SubjectKind::Organization,
            AgentKind::Meeting => SubjectKind::Meeting,
            AgentKind::Family => SubjectKind::Family,
        })
        .ok_or(ReadFailure::UnknownCode {
            what: "agent kind",
            code,
        })
}

/// A record's row, its subject's and its agent's.
struct NodeRow {
    id: i64,
    origin: String,
    key: ControlKey,
    subject: i64,
    subject_kind: u8,
    subject_heading: String,
    subject_parts: String,
    subdivisions: String,
    thesaurus: Option<String>,
    agent: Option<(i64, u8, String, String)>,
}

/// The columns of [`NodeRow`], from `authority_nodes n`.
const NODE_COLUMNS: &str = "n.id, n.origin, n.agency, n.external_id, s.id, s.kind, s.heading,
     s.name_parts, s.subdivisions, t.code, a.id, a.kind, a.heading, a.name_parts";
const NODE_TABLES: &str = "JOIN subjects s ON s.id = n.subject_id
     LEFT JOIN terms t ON t.id = s.thesaurus LEFT JOIN agents a ON a.id = n.agent_id";

impl NodeRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let agent: Option<i64> = row.get(10)?;
        Ok(Self {
            id: row.get(0)?,
            origin: row.get(1)?,
            key: ControlKey {
                agency: row.get(2)?,
                number: row.get(3)?,
            },
            subject: row.get(4)?,
            subject_kind: row.get(5)?,
            subject_heading: row.get(6)?,
            subject_parts: row.get(7)?,
            subdivisions: row.get(8)?,
            thesaurus: row.get(9)?,
            agent: match agent {
                Some(id) => Some((id, row.get(11)?, row.get(12)?, row.get(13)?)),
                None => None,
            },
        })
    }

    /// What the record is here: its agent, or its subject when it names none.
    fn entity(&self) -> LinkedAuthority {
        self.agent.as_ref().map_or(
            LinkedAuthority::Subject(SubjectId(self.subject)),
            |(agent, ..)| LinkedAuthority::Agent(AgentId(*agent)),
        )
    }

    /// The authorized form: the agent's name when there is one, else the subject's.
    fn form(&self) -> Result<NewSubject, ReadFailure> {
        match &self.agent {
            Some((_, kind, heading, parts)) => Named {
                kind: kind_of_agent(*kind)?,
                heading: heading.clone(),
                name_parts: parts.clone(),
            }
            .form(self.thesaurus.clone(), ""),
            None => Named {
                kind: subject_kind(self.subject_kind)?,
                heading: self.subject_heading.clone(),
                name_parts: self.subject_parts.clone(),
            }
            .form(self.thesaurus.clone(), &self.subdivisions),
        }
    }
}

impl<'c> Batch<'c> {
    fn new(c: &'c Connection, selection: &'c AuthoritySelection) -> Result<Self, ReadFailure> {
        let list = |codes: Vec<u8>| serde_json::to_string(&codes).map_err(StoreError::from);
        let kinds = if selection.kinds.is_empty() {
            None
        } else {
            let agents = selection.kinds.iter().filter_map(|kind| kind.agent());
            Some((
                list(selection.kinds.iter().map(|kind| kind.code()).collect())?,
                list(agents.map(AgentKind::code).collect())?,
            ))
        };
        // Each step looks the next one up in the index of the key.
        let origins = c
            .prepare_cached(
                "WITH RECURSIVE o(value) AS (
                     SELECT min(origin) FROM authority_nodes
                     UNION ALL
                     SELECT (SELECT min(origin) FROM authority_nodes WHERE origin > o.value)
                     FROM o WHERE o.value IS NOT NULL)
                 SELECT value FROM o WHERE value IS NOT NULL",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(Self {
            c,
            selection,
            kinds,
            origins,
            agencies: BTreeMap::new(),
            document: None,
        })
    }

    /// Up to `limit` authorities after `after`: records, then agents, then subjects.
    fn read(
        &mut self,
        after: Option<AuthorityPosition>,
        limit: usize,
    ) -> Result<Vec<StoredAuthority>, ReadFailure> {
        let (records, agents, subjects) = match after {
            None => (Some(0), 0, 0),
            Some(AuthorityPosition::Record(id)) => (Some(id), 0, 0),
            Some(AuthorityPosition::Agent(id)) => (None, id, 0),
            Some(AuthorityPosition::Subject(id)) => (None, i64::MAX, id),
        };
        let mut found = Vec::new();
        if let Some(after) = records {
            self.records(after, limit, &mut found)?;
        }
        if found.len() < limit {
            self.agents(agents, limit, &mut found)?;
        }
        if found.len() < limit {
            self.subjects(subjects, limit, &mut found)?;
        }
        Ok(found)
    }

    /// Where `authority` is in the export: its record, the agent it goes out with, or its
    /// own row (items 7 and 8).
    fn position(
        &self,
        authority: LinkedAuthority,
    ) -> Result<Option<AuthorityPosition>, ReadFailure> {
        let find = |sql: &str, id: i64| -> Result<Option<i64>, ReadFailure> {
            Ok(self
                .c
                .prepare_cached(sql)?
                .query_row([id], |row| row.get(0))
                .optional()?)
        };
        Ok(match authority {
            LinkedAuthority::Agent(AgentId(id)) => {
                match find("SELECT id FROM authority_nodes WHERE agent_id = ?1", id)? {
                    Some(record) => Some(AuthorityPosition::Record(record)),
                    None => find("SELECT id FROM agents WHERE id = ?1", id)?
                        .map(AuthorityPosition::Agent),
                }
            }
            LinkedAuthority::Subject(SubjectId(id)) => {
                if let Some(record) =
                    find("SELECT id FROM authority_nodes WHERE subject_id = ?1", id)?
                {
                    return Ok(Some(AuthorityPosition::Record(record)));
                }
                let agent: Option<Option<i64>> = self
                    .c
                    .prepare_cached(&format!(
                        "SELECT ({}) FROM subjects s WHERE s.id = ?1 AND s.uncontrolled = 0",
                        agent_of_subject()
                    ))?
                    .query_row([id], |row| row.get(0))
                    .optional()?;
                agent.map(|agent| {
                    agent.map_or(AuthorityPosition::Subject(id), AuthorityPosition::Agent)
                })
            }
        })
    }

    /// Reads the authority at `position`, which exists in this snapshot.
    fn one(
        &mut self,
        position: AuthorityPosition,
        found: &mut Vec<StoredAuthority>,
    ) -> Result<(), ReadFailure> {
        let limit = found.len().saturating_add(1);
        match position {
            AuthorityPosition::Record(id) => self.records(id - 1, limit, found),
            AuthorityPosition::Agent(id) => self.agents(id - 1, limit, found),
            AuthorityPosition::Subject(id) => self.subjects(id - 1, limit, found),
        }
    }

    fn records(
        &mut self,
        after: i64,
        limit: usize,
        found: &mut Vec<StoredAuthority>,
    ) -> Result<(), ReadFailure> {
        let rows: Vec<NodeRow> = self
            .c
            .prepare_cached(&format!(
                "SELECT {NODE_COLUMNS} FROM authority_nodes n {NODE_TABLES}
                 WHERE n.id > ?1 AND (?2 IS NULL OR s.kind IN (SELECT value FROM json_each(?2)))
                 ORDER BY n.id LIMIT ?3"
            ))?
            .query_map(
                params![
                    after,
                    self.kinds.as_ref().map(|(s, _)| s),
                    room(found, limit)
                ],
                NodeRow::read,
            )?
            .collect::<Result<_, _>>()?;
        for row in rows {
            found.push(self.record(&row)?);
        }
        Ok(())
    }

    fn record(&mut self, row: &NodeRow) -> Result<StoredAuthority, ReadFailure> {
        let mut form = row.form()?;
        let key = self.record_key(row.id, &row.key)?;
        let mut variants = self.record_variants(row.id)?;
        if let Some((agent, ..)) = row.agent {
            variants.extend(self.gained(form.kind, "agent", agent)?);
        }
        // A merge of the agent alone leaves the subject with the record's earlier name.
        variants.push(plain(form.kind, row.subject_heading.clone()));
        variants.extend(self.gained(form.kind, "subject", row.subject)?);
        let original = self.original(row.id)?;
        let local_links = match &original {
            Original::Record(record) => self.local_links(&row.origin, record)?,
            Original::Missing | Original::Unreadable(_) => BTreeMap::new(),
        };
        form.identifiers = self.links_of(
            "SELECT kind, value FROM authority_identifiers
             WHERE node_id = ?1 ORDER BY position",
            params![row.id],
        )?;
        let withdrawn = self.links_of(
            "SELECT kind, value FROM authority_withdrawn_identifiers WHERE node_id = ?1",
            params![row.id],
        )?;
        Ok(StoredAuthority {
            withdrawn,
            position: AuthorityPosition::Record(row.id),
            entity: row.entity(),
            source_key: Some(row.key.clone()),
            key,
            variants: distinct(&form, variants),
            form,
            links: self.all_links(row)?,
            local_links,
            sources: self
                .c
                .prepare_cached(
                    "SELECT citation FROM authority_sources WHERE node_id = ?1 ORDER BY position",
                )?
                .query_map([row.id], |row| row.get(0))?
                .collect::<Result<_, _>>()?,
            notes: self.notes(
                Some(row.id),
                row.agent.as_ref().map(|agent| agent.0),
                Some(row.subject),
            )?,
            original,
        })
    }

    /// The notes and facts of an authority: those its record came with, but for the
    /// sources, and then those the library wrote (authorities.md, item 115).
    fn notes(
        &self,
        node: Option<i64>,
        agent: Option<i64>,
        subject: Option<i64>,
    ) -> Result<Vec<AuthorityNote>, ReadFailure> {
        let mut notes = match node {
            Some(node) => authority_notes::of_record(self.c, node)?,
            None => Vec::new(),
        };
        notes.retain(|note| note.kind != AuthorityNoteKind::Source);
        let linked = [
            agent.map(|id| LinkedAuthority::Agent(AgentId(id))),
            subject.map(|id| LinkedAuthority::Subject(SubjectId(id))),
        ];
        for authority in linked.into_iter().flatten() {
            for note in authority_notes::of(self.c, authority)? {
                if !notes.contains(&note) {
                    notes.push(note);
                }
            }
        }
        Ok(notes)
    }

    /// The first record with `key`, of any installation (item 10).
    fn holder(&self, key: &ControlKey) -> Result<Option<i64>, ReadFailure> {
        let mut first = None;
        for origin in &self.origins {
            let id: Option<i64> = self
                .c
                .prepare_cached(
                    "SELECT node FROM authority_record_keys
                     WHERE origin = ?1 AND agency = ?2 AND external_id = ?3",
                )?
                .query_row(params![origin, key.agency, key.number], |row| row.get(0))
                .optional()?;
            first = match (first, id) {
                (Some(a), Some(b)) => Some(std::cmp::min(a, b)),
                (a, b) => a.or(b),
            };
        }
        Ok(first)
    }

    /// The key a record goes out with: its own, unless an earlier record has it (item 10).
    fn record_key(&self, id: i64, key: &ControlKey) -> Result<ControlKey, ReadFailure> {
        if self.holder(key)?.is_none_or(|first| first == id) {
            return Ok(key.clone());
        }
        self.free_key(format!("record-{id}"))
    }

    /// `number` under the export's agency, with `-1` added until no record has it (item 9).
    fn free_key(&self, number: String) -> Result<ControlKey, ReadFailure> {
        let mut key = ControlKey {
            agency: self.selection.agency.clone(),
            number,
        };
        while self.holder(&key)?.is_some() {
            key.number.push_str("-1");
        }
        Ok(key)
    }

    /// The variant forms the record came with.
    fn record_variants(&self, node: i64) -> Result<Vec<NewSubject>, ReadFailure> {
        let forms: Vec<String> = self
            .c
            .prepare_cached(
                "SELECT form FROM authority_variants WHERE node_id = ?1 ORDER BY position",
            )?
            .query_map([node], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        forms
            .iter()
            .map(|form| Ok(serde_json::from_str(form).map_err(StoreError::from)?))
            .collect()
    }

    /// The variant forms merges left on an agent or a subject (`class`).
    fn gained(
        &self,
        kind: SubjectKind,
        class: &'static str,
        id: i64,
    ) -> Result<Vec<NewSubject>, ReadFailure> {
        Ok(self
            .c
            .prepare_cached(&format!(
                "SELECT heading FROM {class}_variants WHERE {class}_id = ?1 ORDER BY position"
            ))?
            .query_map([id], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?
            .into_iter()
            .map(|heading| plain(kind, heading))
            .collect())
    }

    /// The links of a record: its own, and those the library wrote.
    fn all_links(&self, row: &NodeRow) -> Result<Vec<AuthorityLinkOut>, ReadFailure> {
        let mut links = self.links(row.id)?;
        for link in self.written_links(&[row.entity()])? {
            if !links.iter().any(|held| held.target == link.target) {
                links.push(link);
            }
        }
        Ok(links)
    }

    /// The relations the library wrote of an authority, each once (authorities.md, item
    /// 124).
    fn written_links(
        &self,
        authority: &[LinkedAuthority],
    ) -> Result<Vec<AuthorityLinkOut>, ReadFailure> {
        let mut links: Vec<AuthorityLinkOut> = Vec::new();
        for one in authority {
            for relation in authority_own_relations::of(self.c, *one)? {
                let (entity, target, form) = self.target(relation.other)?;
                if !links.iter().any(|held| held.target == target) {
                    links.push(AuthorityLinkOut {
                        field: 0,
                        entity,
                        target,
                        form,
                        changed: false,
                        relation: relation.relation,
                    });
                }
            }
        }
        Ok(links)
    }

    /// The authority `other` as the file has it: the key it goes out with and its heading.
    fn target(
        &self,
        other: LinkedAuthority,
    ) -> Result<(LinkedAuthority, ControlKey, NewSubject), ReadFailure> {
        let (column, id) = match other {
            LinkedAuthority::Agent(id) => ("agent_id", id.0),
            LinkedAuthority::Subject(id) => ("subject_id", id.0),
        };
        let record = self
            .c
            .prepare_cached(&format!(
                "SELECT {NODE_COLUMNS} FROM authority_nodes n {NODE_TABLES} WHERE n.{column} = ?1"
            ))?
            .query_row([id], NodeRow::read)
            .optional()?;
        if let Some(record) = record {
            let key = self.record_key(record.id, &record.key)?;
            return Ok((record.entity(), key, record.form()?));
        }
        // A subject that goes out with the agent of its name has that one's key (item 8).
        let agent = match other {
            LinkedAuthority::Agent(id) => Some(id.0),
            LinkedAuthority::Subject(id) => self
                .c
                .prepare_cached(&format!(
                    "SELECT ({}) FROM subjects s WHERE s.id = ?1",
                    agent_of_subject()
                ))?
                .query_row([id.0], |row| row.get(0))?,
        };
        let named = |row: &Row<'_>| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        };
        let (sql, id) = match agent {
            Some(agent) => (
                "SELECT kind, heading, name_parts, '' FROM agents WHERE id = ?1",
                agent,
            ),
            None => (
                "SELECT kind, heading, name_parts, subdivisions FROM subjects WHERE id = ?1",
                id,
            ),
        };
        let (kind, heading, name_parts, subdivisions) =
            self.c.prepare_cached(sql)?.query_row([id], named)?;
        let (entity, name, kind) = if agent.is_some() {
            let entity = LinkedAuthority::Agent(AgentId(id));
            (entity, "agent", kind_of_agent(kind)?)
        } else {
            let entity = LinkedAuthority::Subject(SubjectId(id));
            (entity, "subject", subject_kind(kind)?)
        };
        let form = Named {
            kind,
            heading,
            name_parts,
        };
        let key = self.free_key(format!("{name}-{id}"))?;
        Ok((entity, key, form.form(None, &subdivisions)?))
    }

    /// The links of a record to other authorities, each with its target as it is now.
    fn links(&self, node: i64) -> Result<Vec<AuthorityLinkOut>, ReadFailure> {
        let rows: Vec<(i64, String, bool, NodeRow)> = self
            .c
            .prepare_cached(&format!(
                "SELECT {NODE_COLUMNS}, r.position, r.kind,
                        s.row_version <> n.subject_version OR a.row_version IS NOT n.agent_version
                 FROM authority_relations r JOIN authority_nodes n ON n.id = r.target {NODE_TABLES}
                 WHERE r.source = ?1 ORDER BY r.position"
            ))?
            .query_map([node], |row| {
                Ok((
                    row.get(14)?,
                    row.get(15)?,
                    row.get(16)?,
                    NodeRow::read(row)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        rows.into_iter()
            .map(|(position, relation, changed, target)| {
                Ok(AuthorityLinkOut {
                    field: usize::try_from(position).unwrap_or_default(),
                    entity: target.entity(),
                    target: self.record_key(target.id, &target.key)?,
                    form: target.form()?,
                    changed,
                    relation: AuthorityRelation::from_name(&relation).unwrap_or_default(),
                })
            })
            .collect()
    }

    /// The record's latest MARC21 original.
    fn original(&mut self, node: i64) -> Result<Original, ReadFailure> {
        let evidence: Vec<(String, String, i64, i64)> = self
            .c
            .prepare_cached(
                "SELECT document, mapping, offset, original_length FROM authority_evidence
                 WHERE node_id = ?1 ORDER BY rowid DESC",
            )?
            .query_map([node], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?
            .collect::<Result<_, _>>()?;
        for (document, mapping, offset, length) in evidence {
            let bytes = self.slice(&document, offset, length)?;
            let Some(bytes) = bytes else {
                return Ok(Original::Unreadable("it is outside its document".into()));
            };
            match original_record(&mapping, bytes) {
                Ok(None) => {}
                Ok(Some(record)) => return Ok(Original::Record(record)),
                Err(why) => return Ok(Original::Unreadable(why)),
            }
        }
        Ok(Original::Missing)
    }

    /// The bytes of one record in a stored document.
    fn slice(
        &mut self,
        document: &str,
        offset: i64,
        length: i64,
    ) -> Result<Option<&[u8]>, ReadFailure> {
        if self
            .document
            .as_ref()
            .is_none_or(|(sha, _)| sha != document)
        {
            // Release the last one before reading the next.
            self.document = None;
            let bytes = self
                .c
                .prepare_cached("SELECT original FROM authority_documents WHERE sha256 = ?1")?
                .query_row([document], |row| row.get(0))?;
            self.document = Some((document.to_owned(), bytes));
        }
        let range = usize::try_from(offset)
            .ok()
            .zip(usize::try_from(length).ok())
            .and_then(|(start, length)| Some(start..start.checked_add(length)?));
        Ok(self
            .document
            .as_ref()
            .zip(range)
            .and_then(|((_, bytes), range)| bytes.get(range)))
    }

    /// The records of `origin` the `$9`s of a record's `5XX` name (item 12): in a Koha the
    /// number alone names the authority, so it leads to a record when one agency has it.
    fn local_links(
        &mut self,
        origin: &str,
        record: &Record,
    ) -> Result<BTreeMap<String, ControlKey>, ReadFailure> {
        let mut links = BTreeMap::new();
        for field in &record.fields {
            let Field::Data { tag, subfields, .. } = field else {
                continue;
            };
            if tag.as_bytes().first() != Some(&b'5') {
                continue;
            }
            for subfield in subfields.iter().filter(|s| s.code == b'9') {
                let Some(number) = std::str::from_utf8(&subfield.value).ok().map(str::trim) else {
                    continue;
                };
                if links.contains_key(number) {
                    continue;
                }
                let mut targets = Vec::new();
                for agency in self.agencies(origin)? {
                    targets.extend(self.node(origin, agency, number)?);
                }
                if let [(id, key)] = targets.as_slice() {
                    links.insert(number.to_owned(), self.record_key(*id, key)?);
                }
            }
        }
        Ok(links)
    }

    fn node(
        &self,
        origin: &str,
        agency: String,
        number: &str,
    ) -> Result<Option<(i64, ControlKey)>, ReadFailure> {
        let id = self
            .c
            .prepare_cached(
                "SELECT node FROM authority_record_keys
                 WHERE origin = ?1 AND agency = ?2 AND external_id = ?3",
            )?
            .query_row(params![origin, agency, number], |row| row.get(0))
            .optional()?;
        Ok(id.map(|id| {
            let number = number.to_owned();
            (id, ControlKey { agency, number })
        }))
    }

    fn agencies(&mut self, origin: &str) -> Result<Vec<String>, ReadFailure> {
        if let Some(agencies) = self.agencies.get(origin) {
            return Ok(agencies.clone());
        }
        let agencies: Vec<String> = self
            .c
            .prepare_cached(
                "WITH RECURSIVE a(value) AS (
                     SELECT min(agency) FROM authority_nodes WHERE origin = ?1
                     UNION ALL
                     SELECT (SELECT min(agency) FROM authority_nodes
                             WHERE origin = ?1 AND agency > a.value)
                     FROM a WHERE a.value IS NOT NULL)
                 SELECT value FROM a WHERE value IS NOT NULL",
            )?
            .query_map([origin], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        self.agencies.insert(origin.to_owned(), agencies.clone());
        Ok(agencies)
    }

    /// The agents without a record, each with the subject that is the same name (item 8).
    fn agents(
        &self,
        after: i64,
        limit: usize,
        found: &mut Vec<StoredAuthority>,
    ) -> Result<(), ReadFailure> {
        type AgentRow = (i64, u8, String, String, Option<i64>, Option<String>);
        let rows: Vec<AgentRow> = self
            .c
            .prepare_cached(&format!(
                "SELECT a.id, a.kind, a.heading, a.name_parts, s.id, t.code
                 FROM agents a
                 LEFT JOIN subjects s ON s.id = (
                     SELECT min(id) FROM subjects
                     WHERE kind = {SUBJECT_KIND_OF_AGENT} AND heading = a.heading
                       AND identity = a.identity AND {NAME_ONLY}
                       AND id NOT IN (SELECT subject_id FROM authority_nodes))
                 LEFT JOIN terms t ON t.id = s.thesaurus
                 WHERE a.id > ?1 AND (?2 IS NULL OR a.kind IN (SELECT value FROM json_each(?2)))
                   AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)
                 ORDER BY a.id LIMIT ?3"
            ))?
            .query_map(
                params![
                    after,
                    self.kinds.as_ref().map(|(_, a)| a),
                    room(found, limit)
                ],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )?
            .collect::<Result<_, _>>()?;
        for (id, kind, heading, name_parts, subject, thesaurus) in rows {
            let kind = kind_of_agent(kind)?;
            let named = Named {
                kind,
                heading,
                name_parts,
            };
            let mut form = named.form(thesaurus, "")?;
            form.identifiers = self.identifiers(Some(id), subject)?;
            let mut variants = self.gained(kind, "agent", id)?;
            if let Some(subject) = subject {
                variants.extend(self.gained(kind, "subject", subject)?);
            }
            let entities: Vec<LinkedAuthority> = [LinkedAuthority::Agent(AgentId(id))]
                .into_iter()
                .chain(subject.map(|id| LinkedAuthority::Subject(SubjectId(id))))
                .collect();
            let links = self.written_links(&entities)?;
            found.push(made_here(
                (
                    AuthorityPosition::Agent(id),
                    LinkedAuthority::Agent(AgentId(id)),
                ),
                self.free_key(format!("agent-{id}"))?,
                form,
                (variants, self.notes(None, Some(id), subject)?, links),
            ));
        }
        Ok(())
    }

    /// The subjects without a record that did not go out with an agent (item 8).
    fn subjects(
        &self,
        after: i64,
        limit: usize,
        found: &mut Vec<StoredAuthority>,
    ) -> Result<(), ReadFailure> {
        type SubjectRow = (i64, u8, String, String, String, Option<String>);
        let rows: Vec<SubjectRow> = self
            .c
            .prepare_cached(&format!(
                "SELECT s.id, s.kind, s.heading, s.name_parts, s.subdivisions, t.code
                 FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
                 WHERE s.id > ?1 AND (?2 IS NULL OR s.kind IN (SELECT value FROM json_each(?2)))
                   AND s.uncontrolled = 0
                   AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id)
                   AND NOT EXISTS ({})
                 ORDER BY s.id LIMIT ?3",
                agent_of_subject()
            ))?
            .query_map(
                params![
                    after,
                    self.kinds.as_ref().map(|(s, _)| s),
                    room(found, limit)
                ],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )?
            .collect::<Result<_, _>>()?;
        for (id, kind, heading, name_parts, subdivisions, thesaurus) in rows {
            let kind = subject_kind(kind)?;
            let named = Named {
                kind,
                heading,
                name_parts,
            };
            let mut form = named.form(thesaurus, &subdivisions)?;
            form.identifiers = self.identifiers(None, Some(id))?;
            let variants = self.gained(kind, "subject", id)?;
            found.push(made_here(
                (
                    AuthorityPosition::Subject(id),
                    LinkedAuthority::Subject(SubjectId(id)),
                ),
                self.free_key(format!("subject-{id}"))?,
                form,
                (
                    variants,
                    self.notes(None, None, Some(id))?,
                    self.written_links(&[LinkedAuthority::Subject(SubjectId(id))])?,
                ),
            ));
        }
        Ok(())
    }

    /// The identifiers of an authority without a record: those the Works that name it give
    /// its heading and those the library gave it, each once, up to
    /// [`MAX_IDENTIFIERS`] as in its block.
    fn identifiers(
        &self,
        agent: Option<i64>,
        subject: Option<i64>,
    ) -> Result<Vec<AuthorityLink>, ReadFailure> {
        self.links_of(
            "SELECT i.kind, i.value FROM contributions c
             JOIN contribution_identifiers i ON i.work_id = c.work_id
                                            AND i.contribution = c.position
             WHERE c.agent_id = ?1
             UNION
             SELECT i.kind, i.value FROM instance_contributions c
             JOIN instance_contribution_identifiers i ON i.instance_id = c.instance_id
                                                     AND i.contribution = c.position
             WHERE c.agent_id = ?1
             UNION
             SELECT i.kind, i.value FROM work_subjects w
             JOIN subject_identifiers i ON i.work_id = w.work_id AND i.subject = w.position
             WHERE w.subject_id = ?2
             UNION
             SELECT i.kind, i.value FROM instance_places p
             JOIN instance_place_identifiers i ON i.instance_id = p.instance_id
                                              AND i.place = p.position
             WHERE p.subject_id = ?2
             UNION SELECT kind, value FROM agent_own_identifiers WHERE agent_id = ?1
             UNION SELECT kind, value FROM subject_own_identifiers WHERE subject_id = ?2
             ORDER BY 1, 2 LIMIT ?3",
            params![
                agent,
                subject,
                i64::try_from(MAX_IDENTIFIERS).unwrap_or(i64::MAX)
            ],
        )
    }

    /// The identifiers `sql` selects: kind and value.
    fn links_of(
        &self,
        sql: &'static str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<AuthorityLink>, ReadFailure> {
        let rows: Vec<(u8, String)> = self
            .c
            .prepare_cached(sql)?
            .query_map(params, |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        rows.into_iter()
            .map(|(code, value)| {
                let kind = AuthorityLinkKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                    what: "identifier kind",
                    code,
                })?;
                Ok(AuthorityLink { kind, value })
            })
            .collect()
    }
}

/// How many more authorities the batch takes.
fn room(found: &[StoredAuthority], limit: usize) -> i64 {
    i64::try_from(limit.saturating_sub(found.len())).unwrap_or(i64::MAX)
}

/// The variants that say something the authorized form and the ones before do not.
fn distinct(form: &NewSubject, variants: Vec<NewSubject>) -> Vec<NewSubject> {
    let mut kept: Vec<NewSubject> = Vec::with_capacity(variants.len());
    for variant in variants {
        let same =
            |other: &NewSubject| other.kind == variant.kind && other.heading == variant.heading;
        if !same(form) && !kept.iter().any(same) {
            kept.push(variant);
        }
    }
    kept
}

/// An authority cataloguing made, which came with no record.
fn made_here(
    (position, entity): (AuthorityPosition, LinkedAuthority),
    key: ControlKey,
    form: NewSubject,
    (variants, notes, links): (Vec<NewSubject>, Vec<AuthorityNote>, Vec<AuthorityLinkOut>),
) -> StoredAuthority {
    StoredAuthority {
        position,
        key,
        entity,
        source_key: None,
        withdrawn: Vec::new(),
        variants: distinct(&form, variants),
        form,
        links,
        local_links: BTreeMap::new(),
        sources: Vec::new(),
        notes,
        original: Original::Missing,
    }
}
