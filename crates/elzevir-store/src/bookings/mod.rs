// SPDX-License-Identifier: GPL-3.0-or-later
//! `bookings` and `ended_bookings`: Items kept for a patron between two days
//! (docs/specs/circulation/bookings.md).

use elzevir_app::bookings::{
    BookingCommand, BookingDone, BookingOutput, BookingRefused, BookingWish,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::hold_reasons::CancellationReasonId;
use elzevir_domain::booking::{
    BookableItem, BookedPeriod, BookingFacts, BookingId, LoanBesideBooking, OpenBooking,
    Preparation, WantedBooking, check_booking, loan_beside,
};
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::suspension::may_lend_by_the_hour;
use jiff::Zoned;
use jiff::civil::{Date, DateTime};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::circulation_rules::read_rules;
use crate::renewals::zoned;
use crate::{CommandFailed, StoreError};

pub(crate) mod lists;
mod messages;

type Failed = CommandFailed<WriteRefusal>;

/// When a write happens, and the library's choices.
pub(crate) type When<'a> = (&'a Zoned, &'a CirculationPolicy);

fn refused(refusal: impl Into<BookingRefused>) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Booking(
        refusal.into(),
    )))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn moment(row: &Row<'_>, column: usize) -> rusqlite::Result<DateTime> {
    row.get::<_, String>(column)?
        .parse()
        .map_err(|error: jiff::Error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
        })
}

/// The period in the columns `starts` and `ends`, from `column` on.
fn period(row: &Row<'_>, column: usize) -> rusqlite::Result<BookedPeriod> {
    Ok(BookedPeriod {
        from: moment(row, column)?,
        to: moment(row, column + 1)?,
    })
}

/// How many bookings are open.
pub(crate) fn count(connection: &Connection) -> rusqlite::Result<u64> {
    connection.query_row("SELECT count(*) FROM bookings", [], |row| {
        Ok(row.get::<_, i64>(0)?.unsigned_abs())
    })
}

/// Whether any booking is open, so that a library without them reads nothing else.
pub(crate) fn any(connection: &Connection) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM bookings")?
        .exists([])
}

/// An Item as the bookings read it, before its rules.
struct Copy {
    item: ItemId,
    home: BranchId,
    own_policy: PolicyId,
    bookable: bool,
    due: Option<Zoned>,
}

