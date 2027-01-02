// SPDX-License-Identifier: GPL-3.0-or-later
//! The stored records as the export reads them (docs/specs/catalog/command-line.md).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{
    AuthorityLink, CatalogReadError, HubLink, ItemData, ItemNotes, NewContribution, NewIdentifier,
    NewInstance, NewNote, NewRecord, NewSubject, NewWorkRelation, TitleCounts,
};
use elzevir_app::export::{
    ExportedDeposit, ExportedFile, HoldingsSummary, InstanceLinks, RecordSource, StoredRecord,
};
use elzevir_app::item_origin::{ItemOrigin, address_of};
use elzevir_app::rdf::HeldItem;
use elzevir_app::repository::{DepositId, DigitalCollectionId, FileId, Licence};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_data::module::Module;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, BranchId, HubId, IdentifierKind, InstanceId, ItemId,
    Money, NoteKind, SubjectId, SubjectKind, WorkId,
};
use elzevir_domain::pieces::{pieces_of, told};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::ElzevirStore;
use crate::catalog::{
    ReadFailure, name_parts_of_column, status_at, subdivisions_of_column, work_relations,
};
use crate::statements::{read_description, read_statements};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};

use elzevir_app::covers::CoverId;

impl RecordSource for ElzevirStore {
    fn records_after(
        &self,
        after: Option<InstanceId>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredRecord>, CatalogReadError> {
        self.readers()
            .read(|c| leaving_after(c, after, limit))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn held_items(&self, instance: InstanceId) -> Result<Vec<HeldItem>, CatalogReadError> {
        self.readers()
            .read(|c| held_items(c, instance.0))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn cover_ids(&self, instance: InstanceId) -> Result<Vec<CoverId>, CatalogReadError> {
        self.readers()
            .read(|c| crate::covers::order(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn deposit(&self, instance: InstanceId) -> Result<Option<ExportedDeposit>, CatalogReadError> {
        // Its address would lead nowhere (docs/specs/operations/modules.md, item 17).
        if !self.module_switches().is_on(Module::Repository) {
            return Ok(None);
        }
        self.readers()
            .read(|c| exported_deposit(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn opens_on(&self, instance: InstanceId) -> Result<Option<Date>, CatalogReadError> {
        if !self.module_switches().is_on(Module::Repository) {
            return Ok(None);
        }
        self.readers()
            .embargoed_until(instance)
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn instance_links(&self, instance: InstanceId) -> Result<InstanceLinks, CatalogReadError> {
        self.readers()
            .read(|c| instance_links(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn holdings(&self, instance: InstanceId) -> Result<Vec<HoldingsSummary>, CatalogReadError> {
        self.readers()
            .read(|c| holdings(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn preserved_cells(&self, instance: InstanceId) -> Result<Vec<[String; 2]>, CatalogReadError> {
        self.readers()
            .read(|c| preserved_cells(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn of_partner(&self, instance: InstanceId) -> Result<bool, CatalogReadError> {
        self.readers()
            .read(|c| crate::interlibrary::of_partner(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn hidden_items(&self, instance: InstanceId) -> Result<BTreeSet<usize>, CatalogReadError> {
        self.readers()
            .read(|c| hidden_items(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// The positions, in the order [`items`] reads them, of the Items the rules hide from the
/// public (docs/specs/catalog/opac-visibility.md, item 11).
fn hidden_items(c: &Connection, instance: InstanceId) -> rusqlite::Result<BTreeSet<usize>> {
    let hidden = c
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = items.id)
             FROM items WHERE instance_id = ?1 ORDER BY id",
        )?
        .query_map([instance.0], |row| row.get::<_, bool>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(hidden
        .into_iter()
        .enumerate()
        .filter_map(|(position, hidden)| hidden.then_some(position))
        .collect())
}

/// The stored records as one connection reads them: the writer's, inside its
/// transaction, which keeps a deleted Instance's MARC as exported (item-batches.md,
/// item 32).
pub(crate) struct Within<'c>(pub(crate) &'c Connection);

fn read_error(error: impl std::fmt::Display) -> CatalogReadError {
    CatalogReadError(error.to_string())
}

impl RecordSource for Within<'_> {
    fn records_after(
        &self,
        after: Option<InstanceId>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredRecord>, CatalogReadError> {
        leaving_after(self.0, after, limit).map_err(read_error)
    }

    fn held_items(&self, instance: InstanceId) -> Result<Vec<HeldItem>, CatalogReadError> {
        held_items(self.0, instance.0).map_err(read_error)
    }

    fn cover_ids(&self, instance: InstanceId) -> Result<Vec<CoverId>, CatalogReadError> {
        crate::covers::order(self.0, instance).map_err(read_error)
    }

    fn deposit(&self, instance: InstanceId) -> Result<Option<ExportedDeposit>, CatalogReadError> {
        exported_deposit(self.0, instance).map_err(read_error)
    }

    fn opens_on(&self, instance: InstanceId) -> Result<Option<Date>, CatalogReadError> {
        crate::repository::opens_on(self.0, instance).map_err(|e| CatalogReadError(e.to_string()))
    }

    fn instance_links(&self, instance: InstanceId) -> Result<InstanceLinks, CatalogReadError> {
        instance_links(self.0, instance).map_err(read_error)
    }

    fn holdings(&self, instance: InstanceId) -> Result<Vec<HoldingsSummary>, CatalogReadError> {
        holdings(self.0, instance).map_err(read_error)
    }
}

/// The cells the imports preserved for `instance`, newest import first, each source row's
/// in column order (docs/specs/catalog/import-recipe.md, Keeping preserved cells and
/// lineage, point 8). [`Within`] leaves them out on purpose: the MARCXML it keeps of a
/// deleted Instance must not outlive the source rows, which go with the Instance (point 9).
fn preserved_cells(c: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<[String; 2]>> {
    let rows: Vec<String> = c
        .prepare_cached(
            "SELECT r.preserved
             FROM import_source_rows r
             JOIN import_activities a ON a.id = r.activity_id
             WHERE r.instance_id = ?1
             ORDER BY a.started_at DESC, a.id DESC, r.origin, r.external_id",
        )?
        .query_map([instance.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .iter()
        .flat_map(|preserved| elzevir_app::history::pairs(preserved))
        .collect())
}

/// The summary holdings of `instance`'s subscriptions with something of their received list
/// still in the library, in subscription order (docs/specs/serials/history-and-alerts.md, item 32).
fn holdings(c: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<HoldingsSummary>> {
    c.prepare_cached(
        "SELECT s.id, s.branch_id, b.name, p.name, s.call_number, h.received, h.public_note,
                h.staff_note
         FROM subscriptions s
         JOIN branches b ON b.id = s.branch_id
         JOIN subscription_history h ON h.subscription_id = s.id
         LEFT JOIN sublocations p ON p.id = s.sublocation_id
         WHERE s.instance_id = ?1 AND trim(h.received) <> ''
         ORDER BY s.id",
    )?
    .query_map([instance.0], |row| {
        let subscription = SubscriptionId(row.get(0)?);
        let received: String = row.get(5)?;
        Ok(HoldingsSummary {
            subscription,
            branch_id: BranchId(row.get(1)?),
            branch: row.get(2)?,
            shelving: row.get(3)?,
            call_number: row.get(4)?,
            received: crate::subscription_history::held(c, subscription, &received)?,
            public_note: row.get(6)?,
            staff_note: row.get(7)?,
        })
    })?
    .filter(|summary| {
        summary
            .as_ref()
            .map_or(true, |summary| !summary.received.is_empty())
    })
    .collect()
}

/// The hosts and parts of `instance` by either kind of entry, by record number
/// (parts-and-host.md, items 5, 12 and 18).
fn instance_links(c: &Connection, instance: InstanceId) -> rusqlite::Result<InstanceLinks> {
    let ids = |sql: &str| -> rusqlite::Result<Vec<InstanceId>> {
        c.prepare_cached(sql)?
            .query_map([instance.0], |row| row.get(0).map(InstanceId))?
            .collect()
    };
    Ok(InstanceLinks {
        hosts: ids("SELECT host_id FROM instance_hosts WHERE part_id = ?1
             UNION SELECT host_id FROM instance_parts WHERE part_id = ?1 ORDER BY 1")?,
        parts: ids("SELECT part_id FROM instance_hosts WHERE host_id = ?1
             UNION SELECT part_id FROM instance_parts WHERE host_id = ?1 ORDER BY 1")?,
    })
}

/// The published deposit of a visible Instance with its current public primary file and
/// supplements whose objects are sound, and its digital collections (deposit.md, stage 5,
/// item 23).
fn exported_deposit(
    c: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Option<ExportedDeposit>> {
    let Some((key, licence)) = c
        .query_row(
            "SELECT d.id, d.licence FROM repo_deposits d JOIN instances i ON i.id=d.instance_id
             WHERE d.instance_id=?1 AND d.state='published' AND i.opac_hidden=0",
            [instance.0],
            |row| Ok((row.get::<_, [u8; 16]>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut deposit = ExportedDeposit {
        id: DepositId(u128::from_be_bytes(key)),
        licence: licence.as_deref().and_then(Licence::read),
        primary: None,
        supplements: Vec::new(),
        collections: Vec::new(),
    };
    let mut files = c.prepare_cached(
        "SELECT f.id,f.role='primary',f.label,v.seq,v.media_type,o.bytes
         FROM repo_files f JOIN repo_versions v ON v.file_id=f.id AND v.seq=f.current_seq
         JOIN repo_objects o ON o.sha256=v.object_hash
         WHERE f.deposit_id=?1 AND f.access='public' AND f.role IN ('primary','supplement')
           AND v.withdrawn_at IS NULL AND o.integrity='ok'
         ORDER BY f.role!='primary',f.position,f.label,f.id",
    )?;
    let rows = files.query_map([key], |row| {
        let unsigned = |column| {
            let value: i64 = row.get(column)?;
            u64::try_from(value)
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
        };
        Ok((
            row.get::<_, bool>(1)?,
            ExportedFile {
                file: FileId(u128::from_be_bytes(row.get(0)?)),
                label: row.get(2)?,
                seq: unsigned(3)?,
                media_type: row.get(4)?,
                bytes: unsigned(5)?,
            },
        ))
    })?;
    for row in rows {
        match row? {
            (true, file) => deposit.primary = Some(file),
            (false, file) => deposit.supplements.push(file),
        }
    }
    let mut collections = c.prepare_cached(
        "SELECT c.id,c.name FROM repo_collection_members m
         JOIN repo_collections c ON c.id=m.collection_id
         WHERE m.deposit_id=?1 ORDER BY c.name,c.id",
    )?;
    deposit.collections = collections
        .query_map([key], |row| {
            Ok((
                DigitalCollectionId(u128::from_be_bytes(row.get(0)?)),
                row.get(1)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(deposit))
}

/// The Items of an Instance by the names of the registries, for the RDF export
/// (bibframe-completo.md, item 28b).
fn held_items(c: &Connection, instance: i64) -> Result<Vec<HeldItem>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT items.id, barcode, inventory_number, home.id, home.name, policy.name,
                call_number, location.name, collection.name, copy_number, acquired_on,
                not_for_loan, damaged, lost, withdrawn, restricted, issue.enumeration, issue.chronology, issue.statement,
                origin.source, items.came_from
         FROM items LEFT JOIN item_issues AS issue ON issue.item_id=items.id
         LEFT JOIN item_sources AS origin ON origin.item_id = items.id
         JOIN branches AS home ON home.id = items.home_branch
         JOIN circulation_policies AS policy ON policy.id = items.policy_id
         LEFT JOIN sublocations AS location ON location.id = items.sublocation_id
         LEFT JOIN collections AS collection ON collection.id = items.collection_id
         WHERE instance_id = ?1 ORDER BY items.id",
    )?;
    let rows = statement
        .query_map(params![instance], |row| {
            Ok(HeldItem {
                id: ItemId(row.get(0)?),
                barcode: row.get(1)?,
                inventory_number: row.get(2)?,
                branch: BranchId(row.get(3)?),
                branch_name: row.get(4)?,
                policy: row.get(5)?,
                call_number: row.get(6)?,
                sublocation: row.get(7)?,
                collection: row.get(8)?,
                copy_number: row.get(9)?,
                issue_statement: row.get(18)?,
                enumeration: row.get(16)?,
                chronology: row.get(17)?,
                acquired_on: row.get(10)?,
                came_from: row.get(20)?,
                source: crate::gifts::source_at(row, 19)?,
                status: status_at(row, 11)?,
                description: Description::default(),
                kept: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|mut item| {
            item.description = read_description(c, subject(EntityKind::Item, item.id.0))?;
            item.kept = crate::kit_pieces::kept_in(c, item.id)?;
            Ok(item)
        })
        .collect()
}

/// The columns of one Instance and its Work.
struct Head {
    instance: i64,
    work: i64,
    title: String,
    edition: Option<String>,
    place: Option<String>,
    publisher: Option<String>,
    date: Option<String>,
    extent: Option<String>,
    series: Option<String>,
    work_title: String,
    hub: Option<i64>,
    classification: Option<String>,
    classification_scheme: Option<String>,
    summary: Option<String>,
    audience: Option<String>,
    opac_hidden: bool,
    nonsort: TitleCounts,
}

impl Head {
    fn from_row(row: &Row<'_>) -> Result<Self, rusqlite::Error> {
        Ok(Self {
            instance: row.get(0)?,
            work: row.get(1)?,
            title: row.get(2)?,
            edition: row.get(3)?,
            place: row.get(4)?,
            publisher: row.get(5)?,
            date: row.get(6)?,
            extent: row.get(7)?,
            series: row.get(8)?,
            work_title: row.get(9)?,
            hub: row.get(10)?,
            classification: row.get(11)?,
            classification_scheme: row.get(12)?,
            summary: row.get(13)?,
            audience: row.get(14)?,
            opac_hidden: row.get(15)?,
            // A stored Hub is named by its identifier: its title is not exported.
            nonsort: TitleCounts {
                work: row.get(16)?,
                hub: None,
                instance: row.get(17)?,
            },
        })
    }
}

/// What is read of the Instances after `after`, `limit` at most.
fn heads(c: &Connection, after: i64, limit: NonZeroUsize) -> Result<Vec<Head>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT instances.id, works.id, instances.title, edition, place, publisher, date,
                extent, series, works.title, works.hub_id, works.classification, terms.code, works.summary, works.audience,
                instances.opac_hidden, works.nonsort, instances.nonsort
         FROM instances
         JOIN works ON works.id = instances.work_id
         LEFT JOIN terms ON terms.id = works.classification_scheme
         WHERE instances.id > ?1
         ORDER BY instances.id
         LIMIT ?2",
    )?;
    let limit = i64::try_from(limit.get()).unwrap_or(i64::MAX);
    Ok(statement
        .query_map(params![after, limit], Head::from_row)?
        .collect::<Result<_, _>>()?)
}

/// The stored record of `instance` with the authority each heading is linked to, for another
/// record to change part of it (docs/specs/catalog/record-matching.md, item 22).
pub(crate) fn record_of(
    c: &Connection,
    instance: InstanceId,
) -> Result<Option<NewRecord>, ReadFailure> {
    let head = heads(c, instance.0.saturating_sub(1), NonZeroUsize::MIN)?
        .into_iter()
        .find(|head| head.instance == instance.0);
    let Some(head) = head else {
        return Ok(None);
    };
    let StoredRecord {
        work, mut record, ..
    } = stored(c, head)?;
    let linked = |select: &'static str| -> rusqlite::Result<Vec<i64>> {
        c.prepare_cached(select)?
            .query_map([work.0], |row| row.get(0))?
            .collect()
    };
    let agents = linked("SELECT agent_id FROM contributions WHERE work_id = ?1 ORDER BY position")?;
    for (contribution, agent) in record.contributions.iter_mut().zip(agents) {
        contribution.authority = Some(AgentId(agent));
    }
    let subjects =
        linked("SELECT subject_id FROM work_subjects WHERE work_id = ?1 ORDER BY position")?;
    for (subject, id) in record.subjects.iter_mut().zip(subjects) {
        subject.authority = Some(SubjectId(id));
    }
    Ok(Some(record))
}

/// [`records_after`] as they leave: one that has no control number goes with the library's
/// own, its number here under the library's code, so that it is the same record when it comes
/// back or is copied again (docs/specs/catalog/authority-export.md, item 4b).
fn leaving_after(
    c: &Connection,
    after: Option<InstanceId>,
    limit: NonZeroUsize,
) -> Result<Vec<StoredRecord>, ReadFailure> {
    let mut records = records_after(c, after, limit)?;
    if let Some(code) = crate::policy::organization_code(c)?.known() {
        for read in &mut records {
            let description = &mut read.record.instance.description;
            elzevir_app::marc_mapping::number(description, read.instance, code);
        }
    }
    Ok(records)
}

pub(crate) fn records_after(
    c: &Connection,
    after: Option<InstanceId>,
    limit: NonZeroUsize,
) -> Result<Vec<StoredRecord>, ReadFailure> {
    let heads = heads(c, after.map_or(0, |id| id.0), limit)?;
    let code = crate::policy::organization_code(c)?;
    heads
        .into_iter()
        .map(|head| {
            let mut read = stored(c, head)?;
            let from = &read.record;
            // A record with an origin was made by somebody else (authority-export.md, 4a).
            let made_here = from.source.is_none()
                && from.instance.original.is_none()
                && from.instance.origin.is_none();
            if made_here && let Some(day) = first_recorded(c, read.instance)? {
                elzevir_app::marc_mapping::entered(&mut read.record.instance.description, day);
            }
            if let Some(code) = code.known().filter(|_| made_here) {
                elzevir_app::marc_mapping::sign(&mut read.record.instance.description, code);
            }
            Ok(read)
        })
        .collect()
}

/// The day `instance` was made, from the first line of the History about it. A record older
/// than these lines begins with a change, which says nothing of the day it was made.
fn first_recorded(c: &Connection, instance: InstanceId) -> rusqlite::Result<Option<Date>> {
    let at: Option<Option<String>> = c
        .prepare_cached(
            "SELECT CASE WHEN l.kind IN ('catalog.add_record', 'catalog.add_part',
                         'catalog.add_instance', 'catalog.add_work', 'catalog.add_expression',
                         'catalog.add_related_work', 'catalog.add_desk_record',
                         'catalog.import_record', 'catalog.confirm_capture') THEN l.at END
             FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY e.audit_seq LIMIT 1",
        )?
        .query_row(params![AuditEntity::Instance.number(), instance.0], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(at
        .flatten()
        .and_then(|at| at.get(..10).and_then(|day| day.parse().ok())))
}

const fn subject(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

fn stored(c: &Connection, head: Head) -> Result<StoredRecord, ReadFailure> {
    let relations = work_relations(c, head.work)?
        .into_iter()
        .map(|(kind, work)| NewWorkRelation { kind, work })
        .collect();
    let record = NewRecord {
        work_title: head.work_title,
        work_description: read_description(c, subject(EntityKind::Work, head.work))?,
        hub: head.hub.map(|hub| HubLink::Stored(HubId(hub))),
        relations,
        classification: head.classification,
        classification_scheme: head.classification_scheme,
        summary: head.summary,
        audience: head.audience,
        languages: languages(c, head.work)?,
        contributions: contributions(c, head.work)?,
        subjects: subjects(c, head.work)?,
        instance: NewInstance {
            origin: c.query_row(
                "SELECT coalesce((SELECT origin FROM original_records WHERE instance_id=?1),
                     (SELECT min(origin) FROM instance_origins WHERE instance_id=?1 HAVING count(*)=1))",
                [head.instance], |r|r.get(0),
            )?,
            reviewed: None,
            import: None,
            original: c.query_row(
                "SELECT original,declared,decoded,family,serialization FROM original_records WHERE instance_id=?1",
                [head.instance], |r| Ok(elzevir_app::catalog::OriginalRecord {
                    bytes:r.get(0)?, declared:r.get(1)?, decoded:r.get(2)?,
                    family:r.get(3)?, serialization:r.get(4)?,
                }),
            ).optional()?,
            title: head.title,
            nonsort: head.nonsort,
            description: read_description(c, subject(EntityKind::Instance, head.instance))?,
            edition: head.edition,
            place: head.place,
            publisher: head.publisher,
            date: head.date,
            extent: head.extent,
            series: head.series,
            identifiers: identifiers(c, head.instance)?,
            notes: notes(c, head.instance)?,
            opac_hidden: head.opac_hidden,
        },
        items: items(c, head.instance)?.into(),
        source: c
            .query_row(
                "SELECT record FROM source_records WHERE instance_id = ?1",
                params![head.instance],
                |row| row.get(0),
            )
            .optional()?,
    };
    Ok(StoredRecord {
        instance: InstanceId(head.instance),
        work: WorkId(head.work),
        record,
        edition_contributions: crate::edition_contributions::exported(
            c,
            InstanceId(head.instance),
        )?,
        edition_places: crate::edition_places::exported(c, InstanceId(head.instance))?,
    })
}

fn required<T>(
    code: u8,
    what: &'static str,
    from_code: fn(u8) -> Option<T>,
) -> Result<T, ReadFailure> {
    from_code(code).ok_or(ReadFailure::UnknownCode { what, code })
}

fn languages(c: &Connection, work: i64) -> Result<Vec<String>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT terms.code FROM work_languages JOIN terms ON terms.id = work_languages.language
         WHERE work_id = ?1 ORDER BY position",
    )?;
    Ok(statement
        .query_map(params![work], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn contributions(
    c: &Connection,
    work: i64,
) -> Result<Vec<NewContribution>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT agents.kind, agents.heading, terms.code, is_primary, agents.name_parts,
                role_term, position
         FROM contributions
         JOIN agents ON agents.id = contributions.agent_id
         LEFT JOIN terms ON terms.id = contributions.role
         WHERE work_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![work], |row| {
            Ok((
                (row.get::<_, u8>(0)?, row.get(1)?, row.get(2)?, row.get(3)?),
                (row.get::<_, String>(4)?, row.get(5)?, row.get::<_, i64>(6)?),
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(
            |((kind, heading, role, primary), (name_parts, role_term, position))| {
                Ok(NewContribution {
                    kind: required(kind, "agent kind", AgentKind::from_code)?,
                    heading,
                    role,
                    role_term,
                    primary,
                    name_parts: name_parts_of_column(&name_parts)?,
                    identifiers: links(
                        c,
                        "SELECT kind, value FROM contribution_identifiers
                         WHERE work_id = ?1 AND contribution = ?2 ORDER BY position",
                        work,
                        position,
                    )?,
                    authority: None,
                })
            },
        )
        .collect()
}

/// The links of the heading at `position` of `work`, read by `select` (a fixed statement).
fn links(
    c: &Connection,
    select: &'static str,
    work: i64,
    position: i64,
) -> Result<Vec<AuthorityLink>, ReadFailure> {
    let mut statement = c.prepare_cached(select)?;
    let rows = statement
        .query_map(params![work, position], |row| {
            Ok((row.get::<_, u8>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(kind, value)| {
            Ok(AuthorityLink {
                kind: required(kind, "authority link kind", AuthorityLinkKind::from_code)?,
                value,
            })
        })
        .collect()
}

pub(crate) fn subjects(c: &Connection, work: i64) -> Result<Vec<NewSubject>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT subjects.kind, subjects.heading, terms.code, subjects.subdivisions,
                subjects.name_parts, position, subjects.uncontrolled
         FROM work_subjects
         JOIN subjects ON subjects.id = work_subjects.subject_id
         LEFT JOIN terms ON terms.id = subjects.thesaurus
         WHERE work_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![work], |row| {
            Ok((
                (row.get::<_, u8>(0)?, row.get(1)?, row.get(2)?),
                (
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, bool>(6)?,
                ),
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(
            |((kind, heading, thesaurus), (subdivisions, name_parts, position, uncontrolled))| {
                Ok(NewSubject {
                    kind: required(kind, "subject kind", SubjectKind::from_code)?,
                    heading,
                    thesaurus,
                    uncontrolled,
                    subdivisions: subdivisions_of_column(&subdivisions)?,
                    name_parts: name_parts_of_column(&name_parts)?,
                    identifiers: links(
                        c,
                        "SELECT kind, value FROM subject_identifiers
                         WHERE work_id = ?1 AND subject = ?2 ORDER BY position",
                        work,
                        position,
                    )?,
                    authority: None,
                })
            },
        )
        .collect()
}

pub(crate) fn notes(c: &Connection, instance: i64) -> Result<Vec<NewNote>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT kind, text, public FROM instance_notes LEFT JOIN note_visibility USING(instance_id,position) WHERE instance_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![instance], |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get(1)?,
                row.get::<_, Option<bool>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(kind, text, public)| {
            Ok(NewNote {
                visibility: public.map(|public| {
                    if public {
                        elzevir_app::catalog::NoteVisibility::Public
                    } else {
                        elzevir_app::catalog::NoteVisibility::Staff
                    }
                }),
                kind: required(kind, "note kind", NoteKind::from_code)?,
                text,
            })
        })
        .collect()
}

pub(crate) fn identifiers(
    c: &Connection,
    instance: i64,
) -> Result<Vec<NewIdentifier>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT kind, value, qualifier FROM instance_identifiers
         WHERE instance_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![instance], |row| {
            Ok((row.get::<_, u8>(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(kind, value, qualifier)| {
            Ok(NewIdentifier {
                kind: required(kind, "identifier kind", IdentifierKind::from_code)?,
                value,
                qualifier,
            })
        })
        .collect()
}

/// The Items of an Instance as the MARC edge writes them: each registry row by its Koha
/// code (item 23b), or by its name when it has none.
fn items(c: &Connection, instance: i64) -> Result<Vec<ItemData>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT barcode, inventory_number,
                COALESCE(home_code.code, home.name), COALESCE(holding_code.code, holding.name),
                COALESCE(policy_code.code, policy.name), call_number,
                COALESCE(location_code.code, location.name),
                COALESCE(collection_code.code, collection.name), price_cents,
                replacement_price_cents, copy_number, acquired_on,
                not_for_loan, damaged, lost, withdrawn, restricted, issue.enumeration, issue.chronology, issue.statement,
                items.id, came_from, replacement_price_on
         FROM items LEFT JOIN item_issues issue ON issue.item_id=items.id
         JOIN branches AS home ON home.id = items.home_branch
         JOIN branches AS holding ON holding.id = items.holding_branch
         JOIN circulation_policies AS policy ON policy.id = items.policy_id
         LEFT JOIN sublocations AS location ON location.id = items.sublocation_id
         LEFT JOIN collections AS collection ON collection.id = items.collection_id
         LEFT JOIN koha_codes AS home_code
              ON home_code.kind = 1 AND home_code.local_id = home.id
         LEFT JOIN koha_codes AS holding_code
              ON holding_code.kind = 1 AND holding_code.local_id = holding.id
         LEFT JOIN koha_codes AS policy_code
              ON policy_code.kind = 4 AND policy_code.local_id = policy.id
         LEFT JOIN koha_codes AS location_code
              ON location_code.kind = 2 AND location_code.local_id = location.id
         LEFT JOIN koha_codes AS collection_code
              ON collection_code.kind = 3 AND collection_code.local_id = collection.id
         WHERE instance_id = ?1 ORDER BY items.id",
    )?;
    let items = statement
        .query_map(params![instance], |row| {
            let item = ItemData {
                issue_statement: row.get(19)?,
                enumeration: row.get(17)?,
                chronology: row.get(18)?,
                barcode: row.get(0)?,
                inventory_number: row.get(1)?,
                home_branch: row.get(2)?,
                holding_branch: row.get(3)?,
                item_type: row.get(4)?,
                call_number: row.get(5)?,
                location: row.get(6)?,
                collection: row.get(7)?,
                price: row.get::<_, Option<i64>>(8)?.map(Money),
                replacement_price: row.get::<_, Option<i64>>(9)?.map(Money),
                copy_number: row.get(10)?,
                acquired_on: row.get(11)?,
                status: status_at(row, 12)?,
                notes: ItemNotes::default(),
                origin: ItemOrigin {
                    came_from: row.get(21)?,
                    replacement_price_on: row.get(22)?,
                    address: None,
                },
            };
            Ok((row.get::<_, i64>(20)?, item))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // The notes are statements of the Item (item-batches.md, item 20).
    items
        .into_iter()
        .map(|(id, mut item)| {
            let statements = read_statements(c, subject(EntityKind::Item, id))?;
            item.notes = ItemNotes::of(&statements);
            item.origin.address = address_of(&statements).map(str::to_owned);
            // A kit without a note tells its pieces there (docs/specs/circulation/kits.md,
            // item 4).
            if item.notes.parts.is_none() {
                item.notes.parts = told(&pieces_of(&statements));
            }
            Ok(item)
        })
        .collect()
}
