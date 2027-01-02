// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing an agent or a subject once for every record that names it, and linking one
//! to a Work (docs/specs/catalog/authorities.md).

use elzevir_app::authorities::{
    AgentView, AuthorityReader, MAX_IDENTIFIERS, SubjectView, renamed_parts,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, AuthorityLink, AuthorityRole, CatalogOutput, CatalogReadError,
    CatalogRefusal, NewContribution, NewSubject, SubjectUpdate, WorkAuthority,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, InstanceId, SubjectId, SubjectKind, WorkId,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::authority_impact::{AGENT_OWN_WORKS, AGENT_RECORDS, SUBJECT_OWN_WORKS, SUBJECT_RECORDS};
use crate::authority_own_identifiers as own_identifiers;
use crate::authority_search_terms as search_terms;
use crate::catalog::{
    exists, link_contributions_at, link_subjects_at, name_parts_column, name_parts_of_column,
    record_changed, refused,
};
use crate::cataloging_rules::check;
use crate::editing::{bump, check_version, version};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// `catalog.update_agent`: the agent changes, and every Work that names it and every
/// Instance of those Works get a new version, so open forms see the change and the OPAC
/// and the search index show the new heading.
pub(crate) fn update_agent(
    tx: &WriteTx<'_>,
    update: &AgentUpdate,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let agent = update.agent;
    let current = version(
        connection,
        "SELECT row_version FROM agents WHERE id = ?1",
        agent.0,
    )?
    .ok_or_else(|| refused(CatalogRefusal::UnknownAgent(agent)))?;
    check_version(update.row_version, current)?;
    check_reach(connection, LinkedAuthority::Agent(agent), update.works)?;
    if !stores(&update.changes) {
        return Ok(CatalogOutput::AgentUpdated {
            agent,
            row_version: current,
        });
    }
    let keep = keeps_old_form(&update.changes);
    for change in &update.changes {
        match change {
            AgentChange::DropOldForm(_) | AgentChange::SameName(_) => {}
            AgentChange::Heading(heading) => {
                let taken: Option<i64> = connection
                    .query_row(
                        "SELECT other.id FROM agents other JOIN agents this ON this.id = ?1
                         WHERE other.kind = this.kind AND other.heading = ?2
                           AND other.id <> this.id",
                        params![agent.0, heading],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(other) = taken {
                    return Err(refused(CatalogRefusal::AgentHeadingTaken {
                        heading: heading.clone(),
                        other: AgentId(other),
                    }));
                }
                let old = rename(connection, &AGENTS, agent.0, heading, keep)?;
                let subject: Option<i64> = connection
                    .query_row(
                        "SELECT subject_id FROM authority_nodes WHERE agent_id = ?1",
                        [agent.0],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(subject) = subject {
                    rename(connection, &SUBJECTS, subject, heading, keep)?;
                    connection
                        .execute(
                            "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1",
                            [subject],
                        )
                        .map_err(StoreError::from)?;
                }
                let authority = LinkedAuthority::Agent(agent);
                search_terms::drop_names(connection, authority)?;
                if reaches_same_name(&update.changes) {
                    crate::authority_same_name::rename_all(tx, authority, (&old, heading), keep)?;
                }
            }
            AgentChange::SearchTerms(terms) => {
                search_terms::replace(connection, LinkedAuthority::Agent(agent), terms)?;
            }
            AgentChange::Identifiers(values) => {
                own_identifiers::replace(connection, LinkedAuthority::Agent(agent), values)?;
            }
        }
    }
    let row_version = bump(
        connection,
        "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
        agent.0,
    )?;
    records_changed(tx, (AGENT_OWN_WORKS, AGENT_RECORDS), agent.0)?;
    crate::authority_relatives::heading_changed(tx, LinkedAuthority::Agent(agent))?;
    Ok(CatalogOutput::AgentUpdated { agent, row_version })
}

/// `catalog.update_subject`: as [`update_agent`], for a subject heading. A heading keeps
/// the typed subdivisions of the subject, so it has as many ` -- ` parts after the first.
pub(crate) fn update_subject(
    tx: &WriteTx<'_>,
    update: &SubjectUpdate,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let subject = update.subject;
    let current = version(
        connection,
        "SELECT row_version FROM subjects WHERE id = ?1",
        subject.0,
    )?
    .ok_or_else(|| refused(CatalogRefusal::UnknownSubject(subject)))?;
    check_version(update.row_version, current)?;
    check_reach(connection, LinkedAuthority::Subject(subject), update.works)?;
    if !stores(&update.changes) {
        return Ok(CatalogOutput::SubjectUpdated {
            subject,
            row_version: current,
        });
    }
    let keep = keeps_old_form(&update.changes);
    for change in &update.changes {
        match change {
            AgentChange::DropOldForm(_) | AgentChange::SameName(_) => {}
            AgentChange::Heading(heading) => {
                let subdivisions: String = connection
                    .query_row(
                        "SELECT subdivisions FROM subjects WHERE id = ?1",
                        params![subject.0],
                        |row| row.get(0),
                    )
                    .map_err(StoreError::from)?;
                let typed = subdivisions
                    .split(',')
                    .filter(|code| !code.is_empty())
                    .count();
                let parts = heading.split(" -- ").count().saturating_sub(1);
                if typed > 0 && parts != typed {
                    return Err(refused(CatalogRefusal::SubdivisionsChanged(
                        heading.clone(),
                    )));
                }
                let taken: Option<i64> = connection
                    .query_row(
                        "SELECT other.id FROM subjects other JOIN subjects this ON this.id = ?1
                         WHERE other.kind = this.kind AND other.heading = ?2
                           AND coalesce(other.thesaurus, 0) = coalesce(this.thesaurus, 0)
                           AND other.subdivisions = this.subdivisions AND other.id <> this.id",
                        params![subject.0, heading],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(other) = taken {
                    return Err(refused(CatalogRefusal::SubjectHeadingTaken {
                        heading: heading.clone(),
                        other: SubjectId(other),
                    }));
                }
                let old = rename(connection, &SUBJECTS, subject.0, heading, keep)?;
                let agent: Option<i64> = connection
                    .query_row(
                        "SELECT agent_id FROM authority_nodes
                         WHERE subject_id = ?1 AND agent_id IS NOT NULL",
                        [subject.0],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(agent) = agent {
                    rename(connection, &AGENTS, agent, heading, keep)?;
                    connection
                        .execute(
                            "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1",
                            [agent],
                        )
                        .map_err(StoreError::from)?;
                }
                let authority = LinkedAuthority::Subject(subject);
                search_terms::drop_names(connection, authority)?;
                if reaches_same_name(&update.changes) {
                    crate::authority_same_name::rename_all(tx, authority, (&old, heading), keep)?;
                }
            }
            AgentChange::SearchTerms(terms) => {
                search_terms::replace(connection, LinkedAuthority::Subject(subject), terms)?;
            }
            AgentChange::Identifiers(values) => {
                own_identifiers::replace(connection, LinkedAuthority::Subject(subject), values)?;
            }
        }
    }
    let row_version = bump(
        connection,
        "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
        subject.0,
    )?;
    records_changed(tx, (SUBJECT_OWN_WORKS, SUBJECT_RECORDS), subject.0)?;
    crate::authority_relatives::heading_changed(tx, LinkedAuthority::Subject(subject))?;
    Ok(CatalogOutput::SubjectUpdated {
        subject,
        row_version,
    })
}

/// The statements that rename a class of authority: constants, never built from input.
pub(crate) struct Names {
    read: &'static str,
    write: &'static str,
    variants: &'static str,
    forget_variants: &'static str,
    add_variant: &'static str,
}

pub(crate) const AGENTS: Names = Names {
    read: "SELECT heading, name_parts FROM agents WHERE id = ?1",
    write: "UPDATE agents SET heading = ?2, name_parts = ?3 WHERE id = ?1",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM agent_variants WHERE agent_id = ?1",
    add_variant: "INSERT INTO agent_variants (agent_id, position, heading) VALUES (?1, ?2, ?3)",
};

pub(crate) const SUBJECTS: Names = Names {
    read: "SELECT heading, name_parts FROM subjects WHERE id = ?1",
    write: "UPDATE subjects SET heading = ?2, name_parts = ?3 WHERE id = ?1",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM subject_variants WHERE subject_id = ?1",
    add_variant: "INSERT INTO subject_variants (subject_id, position, heading)
                  VALUES (?1, ?2, ?3)",
};

/// Whether the edit has something to store. What to do with the old form and with the same
/// name on the other side says nothing without a new heading.
fn stores(changes: &[AgentChange]) -> bool {
    changes.iter().any(|change| {
        !matches!(
            change,
            AgentChange::DropOldForm(_) | AgentChange::SameName(_)
        )
    })
}

/// Whether the heading replaced becomes a variant form (item 46).
fn keeps_old_form(changes: &[AgentChange]) -> bool {
    !changes
        .iter()
        .any(|change| matches!(change, AgentChange::DropOldForm(true)))
}

/// Whether the same name on the other side gets the new heading too (item 46a).
fn reaches_same_name(changes: &[AgentChange]) -> bool {
    changes
        .iter()
        .any(|change| matches!(change, AgentChange::SameName(true)))
}

/// Refuses an edit that would change another number of Works than the editor was told
/// (item 47).
fn check_reach(
    connection: &Connection,
    authority: LinkedAuthority,
    read: Option<usize>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(read) = read else {
        return Ok(());
    };
    let current = crate::authority_impact::works(
        connection,
        authority,
        elzevir_app::authority_impact::ImpactScope::Correction,
    )
    .map_err(StoreError::from)?;
    if current == read {
        Ok(())
    } else {
        Err(refused(CatalogRefusal::ReachChanged { read, current }))
    }
}

/// Gives an authority its new heading, with the parts of the name where they start in it
/// (authority-export.md, item 17). The old heading goes after its variant forms when
/// `keep`, and the new one is no longer a variant of itself. Answers the old heading.
pub(crate) fn rename(
    connection: &Connection,
    names: &Names,
    id: i64,
    heading: &str,
    keep: bool,
) -> Result<String, StoreError> {
    let (old, parts): (String, String) =
        connection.query_row(names.read, [id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let parts = name_parts_of_column(&parts).map_err(|e| StoreError::Sqlite(e.to_string()))?;
    let parts = name_parts_column(&renamed_parts(&old, heading, &parts));
    connection.execute(names.write, params![id, heading, parts])?;
    let held: Vec<String> = connection
        .prepare_cached(names.variants)?
        .query_map([id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut forms: Vec<&str> = held
        .iter()
        .map(String::as_str)
        .filter(|form| *form != heading)
        .collect();
    if keep && old != heading && !forms.contains(&old.as_str()) {
        forms.push(&old);
    }
    if forms != held {
        connection.execute(names.forget_variants, [id])?;
        for (position, form) in forms.iter().enumerate() {
            let position = i64::try_from(position).unwrap_or(i64::MAX);
            connection.execute(names.add_variant, params![id, position, form])?;
        }
    }
    Ok(old)
}

/// What naming `authority` differently changes: every Work that names it, and the
/// Instances of those Works.
pub(crate) fn renamed(
    tx: &WriteTx<'_>,
    authority: LinkedAuthority,
) -> Result<(), CommandFailed<WriteRefusal>> {
    match authority {
        LinkedAuthority::Agent(agent) => {
            records_changed(tx, (AGENT_OWN_WORKS, AGENT_RECORDS), agent.0)
        }
        LinkedAuthority::Subject(subject) => {
            records_changed(tx, (SUBJECT_OWN_WORKS, SUBJECT_RECORDS), subject.0)
        }
    }
}

/// Every Work `works` and every Instance `records` (constants selecting ids by `?1`) name get
/// a new version, and the Instances are reindexed: open forms are refused
/// instead of writing the old heading back, and the OPAC cache by version renders again.
pub(crate) fn records_changed(
    tx: &WriteTx<'_>,
    (works, records): (&'static str, &'static str),
    id: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    // Both are constants of `authority_impact`, never input.
    connection
        .execute(
            &format!("UPDATE works SET row_version = row_version + 1 WHERE id IN ({works})"),
            params![id],
        )
        .map_err(StoreError::from)?;
    let instances: Vec<i64> = {
        let mut statement = connection
            .prepare_cached(&format!("SELECT id FROM ({records}) ORDER BY id"))
            .map_err(StoreError::from)?;
        statement
            .query_map(params![id], |row| row.get(0))
            .map_err(StoreError::from)?
            .collect::<Result<_, _>>()
            .map_err(StoreError::from)?
    };
    for instance in instances {
        record_changed(tx, InstanceId(instance))?;
    }
    Ok(())
}

/// `catalog.link_authority`: the authority, found by its class and heading or created,
/// goes after the Work's other contributors or subjects; the Work and its Instances get
/// new versions, so an open form cannot write the old list back.
pub(crate) fn link_authority(
    tx: &WriteTx<'_>,
    link: &WorkAuthority,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let work = link.work;
    if !exists(connection, "SELECT 1 FROM works WHERE id = ?1", work.0)? {
        return Err(refused(CatalogRefusal::UnknownWork(work)));
    }
    match &link.role {
        AuthorityRole::Contribution {
            kind,
            heading,
            relator,
            identifier,
        } => {
            let identifier = identifier.as_deref();
            let contribution = contribution(*kind, heading, relator.as_ref(), identifier);
            link_to_work(tx, work, &contribution)?;
        }
        AuthorityRole::Subject {
            kind,
            heading,
            thesaurus,
            identifier,
        } => {
            let subject = NewSubject {
                kind: *kind,
                heading: heading.clone(),
                thesaurus: thesaurus.clone(),
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: authority_record(identifier.as_deref()),
                authority: None,
            };
            link_subject_to_work(tx, work, &subject)?;
        }
        AuthorityRole::EditionContribution {
            instance,
            kind,
            heading,
            relator,
            identifier,
        } => {
            let identifier = identifier.as_deref();
            let contribution = contribution(*kind, heading, relator.as_ref(), identifier);
            let row_version =
                crate::edition_contributions::link(tx, work, *instance, &contribution)?;
            return Ok(CatalogOutput::InstanceUpdated {
                instance: *instance,
                row_version,
            });
        }
        AuthorityRole::PublicationPlace {
            instance,
            heading,
            identifier,
        } => {
            let place = NewSubject {
                kind: SubjectKind::Place,
                heading: heading.clone(),
                thesaurus: None,
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: authority_record(identifier.as_deref()),
                authority: None,
            };
            let row_version = crate::edition_places::link(tx, work, *instance, &place)?;
            return Ok(CatalogOutput::InstanceUpdated {
                instance: *instance,
                row_version,
            });
        }
    }
    let row_version = bump(
        connection,
        "UPDATE works SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
        work.0,
    )?;
    let instances: Vec<i64> = {
        let mut statement = connection
            .prepare_cached("SELECT id FROM instances WHERE work_id = ?1 ORDER BY id")
            .map_err(StoreError::from)?;
        statement
            .query_map(params![work.0], |row| row.get(0))
            .map_err(StoreError::from)?
            .collect::<Result<_, _>>()
            .map_err(StoreError::from)?
    };
    for instance in instances {
        record_changed(tx, InstanceId(instance))?;
    }
    Ok(CatalogOutput::WorkUpdated { work, row_version })
}

/// The contribution a link writes: never the main entry.
fn contribution(
    kind: AgentKind,
    heading: &str,
    relator: Option<&String>,
    identifier: Option<&str>,
) -> NewContribution {
    NewContribution {
        kind,
        heading: heading.to_owned(),
        role: relator.cloned(),
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: authority_record(identifier),
        authority: None,
    }
}

/// `contribution` after the other contributors of `work`, unless it has that one.
fn link_to_work(
    tx: &WriteTx<'_>,
    work: WorkId,
    contribution: &NewContribution,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (kind, heading, role) = (contribution.kind, &contribution.heading, &contribution.role);
    let linked = exists_with(
        connection,
        "SELECT 1 FROM contributions c JOIN agents a ON a.id = c.agent_id
         LEFT JOIN terms t ON t.id = c.role
         WHERE c.work_id = ?1 AND a.kind = ?2 AND a.heading = ?3
           AND coalesce(t.code, '') = coalesce(?4, '')",
        params![work.0, kind.code(), heading, role],
    )?;
    if linked {
        return Err(refused(CatalogRefusal::AlreadyLinked(heading.clone())));
    }
    let next = next_position(
        connection,
        "SELECT coalesce(max(position) + 1, 0) FROM contributions WHERE work_id = ?1",
        work.0,
    )?;
    let contributions = std::slice::from_ref(contribution);
    check(tx, Some(work.0), contributions, &[])?;
    link_contributions_at(connection, work.0, next, contributions)?;
    Ok(())
}

/// `subject` after the other subjects of `work`, unless it has that one.
fn link_subject_to_work(
    tx: &WriteTx<'_>,
    work: WorkId,
    subject: &NewSubject,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (kind, heading, thesaurus) = (subject.kind, &subject.heading, &subject.thesaurus);
    let linked = exists_with(
        connection,
        "SELECT 1 FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
         LEFT JOIN terms t ON t.id = s.thesaurus
         WHERE w.work_id = ?1 AND s.kind = ?2 AND s.heading = ?3
           AND coalesce(t.code, '') = coalesce(?4, '')",
        params![work.0, kind.code(), heading, thesaurus],
    )?;
    if linked {
        return Err(refused(CatalogRefusal::AlreadyLinked(heading.clone())));
    }
    let next = next_position(
        connection,
        "SELECT coalesce(max(position) + 1, 0) FROM work_subjects WHERE work_id = ?1",
        work.0,
    )?;
    let subjects = std::slice::from_ref(subject);
    check(tx, Some(work.0), &[], subjects)?;
    link_subjects_at(connection, work.0, next, subjects)?;
    Ok(())
}

/// The `$0` of an authority approved from a source, if any (fontes-de-autoridade.md,
/// item 20).
fn authority_record(identifier: Option<&str>) -> Vec<AuthorityLink> {
    identifier
        .map(|value| AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: value.to_owned(),
        })
        .into_iter()
        .collect()
}

fn exists_with(
    connection: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, values, |_| Ok(()))
        .optional()?
        .is_some())
}

fn next_position(connection: &Connection, sql: &str, work: i64) -> Result<i64, StoreError> {
    Ok(connection.query_row(sql, params![work], |row| row.get(0))?)
}

impl ElzevirStore {
    /// The search-only terms of an authority, in order.
    fn search_terms(&self, authority: LinkedAuthority) -> Result<Vec<String>, CatalogReadError> {
        self.readers()
            .read(|c| search_terms::of(c, authority))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    /// The identifiers of an authority that are its own, in order.
    fn own_identifiers(&self, authority: LinkedAuthority) -> Result<Vec<String>, CatalogReadError> {
        self.readers()
            .read(|c| own_identifiers::values(c, authority))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    /// The distinct identifiers `sql` (a constant taking the authority as `?1` and the
    /// limit as `?2`) selects, up to [`MAX_IDENTIFIERS`].
    fn identifiers(
        &self,
        sql: &'static str,
        id: i64,
    ) -> Result<Vec<AuthorityLink>, CatalogReadError> {
        let limit = i64::try_from(MAX_IDENTIFIERS).unwrap_or(i64::MAX);
        let rows: Vec<(u8, String)> = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare_cached(sql)?;
                statement
                    .query_map(params![id, limit], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))?;
        rows.into_iter()
            .map(|(code, value)| {
                let kind = AuthorityLinkKind::from_code(code).ok_or_else(|| {
                    CatalogReadError(format!("unknown identifier kind {code} (newer schema?)"))
                })?;
                Ok(AuthorityLink { kind, value })
            })
            .collect()
    }
}

impl AuthorityReader for ElzevirStore {
    fn agent(&self, id: AgentId) -> Result<Option<AgentView>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT kind, heading, row_version,
                            (SELECT count(DISTINCT work_id) FROM authority_uses
                             WHERE agent_id = agents.id),
                            (SELECT count(DISTINCT i.id) FROM authority_uses u
                             JOIN instances i ON i.work_id = u.work_id
                                             AND coalesce(u.instance_id, i.id) = i.id
                             WHERE u.agent_id = agents.id)
                     FROM agents WHERE id = ?1",
                    params![id.0],
                    |row| {
                        let code: u8 = row.get(0)?;
                        let works: i64 = row.get(3)?;
                        let instances: i64 = row.get(4)?;
                        Ok((
                            code,
                            row.get::<_, String>(1)?,
                            row.get(2)?,
                            works,
                            instances,
                        ))
                    },
                )
                .optional()
            })
            .map_err(|e| CatalogReadError(e.to_string()))?
            .map(|(code, heading, version, works, instances)| {
                let kind = AgentKind::from_code(code).ok_or_else(|| {
                    CatalogReadError(format!("unknown agent kind {code} (newer schema?)"))
                })?;
                Ok(AgentView {
                    id,
                    kind,
                    heading,
                    version,
                    works: usize::try_from(works).unwrap_or_default(),
                    instances: usize::try_from(instances).unwrap_or_default(),
                    search_terms: self.search_terms(LinkedAuthority::Agent(id))?,
                    own_identifiers: self.own_identifiers(LinkedAuthority::Agent(id))?,
                    identifiers: self.identifiers(
                        "SELECT DISTINCT i.kind, i.value FROM contribution_identifiers i
                         JOIN contributions c ON c.work_id = i.work_id
                                             AND c.position = i.contribution
                         WHERE c.agent_id = ?1
                         UNION SELECT i.kind, i.value FROM instance_contribution_identifiers i
                         JOIN instance_contributions c ON c.instance_id = i.instance_id
                                                      AND c.position = i.contribution
                         WHERE c.agent_id = ?1 UNION SELECT i.kind,i.value FROM authority_identifiers i
                         JOIN authority_nodes n ON n.id=i.node_id WHERE n.agent_id=?1
                         UNION SELECT kind, value FROM agent_own_identifiers WHERE agent_id = ?1
                         ORDER BY 1,2 LIMIT ?2",
                        id.0,
                    )?,
                })
            })
            .transpose()
    }

    fn subject(&self, id: SubjectId) -> Result<Option<SubjectView>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT s.kind, s.heading, t.code, s.row_version,
                            (SELECT count(DISTINCT work_id) FROM subject_uses
                             WHERE subject_id = s.id),
                            (SELECT count(DISTINCT i.id) FROM subject_uses u
                             JOIN instances i ON i.work_id = u.work_id
                                             AND coalesce(u.instance_id, i.id) = i.id
                             WHERE u.subject_id = s.id)
                     FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
                     WHERE s.id = ?1",
                    params![id.0],
                    |row| {
                        let code: u8 = row.get(0)?;
                        let works: i64 = row.get(4)?;
                        let instances: i64 = row.get(5)?;
                        Ok((
                            code,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get(3)?,
                            works,
                            instances,
                        ))
                    },
                )
                .optional()
            })
            .map_err(|e| CatalogReadError(e.to_string()))?
            .map(|(code, heading, thesaurus, version, works, instances)| {
                let kind = SubjectKind::from_code(code).ok_or_else(|| {
                    CatalogReadError(format!("unknown subject kind {code} (newer schema?)"))
                })?;
                Ok(SubjectView {
                    id,
                    kind,
                    heading,
                    thesaurus,
                    version,
                    works: usize::try_from(works).unwrap_or_default(),
                    instances: usize::try_from(instances).unwrap_or_default(),
                    search_terms: self.search_terms(LinkedAuthority::Subject(id))?,
                    own_identifiers: self.own_identifiers(LinkedAuthority::Subject(id))?,
                    identifiers: self.identifiers(
                        "SELECT DISTINCT i.kind, i.value FROM subject_identifiers i
                         JOIN work_subjects w ON w.work_id = i.work_id
                                             AND w.position = i.subject
                         WHERE w.subject_id = ?1
                         UNION SELECT i.kind, i.value FROM instance_place_identifiers i
                         JOIN instance_places p ON p.instance_id = i.instance_id
                                               AND p.position = i.place
                         WHERE p.subject_id = ?1 UNION SELECT i.kind,i.value FROM authority_identifiers i
                         JOIN authority_nodes n ON n.id=i.node_id WHERE n.subject_id=?1
                         UNION SELECT kind, value FROM subject_own_identifiers WHERE subject_id = ?1
                         ORDER BY 1,2 LIMIT ?2",
                        id.0,
                    )?,
                })
            })
            .transpose()
    }

    fn unlinking(
        &self,
        authority: LinkedAuthority,
        works: &[WorkId],
    ) -> Result<Option<elzevir_app::authority_unlink::UnlinkingAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_unlink::unlinking(c, authority, works))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn works_of(
        &self,
        authority: LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_works::AuthorityWorks>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_works::works_of(c, authority))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn authority_page(
        &self,
        authority: LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_page::AuthorityPage>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_page::page(c, authority))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn authority_relations(
        &self,
        authority: LinkedAuthority,
    ) -> Result<Vec<elzevir_app::authority_own_relations::ShownRelation>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_own_relations::shown(c, authority))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn authorities_named(
        &self,
        name: &str,
    ) -> Result<Vec<elzevir_app::authority_own_relations::NamedAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_own_relations::named(c, name))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn unused(&self) -> Result<elzevir_app::authority_unused::UnusedAuthorities, CatalogReadError> {
        self.until_changed(&self.unused_authorities, crate::authority_unused::unused)
    }

    fn unrecorded_count(
        &self,
    ) -> Result<elzevir_app::authority_unrecorded::UnrecordedCount, CatalogReadError> {
        self.until_changed(&self.unrecorded_count, crate::authority_unrecorded::count)
    }

    fn unrecorded(
        &self,
        page: usize,
    ) -> Result<Vec<elzevir_app::authority_unrecorded::UnrecordedHeading>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_unrecorded::page(c, page))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn link_input(&self) -> Result<elzevir_app::authority_linking::LinkInput, CatalogReadError> {
        self.readers()
            .read(crate::authority_linking::link_input)
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn link_plan(&self) -> Result<elzevir_app::authority_linking::LinkPlan, CatalogReadError> {
        self.until_changed(&self.link_plan, |c| {
            crate::authority_linking::link_input(c)
                .map(|input| elzevir_app::authority_linking::plan(&input))
        })
    }

    fn relatives(
        &self,
        authority: LinkedAuthority,
    ) -> Result<elzevir_app::authority_relatives::Relatives, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_relatives::read(c, authority))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn heading_uses(
        &self,
        authorities: &[LinkedAuthority],
    ) -> Result<Vec<(LinkedAuthority, elzevir_domain::heading_use::HeadingUse)>, CatalogReadError>
    {
        self.readers()
            .read(|c| crate::author_facts::heading_uses(c, authorities))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn author_facts(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<elzevir_app::author_facts::AuthorFacts>, CatalogReadError> {
        self.readers()
            .read(|c| crate::author_facts::of_instance(c, instance))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn public_authority(
        &self,
        authority: LinkedAuthority,
    ) -> Result<Option<elzevir_app::authority_public::PublicAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_page::public(c, authority))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn impact(
        &self,
        authority: LinkedAuthority,
        scope: elzevir_app::authority_impact::ImpactScope,
    ) -> Result<Option<elzevir_app::authority_impact::AuthorityImpact>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_impact::impact(c, authority, scope))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn named_by_both(
        &self,
        pair: elzevir_app::authority_merge::MergedPair,
    ) -> Result<usize, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_merge::named_by_both(c, pair))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn two_records(
        &self,
        pair: elzevir_app::authority_merge::MergedPair,
    ) -> Result<Option<elzevir_app::authority_merge::TwoRecords>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_records_aside::two_records(c, pair))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn merged_into(
        &self,
        removed: LinkedAuthority,
    ) -> Result<Option<LinkedAuthority>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_merge::merged_into(c, removed))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn duplicate_input(
        &self,
    ) -> Result<elzevir_app::authority_duplicates::DuplicateInput, CatalogReadError> {
        self.readers()
            .read(crate::authority_merge::duplicate_input)
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn duplicate_groups(
        &self,
    ) -> Result<Vec<elzevir_app::authority_duplicates::DuplicateGroup>, CatalogReadError> {
        self.until_changed(&self.duplicate_groups, |c| {
            crate::authority_merge::duplicate_input(c)
                .map(|input| elzevir_app::authority_duplicates::groups(&input))
        })
    }

    fn shared_identifiers(
        &self,
    ) -> Result<elzevir_app::authority_duplicates::DuplicateInput, CatalogReadError> {
        self.until_changed(
            &self.shared_identifiers,
            crate::authority_merge::shared_identifiers,
        )
    }
}

impl ElzevirStore {
    /// What `read` answers, kept in `kept` until a command that may change the authorities or
    /// their links. These readings compare every heading of the catalog, which costs more than
    /// a hub page may spend each time it opens (docs/performance/w1-5b-authority-lists.md).
    ///
    /// The last such command is read first: one after it only makes the next call read again.
    fn until_changed<T: Clone>(
        &self,
        kept: &crate::versioned::Versioned<T>,
        read: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, CatalogReadError> {
        let readers = self.readers();
        readers
            .read(crate::authority_merge::last_change)
            .and_then(|change| kept.get(change, || readers.read(read)))
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }
}
