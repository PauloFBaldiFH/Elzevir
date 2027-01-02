// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check port: an Item by its barcode, the patron of a hold and branch names
//! (docs/specs/circulation/sip2.md, items 25 and 27).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::self_check::{HoldPatron, OpenCharge, SelfCheck, SelfCheckItem};
use elzevir_app::staff::StaffId;
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::OptionalExtension;
use rusqlite::types::Type;

use crate::ElzevirStore;
use crate::course_rules::current_place;

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

fn conversion(
    index: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
}

const ITEM: &str = "SELECT i.id, coalesce(i.barcode, ''), n.title, home.name, holding.name,
        i.call_number, (SELECT o.due FROM items_out o WHERE o.item_id = i.id), i.lost, i.damaged,
        CASE WHEN i.not_for_loan = 0 AND EXISTS (SELECT 1 FROM kit_items k WHERE k.item_id = i.id)
            THEN 1 ELSE i.not_for_loan END,
        EXISTS (SELECT 1 FROM transfers t WHERE t.item_id = i.id AND t.arrived_at IS NULL),
        (SELECT count(*) FROM holds h WHERE h.instance_id = i.instance_id
            AND (h.found IS NOT NULL OR h.starts_on IS NULL OR h.starts_on <= ?2)),
        EXISTS (SELECT 1 FROM holds h WHERE h.item_id = i.id AND h.found IS NOT NULL),
        (SELECT h.expires_on FROM holds h WHERE h.item_id = i.id AND h.found = 'W'),
        i.instance_id, place.name, collection.name
     FROM items i
     JOIN instances n ON n.id = i.instance_id
     JOIN branches home ON home.id = i.home_branch
     JOIN branches holding ON holding.id = i.holding_branch
     LEFT JOIN items_in_passing passing ON passing.item_id = i.id
        AND passing.at_sublocation = i.sublocation_id
     LEFT JOIN sublocations place ON place.id = CASE WHEN passing.item_id IS NULL
        THEN i.sublocation_id ELSE passing.own_sublocation END
     LEFT JOIN collections collection ON collection.id = i.collection_id
     WHERE i.barcode = ?1";

/// The reason is the patron's to read only on a charge the staff made (account.md, item 39).
const OPEN_CHARGES: &str = "SELECT a.debit_type,
        CASE WHEN a.debit_type IN ('MANUAL', 'PAYOUT', 'PROCESSING') THEN a.note END,
        coalesce(n.title, gone.title), a.outstanding
     FROM account_lines a
     LEFT JOIN items i ON i.id = a.item_id
     LEFT JOIN instances n ON n.id = i.instance_id
     LEFT JOIN deleted_items gone ON gone.id = a.item_id
     WHERE a.patron_id = ?1 AND a.debit_type IS NOT NULL AND a.outstanding > 0
     ORDER BY a.created_at, a.id";

/// The loan of the Item to the patron, as a terminal made it: with no renewal since, and in
/// the audit log with the account of the terminal.
const JUST_LENT: &str = "SELECT l.issued_at, l.due FROM loans l
     WHERE l.item_id = ?1 AND l.patron_id = ?2 AND l.branch_id = ?3 AND l.renewed_at IS NULL
       AND EXISTS (SELECT 1 FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                   WHERE e.entity_kind = ?4 AND e.entity_id = l.item_id
                     AND a.kind = 'circ.checkout' AND a.actor = ?5
                     AND json_extract(a.command, '$.Circulation.CheckoutAtTerminal.at')
                         = l.issued_at)";

