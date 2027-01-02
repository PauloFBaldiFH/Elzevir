// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's current loans and holds, read for the migration
//! (docs/specs/migration/koha-circulation.md). Patrons, records and Items are named by
//! Koha's numbers; the writer finds them through the edge tables.

use std::collections::BTreeMap;

use elzevir_domain::auto_renewal::AutoRenewal;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::differences::OnlyItems;
use super::dump::{Row, Table};
use super::{
    KohaBooking, KohaClaim, KohaItemVolume, KohaKitItem, KohaPlan, KohaRecall, KohaTransfer,
    KohaVolumesBrought, TransferLeftover, date, number, text,
};
use crate::holds::Suspension;

/// Most loans or holds in one write command.
pub const CIRCULATION_PER_COMMAND: usize = 500;

/// An Item as Koha numbers it, with its barcode for an Item imported without the number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaItem {
    /// `itemnumber`.
    pub itemnumber: u64,
    /// `items.barcode`.
    pub barcode: Option<String>,
}

/// A current loan (`issues`), item 2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLoan {
    /// `issue_id`.
    pub issue_id: u64,
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// The Item.
    pub item: KohaItem,
    /// `branchcode`, where it was lent.
    pub branch: String,
    /// `issuedate`, in the library's zone.
    pub issued_at: String,
    /// `date_due`, in the library's zone.
    pub due: String,
    /// `renewals_count`.
    pub renewals: u32,
    /// `lastreneweddate`, in the library's zone.
    pub renewed_at: Option<String>,
    /// `onsite_checkout`.
    pub on_site: bool,
    /// `auto_renew`, marked for automatic renewal (automatic-renewal.md, item 18).
    #[serde(default)]
    pub auto_renew: bool,
    /// `auto_renew_error`, when the Elzevir has that result (item 19).
    #[serde(default)]
    pub auto_renew_result: Option<String>,
}

/// Where a hold stands (`reserves.found`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaHoldState {
    /// In the queue, at this place.
    Queued(u32),
    /// Set aside and waiting at the pickup branch since this day, until the other.
    Waiting {
        /// `waitingdate`.
        since: Date,
        /// `expirationdate`, the last day to pick it up.
        until: Option<Date>,
    },
    /// Set aside and travelling to the pickup branch.
    InTransit,
}

/// A current hold (`reserves`), item 4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHold {
    /// `reserve_id`.
    pub reserve_id: u64,
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// `biblionumber`.
    pub biblionumber: u64,
    /// The Item asked for, or set aside.
    pub item: Option<KohaItem>,
    /// Whether the patron asked for that Item (`item_level_hold`).
    pub item_level: bool,
    /// `branchcode`, the pickup branch.
    pub pickup: String,
    /// `reservedate`.
    pub placed_on: Date,
    /// The day it enters the queue, when Koha had it for a later day (holds.md, item 3b).
    pub starts_on: Option<Date>,
    /// When it was placed, in the library's zone (`reservedate` at midnight).
    pub created_at: String,
    /// Where it stands.
    pub state: KohaHoldState,
    /// Whether it is suspended (`suspend`), and until when (`suspend_until`, its day). Only
    /// a queued hold is: Koha refuses to suspend one set aside.
    #[serde(default)]
    pub suspended: Option<Suspension>,
    /// When the patron first asked to cancel it (`hold_cancellation_requests`), in the
    /// library's zone.
    #[serde(default)]
    pub cancellation_requested_at: Option<String>,
    /// `expirationdate` of a hold not waiting to be picked up: the day it ends by itself
    /// (holds.md, item 9a).
    #[serde(default)]
    pub ends_on: Option<Date>,
    /// `patron_expiration_date`, the last day the patron asked for.
    #[serde(default)]
    pub wanted_until: Option<Date>,
    /// `reservenotes`, the note of the hold (holds.md, item 7a).
    pub note: Option<String>,
    /// `desk_id`, the name of the desk where it waits (branch-desks.md, item 17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<String>,
    /// `item_group_id`, the name of the group (volume-holds.md, item 17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
}

