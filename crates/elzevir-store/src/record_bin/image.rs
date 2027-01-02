// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the image of an entity that is still in the catalog (docs/specs/catalog/
//! record-bin.md, items 1 to 5). Every column of every table that refers to the entity is
//! here, or declared in the test that reads the schema (`tests/record_bin.rs`).

use elzevir_app::catalog::{
    AuthorityLink, ItemStatus, NewIdentifier, NewNote, NewWorkRelation, NoteVisibility,
};
use elzevir_app::entity_image::{
    AgentImage, ContributionImage, CourseRuleImage, CoverAsked, CoverImage, CoverLinkImage,
    ExternalIdentity, HubImage, ImportActivity, InstanceImage, IssueRef, ItemImage, LabelPlace,
    ListPlace, MatchKeyImage, Named, Numbering, OriginalImage, Passing, PictureSize, SavedPlace,
    SourceImage, SourceRowImage, SubjectImage, SuggestionRef, TakenImage, WorkImage,
};
use elzevir_app::gifts::GiftTitleId;
use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, BranchId, CollectionId, HubId, IdentifierKind,
    InstanceId, ItemId, MatchRule, Money, NoteKind, PolicyId, SourceFormat, SubjectId, SubjectKind,
    SublocationId, WorkId,
};
use elzevir_domain::statement::EntityKind;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::entity;
use crate::StoreError;
use crate::cached::CachedStatements;
use crate::catalog::{ReadFailure, name_parts_of_column, subdivisions_of_column, work_relations};
use crate::course_rules::day;
use crate::courses::lists::{Of, pointing};
use crate::statements::read_description;

/// The rows of `sql` for `id`, each read by `read`.
fn rows<T>(
    connection: &Connection,
    sql: &str,
    id: i64,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    connection
        .prepare_cached(sql)?
        .query_map(params![id], read)?
        .collect()
}

/// The value `code` names, or the failure of a newer schema.
fn known<T>(
    what: &'static str,
    code: u8,
    from_code: impl Fn(u8) -> Option<T>,
) -> Result<T, ReadFailure> {
    from_code(code).ok_or(ReadFailure::UnknownCode { what, code })
}

/// The places of family `head` in the saved lists.
fn saved_lists(connection: &Connection, head: &str) -> rusqlite::Result<Vec<SavedPlace>> {
    connection
        .prepare_cached(
            "SELECT l.name, f.added FROM saved_list_families f
             JOIN saved_lists l ON l.id = f.list_id
             WHERE f.head = ?1 ORDER BY f.list_id",
        )?
        .query_map(params![head], |row| {
            Ok(SavedPlace {
                list: row.get(0)?,
                added: row.get(1)?,
            })
        })?
        .collect()
}