/// The moment a column keeps.
fn moment(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Zoned> {
    let text: String = row.get(index)?;
    elzevir_domain::moment::stored(&text).map_err(|error| conversion(index, error))
}

fn item_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<SelfCheckItem> {
    let due = row
        .get::<_, Option<String>>(6)?
        .map(|text| elzevir_domain::moment::stored(&text).map_err(|error| conversion(6, error)))
        .transpose()?;
    let waiting_until = row
        .get::<_, Option<String>>(13)?
        .map(|text| text.parse::<Date>().map_err(|error| conversion(13, error)))
        .transpose()?;
    Ok(SelfCheckItem {
        id: ItemId(row.get(0)?),
        instance: InstanceId(row.get(14)?),
        barcode: row.get(1)?,
        title: row.get(2)?,
        home_branch: row.get(3)?,
        location: row.get(15)?,
        collection: row.get(16)?,
        holding_branch: row.get(4)?,
        call_number: row.get(5)?,
        due,
        lost: row.get::<_, i64>(7)? != 0,
        damaged: row.get::<_, i64>(8)? != 0,
        not_for_loan: row.get(9)?,
        in_transit: row.get(10)?,
        holds: usize::try_from(row.get::<_, i64>(11)?).unwrap_or(0),
        set_aside: row.get(12)?,
        waiting_until,
    })
}

fn open_charges(
    connection: &rusqlite::Connection,
    patron: PatronId,
) -> rusqlite::Result<Vec<OpenCharge>> {
    let mut statement = connection.prepare_cached(OPEN_CHARGES)?;
    let mut rows = statement.query([patron.0])?;
    let mut charges = Vec::new();
    while let Some(row) = rows.next()? {
        // As in the account, a type this version does not know is left out.
        if let Some(kind) = DebitType::from_code(&row.get::<_, String>(0)?) {
            charges.push(OpenCharge {
                kind,
                reason: row.get(1)?,
                title: row.get(2)?,
                outstanding: Money(row.get(3)?),
            });
        }
    }
    Ok(charges)
}

impl SelfCheck for ElzevirStore {
    fn item(
        &self,
        barcode: &str,
        today: Date,
    ) -> Result<Option<SelfCheckItem>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let barcode = crate::policy::scanned_barcode(c, barcode)?;
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                let until = policy.holds_counted_until(today).to_string();
                let found = c
                    .query_row(ITEM, rusqlite::params![barcode, until], item_of)
                    .optional()?;
                let Some(mut item) = found else {
                    return Ok(None);
                };
                // The place a course gives it today, which is where it goes back to.
                if let (Some(place), _) = current_place(c, item.id, (None, None), today)? {
                    item.location = c
                        .prepare_cached("SELECT name FROM sublocations WHERE id = ?1")?
                        .query_row([place.0], |row| row.get(0))
                        .optional()?;
                }
                Ok(Some(item))
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn just_lent(
        &self,
        (item, patron): (ItemId, PatronId),
        (lender, desk): (StaffId, BranchId),
        (since, now): (&Zoned, &Zoned),
    ) -> Result<Option<Zoned>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let lent = c
                    .prepare_cached(JUST_LENT)?
                    .query_row(
                        rusqlite::params![
                            item.0,
                            patron.0,
                            desk.0,
                            AuditEntity::Item.number(),
                            lender.0
                        ],
                        |row| Ok((moment(row, 0)?, moment(row, 1)?)),
                    )
                    .optional()?;
                Ok(lent.and_then(|(at, due)| (*since <= at && at <= *now).then_some(due)))
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn hold_patron(&self, hold: HoldId) -> Result<Option<HoldPatron>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT p.cardnumber, p.first_name, p.surname, p.email, p.phone, p.id
                     FROM holds h JOIN patrons p ON p.id = h.patron_id WHERE h.id = ?1",
                    [hold.0],
                    |row| {
                        Ok(HoldPatron {
                            cardnumber: row.get(0)?,
                            first_name: row.get(1)?,
                            surname: row.get(2)?,
                            email: row.get(3)?,
                            phone: row.get(4)?,
                            id: PatronId(row.get(5)?),
                        })
                    },
                )
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn open_charges(&self, patron: PatronId) -> Result<Vec<OpenCharge>, CirculationDeskError> {
        self.readers()
            .read(|c| open_charges(c, patron))
            .map_err(|error| unavailable(&error))
    }

    fn branch_named(&self, name: &str) -> Result<Option<BranchId>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.query_row("SELECT id FROM branches WHERE name = ?1", [name], |row| {
                    row.get(0).map(BranchId)
                })
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn branch_name(&self, branch: BranchId) -> Result<Option<String>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT name FROM branches WHERE id = ?1",
                    [branch.0],
                    |row| row.get(0),
                )
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }
}