/// Holds of one patron that any one of them meets (`hold_groups`): a request with no Work
/// (docs/specs/circulation/any-edition.md, item 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHoldGroup {
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// The source group, for the report.
    #[serde(default)]
    pub hold_group_id: u64,
    /// The source hold numbers, including members that could not be imported.
    #[serde(default)]
    pub reserve_ids: Vec<u64>,
}

/// One write of loans and holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCirculationBatch {
    /// Loans to add.
    pub loans: Vec<KohaLoan>,
    /// Holds to add.
    pub holds: Vec<KohaHold>,
    /// Open transfers to add, after the holds (transfers.md, item 17).
    #[serde(default)]
    pub transfers: Vec<KohaTransfer>,
    /// Open return claims to add, after the loans (return-claims.md, item 30).
    #[serde(default)]
    pub claims: Vec<KohaClaim>,
    /// Groups of holds to join, after every hold they name.
    #[serde(default)]
    pub groups: Vec<KohaHoldGroup>,
    /// Open recalls to add as holds, after every hold and open transfer (item 25).
    #[serde(default)]
    pub recalls: Vec<KohaRecall>,
    /// Bookings to add, open or ended (item 31).
    #[serde(default)]
    pub bookings: Vec<KohaBooking>,
    /// Item types whose Items are for booking (item 33).
    #[serde(default)]
    pub bookable_types: Vec<String>,
    /// Items that say so for themselves.
    #[serde(default)]
    pub bookable_items: Vec<(KohaItem, bool)>,
    /// Items to put in their kits (item 35).
    #[serde(default)]
    pub kits: Vec<KohaKitItem>,
    /// What the groups say of their Items, before every hold (volume-holds.md, item 16).
    #[serde(default)]
    pub volumes: Vec<KohaItemVolume>,
}

/// Why a loan or a hold does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CirculationLeftover {
    /// A row without a number, patron, Item or date it needs.
    Incomplete,
    /// Its patron did not come.
    Patron,
    /// No Elzevir Item has its `itemnumber` or barcode, or two do.
    Item,
    /// No Elzevir Instance has its `biblionumber`, or two do.
    Record,
    /// The branch is not in the migration.
    Branch,
    /// The Item is already lent to another patron.
    ItemOnLoan,
    /// The loan a return claim is about ended, or did not come.
    LoanEnded,
    /// A hold imported before active numbers were saved cannot be identified safely.
    UnnumberedHold,
    /// A hold with a `found` this version does not know.
    UnknownState,
}

/// What a write of loans and holds did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCirculationMigrated {
    /// Loans added.
    pub loans: usize,
    /// Holds added.
    pub holds: usize,
    /// Loans and holds a former run already added.
    pub already_migrated: usize,
    /// Loans left out, by `issue_id`.
    pub loans_left: Vec<(u64, CirculationLeftover)>,
    /// Holds left out, by `reserve_id`.
    pub holds_left: Vec<(u64, CirculationLeftover)>,
    /// Open transfers added (transfers.md, item 17).
    pub transfers: usize,
    /// Open transfers a former run already added.
    pub transfers_existing: usize,
    /// Open transfers left out, by `branchtransfer_id`.
    pub transfers_left: Vec<(u64, TransferLeftover)>,
    /// Open return claims added (return-claims.md, item 30).
    pub claims: usize,
    /// Open return claims a former run already added.
    pub claims_existing: usize,
    /// Open return claims left out, by `return_claims.id`.
    pub claims_left: Vec<(u64, CirculationLeftover)>,
    /// Groups of holds that came as requests.
    pub groups: usize,
    /// Requests missing some members, by `hold_group_id`.
    pub partial_groups: Vec<u64>,
    /// Groups with fewer than two members here, by `hold_group_id`.
    pub unformed_groups: Vec<u64>,
    /// Open recalls added as holds in a queue, with the place each got (item 27).
    pub recalls_queued: Vec<(u64, i64)>,
    /// Those of them for which nothing is on loan, so the hold only waits (item 26).
    pub recalls_without_loan: Vec<u64>,
    /// Open recalls added as holds set aside or on their way.
    pub recalls_set_aside: usize,
    /// Open recalls a former run already added.
    pub recalls_existing: usize,
    /// Open recalls left out, by `recall_id`.
    pub recalls_left: Vec<(u64, CirculationLeftover)>,
    /// Open bookings added.
    pub bookings: usize,
    /// Bookings added among those that ended.
    pub bookings_ended: usize,
    /// Bookings a former run already added.
    pub bookings_existing: usize,
    /// Bookings left out, by `booking_id`.
    pub bookings_left: Vec<(u64, CirculationLeftover)>,
    /// Item types and Items said to be for booking, or not.
    pub bookable: usize,
    /// Items put in their kits.
    pub kits: usize,
    /// Items a former run already put there.
    pub kits_existing: usize,
    /// Items left out of their kit, by `item`.
    pub kits_left: Vec<(u64, CirculationLeftover)>,
    /// What came of the groups of Items (volume-holds.md, item 16).
    pub volumes: Box<KohaVolumesBrought>,
}