/// The image of a Hub.
pub(super) fn hub(connection: &Connection, id: HubId) -> Result<HubImage, StoreError> {
    let (row_version, title, nonsort) = connection.query_row_cached(
        "SELECT row_version, title, nonsort FROM hubs WHERE id = ?1",
        params![id.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(HubImage {
        id,
        row_version,
        title,
        nonsort,
        description: read_description(connection, entity(EntityKind::Hub, id.0))?,
        saved_lists: saved_lists(connection, &format!("h{}", id.0))?,
    })
}

/// The image of a Work.
pub(super) fn work(connection: &Connection, id: WorkId) -> Result<WorkImage, ReadFailure> {
    let mut image = connection.query_row_cached(
        "SELECT w.row_version, w.title, w.hub_id, w.classification, t.code, w.summary, w.audience,
                w.nonsort
         FROM works w LEFT JOIN terms t ON t.id = w.classification_scheme
         WHERE w.id = ?1",
        params![id.0],
        |row| {
            Ok(WorkImage {
                id,
                row_version: row.get(0)?,
                title: row.get(1)?,
                nonsort: row.get(7)?,
                hub: row.get::<_, Option<i64>>(2)?.map(HubId),
                classification: row.get(3)?,
                classification_scheme: row.get(4)?,
                summary: row.get(5)?,
                audience: row.get(6)?,
                languages: Vec::new(),
                contributions: Vec::new(),
                subjects: Vec::new(),
                relations: Vec::new(),
                description: elzevir_domain::statement::Description::default(),
                saved_lists: Vec::new(),
                reading_entries: Vec::new(),
            })
        },
    )?;
    image.languages = rows(
        connection,
        "SELECT t.code FROM work_languages l JOIN terms t ON t.id = l.language
         WHERE l.work_id = ?1 ORDER BY l.position",
        id.0,
        |row| row.get(0),
    )?;
    image.contributions = contributions(connection, id)?;
    image.subjects = subjects(connection, id)?;
    image.relations = work_relations(connection, id.0)?
        .into_iter()
        .map(|(kind, work)| NewWorkRelation { kind, work })
        .collect();
    image.description = read_description(connection, entity(EntityKind::Work, id.0))?;
    image.saved_lists = saved_lists(connection, &format!("w{}", id.0))?;
    image.reading_entries = pointing(connection, &Of::Work(id.0))?;
    Ok(image)
}

/// The links of the heading at `position` of a Work, from the table `sql` reads.
fn links(
    connection: &Connection,
    sql: &str,
    work: WorkId,
    position: i64,
) -> Result<Vec<AuthorityLink>, ReadFailure> {
    let found = connection
        .prepare_cached(sql)?
        .query_map(params![work.0, position], |row| {
            Ok((row.get::<_, u8>(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    found
        .into_iter()
        .map(|(kind, value)| {
            Ok(AuthorityLink {
                kind: known("authority link kind", kind, AuthorityLinkKind::from_code)?,
                value,
            })
        })
        .collect()
}

fn contributions(
    connection: &Connection,
    work: WorkId,
) -> Result<Vec<ContributionImage>, ReadFailure> {
    let found = rows(
        connection,
        "SELECT c.position, a.id, a.kind, a.heading, a.name_parts, a.identity, t.code,
                c.role_term, c.is_primary
         FROM contributions c JOIN agents a ON a.id = c.agent_id
         LEFT JOIN terms t ON t.id = c.role
         WHERE c.work_id = ?1 ORDER BY c.position",
        work.0,
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u8>(2)?,
                row.get::<_, String>(4)?,
                ContributionImage {
                    agent: AgentImage {
                        id: AgentId(row.get(1)?),
                        kind: AgentKind::Person,
                        heading: row.get(3)?,
                        name_parts: Vec::new(),
                        identity: row.get(5)?,
                    },
                    role: row.get(6)?,
                    role_term: row.get(7)?,
                    primary: row.get(8)?,
                    identifiers: Vec::new(),
                },
            ))
        },
    )?;
    found
        .into_iter()
        .map(|(position, kind, parts, mut contribution)| {
            contribution.agent.kind = known("agent kind", kind, AgentKind::from_code)?;
            contribution.agent.name_parts = name_parts_of_column(&parts)?;
            contribution.identifiers = links(
                connection,
                "SELECT kind, value FROM contribution_identifiers
                 WHERE work_id = ?1 AND contribution = ?2 ORDER BY position",
                work,
                position,
            )?;
            Ok(contribution)
        })
        .collect()
}

fn subjects(connection: &Connection, work: WorkId) -> Result<Vec<SubjectImage>, ReadFailure> {
    let found = rows(
        connection,
        "SELECT w.position, s.id, s.kind, s.heading, t.code, s.subdivisions, s.name_parts,
                s.identity, s.uncontrolled
         FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
         LEFT JOIN terms t ON t.id = s.thesaurus
         WHERE w.work_id = ?1 ORDER BY w.position",
        work.0,
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u8>(2)?,
                [row.get::<_, String>(5)?, row.get(6)?],
                SubjectImage {
                    id: SubjectId(row.get(1)?),
                    kind: SubjectKind::Topic,
                    heading: row.get(3)?,
                    thesaurus: row.get(4)?,
                    subdivisions: Vec::new(),
                    name_parts: Vec::new(),
                    identity: row.get(7)?,
                    uncontrolled: row.get(8)?,
                    identifiers: Vec::new(),
                },
            ))
        },
    )?;
    found
        .into_iter()
        .map(|(position, kind, [subdivisions, parts], mut subject)| {
            subject.kind = known("subject kind", kind, SubjectKind::from_code)?;
            subject.subdivisions = subdivisions_of_column(&subdivisions)?;
            subject.name_parts = name_parts_of_column(&parts)?;
            subject.identifiers = links(
                connection,
                "SELECT kind, value FROM subject_identifiers
                 WHERE work_id = ?1 AND subject = ?2 ORDER BY position",
                work,
                position,
            )?;
            Ok(subject)
        })
        .collect()
}

/// What an Instance says of itself: its columns, identifiers, notes, classes and
/// statements. Where it came from, its covers and its places in lists are left empty.
pub(super) fn described_instance(
    connection: &Connection,
    id: InstanceId,
) -> Result<InstanceImage, ReadFailure> {
    let mut image = connection.query_row_cached(
        "SELECT row_version, work_id, title, edition, place, publisher, date, extent, series,
                opac_hidden, nonsort
         FROM instances WHERE id = ?1",
        params![id.0],
        |row| {
            Ok(InstanceImage {
                id,
                row_version: row.get(0)?,
                work: WorkId(row.get(1)?),
                title: row.get(2)?,
                nonsort: row.get(10)?,
                edition: row.get(3)?,
                place: row.get(4)?,
                publisher: row.get(5)?,
                date: row.get(6)?,
                extent: row.get(7)?,
                series: row.get(8)?,
                opac_hidden: row.get(9)?,
                identifiers: Vec::new(),
                notes: Vec::new(),
                description: elzevir_domain::statement::Description::default(),
                linking_entries_read: true,
                match_keys: Vec::new(),
                origins: Vec::new(),
                identities: Vec::new(),
                source_rows: Vec::new(),
                source_record: None,
                original_record: None,
                covers: Vec::new(),
                cover_link: None,
                cover_lookup: None,
                cover_search: None,
                lists: Vec::new(),
                suggestions: Vec::new(),
                reading_entries: Vec::new(),
                online_titles: Vec::new(),
                contributions: Vec::new(),
                places: Vec::new(),
            })
        },
    )?;
    image.contributions = crate::edition_contributions::images(connection, id)?;
    image.places = crate::edition_places::images(connection, id)?;
    image.identifiers = identifiers(connection, id)?;
    image.notes = notes(connection, id)?;
    image.description = read_description(connection, entity(EntityKind::Instance, id.0))?;
    Ok(image)
}

/// The image of an Instance.
pub(super) fn instance(
    connection: &Connection,
    id: InstanceId,
) -> Result<InstanceImage, ReadFailure> {
    let mut image = described_instance(connection, id)?;
    origins(connection, &mut image)?;
    covers(connection, &mut image)?;
    image.lists = rows(
        connection,
        "SELECT list_id, added_at FROM record_list_entries WHERE instance_id = ?1
         ORDER BY list_id",
        id.0,
        |row| {
            Ok(ListPlace {
                list: row.get(0)?,
                added_at: row.get(1)?,
            })
        },
    )?;
    image.suggestions = rows(
        connection,
        "SELECT id, title FROM suggestions WHERE instance_id = ?1 ORDER BY id",
        id.0,
        |row| {
            Ok(SuggestionRef {
                suggestion: row.get(0)?,
                title: row.get(1)?,
            })
        },
    )?;
    image.reading_entries = pointing(connection, &Of::Instance(id.0))?;
    image.online_titles = rows(
        connection,
        "SELECT id FROM online_titles WHERE instance_id = ?1 ORDER BY id",
        id.0,
        |row| row.get(0),
    )?;
    Ok(image)
}

fn identifiers(connection: &Connection, id: InstanceId) -> Result<Vec<NewIdentifier>, ReadFailure> {
    rows(
        connection,
        "SELECT kind, value, qualifier FROM instance_identifiers
         WHERE instance_id = ?1 ORDER BY position",
        id.0,
        |row| Ok((row.get::<_, u8>(0)?, row.get(1)?, row.get(2)?)),
    )?
    .into_iter()
    .map(|(kind, value, qualifier)| {
        Ok(NewIdentifier {
            kind: known("identifier kind", kind, IdentifierKind::from_code)?,
            value,
            qualifier,
        })
    })
    .collect()
}

fn notes(connection: &Connection, id: InstanceId) -> Result<Vec<NewNote>, ReadFailure> {
    rows(
        connection,
        "SELECT n.kind, n.text, v.public
         FROM instance_notes n LEFT JOIN note_visibility v
              ON v.instance_id = n.instance_id AND v.position = n.position
         WHERE n.instance_id = ?1 ORDER BY n.position",
        id.0,
        |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get(1)?,
                row.get::<_, Option<bool>>(2)?,
            ))
        },
    )?
    .into_iter()
    .map(|(kind, text, public)| {
        Ok(NewNote {
            visibility: public.map(|public| {
                if public {
                    NoteVisibility::Public
                } else {
                    NoteVisibility::Staff
                }
            }),
            kind: known("note kind", kind, NoteKind::from_code)?,
            text,
        })
    })
    .collect()
}

