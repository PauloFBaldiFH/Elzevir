// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup, as a work list for the desk
//! (docs/specs/circulation/holds.md, items 26 to 46).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::hold_reasons::CancellationReasonId;

/// Rows on one page of the list (holds.md, item 28).
pub const ROWS_PER_PAGE: usize = 50;

/// A hold set aside and waiting at its pickup branch, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingHold {
    /// Which hold.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The Instance's title.
    pub title: String,
    /// The barcode of the Item set aside; `None` when it has none.
    pub barcode: Option<String>,
    /// The pickup branch.
    pub pickup_id: BranchId,
    /// The pickup branch's name.
    pub pickup: String,
    /// The day it started waiting; a hold brought from Koha may lack it.
    pub waiting_since: Option<Date>,
    /// The last day to pick it up; a hold brought from Koha may lack it.
    pub last_day: Option<Date>,
    /// The patron asked to cancel it (holds.md, item 41).
    pub asked_to_cancel: bool,
}

/// A hold that took the Item of an expired one by itself, until someone reads the Item
/// (holds.md, item 18b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedOnHold {
    /// Which hold.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The Instance's title.
    pub title: String,
    /// The barcode of the Item; `None` when it has none.
    pub barcode: Option<String>,
    /// The name of the branch whose hold shelf has the Item.
    pub at: String,
    /// The name of the pickup branch, when the Item is to be sent there.
    pub send_to: Option<String>,
    /// The day the Item passed to this hold.
    pub since: Date,
}

/// An Item still on the hold shelf whose hold the hourly run ended, until someone reads it
/// (holds.md, item 26a). It names no patron: the hold is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOnShelf {
    /// The Instance's title.
    pub title: String,
    /// The barcode of the Item; `None` when it has none.
    pub barcode: Option<String>,
    /// The name of the branch whose hold shelf has it.
    pub at: String,
    /// The day its hold ended.
    pub since: Date,
}

/// A hold still in the queue whose patron asked the staff to cancel it (holds.md, item 46).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedRequest {
    /// Which hold.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The Instance's title.
    pub title: String,
    /// The pickup branch's name.
    pub pickup: String,
    /// Its place in the queue.
    pub priority: u32,
    /// The day the patron asked.
    pub asked_on: Date,
}

/// The four groups of the list, in the order the page shows them (holds.md, item 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WaitingGroup {
    /// The last day for pickup is today.
    DueToday,
    /// The last day is after today, or not known.
    Waiting,
    /// The last day is before today: the hold is to collect from the shelf.
    Past,
    /// The patron asked to cancel the hold, whatever its last day: it is to collect too.
    AskedToCancel,
}

impl WaitingGroup {
    /// Every group, in the page's order.
    pub const ALL: [Self; 4] = [
        Self::DueToday,
        Self::Waiting,
        Self::Past,
        Self::AskedToCancel,
    ];

    /// The group of a hold whose last day is `last_day`, on `today` in the library time
    /// zone, and whose patron `asked` to cancel it or not. A closed day changes nothing: the last day was counted without skipping
    /// closed days, and the expiry run does not skip them either (holds.md, item 26).
    /// A hold with no last day, as some brought from Koha are, waits: Koha's tab of
    /// expired holds asks for `today > expirationdate`, which a missing date never meets.
    ///
    /// Koha: `circ/waitingreserves.pl`.
    #[must_use]
    pub fn of(asked: bool, last_day: Option<Date>, today: Date) -> Self {
        if asked {
            return Self::AskedToCancel;
        }
        match last_day.map(|day| day.cmp(&today)) {
            Some(std::cmp::Ordering::Equal) => Self::DueToday,
            Some(std::cmp::Ordering::Less) => Self::Past,
            Some(std::cmp::Ordering::Greater) | None => Self::Waiting,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::DueToday => 0,
            Self::Waiting => 1,
            Self::Past => 2,
            Self::AskedToCancel => 3,
        }
    }