impl KohaCirculationMigrated {
    /// Adds what another write did.
    pub fn add(&mut self, other: Self) {
        self.loans += other.loans;
        self.holds += other.holds;
        self.groups += other.groups;
        self.partial_groups.extend(other.partial_groups);
        self.unformed_groups.extend(other.unformed_groups);
        self.already_migrated += other.already_migrated;
        self.loans_left.extend(other.loans_left);
        self.holds_left.extend(other.holds_left);
        self.transfers += other.transfers;
        self.transfers_existing += other.transfers_existing;
        self.transfers_left.extend(other.transfers_left);
        self.claims += other.claims;
        self.claims_existing += other.claims_existing;
        self.claims_left.extend(other.claims_left);
        self.recalls_queued.extend(other.recalls_queued);
        self.recalls_without_loan.extend(other.recalls_without_loan);
        self.recalls_set_aside += other.recalls_set_aside;
        self.recalls_existing += other.recalls_existing;
        self.recalls_left.extend(other.recalls_left);
        self.bookings += other.bookings;
        self.bookings_ended += other.bookings_ended;
        self.bookings_existing += other.bookings_existing;
        self.bookings_left.extend(other.bookings_left);
        self.bookable += other.bookable;
        self.kits += other.kits;
        self.kits_existing += other.kits_existing;
        self.kits_left.extend(other.kits_left);
        self.volumes.add(*other.volumes);
    }
}

/// A Koha date and time, in the library's zone.
pub(super) fn zoned(value: Option<&str>, zone: &TimeZone) -> Option<String> {
    let at: DateTime = value?.parse().ok()?;
    Some(at.to_zoned(zone.clone()).ok()?.to_string())
}

/// A Koha `TIMESTAMP`, which `mysqldump` writes in UTC by default (`--tz-utc`, as
/// `koha-dump` runs it), in the library's zone.
pub(super) fn zoned_from_utc(value: Option<&str>, zone: &TimeZone) -> Option<String> {
    let at: DateTime = value?.parse().ok()?;
    Some(
        at.to_zoned(TimeZone::UTC)
            .ok()?
            .with_time_zone(zone.clone())
            .to_string(),
    )
}

/// The day of a Koha `TIMESTAMP`, in the library's zone.
fn day_from_utc(value: Option<&str>, zone: &TimeZone) -> Option<Date> {
    let at: DateTime = value?.parse().ok()?;
    let at = at.to_zoned(TimeZone::UTC).ok()?;
    Some(at.with_time_zone(zone.clone()).date())
}

/// Each Item's barcode, by `itemnumber`.
pub(super) fn barcodes(tables: &BTreeMap<Table, Vec<Row>>) -> BTreeMap<u64, String> {
    tables
        .get(&Table::Items)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|row| {
            Some((
                number(text(row, "itemnumber").as_deref())?,
                text(row, "barcode")?,
            ))
        })
        .collect()
}

/// The Item a row names by `itemnumber`, with its barcode.
pub(super) fn row_item(row: &Row, barcodes: &BTreeMap<u64, String>) -> Option<KohaItem> {
    number(text(row, "itemnumber").as_deref()).map(|itemnumber| KohaItem {
        itemnumber,
        barcode: barcodes.get(&itemnumber).cloned(),
    })
}

