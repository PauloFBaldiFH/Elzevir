// SPDX-License-Identifier: GPL-3.0-or-later
//! The trail of an entity, read from `audit_log` through `audit_entities`
//! (docs/specs/catalog/history.md, section 5).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::staff::StaffId;
use elzevir_app::trail::{
    RECENT_COMMANDS_READ, RecentRecord, TrailEntry, TrailItem, TrailPage, TrailReader,
};
use rusqlite::{OptionalExtension, Row, params};

use crate::ElzevirStore;

/// Reads the number, the kind, the moment, who did it, the command and whether it was done on
/// the patron's own device, in that order. What a
/// patron did at a self-service station says the name of the station
/// (docs/specs/circulation/self-service.md, item 15).
fn entry_of(row: &Row<'_>) -> rusqlite::Result<TrailEntry> {
    Ok(TrailEntry {
        seq: row.get(0)?,
        kind: row.get(1)?,
        at: row.get(2)?,
        actor: row.get(3)?,
        command: row.get(4)?,
        own_device: row.get(5)?,
    })
}

/// A count or position as SQLite takes it; past `i64` is past any table.
fn sql_number(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

impl TrailReader for ElzevirStore {
    fn trail(
        &self,
        entity: AuditEntity,
        id: i64,
        offset: usize,
        limit: usize,
    ) -> Result<TrailPage, CatalogReadError> {
        self.readers()
            .read(|c| {
                let total: i64 = c
                    .prepare_cached(
                        "SELECT count(*) FROM audit_entities
                         WHERE entity_kind = ?1 AND entity_id = ?2",
                    )?
                    .query_row(params![entity.number(), id], |row| row.get(0))?;
                let entries = c
                    .prepare_cached(
                        // A checkout made offline ends the loan of whoever had the Item: in
                        // that patron's History it is the return, and nothing else
                        // (docs/specs/circulation/offline.md, item 22).
                        "SELECT l.seq,
                                CASE WHEN l.kind = 'offline.apply' AND ?1 = ?5
                                      AND json_extract(l.command, '$.Offline.Apply.act') = 'Checkout'
                                      AND NOT EXISTS (
                                          SELECT 1 FROM offline_lines o
                                          WHERE o.id = json_extract(l.command, '$.Offline.Apply.line')
                                            AND o.patron_id = ?2)
                                     THEN 'offline.returned_at_checkout' ELSE l.kind END,
                                l.at, coalesce(s.login,
                                    (SELECT t.name FROM self_service_acts x
                                     JOIN self_service_stations t ON t.id = x.station_id
                                     WHERE x.audit_seq = l.seq)), l.command,
                                EXISTS (SELECT 1 FROM self_service_acts x
                                        WHERE x.audit_seq = l.seq AND x.station_id IS NULL)
                         FROM audit_entities e
                         JOIN audit_log l ON l.seq = e.audit_seq
                         LEFT JOIN staff_accounts s ON s.id = l.actor
                         WHERE e.entity_kind = ?1 AND e.entity_id = ?2
                         ORDER BY e.audit_seq DESC
                         LIMIT ?3 OFFSET ?4",
                    )?
                    .query_map(
                        params![
                            entity.number(),
                            id,
                            sql_number(limit),
                            sql_number(offset),
                            AuditEntity::Patron.number()
                        ],
                        entry_of,
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(TrailPage {
                    entries,
                    total: usize::try_from(total).unwrap_or(0),
                })
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn of_kinds(
        &self,
        kinds: &[&str],
        offset: usize,
        limit: usize,
    ) -> Result<TrailPage, CatalogReadError> {
        let kinds = serde_json::json!(kinds).to_string();
        self.readers()
            .read(|c| {
                let total: i64 = c
                    .prepare_cached(
                        "SELECT count(*) FROM audit_log
                         WHERE kind IN (SELECT value FROM json_each(?1))",
                    )?
                    .query_row([&kinds], |row| row.get(0))?;
                let entries = c
                    .prepare_cached(
                        "SELECT l.seq, l.kind, l.at, coalesce(s.login,
                                    (SELECT t.name FROM self_service_acts x
                                     JOIN self_service_stations t ON t.id = x.station_id
                                     WHERE x.audit_seq = l.seq)), l.command,
                                EXISTS (SELECT 1 FROM self_service_acts x
                                        WHERE x.audit_seq = l.seq AND x.station_id IS NULL)
                         FROM audit_log l LEFT JOIN staff_accounts s ON s.id = l.actor
                         WHERE l.kind IN (SELECT value FROM json_each(?1))
                         ORDER BY l.seq DESC LIMIT ?2 OFFSET ?3",
                    )?
                    .query_map(
                        params![kinds, sql_number(limit), sql_number(offset)],
                        entry_of,
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(TrailPage {
                    entries,
                    total: usize::try_from(total).unwrap_or(0),
                })
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn latest_before(
        &self,
        entity: AuditEntity,
        id: i64,
        seq: i64,
        kinds: &[&str],
    ) -> Result<Option<TrailEntry>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT l.seq, l.kind, l.at, coalesce(s.login,
                                    (SELECT t.name FROM self_service_acts x
                                     JOIN self_service_stations t ON t.id = x.station_id
                                     WHERE x.audit_seq = l.seq)), l.command,
                                EXISTS (SELECT 1 FROM self_service_acts x
                                        WHERE x.audit_seq = l.seq AND x.station_id IS NULL)
                     FROM audit_entities e
                     JOIN audit_log l ON l.seq = e.audit_seq
                     LEFT JOIN staff_accounts s ON s.id = l.actor
                     WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND e.audit_seq < ?3
                       AND l.kind = ?4
                     ORDER BY e.audit_seq DESC
                     LIMIT 1",
                )?;
                let mut latest: Option<TrailEntry> = None;
                for kind in kinds {
                    let found = statement
                        .query_map(params![entity.number(), id, seq, kind], entry_of)?
                        .next()
                        .transpose()?;
                    if let Some(found) = found
                        && latest.as_ref().is_none_or(|latest| found.seq > latest.seq)
                    {
                        latest = Some(found);
                    }
                }
                Ok(latest)
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn shares(
        &self,
        (entity, id): (AuditEntity, i64),
        (with, with_id): (AuditEntity, i64),
    ) -> Result<bool, CatalogReadError> {
        self.readers()
            .read(|c| {
                // Moving a hold in its queue, or asking for a loan back, touches the holds it
                // passes, which are of other patrons: there, only the hold moved goes with the patron. A hold brought
                // from Koha may have no line of its own yet, so its row answers too.
                c.prepare_cached(
                    "SELECT EXISTS (
                         SELECT 1 FROM audit_entities a
                         JOIN audit_entities b ON b.audit_seq = a.audit_seq
                         JOIN audit_log l ON l.seq = a.audit_seq
                         WHERE a.entity_kind = ?1 AND a.entity_id = ?2
                           AND b.entity_kind = ?3 AND b.entity_id = ?4
                           AND (l.kind <> 'circ.move_hold'
                                OR json_extract(l.command, '$.Circulation.MoveHold.hold') = ?2)
                           AND (l.kind <> 'recalls.ask'
                                OR json_extract(l.command, '$.Circulation.Recall.Ask.hold') = ?2))
                         OR (?1 = ?5 AND ?3 = ?6 AND EXISTS (
                             SELECT 1 FROM holds WHERE id = ?2 AND patron_id = ?4))",
                )?
                .query_row(
                    params![
                        entity.number(),
                        id,
                        with.number(),
                        with_id,
                        AuditEntity::Hold.number(),
                        AuditEntity::Patron.number()
                    ],
                    |row| row.get(0),
                )
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn item(&self, id: i64) -> Result<Option<TrailItem>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT i.barcode, n.title FROM items i
                     JOIN instances n ON n.id = i.instance_id
                     WHERE i.id = ?1",
                )?
                .query_row([id], |row| {
                    Ok(TrailItem {
                        barcode: row.get(0)?,
                        title: row.get(1)?,
                    })
                })
                .optional()
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn account_amount(
        &self,
        line: elzevir_app::accounts::AccountLineId,
    ) -> Result<Option<elzevir_domain::catalog::Money>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.prepare_cached("SELECT amount FROM account_lines WHERE id = ?1")?
                    .query_row([line.0], |row| row.get(0))
                    .optional()
            })
            .map(|amount| amount.map(elzevir_domain::catalog::Money))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn name(&self, entity: AuditEntity, id: i64) -> Result<Option<String>, CatalogReadError> {
        // One fixed statement per entity; every other entity has no name here.
        let sql = match entity {
            AuditEntity::Agent => "SELECT heading FROM agents WHERE id = ?1",
            AuditEntity::Subject => "SELECT heading FROM subjects WHERE id = ?1",
            AuditEntity::Vendor => "SELECT name FROM vendors WHERE id = ?1",
            AuditEntity::SourceServer => "SELECT name FROM source_servers WHERE id = ?1",
            AuditEntity::SignInProvider => "SELECT name FROM sign_in_providers WHERE id = ?1",
            // The heading says the number: the name may be a patron's (gifts.md, item 9).
            AuditEntity::Donor => "SELECT CAST(id AS TEXT) FROM donors WHERE id = ?1",
            AuditEntity::GiftEntry => "SELECT CAST(id AS TEXT) FROM gift_entries WHERE id = ?1",
            AuditEntity::Report => "SELECT name FROM report_definitions WHERE id = ?1",
            AuditEntity::ReportDestination => "SELECT name FROM report_destinations WHERE id = ?1",
            AuditEntity::CashRegister => "SELECT name FROM cash_registers WHERE id = ?1",
            AuditEntity::ArticleCopy => {
                "SELECT title FROM interlibrary_requests WHERE id = ?1 AND shelf = 1"
            }
            AuditEntity::Rotation => "SELECT name FROM rotations WHERE id = ?1",
            AuditEntity::EdiConnection => "SELECT description FROM edi_connections WHERE id = ?1",
            AuditEntity::HomeDelivery => {
                "SELECT trim(coalesce(preferred_name, first_name, '') || ' ' || surname)
                 FROM patrons WHERE id = ?1"
            }
            AuditEntity::EdiMessage => "SELECT number FROM edi_messages WHERE id = ?1",
            AuditEntity::SaleArticle => "SELECT name FROM sale_articles WHERE id = ?1",
            AuditEntity::Sale => "SELECT CAST(id AS TEXT) FROM sales WHERE id = ?1",
            AuditEntity::Course => "SELECT name FROM courses WHERE id = ?1",
            AuditEntity::PartnerLibrary => "SELECT name FROM partner_libraries WHERE id = ?1",
            AuditEntity::InterlibraryBatch => "SELECT name FROM interlibrary_batches WHERE id = ?1",
            AuditEntity::OnlineAgreement => "SELECT name FROM online_agreements WHERE id = ?1",
            AuditEntity::OnlinePlatform => "SELECT name FROM online_platforms WHERE id = ?1",
            AuditEntity::OnlinePackage => "SELECT name FROM online_packages WHERE id = ?1",
            AuditEntity::InterlibraryRequest => {
                "SELECT title FROM interlibrary_requests WHERE id = ?1"
            }
            AuditEntity::CourseOffering => {
                "SELECT c.name || CASE o.term WHEN '' THEN '' ELSE ' · ' || o.term END
                 FROM course_offerings o JOIN courses c ON c.id = o.course_id WHERE o.id = ?1"
            }
            AuditEntity::CashSession => {
                "SELECT r.name FROM cash_sessions s JOIN cash_registers r ON r.id = s.register_id
                 WHERE s.id = ?1"
            }
            AuditEntity::Subscription => {
                "SELECT n.title FROM subscriptions s JOIN instances n ON n.id = s.instance_id
                 WHERE s.id = ?1"
            }
            AuditEntity::Basket => "SELECT name FROM baskets WHERE id = ?1",
            // A line whose record was deleted keeps no title, but the line is still there.
            AuditEntity::OrderLine => {
                "SELECT coalesce(n.title, '') FROM order_lines o
                 LEFT JOIN instances n ON n.id = o.instance_id WHERE o.id = ?1"
            }
            AuditEntity::Invoice => "SELECT number FROM invoices WHERE id = ?1",
            AuditEntity::Fund => "SELECT code || ' · ' || name FROM funds WHERE id = ?1",
            AuditEntity::Budget => "SELECT description FROM budgets WHERE id = ?1",
            AuditEntity::StaffAccount => "SELECT login FROM staff_accounts WHERE id = ?1",
            AuditEntity::StaffProfile => "SELECT name FROM staff_profiles WHERE id = ?1",
            AuditEntity::Branch => "SELECT name FROM branches WHERE id = ?1",
            AuditEntity::CirculationPolicy => "SELECT name FROM circulation_policies WHERE id = ?1",
            AuditEntity::PatronCategory => "SELECT name FROM patron_categories WHERE id = ?1",
            // One entity each, always there: its heading needs no name.
            AuditEntity::CirculationRules | AuditEntity::Settings | AuditEntity::Task => {
                "SELECT '' WHERE ?1 > 0"
            }
            _ => return Ok(None),
        };
        self.readers()
            .read(|c| {
                c.prepare_cached(sql)?
                    .query_row([id], |row| row.get(0))
                    .optional()
            })
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    fn recent(
        &self,
        actor: StaffId,
        entities: &[AuditEntity],
        limit: usize,
    ) -> Result<Vec<RecentRecord>, CatalogReadError> {
        if entities.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        self.readers()
            .read(|c| recent(c, actor, entities, limit))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }
}

/// The account's latest commands, newest first through `audit_by_actor`, and the records
/// of the wanted kinds each touched, the first time each appears.
fn recent(
    connection: &rusqlite::Connection,
    actor: StaffId,
    entities: &[AuditEntity],
    limit: usize,
) -> rusqlite::Result<Vec<RecentRecord>> {
    let mut statement = connection.prepare_cached(
        "SELECT l.at, e.entity_kind, e.entity_id
         FROM (SELECT seq, at FROM audit_log WHERE actor = ?1 ORDER BY seq DESC LIMIT ?2) l
         JOIN audit_entities e ON e.audit_seq = l.seq
         ORDER BY l.seq DESC",
    )?;
    let mut rows = statement.query(params![actor.0, sql_number(RECENT_COMMANDS_READ)])?;
    let mut found: Vec<RecentRecord> = Vec::new();
    while found.len() < limit
        && let Some(row) = rows.next()?
    {
        let number: i64 = row.get(1)?;
        let id: i64 = row.get(2)?;
        let wanted = entities
            .iter()
            .find(|entity| entity.number() == number)
            .copied();
        if let Some(entity) = wanted
            && !found
                .iter()
                .any(|record| record.entity == entity && record.id == id)
        {
            found.push(RecentRecord {
                entity,
                id,
                at: row.get(0)?,
            });
        }
    }
    Ok(found)
}