/// Where the Instance came from: its match keys, origins, external numbers, source rows
/// and the records it was read from.
fn origins(connection: &Connection, image: &mut InstanceImage) -> Result<(), ReadFailure> {
    let id = image.id.0;
    image.match_keys = rows(
        connection,
        "SELECT rule, key FROM match_keys WHERE instance_id = ?1 ORDER BY rule, key",
        id,
        |row| Ok((row.get::<_, u8>(0)?, row.get(1)?)),
    )?
    .into_iter()
    .map(|(rule, key)| {
        Ok(MatchKeyImage {
            rule: known("match rule", rule, MatchRule::from_code)?,
            key,
        })
    })
    .collect::<Result<_, ReadFailure>>()?;
    image.origins = rows(
        connection,
        "SELECT origin FROM instance_origins WHERE instance_id = ?1 ORDER BY origin",
        id,
        |row| row.get(0),
    )?;
    image.identities = rows(
        connection,
        "SELECT origin, system, external_id FROM import_identities WHERE instance_id = ?1
         ORDER BY origin, system, external_id",
        id,
        external,
    )?;
    image.source_rows = rows(
        connection,
        "SELECT r.origin, r.system, r.external_id, r.row_sha256, r.preserved, a.batch,
                a.selection, a.kind, a.origin, a.member_sha256, a.recipe_sha256, a.engine,
                a.staff_id, a.started_at, a.ended_at
         FROM import_source_rows r JOIN import_activities a ON a.id = r.activity_id
         WHERE r.instance_id = ?1 ORDER BY r.origin, r.system, r.external_id",
        id,
        |row| {
            Ok(SourceRowImage {
                identity: external(row)?,
                row_sha256: row.get(3)?,
                preserved: row.get(4)?,
                activity: ImportActivity {
                    batch: row.get(5)?,
                    selection: row.get(6)?,
                    kind: row.get(7)?,
                    origin: row.get(8)?,
                    member_sha256: row.get(9)?,
                    recipe_sha256: row.get(10)?,
                    engine: row.get(11)?,
                    staff: row.get(12)?,
                    started_at: row.get(13)?,
                    ended_at: row.get(14)?,
                },
            })
        },
    )?;
    image.source_record = connection
        .query_row_cached(
            "SELECT format FROM source_records WHERE instance_id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?
        .map(|format| known("source format", format, SourceFormat::from_code))
        .transpose()?;
    image.original_record = connection
        .query_row_cached(
            "SELECT serialization, declared, decoded, family, origin FROM original_records
             WHERE instance_id = ?1",
            params![id],
            |row| {
                Ok(OriginalImage {
                    serialization: row.get(0)?,
                    declared: row.get(1)?,
                    decoded: row.get(2)?,
                    family: row.get(3)?,
                    origin: row.get(4)?,
                })
            },
        )
        .optional()?;
    Ok(())
}

/// The origin, system and number of the first three columns of `row`.
fn external(row: &Row<'_>) -> rusqlite::Result<ExternalIdentity> {
    Ok(ExternalIdentity {
        origin: row.get(0)?,
        system: row.get(1)?,
        external_id: row.get(2)?,
    })
}

/// The covers of the Instance, the address of one kept outside, and what was asked.
fn covers(connection: &Connection, image: &mut InstanceImage) -> rusqlite::Result<()> {
    let id = image.id.0;
    image.covers = rows(
        connection,
        "SELECT position, source, open_library_number, archive_identifier, media_type,
                image_width, image_height, thumbnail_width, thumbnail_height, added_by,
                added_at, sketch
         FROM covers WHERE instance_id = ?1 ORDER BY position",
        id,
        |row| {
            Ok(CoverImage {
                position: row.get(0)?,
                source: row.get(1)?,
                open_library_number: row.get(2)?,
                archive_identifier: row.get(3)?,
                media_type: row.get(4)?,
                picture: PictureSize {
                    width: row.get(5)?,
                    height: row.get(6)?,
                },
                thumbnail: PictureSize {
                    width: row.get(7)?,
                    height: row.get(8)?,
                },
                added_by: row.get(9)?,
                added_at: row.get(10)?,
                sketch: row.get(11)?,
            })
        },
    )?;
    image.cover_link = connection
        .query_row_cached(
            "SELECT source, address, found_at, sketch FROM cover_links WHERE instance_id = ?1",
            params![id],
            |row| {
                Ok(CoverLinkImage {
                    source: row.get(0)?,
                    address: row.get(1)?,
                    found_at: row.get(2)?,
                    sketch: row.get(3)?,
                })
            },
        )
        .optional()?;
    let asked = |sql: &str| {
        connection
            .query_row_cached(sql, params![id], |row| {
                Ok(CoverAsked {
                    by: row.get(0)?,
                    at: row.get(1)?,
                    blocked: row.get(2)?,
                })
            })
            .optional()
    };
    image.cover_lookup =
        asked("SELECT isbn, looked_at, blocked FROM cover_lookups WHERE instance_id = ?1")?;
    image.cover_search = asked(
        "SELECT fingerprint, searched_at, blocked FROM cover_searches WHERE instance_id = ?1",
    )?;
    Ok(())
}

/// The image of an Item.
pub(super) fn item(connection: &Connection, id: ItemId) -> Result<ItemImage, StoreError> {
    let mut image = connection.query_row_cached(
        "SELECT i.row_version, i.instance_id, i.barcode, i.inventory_number,
                i.home_branch, h.name, i.holding_branch, a.name, i.policy_id, p.name,
                i.call_number, i.copy_number, i.sublocation_id, s.name, i.collection_id, c.name,
                i.not_for_loan, i.damaged, i.lost, i.withdrawn, i.restricted,
                i.lost_on, i.damaged_on, i.withdrawn_on, i.price_cents,
                i.replacement_price_cents, i.acquired_on, i.last_seen,
                i.came_from, i.replacement_price_on
         FROM items i
         JOIN branches h ON h.id = i.home_branch
         JOIN branches a ON a.id = i.holding_branch
         JOIN circulation_policies p ON p.id = i.policy_id
         LEFT JOIN sublocations s ON s.id = i.sublocation_id
         LEFT JOIN collections c ON c.id = i.collection_id
         WHERE i.id = ?1",
        params![id.0],
        |row| {
            Ok(ItemImage {
                id,
                row_version: row.get(0)?,
                instance: InstanceId(row.get(1)?),
                barcode: row.get(2)?,
                inventory_number: row.get(3)?,
                home_branch: Named {
                    id: BranchId(row.get(4)?),
                    name: row.get(5)?,
                },
                holding_branch: Named {
                    id: BranchId(row.get(6)?),
                    name: row.get(7)?,
                },
                policy: Named {
                    id: PolicyId(row.get(8)?),
                    name: row.get(9)?,
                },
                call_number: row.get(10)?,
                copy_number: row.get(11)?,
                sublocation: named(row, 12, SublocationId)?,
                passing: None,
                collection: named(row, 14, CollectionId)?,
                status: ItemStatus {
                    not_for_loan: row.get(16)?,
                    damaged: row.get(17)?,
                    lost: row.get(18)?,
                    withdrawn: row.get(19)?,
                    restricted: row.get(20)?,
                },
                lost_on: row.get(21)?,
                damaged_on: row.get(22)?,
                withdrawn_on: row.get(23)?,
                price: row.get::<_, Option<i64>>(24)?.map(Money),
                replacement_price: row.get::<_, Option<i64>>(25)?.map(Money),
                acquired_on: row.get(26)?,
                last_seen: row.get(27)?,
                came_from: row.get(28)?,
                replacement_price_on: row.get(29)?,
                numbering: None,
                description: elzevir_domain::statement::Description::default(),
                identities: Vec::new(),
                issue: None,
                order_line: None,
                label_batches: Vec::new(),
                course_rules: Vec::new(),
                taken: Vec::new(),
                source: None,
            })
        },
    )?;
    image.description = read_description(connection, entity(EntityKind::Item, id.0))?;
    item_links(connection, &mut image)?;
    Ok(image)
}

/// The registry row at `column` with its name in the next one, when the Item has one.
fn named<Id>(
    row: &Row<'_>,
    column: usize,
    id: impl Fn(i64) -> Id,
) -> rusqlite::Result<Option<Named<Id>>> {
    let (found, name): (Option<i64>, Option<String>) = (row.get(column)?, row.get(column + 1)?);
    Ok(found.zip(name).map(|(found, name)| Named {
        id: id(found),
        name,
    }))
}

/// Where the staff took the Item for some days.
fn taken(connection: &Connection, id: i64) -> rusqlite::Result<Vec<TakenImage>> {
    rows(
        connection,
        "SELECT p.sublocation_id, s.name, p.reason, p.first_day, p.last_day, p.put_back_on
         FROM item_temporary_places p JOIN sublocations s ON s.id = p.sublocation_id
         WHERE p.item_id = ?1 ORDER BY p.first_day, p.id",
        id,
        |row| {
            Ok(TakenImage {
                sublocation: Named {
                    id: SublocationId(row.get(0)?),
                    name: row.get(1)?,
                },
                reason: row.get(2)?,
                first: day(&row.get::<_, String>(3)?, 3)?,
                last: (row.get::<_, Option<String>>(4)?)
                    .map(|text| day(&text, 4))
                    .transpose()?,
                put_back: (row.get::<_, Option<String>>(5)?)
                    .map(|text| day(&text, 5))
                    .transpose()?,
            })
        },
    )
}

/// What the courses the Item is set aside for change about it.
fn course_rules(connection: &Connection, id: i64) -> rusqlite::Result<Vec<CourseRuleImage>> {
    rows(
        connection,
        "SELECT r.offering_id, r.policy_id, p.name, r.sublocation_id, s.name, r.collection_id,
                c.name, r.put_back_on
         FROM course_item_rules r
         LEFT JOIN circulation_policies p ON p.id = r.policy_id
         LEFT JOIN sublocations s ON s.id = r.sublocation_id
         LEFT JOIN collections c ON c.id = r.collection_id
         WHERE r.item_id = ?1 ORDER BY r.offering_id",
        id,
        |row| {
            Ok(CourseRuleImage {
                offering: row.get(0)?,
                policy: named(row, 1, PolicyId)?,
                sublocation: named(row, 3, SublocationId)?,
                collection: named(row, 5, CollectionId)?,
                put_back: row
                    .get::<_, Option<String>>(7)?
                    .and_then(|day| day.parse().ok()),
            })
        },
    )
}

/// What the Item is linked to in the other modules.
fn item_links(connection: &Connection, image: &mut ItemImage) -> rusqlite::Result<()> {
    let id = image.id.0;
    image.numbering = connection
        .query_row_cached(
            "SELECT enumeration, chronology, statement FROM item_issues WHERE item_id = ?1",
            params![id],
            |row| {
                Ok(Numbering {
                    enumeration: row.get(0)?,
                    chronology: row.get(1)?,
                    statement: row.get(2)?,
                })
            },
        )
        .optional()?;
    image.identities = rows(
        connection,
        "SELECT origin, system, external_id FROM item_origins WHERE item_id = ?1
         ORDER BY origin, system, external_id",
        id,
        external,
    )?;
    image.issue = connection
        .query_row_cached(
            "SELECT i.id, i.subscription_id, i.number FROM serial_items s
             JOIN serial_issues i ON i.id = s.issue_id WHERE s.item_id = ?1",
            params![id],
            |row| {
                Ok(IssueRef {
                    issue: row.get(0)?,
                    subscription: row.get(1)?,
                    number: row.get(2)?,
                })
            },
        )
        .optional()?;
    image.order_line = connection
        .query_row_cached(
            "SELECT line_id FROM order_line_items WHERE item_id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    image.source = connection
        .query_row_cached(
            "SELECT source, title_id FROM item_sources WHERE item_id = ?1",
            params![id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?.map(GiftTitleId),
                ))
            },
        )
        .optional()?
        .and_then(|(source, title)| {
            ItemSource::from_name(&source).map(|source| SourceImage { source, title })
        });
    image.passing = connection
        .query_row_cached(
            "SELECT p.own_sublocation, s.name FROM items_in_passing p
             JOIN items i ON i.id = p.item_id AND i.sublocation_id = p.at_sublocation
             LEFT JOIN sublocations s ON s.id = p.own_sublocation
             WHERE p.item_id = ?1",
            params![id],
            |row| {
                Ok(Passing {
                    own: named(row, 0, SublocationId)?,
                })
            },
        )
        .optional()?;
    image.course_rules = course_rules(connection, id)?;
    image.taken = taken(connection, id)?;
    image.label_batches = rows(
        connection,
        "SELECT batch_id, position FROM label_batch_entries WHERE item_id = ?1 ORDER BY id",
        id,
        |row| {
            Ok(LabelPlace {
                batch: row.get(0)?,
                position: row.get(1)?,
            })
        },
    )?;
    Ok(())
}