/// The Items of the title, with what each allows (item 2) and until when it is out. A loan late
/// today is out for today at least.
pub(crate) fn copies(
    connection: &Connection,
    rules: &[CirculationRule],
    instance: InstanceId,
    (now, policy): When<'_>,
) -> rusqlite::Result<Vec<BookableItem>> {
    let rows = connection
        .prepare_cached(
            "SELECT i.id, i.home_branch, i.policy_id,
                    coalesce(b.bookable, p.policy_id IS NOT NULL)
                      AND i.lost = 0 AND i.withdrawn = 0 AND i.not_for_loan = 0
                      AND (i.damaged = 0 OR ?2),
                    l.due
             FROM items i
             LEFT JOIN booking_items b ON b.item_id = i.id
             LEFT JOIN booking_policies p ON p.policy_id = i.policy_id
             LEFT JOIN loans l ON l.item_id = i.id
             WHERE i.instance_id = ?1 ORDER BY i.id",
        )?
        .query_map(
            params![instance.0, policy.holds_on_damaged_items().value],
            |row| {
                Ok(Copy {
                    item: ItemId(row.get(0)?),
                    home: BranchId(row.get(1)?),
                    own_policy: PolicyId(row.get(2)?),
                    bookable: row.get(3)?,
                    due: row
                        .get::<_, Option<String>>(4)?
                        .map(|text| zoned(&text, 4))
                        .transpose()?,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let today = BookedPeriod::days(now.date(), now.date());
    rows.into_iter()
        .map(|copy| {
            Ok(BookableItem {
                item: copy.item,
                bookable: copy.bookable,
                on_loan_until: copy.due.map(|due| {
                    let due = due.datetime();
                    if due < now.datetime() { today.to } else { due }
                }),
                preparation: preparation(
                    connection,
                    rules,
                    (copy.item, copy.home, copy.own_policy),
                    now.date(),
                )?,
            })
        })
        .collect()
}

/// The days the Item needs between two bookings, by the rules of its home branch for its policy
/// (item 3).
fn preparation(
    connection: &Connection,
    rules: &[CirculationRule],
    (item, home, own): (ItemId, BranchId, PolicyId),
    today: Date,
) -> rusqlite::Result<Preparation> {
    let policy = crate::course_rules::current_policy(connection, item, own, today)?;
    Ok(Preparation::of(
        rules,
        &RuleScopeKey {
            branch: Some(home),
            category: None,
            policy: Some(policy),
        },
    ))
}

/// Whether the Item is lent by the hour to some patron, and so may be booked by the hour
/// (item 30).
pub(super) fn lent_by_the_hour(
    connection: &Connection,
    rules: &[CirculationRule],
    item: ItemId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT home_branch, policy_id FROM items WHERE id = ?1")?
        .query_row([item.0], |row| {
            let at = RuleScopeKey {
                branch: Some(BranchId(row.get(0)?)),
                category: None,
                policy: Some(PolicyId(row.get(1)?)),
            };
            Ok(may_lend_by_the_hour(rules, &at))
        })
}

/// The open bookings of the title, by the day they begin.
fn open_of(connection: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<Booked>> {
    connection
        .prepare_cached(
            "SELECT id, item_id, starts, ends, patron_id, asked_item_id FROM bookings
             WHERE instance_id = ?1 ORDER BY starts, id",
        )?
        .query_map([instance.0], booked)?
        .collect()
}

/// An open booking, with whose it is.
#[derive(Clone, Copy)]
struct Booked {
    open: OpenBooking,
    patron: PatronId,
    asked: Option<ItemId>,
}

fn booked(row: &Row<'_>) -> rusqlite::Result<Booked> {
    Ok(Booked {
        open: OpenBooking {
            id: BookingId(row.get(0)?),
            item: row.get::<_, Option<i64>>(1)?.map(ItemId),
            period: period(row, 2)?,
        },
        patron: PatronId(row.get(4)?),
        asked: row.get::<_, Option<i64>>(5)?.map(ItemId),
    })
}

/// Applies a write about bookings inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &BookingCommand,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, Failed> {
    let done = match command {
        BookingCommand::Make {
            patron,
            instance,
            wish,
            at,
        } => make(connection, (*patron, *instance), wish, (at, policy))?,
        BookingCommand::Change {
            booking,
            row_version,
            wish,
            at,
        } => change(connection, (*booking, *row_version), wish, (at, policy))?,
        BookingCommand::Cancel {
            booking,
            reason,
            at,
        } => cancel(connection, *booking, *reason, at)?,
        BookingCommand::OwnCancel {
            booking,
            patron,
            at,
        } => {
            // Somebody else's booking answers as one that is gone.
            if Some(find(connection, *booking)?.0.patron) != *patron {
                return Err(refused(BookingRefused::NotOpen));
            }
            cancel(connection, *booking, None, at)?
        }
        BookingCommand::Close { at } => close(connection, (at, policy)).map_err(storage)?,
        BookingCommand::SetPolicies { policies, at } => {
            set_policies(connection, policies, (at, policy))?
        }
        BookingCommand::SetItem { item, bookable, at } => {
            set_item(connection, *item, *bookable, (at, policy))?
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::Booking(done)))
}

/// Checks what somebody asks for, and gives the Item it gets.
fn decide(
    connection: &Connection,
    instance: InstanceId,
    (booking, wish): (Option<&OpenBooking>, &BookingWish),
    when: When<'_>,
) -> Result<(ItemId, BookedPeriod), Failed> {
    let pickup = crate::holds::pickup_branches(connection).map_err(storage)?;
    if !pickup.contains(&wish.pickup) {
        return Err(refused(BookingRefused::NoPickupThere));
    }
    let rules = read_rules(connection).map_err(storage)?;
    let mut items = copies(connection, &rules, instance, when).map_err(storage)?;
    if wish.hours.is_some() {
        let mut by_the_hour = Vec::new();
        for copy in &items {
            if lent_by_the_hour(connection, &rules, copy.item).map_err(storage)? {
                by_the_hour.push(*copy);
            }
        }
        // None of them, or not the one asked for, is lent by the hour.
        let serves = |copy: &BookableItem| wish.item.is_none_or(|item| item == copy.item);
        if items.iter().any(serves) && !by_the_hour.iter().any(serves) {
            return Err(refused(BookingRefused::NotByTheHour));
        }
        items = by_the_hour;
    }
    if (wish.item).is_some_and(|item| !items.iter().any(|copy| copy.item == item)) {
        return Err(refused(BookingRefused::UnknownItem));
    }
    let open: Vec<_> = open_of(connection, instance)
        .map_err(storage)?
        .into_iter()
        .map(|booked| booked.open)
        .collect();
    let wanted = WantedBooking {
        booking: booking.map(|booking| booking.id),
        begins_now: booking.map(|booking| booking.period.from),
        item: wish.item,
        period: wish.period(),
    };
    let facts = BookingFacts {
        now: when.0.datetime(),
        items: &items,
        bookings: &open,
    };
    let item = check_booking(&facts, &wanted).map_err(refused)?;
    Ok((item, wanted.period))
}

/// Koha: `Koha::Booking::store`
fn make(
    connection: &Connection,
    (patron, instance): (PatronId, InstanceId),
    wish: &BookingWish,
    when: When<'_>,
) -> Result<BookingOutput, Failed> {
    let exists = |sql: &str, id: i64| connection.prepare_cached(sql)?.exists([id]);
    if !exists(
        "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
        patron.0,
    )
    .map_err(storage)?
    {
        return Err(refused(BookingRefused::UnknownPatron));
    }
    if !exists("SELECT 1 FROM instances WHERE id = ?1", instance.0).map_err(storage)? {
        return Err(refused(BookingRefused::UnknownItem));
    }
    let (item, period) = decide(connection, instance, (None, wish), when)?;
    connection
        .execute(
            "INSERT INTO bookings (patron_id, instance_id, asked_item_id, item_id, pickup_id,
                                   starts, ends, made_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                patron.0,
                instance.0,
                wish.item.map(|item| item.0),
                item.0,
                wish.pickup.0,
                period.from.to_string(),
                period.to.to_string(),
                when.0.to_string()
            ],
        )
        .map_err(storage)?;
    let booking = BookingId(connection.last_insert_rowid());
    messages::tell(connection, booking, (BookingNotice::Made, None), when.0).map_err(storage)?;
    Ok(BookingOutput::Booking(Box::new(BookingDone {
        booking,
        patron,
        instance,
        item: Some(item),
        had: None,
        period,
    })))
}

/// The open booking with its title and version, or why there is none.
fn find(
    connection: &Connection,
    booking: BookingId,
) -> Result<(Booked, InstanceId, i64), CommandFailed<WriteRefusal>> {
    connection
        .prepare_cached(
            "SELECT id, item_id, starts, ends, patron_id, asked_item_id, instance_id, row_version
             FROM bookings WHERE id = ?1",
        )
        .and_then(|mut statement| {
            statement
                .query_row([booking.0], |row| {
                    Ok((booked(row)?, InstanceId(row.get(6)?), row.get(7)?))
                })
                .optional()
        })
        .map_err(storage)?
        .ok_or_else(|| refused(BookingRefused::NotOpen))
}

fn done(of: &Booked, instance: InstanceId, item: Option<ItemId>) -> BookingDone {
    BookingDone {
        booking: of.open.id,
        patron: of.patron,
        instance,
        item,
        had: of.open.item,
        period: of.open.period,
    }
}

fn change(
    connection: &Connection,
    (booking, row_version): (BookingId, i64),
    wish: &BookingWish,
    when: When<'_>,
) -> Result<BookingOutput, Failed> {
    let (before, instance, now) = find(connection, booking)?;
    let pickup = connection
        .prepare_cached("SELECT pickup_id FROM bookings WHERE id = ?1")
        .and_then(|mut found| found.query_row([booking.0], |row| Ok(BranchId(row.get(0)?))))
        .map_err(storage)?;
    if now != row_version {
        return Err(refused(BookingRefused::Changed));
    }
    let (item, period) = decide(connection, instance, (Some(&before.open), wish), when)?;
    connection
        .execute(
            "UPDATE bookings SET asked_item_id = ?2, item_id = ?3, pickup_id = ?4, starts = ?5,
                                 ends = ?6, row_version = row_version + 1
             WHERE id = ?1",
            params![
                booking.0,
                wish.item.map(|item| item.0),
                item.0,
                wish.pickup.0,
                period.from.to_string(),
                period.to.to_string()
            ],
        )
        .map_err(storage)?;
    // Another copy is no news to the patron.
    if period != before.open.period || wish.pickup != pickup {
        messages::tell(connection, booking, (BookingNotice::Changed, None), when.0)
            .map_err(storage)?;
    }
    // The days it leaves may serve a booking without a copy.
    settle(connection, instance, when).map_err(storage)?;
    let mut changed = done(&before, instance, Some(item));
    changed.period = period;
    Ok(BookingOutput::Booking(Box::new(changed)))
}

/// Ends an open booking at `at`, which goes to those that ended.
pub(crate) fn end(
    connection: &Connection,
    booking: BookingId,
    (outcome, reason, loan): (&str, Option<&str>, Option<i64>),
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO ended_bookings (id, patron_id, instance_id, item_id, asked_item, pickup_id,
                                     starts, ends, made_at, ended_at, outcome, reason, loan_id)
         SELECT id, patron_id, instance_id, coalesce(item_id, asked_item_id),
                asked_item_id IS NOT NULL, pickup_id, starts, ends, made_at, ?2, ?3, ?4, ?5
         FROM bookings WHERE id = ?1",
        params![booking.0, at, outcome, reason, loan],
    )?;
    connection.execute("DELETE FROM bookings WHERE id = ?1", [booking.0])?;
    Ok(())
}

fn cancel(
    connection: &Connection,
    booking: BookingId,
    reason: Option<CancellationReasonId>,
    at: &Zoned,
) -> Result<BookingOutput, Failed> {
    let (before, instance, _) = find(connection, booking)?;
    let reason = match reason {
        Some(reason) => Some(
            crate::hold_reasons::name(connection, reason)
                .map_err(storage)?
                .ok_or_else(|| refused(BookingRefused::UnknownReason))?,
        ),
        None => None,
    };
    let said = (BookingNotice::Cancelled, reason.as_deref());
    messages::tell(connection, booking, said, at).map_err(storage)?;
    end(
        connection,
        booking,
        ("cancelled", reason.as_deref(), None),
        &at.to_string(),
    )
    .map_err(storage)?;
    Ok(BookingOutput::Booking(Box::new(done(
        &before,
        instance,
        before.open.item,
    ))))
}

/// The daily run: ends the bookings whose last day is over, and sees to the Items of the others.
fn close(connection: &Connection, when: When<'_>) -> rusqlite::Result<BookingOutput> {
    let over = connection
        .prepare_cached(
            "SELECT id, item_id, starts, ends, patron_id, asked_item_id, instance_id
             FROM bookings WHERE ends < ?1 ORDER BY id",
        )?
        .query_map([when.0.datetime().to_string()], |row| {
            Ok((booked(row)?, InstanceId(row.get(6)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut ended = Vec::new();
    for (booking, instance) in over {
        end(
            connection,
            booking.open.id,
            ("not_collected", None, None),
            &when.0.to_string(),
        )?;
        ended.push(done(&booking, instance, booking.open.item));
    }
    let moved = settle_all(connection, when)?;
    Ok(BookingOutput::Closed { ended, moved })
}

/// Sees to the Items of every open booking.
fn settle_all(connection: &Connection, when: When<'_>) -> rusqlite::Result<Vec<BookingDone>> {
    let titles = connection
        .prepare_cached("SELECT DISTINCT instance_id FROM bookings ORDER BY instance_id")?
        .query_map([], |row| Ok(InstanceId(row.get(0)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut moved = Vec::new();
    for title in titles {
        moved.extend(settle(connection, title, when)?);
    }
    Ok(moved)
}

/// Gives another copy to the bookings of the title whose Item cannot be there, and none when
/// there is none; those without a copy get the one that came free (item 9). Says which changed.
///
/// An Item cannot be there when it is not for booking now, or is on loan to somebody else past
/// the beginning of the booking.
pub(crate) fn settle(
    connection: &Connection,
    instance: InstanceId,
    when: When<'_>,
) -> rusqlite::Result<Vec<BookingDone>> {
    let mut open = open_of(connection, instance)?;
    if open.is_empty() {
        return Ok(Vec::new());
    }
    let rules = read_rules(connection)?;
    let items = copies(connection, &rules, instance, when)?;
    let today = BookedPeriod::days(when.0.date(), when.0.date()).from;
    let mut moved = Vec::new();
    for at in 0..open.len() {
        let Some(booking) = open.get(at).copied() else {
            continue;
        };
        let begins = booking.open.period.from.max(today);
        let stands = booking.open.item.is_some_and(|item| {
            items.iter().any(|copy| {
                copy.item == item
                    && copy.bookable
                    && copy.on_loan_until.is_none_or(|due| due < begins)
            })
        });
        if stands || booking.open.period.to < begins {
            continue;
        }
        let bookings: Vec<_> = open.iter().map(|booked| booked.open).collect();
        let facts = BookingFacts {
            now: when.0.datetime(),
            items: &items,
            bookings: &bookings,
        };
        let wanted = WantedBooking {
            booking: Some(booking.open.id),
            begins_now: None,
            item: booking.asked,
            period: BookedPeriod {
                from: begins,
                to: booking.open.period.to,
            },
        };
        let gets = check_booking(&facts, &wanted).ok();
        if gets == booking.open.item {
            continue;
        }
        connection.execute(
            "UPDATE bookings SET item_id = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![booking.open.id.0, gets.map(|item| item.0)],
        )?;
        if let Some(booking) = open.get_mut(at) {
            booking.open.item = gets;
        }
        moved.push(done(&booking, instance, gets));
    }
    Ok(moved)
}

/// [`settle`] for the title of the Item that a command of the desk lent, took back or changed.
pub(crate) fn after(
    connection: &Connection,
    command: &CirculationCommand,
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    if !any(connection)? {
        return Ok(());
    }
    let (barcode, item, at) = match command {
        CirculationCommand::Checkout(asked) | CirculationCommand::CheckoutAtTerminal(asked) => {
            (Some(&asked.barcode), None, &asked.at)
        }
        CirculationCommand::UndoCheckout(asked) => (Some(&asked.barcode), None, &asked.at),
        CirculationCommand::Checkin(asked) => (Some(&asked.barcode), None, &asked.at),
        CirculationCommand::SetItemStatus(change) => (None, Some(change.item.0), &change.at),
        _ => return Ok(()),
    };
    let barcode = barcode
        .map(|code| crate::policy::scanned_barcode(connection, code))
        .transpose()?;
    let title = connection
        .prepare_cached("SELECT instance_id FROM items WHERE id = ?1 OR barcode = ?2")?
        .query_row(params![item, barcode], |row| Ok(InstanceId(row.get(0)?)))
        .optional()?;
    if let Some(title) = title {
        settle(connection, title, (at, policy))?;
    }
    Ok(())
}

fn set_policies(
    connection: &Connection,
    policies: &[PolicyId],
    when: When<'_>,
) -> Result<BookingOutput, Failed> {
    for policy in policies {
        if !connection
            .prepare_cached("SELECT 1 FROM circulation_policies WHERE id = ?1")
            .and_then(|mut known| known.exists([policy.0]))
            .map_err(storage)?
        {
            return Err(refused(BookingRefused::UnknownItem));
        }
    }
    let write = || {
        connection.execute("DELETE FROM booking_policies", [])?;
        for policy in policies {
            connection.execute(
                "INSERT OR IGNORE INTO booking_policies (policy_id) VALUES (?1)",
                [policy.0],
            )?;
        }
        settle_all(connection, when)
    };
    write().map(BookingOutput::Bookable).map_err(storage)
}

fn set_item(
    connection: &Connection,
    item: ItemId,
    bookable: Option<bool>,
    when: When<'_>,
) -> Result<BookingOutput, Failed> {
    let instance = connection
        .prepare_cached("SELECT instance_id FROM items WHERE id = ?1")
        .and_then(|mut statement| {
            statement
                .query_row([item.0], |row| Ok(InstanceId(row.get(0)?)))
                .optional()
        })
        .map_err(storage)?
        .ok_or_else(|| refused(BookingRefused::UnknownItem))?;
    let write = || {
        match bookable {
            Some(bookable) => connection.execute(
                "INSERT INTO booking_items (item_id, bookable) VALUES (?1, ?2)
                 ON CONFLICT (item_id) DO UPDATE SET bookable = excluded.bookable",
                params![item.0, bookable],
            )?,
            None => connection.execute("DELETE FROM booking_items WHERE item_id = ?1", [item.0])?,
        };
        settle(connection, instance, when)
    };
    write().map(BookingOutput::Bookable).map_err(storage)
}

/// What the bookings of an Item say of a loan of `patron` from now to `due`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Beside {
    /// The patron's own booking that the loan meets, and whether it began.
    pub(crate) own: Option<(BookingId, BookedPeriod, bool)>,
    /// When the booking of somebody else that the loan would reach begins, and the last moment
    /// the loan may have.
    pub(crate) another: Option<(DateTime, Option<DateTime>)>,
}

/// Reads the bookings of the Item beside a loan from `now` to `due` (items 11 to 15).
///
/// Koha: `Koha::Item::find_booking`, which stops at the first booking, the patron's own or not.
pub(crate) fn beside(
    connection: &Connection,
    (item, patron): (ItemId, PatronId),
    (now, due): (&Zoned, &Zoned),
) -> rusqlite::Result<Beside> {
    let found = of_item(connection, item)?;
    if found.is_empty() {
        return Ok(Beside::default());
    }
    let before = before_of(connection, item, now.date())?;
    let loan = (now.datetime(), due.datetime());
    let mine = |mine: bool| {
        found
            .iter()
            .filter(move |booked| (booked.patron == patron) == mine)
            .map(|booked| &booked.open)
    };
    let period = |booking: BookingId| {
        (found.iter())
            .find(|booked| booked.open.id == booking)
            .map(|booked| booked.open.period)
    };
    let own = match loan_beside(loan, before, mine(true), |_| true) {
        LoanBesideBooking::Own(id) => period(id).map(|period| (id, period, true)),
        LoanBesideBooking::OwnLater(id) => period(id).map(|period| (id, period, false)),
        _ => None,
    };
    let another = match loan_beside(loan, before, mine(false), |_| false) {
        LoanBesideBooking::AnothersNow(id) => period(id).map(|period| (period.from, None)),
        LoanBesideBooking::AnothersLater { booking, last } => {
            period(booking).map(|period| (period.from, last))
        }
        _ => None,
    };
    Ok(Beside { own, another })
}

/// The open bookings that have the Item.
fn of_item(connection: &Connection, item: ItemId) -> rusqlite::Result<Vec<Booked>> {
    connection
        .prepare_cached(
            "SELECT id, item_id, starts, ends, patron_id, asked_item_id FROM bookings
             WHERE item_id = ?1 ORDER BY starts, id",
        )?
        .query_map([item.0], booked)?
        .collect()
}

/// The days the Item needs before a booking.
fn before_of(connection: &Connection, item: ItemId, today: Date) -> rusqlite::Result<u32> {
    let own = connection
        .prepare_cached("SELECT home_branch, policy_id FROM items WHERE id = ?1")?
        .query_row([item.0], |row| {
            Ok((item, BranchId(row.get(0)?), PolicyId(row.get(1)?)))
        })?;
    Ok(preparation(connection, &read_rules(connection)?, own, today)?.before)
}

/// The day the Item is wanted back for the first booking that is not of `patron`, the days of
/// preparation included; `None` when nobody else booked it.
pub(crate) fn wanted_from(
    connection: &Connection,
    item: ItemId,
    patron: Option<PatronId>,
    today: Date,
) -> rusqlite::Result<Option<Date>> {
    let found = of_item(connection, item)?;
    let first = found.iter().find(|booked| Some(booked.patron) != patron);
    let Some(first) = first else {
        return Ok(None);
    };
    let preparation = Preparation {
        before: before_of(connection, item, today)?,
        after: 0,
    };
    Ok(Some(preparation.begins(&first.open.period)))
}

/// The booking an Item back at the desk is to be set aside for: the first that began or whose
/// days of preparation did, with its beginning and its branch (item 17).
pub(crate) fn set_aside_for(
    connection: &Connection,
    item: ItemId,
    now: &Zoned,
) -> rusqlite::Result<Option<(DateTime, BranchId)>> {
    let today = now.date();
    // One whose hours are over waits for nobody.
    let mut open = of_item(connection, item)?.into_iter();
    let Some(first) = open.find(|booked| booked.open.period.to >= now.datetime()) else {
        return Ok(None);
    };
    let preparation = Preparation {
        before: before_of(connection, item, today)?,
        after: 0,
    };
    if preparation.begins(&first.open.period) > today {
        return Ok(None);
    }
    let pickup = connection
        .prepare_cached("SELECT pickup_id FROM bookings WHERE id = ?1")?
        .query_row([first.open.id.0], |row| Ok(BranchId(row.get(0)?)))?;
    Ok(Some((first.open.period.from, pickup)))
}

/// The checkout collects the patron's own booking (item 14).
///
/// Koha: `C4::Circulation::AddIssue`, which completes it
pub(crate) fn collect(
    connection: &Connection,
    booking: BookingId,
    loan: i64,
    at: &Zoned,
) -> rusqlite::Result<()> {
    end(
        connection,
        booking,
        ("collected", None, Some(loan)),
        &at.to_string(),
    )
}

/// Opens again the booking the checkout of `loan` collected, once the checkout is undone.
pub(crate) fn uncollect(connection: &Connection, loan: i64) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO bookings (id, patron_id, instance_id, asked_item_id, item_id, pickup_id,
                               starts, ends, made_at)
         SELECT id, patron_id, instance_id, CASE asked_item WHEN 1 THEN item_id END, item_id,
                pickup_id, starts, ends, made_at
         FROM ended_bookings
         WHERE loan_id = ?1 AND outcome = 'collected' AND patron_id IS NOT NULL",
        [loan],
    )?;
    connection.execute(
        "DELETE FROM ended_bookings
         WHERE loan_id = ?1 AND EXISTS (SELECT 1 FROM bookings b WHERE b.id = ended_bookings.id)",
        [loan],
    )?;
    Ok(())
}

/// Whether a booking keeps the Item from being deleted: it names it, or its title has one
/// without a copy (item 9a).
pub(crate) fn keeps(
    connection: &Connection,
    item: ItemId,
    instance: InstanceId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM bookings
             WHERE item_id = ?1 OR asked_item_id = ?1 OR (instance_id = ?2 AND item_id IS NULL)",
        )?
        .exists([item.0, instance.0])
}

/// The bookings of an Item that moved to another title go with it, and those without a copy
/// when it was the last one.
pub(crate) fn follow(
    connection: &Connection,
    item: ItemId,
    (from, to): (InstanceId, InstanceId),
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE bookings SET instance_id = ?3
         WHERE instance_id = ?2
           AND (item_id = ?1 OR asked_item_id = ?1
                OR NOT EXISTS (SELECT 1 FROM items WHERE instance_id = ?2))",
        [item.0, from.0, to.0],
    )?;
    Ok(())
}

/// Cancels every booking of the patron, whose record closes.
pub(crate) fn cancel_all(
    connection: &Connection,
    patron: PatronId,
    at: &Zoned,
) -> rusqlite::Result<()> {
    let open = connection
        .prepare_cached("SELECT id FROM bookings WHERE patron_id = ?1 ORDER BY id")?
        .query_map([patron.0], |row| Ok(BookingId(row.get(0)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for booking in open {
        end(
            connection,
            booking,
            ("cancelled", None, None),
            &at.to_string(),
        )?;
    }
    Ok(())
}

/// Whether a renewed loan would reach the booking of somebody else, and from when
/// (item 15).
///
/// Koha: `C4::Circulation::CanBookBeRenewed` (`booked`)
pub(crate) fn stops_renewal(
    connection: &Connection,
    whose: (ItemId, PatronId),
    period: (&Zoned, &Zoned),
) -> rusqlite::Result<Option<DateTime>> {
    Ok(beside(connection, whose, period)?
        .another
        .map(|(from, _)| from))
}