/// When each hold's patron first asked to cancel it and how many times they asked, by
/// `reserve_id` (item 5a). Koha keeps a row for each time.
fn cancellation_requests(
    tables: &BTreeMap<Table, Vec<Row>>,
    zone: &TimeZone,
) -> BTreeMap<u64, (String, usize)> {
    let mut asked = BTreeMap::new();
    let rows = tables.get(&Table::HoldCancellationRequests);
    for row in rows.into_iter().flatten() {
        let hold = number(text(row, "hold_id").as_deref());
        // A `TIMESTAMP`, in UTC in the dump.
        let at = zoned_from_utc(text(row, "creation_date").as_deref(), zone);
        if let (Some(hold), Some(at)) = (hold, at) {
            let (first, times) = asked.entry(hold).or_insert_with(|| (at.clone(), 0));
            *times += 1;
            if at < *first {
                *first = at;
            }
        }
    }
    asked
}

/// Reads `issues` and `reserves` into the plan, with the Items' barcodes.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let barcodes = barcodes(tables);
    let item = |row: &Row| row_item(row, &barcodes);
    for row in rows(Table::Issues) {
        let issue_id = number(text(row, "issue_id").as_deref()).unwrap_or(0);
        match loan(row, issue_id, item(row), zone) {
            Some(loan) => {
                if loan.auto_renew_result.is_none() && text(row, "auto_renew_error").is_some() {
                    plan.auto_renew_results_left += 1;
                }
                plan.loans.push(loan);
            }
            None => plan
                .loans_left
                .push((issue_id, CirculationLeftover::Incomplete)),
        }
    }
    let requests = cancellation_requests(tables, zone);
    let only = OnlyItems::read(tables);
    let desks = super::desks::by_number(tables);
    let volumes = super::volumes::names(tables);
    let mut holds = Vec::new();
    let mut groups: BTreeMap<(u64, u64), Vec<u64>> = BTreeMap::new();
    for row in rows(Table::Reserves) {
        let reserve_id = number(text(row, "reserve_id").as_deref()).unwrap_or(0);
        if let Some(group) = number(text(row, "hold_group_id").as_deref()) {
            let borrower = number(text(row, "borrowernumber").as_deref()).unwrap_or(0);
            groups
                .entry((group, borrower))
                .or_default()
                .push(reserve_id);
        }
        match hold(row, reserve_id, item(row), zone) {
            Ok(mut hold) => {
                plan.holds_with_end += usize::from(
                    matches!(hold.state, KohaHoldState::Queued(_)) && hold.ends_on.is_some(),
                );
                plan.suspended_holds += usize::from(hold.suspended.is_some());
                if let Some(kind) = text(row, "itemtype") {
                    let one = only.of(hold.biblionumber, &kind);
                    of_one_type(&mut hold, one, &barcodes, plan);
                }
                let asked = requests.get(&reserve_id);
                if let Some((_, times)) = asked {
                    plan.holds_with_cancellation_request += 1;
                    plan.repeated_cancellation_requests += times - 1;
                }
                holds.push(KohaHold {
                    cancellation_requested_at: asked.map(|(first, _)| first.clone()),
                    volume: number(text(row, "item_group_id").as_deref())
                        .and_then(|group| volumes.get(&group).cloned()),
                    desk: number(text(row, "desk_id").as_deref())
                        .and_then(|desk| desks.get(&desk))
                        .filter(|desk| {
                            let waits = matches!(hold.state, KohaHoldState::Waiting { .. });
                            waits && desk.branch == hold.pickup
                        })
                        .map(|desk| desk.name.clone()),
                    ..hold
                });
            }
            Err(why) => plan.holds_left.push((reserve_id, why)),
        }
    }
    // Keep even a singleton for the report. A repeated row is still only one member.
    plan.hold_groups = groups
        .into_iter()
        .map(|((hold_group_id, borrowernumber), mut reserve_ids)| {
            reserve_ids.sort_unstable();
            reserve_ids.dedup();
            KohaHoldGroup {
                borrowernumber,
                hold_group_id,
                reserve_ids,
            }
        })
        .collect();
    // The queue in Koha's order: set aside first, then by place, then by age.
    holds.sort_by_key(|hold| {
        let place = match hold.state {
            KohaHoldState::Queued(place) => place,
            KohaHoldState::Waiting { .. } | KohaHoldState::InTransit => 0,
        };
        (hold.biblionumber, place, hold.reserve_id)
    });
    plan.holds = holds;
}