    /// Whether its Items are to take off the hold shelf: the barcode read there cancels the
    /// hold (holds.md, item 37).
    #[must_use]
    pub const fn is_to_collect(self) -> bool {
        matches!(self, Self::Past | Self::AskedToCancel)
    }
}

/// One row of a page: the hold and its group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingRow {
    /// The hold's group.
    pub group: WaitingGroup,
    /// The hold.
    pub hold: WaitingHold,
}

/// A page of the list, with the counts of the whole list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingPage {
    /// Holds in each group of the whole list, in the order of [`WaitingGroup::ALL`].
    pub counts: [usize; 4],
    /// The page shown, from 1.
    pub page: usize,
    /// How many pages the list has; at least 1.
    pub pages: usize,
    /// The rows of this page, groups continuing from the previous page.
    pub rows: Vec<WaitingRow>,
}

impl WaitingPage {
    /// Every hold of the list.
    #[must_use]
    pub fn total(&self) -> usize {
        self.counts.iter().sum()
    }

    /// The patrons named on this page, each once, in the order they first appear.
    #[must_use]
    pub fn patrons(&self) -> Vec<PatronId> {
        let mut seen = Vec::new();
        for row in &self.rows {
            if !seen.contains(&row.hold.patron) {
                seen.push(row.hold.patron);
            }
        }
        seen
    }
}

/// Where the list goes for the page asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageOf {
    /// The page asked exists.
    Shown(WaitingPage),
    /// The page asked is past the end: this is the last page (holds.md, item 28).
    PastTheEnd(usize),
}

/// Groups `holds` on `today` and cuts page `page` (from 1). Within a group, rows follow
/// the last day, then the day the hold started waiting (Koha's order), the pickup branch
/// and the hold, with unknown days last.
#[must_use]
pub fn page_of(holds: Vec<WaitingHold>, today: Date, page: usize) -> PageOf {
    let mut rows: Vec<WaitingRow> = holds
        .into_iter()
        .map(|hold| WaitingRow {
            group: WaitingGroup::of(hold.asked_to_cancel, hold.last_day, today),
            hold,
        })
        .collect();
    rows.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then_with(|| known_first(a.hold.last_day, b.hold.last_day))
            .then_with(|| known_first(a.hold.waiting_since, b.hold.waiting_since))
            .then_with(|| a.hold.pickup.cmp(&b.hold.pickup))
            .then_with(|| a.hold.hold.0.cmp(&b.hold.hold.0))
    });
    let mut counts = [0; 4];
    for row in &rows {
        if let Some(count) = counts.get_mut(row.group.index()) {
            *count += 1;
        }
    }
    let pages = rows.len().div_ceil(ROWS_PER_PAGE).max(1);
    let page = page.max(1);
    if page > pages {
        return PageOf::PastTheEnd(pages);
    }
    let rows = rows
        .into_iter()
        .skip((page - 1) * ROWS_PER_PAGE)
        .take(ROWS_PER_PAGE)
        .collect();
    PageOf::Shown(WaitingPage {
        counts,
        page,
        pages,
        rows,
    })
}

/// Known days in order, then unknown ones.
fn known_first(a: Option<Date>, b: Option<Date>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Most holds one action takes: a page of the list, with room to spare (holds.md,
/// item 32).
pub const MOST_HOLDS_AT_ONCE: usize = 200;

/// What the desk does to the holds it ticked on the list (holds.md, items 32 to 35).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingHoldsChange {
    /// The holds, in the list's order; at most [`MOST_HOLDS_AT_ONCE`].
    pub holds: Vec<HoldId>,
    /// What to do to each.
    pub action: WaitingAction,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// One action of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitingAction {
    /// Tells the patron again that the hold waits, by the patron's "hold waiting"
    /// preference (holds.md, item 33).
    NotifyAgain,
    /// Moves the last day for pickup (Koha: `ModReserve` with `expirationdate`; holds.md,
    /// item 34).
    ChangeLastDay(Date),
    /// Cancels the hold, with one of the library's reasons or none (holds.md, item 35).
    Cancel(Option<CancellationReasonId>),
}

/// Why the action left one hold as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WaitingRefusal {
    /// The hold no longer waits: it was picked up, cancelled or sent back to the queue
    /// since the list was read.
    #[error("the hold no longer waits for pickup")]
    NotWaiting,
    /// The patron takes no "hold waiting" notice, so none was queued.
    #[error("the patron takes no hold waiting notice")]
    NoNotice,
    /// The new last day is before today.
    #[error("the last day {0} is before today")]
    DayPassed(Date),
}