/// A hold for one item type: it asks for the only Item of the type, or takes any Item.
///
/// Koha: `C4::Reserves::CheckReserves` (`reserves.itemtype`)
fn of_one_type(
    hold: &mut KohaHold,
    only: Option<u64>,
    barcodes: &BTreeMap<u64, String>,
    plan: &mut KohaPlan,
) {
    // One set aside or for a given Item already has it.
    if hold.item.is_some() {
        return;
    }
    let Some(itemnumber) = only else {
        plan.differences.holds_of_type += 1;
        return;
    };
    plan.differences.holds_of_type_to_item += 1;
    hold.item_level = true;
    hold.item = Some(KohaItem {
        itemnumber,
        barcode: barcodes.get(&itemnumber).cloned(),
    });
}

fn loan(row: &Row, issue_id: u64, item: Option<KohaItem>, zone: &TimeZone) -> Option<KohaLoan> {
    let issued_at = zoned(text(row, "issuedate").as_deref(), zone)?;
    Some(KohaLoan {
        issue_id: (issue_id > 0).then_some(issue_id)?,
        borrowernumber: number(text(row, "borrowernumber").as_deref())?,
        item: item?,
        branch: text(row, "branchcode")?,
        due: zoned(text(row, "date_due").as_deref(), zone)?,
        renewals: text(row, "renewals_count")
            .and_then(|count| count.parse().ok())
            .unwrap_or(0),
        renewed_at: zoned(text(row, "lastreneweddate").as_deref(), zone),
        on_site: text(row, "onsite_checkout").as_deref() == Some("1"),
        auto_renew: text(row, "auto_renew").as_deref() == Some("1"),
        auto_renew_result: text(row, "auto_renew_error")
            .filter(|code| AutoRenewal::from_code(code).is_some()),
        issued_at,
    })
}

/// A current hold, or why it stays in Koha.
fn hold(
    row: &Row,
    reserve_id: u64,
    item: Option<KohaItem>,
    zone: &TimeZone,
) -> Result<KohaHold, CirculationLeftover> {
    let found = text(row, "found");
    if !matches!(found.as_deref(), None | Some("T" | "P" | "W")) {
        return Err(CirculationLeftover::UnknownState);
    }
    known_hold(row, reserve_id, item, found.as_deref(), zone).ok_or(CirculationLeftover::Incomplete)
}

fn known_hold(
    row: &Row,
    reserve_id: u64,
    item: Option<KohaItem>,
    found: Option<&str>,
    zone: &TimeZone,
) -> Option<KohaHold> {
    let first_day = date(text(row, "reservedate").as_deref())?;
    // Koha keeps only the first day. A hold last changed before it was asked for that later
    // day, and the change is the nearest there is to the day it was placed.
    let changed_on =
        day_from_utc(text(row, "timestamp").as_deref(), zone).filter(|day| *day < first_day);
    let placed_on = changed_on.unwrap_or(first_day);
    let starts_on = changed_on.map(|_| first_day);
    let ends_on = date(text(row, "expirationdate").as_deref());
    let state = match found {
        None => KohaHoldState::Queued(
            text(row, "priority")
                .and_then(|place| place.parse().ok())
                .unwrap_or(u32::MAX),
        ),
        Some("T") => KohaHoldState::InTransit,
        // `P` is a hold set aside and being processed at the desk: it waits there.
        Some(_) => KohaHoldState::Waiting {
            since: date(text(row, "waitingdate").as_deref()).unwrap_or(first_day),
            until: ends_on,
        },
    };
    if !matches!(state, KohaHoldState::Queued(_)) && item.is_none() {
        return None;
    }
    let suspended = (matches!(state, KohaHoldState::Queued(_))
        && text(row, "suspend").as_deref() == Some("1"))
    .then(|| {
        // `suspend_until` is a datetime whose time Koha cuts to the start of the day.
        match date(text(row, "suspend_until").as_deref()) {
            Some(day) => Suspension::Until(day),
            None => Suspension::Indefinite,
        }
    });
    Some(KohaHold {
        reserve_id: (reserve_id > 0).then_some(reserve_id)?,
        borrowernumber: number(text(row, "borrowernumber").as_deref())?,
        biblionumber: number(text(row, "biblionumber").as_deref())?,
        item_level: text(row, "item_level_hold").as_deref() == Some("1"),
        item,
        pickup: text(row, "branchcode")?,
        created_at: placed_on
            .to_datetime(Time::midnight())
            .to_zoned(zone.clone())
            .ok()?
            .to_string(),
        placed_on,
        starts_on,
        state,
        ends_on: ends_on.filter(|_| !matches!(state, KohaHoldState::Waiting { .. })),
        wanted_until: date(text(row, "patron_expiration_date").as_deref()),
        suspended,
        note: text(row, "reservenotes")
            .map(|note| note.trim().to_owned())
            .filter(|note| !note.is_empty()),
        cancellation_requested_at: None,
        desk: None,
        volume: None,
    })
}