/// What the action did: the holds it changed, with their patrons, and those it left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaitingHoldsActed {
    /// The holds changed, each with its patron.
    pub done: Vec<(HoldId, PatronId)>,
    /// The holds left as they were, each with the reason.
    pub refused: Vec<(HoldId, WaitingRefusal)>,
    /// The holds cancelled whose Item started its way to its own branch, when the library
    /// chose it (Koha: `TransferWhenCancelAllWaitingHolds`; holds.md, item 35).
    pub sent: Vec<HoldId>,
}

/// The desk reads the barcode of an Item whose hold is past its last day, or whose patron
/// asked to cancel it, to take it off the hold shelf (Koha: `circ/waitingreserves.pl`, `cancel` on the holds-over tab;
/// holds.md, items 37 to 40).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectWaitingHold {
    /// The Item's barcode, as read.
    pub barcode: String,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// Where the Item goes once its hold past the last day is cancelled (holds.md, item 38).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectedDestination {
    /// Another hold can take the Item: the desk keeps it and checks it in, which sets it
    /// aside or sends it (Koha: "Please retain this item and check it in").
    NextHold {
        /// Where that hold is picked up.
        pickup: BranchId,
        /// Whether the Item is already there.
        here: bool,
    },
    /// The Item is marked lost, yet it was just read: its check-in records it as found.
    Lost,
    /// The Item is away from its home branch: a transfer home is recorded.
    Transfer {
        /// The Item's home branch.
        to: BranchId,
    },
    /// The Item is at its home branch: it goes back to the shelf.
    Shelf,
}

impl CollectedDestination {
    /// The destination of an Item held at `holding`, of the `home` branch, when `next` is
    /// the pickup branch of the next hold it can fill.
    ///
    /// Koha: `circ/waitingreserves.pl`, `cancel`
    #[must_use]
    pub fn of(next: Option<BranchId>, holding: BranchId, home: BranchId, lost: bool) -> Self {
        match next {
            Some(pickup) => Self::NextHold {
                pickup,
                here: pickup == holding,
            },
            None if lost => Self::Lost,
            None if holding != home => Self::Transfer { to: home },
            None => Self::Shelf,
        }
    }
}

/// What collecting did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingHoldCollected {
    /// The hold cancelled and its patron; `None` when the hourly run had ended it already
    /// (holds.md, item 26a).
    pub hold: Option<(HoldId, PatronId)>,
    /// Where the Item goes now.
    pub destination: CollectedDestination,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_hold_comes_before_the_transfer_home_and_a_lost_item_is_not_sent() {
        let (home, away) = (BranchId(1), BranchId(2));
        let of = CollectedDestination::of;
        let next = |pickup, here| CollectedDestination::NextHold { pickup, here };
        assert_eq!(of(Some(away), away, home, false), next(away, true));
        assert_eq!(of(Some(home), away, home, true), next(home, false));
        assert_eq!(
            of(None, away, home, false),
            CollectedDestination::Transfer { to: home }
        );
        assert_eq!(of(None, away, home, true), CollectedDestination::Lost);
        assert_eq!(of(None, home, home, false), CollectedDestination::Shelf);
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn hold(id: i64, patron: i64, last_day: Option<&str>) -> WaitingHold {
        WaitingHold {
            hold: HoldId(id),
            patron: PatronId(patron),
            surname: format!("Surname {patron}"),
            first_name: None,
            title: format!("Title {id}"),
            barcode: Some(format!("B{id}")),
            pickup_id: BranchId(1),
            pickup: "Central".to_owned(),
            waiting_since: Some(day("2026-12-01")),
            last_day: last_day.map(day),
            asked_to_cancel: false,
        }
    }

    fn shown(page: PageOf) -> WaitingPage {
        match page {
            PageOf::Shown(page) => page,
            PageOf::PastTheEnd(last) => panic!("past the end, last {last}"),
        }
    }

    #[test]
    fn the_last_day_against_today_gives_the_group() {
        let today = day("2026-12-20");
        let of = |last_day| WaitingGroup::of(false, last_day, today);
        assert_eq!(of(Some(today)), WaitingGroup::DueToday);
        assert_eq!(of(Some(day("2026-12-21"))), WaitingGroup::Waiting);
        assert_eq!(of(Some(day("2026-12-19"))), WaitingGroup::Past);
        assert_eq!(of(None), WaitingGroup::Waiting);
        for last_day in [None, Some(today), Some(day("2026-12-19"))] {
            let group = WaitingGroup::of(true, last_day, today);
            assert_eq!(group, WaitingGroup::AskedToCancel);
            assert!(group.is_to_collect());
        }
    }

    #[test]
    fn groups_come_in_order_and_their_counts_add_up_to_every_hold() {
        let today = day("2026-12-20");
        let holds = vec![
            hold(1, 10, Some("2026-12-18")),
            hold(2, 11, Some("2026-12-25")),
            hold(3, 12, Some("2026-12-20")),
            hold(4, 10, None),
            hold(5, 13, Some("2026-12-22")),
            WaitingHold {
                asked_to_cancel: true,
                ..hold(6, 14, Some("2026-12-19"))
            },
        ];
        let page = shown(page_of(holds, today, 1));
        assert_eq!(page.counts, [1, 3, 1, 1]);
        assert_eq!(page.total(), 6);
        let order: Vec<i64> = page.rows.iter().map(|row| row.hold.hold.0).collect();
        assert_eq!(order, [3, 5, 2, 4, 1, 6]);
        assert_eq!(
            page.patrons(),
            [
                PatronId(12),
                PatronId(13),
                PatronId(11),
                PatronId(10),
                PatronId(14)
            ]
        );
    }

    #[test]
    fn the_same_last_day_follows_the_day_it_started_waiting() {
        let today = day("2026-12-20");
        let mut later = hold(1, 10, Some("2026-12-24"));
        later.waiting_since = Some(day("2026-12-17"));
        let mut earlier = hold(2, 11, Some("2026-12-24"));
        earlier.waiting_since = Some(day("2026-12-15"));
        let page = shown(page_of(vec![later, earlier], today, 1));
        let order: Vec<i64> = page.rows.iter().map(|row| row.hold.hold.0).collect();
        assert_eq!(order, [2, 1]);
    }

    #[test]
    fn pages_hold_fifty_rows_and_a_page_past_the_end_names_the_last() {
        let today = day("2026-12-20");
        let holds = || -> Vec<WaitingHold> {
            (1..=120)
                .map(|id| hold(id, id, Some("2026-12-24")))
                .collect()
        };
        let first = shown(page_of(holds(), today, 1));
        assert_eq!((first.page, first.pages, first.rows.len()), (1, 3, 50));
        let third = shown(page_of(holds(), today, 3));
        assert_eq!(third.rows.len(), 20);
        assert_eq!(third.total(), 120);
        assert_eq!(page_of(holds(), today, 4), PageOf::PastTheEnd(3));
        assert_eq!(shown(page_of(holds(), today, 0)).page, 1);
    }

    #[test]
    fn an_empty_list_has_one_empty_page() {
        let page = shown(page_of(Vec::new(), day("2026-12-20"), 1));
        assert_eq!((page.pages, page.total()), (1, 0));
        assert!(page.rows.is_empty() && page.patrons().is_empty());
        assert_eq!(
            page_of(Vec::new(), day("2026-12-20"), 2),
            PageOf::PastTheEnd(1)
        );
    }
}