impl KohaPlan {
    /// The writes of loans, holds and open transfers, at most [`CIRCULATION_PER_COMMAND`]
    /// of each.
    #[must_use]
    pub fn circulation_batches(&self) -> Vec<KohaCirculationBatch> {
        let mut loans = self.loans.chunks(CIRCULATION_PER_COMMAND);
        let mut holds = self.holds.chunks(CIRCULATION_PER_COMMAND);
        let mut transfers = self.transfers.chunks(CIRCULATION_PER_COMMAND);
        // A hold on a volume needs the Items that say it.
        let volumes = self.volumes.items.chunks(CIRCULATION_PER_COMMAND);
        let mut batches: Vec<_> = volumes
            .map(|volumes| KohaCirculationBatch {
                volumes: volumes.to_vec(),
                ..KohaCirculationBatch::default()
            })
            .collect();
        loop {
            let batch = KohaCirculationBatch {
                loans: loans.next().map(<[_]>::to_vec).unwrap_or_default(),
                holds: holds.next().map(<[_]>::to_vec).unwrap_or_default(),
                transfers: transfers.next().map(<[_]>::to_vec).unwrap_or_default(),
                ..KohaCirculationBatch::default()
            };
            if batch.loans.is_empty() && batch.holds.is_empty() && batch.transfers.is_empty() {
                break;
            }
            batches.push(batch);
        }
        // A claim needs its loan, so the claims go after every loan.
        batches.extend(self.claims.chunks(CIRCULATION_PER_COMMAND).map(|claims| {
            KohaCirculationBatch {
                claims: claims.to_vec(),
                ..KohaCirculationBatch::default()
            }
        }));
        // A group needs every hold it names.
        let groups = self.hold_groups.chunks(CIRCULATION_PER_COMMAND);
        batches.extend(groups.map(|groups| KohaCirculationBatch {
            groups: groups.to_vec(),
            ..KohaCirculationBatch::default()
        }));
        // A recall takes its place in the queue that came, and asks for a loan that did.
        let recalls = self.recalls.open.chunks(CIRCULATION_PER_COMMAND);
        batches.extend(recalls.map(|recalls| KohaCirculationBatch {
            recalls: recalls.to_vec(),
            ..KohaCirculationBatch::default()
        }));
        let bookings = &self.bookings;
        if !bookings.item_types.is_empty() {
            batches.push(KohaCirculationBatch {
                bookable_types: bookings.item_types.clone(),
                ..KohaCirculationBatch::default()
            });
        }
        let items = bookings.items.chunks(CIRCULATION_PER_COMMAND);
        batches.extend(items.map(|items| KohaCirculationBatch {
            bookable_items: items.to_vec(),
            ..KohaCirculationBatch::default()
        }));
        let rows = bookings.rows.chunks(CIRCULATION_PER_COMMAND);
        batches.extend(rows.map(|rows| KohaCirculationBatch {
            bookings: rows.to_vec(),
            ..KohaCirculationBatch::default()
        }));
        let kits = self.kits.rows.chunks(CIRCULATION_PER_COMMAND);
        batches.extend(kits.map(|kits| KohaCirculationBatch {
            kits: kits.to_vec(),
            ..KohaCirculationBatch::default()
        }));
        batches
    }
}
