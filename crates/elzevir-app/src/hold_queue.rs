// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold queue of a title as a screen, and moving a hold in it
//! (docs/specs/circulation/holds.md, items 52 to 60).

use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold::{Found, HoldId};
use elzevir_domain::hold_queue::{HoldsPerItem, items_to_buy};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::holds::Suspension;

/// Rows on one page of the titles and of a queue (holds.md, items 52 and 54).
pub const ROWS_PER_PAGE: usize = 50;

/// Most characters of the reason of a move (holds.md, item 56).
pub const MAX_REASON_CHARS: usize = 200;

/// A title with holds in its queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedTitle {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The Work's main contributor.
    pub author: Option<String>,
    /// Holds in the queue, suspended ones too, without those set aside.
    pub queued: u32,
    /// Its Items in circulation: not lost, not withdrawn and lendable.
    pub copies: u32,
    /// The day the oldest hold of the queue was placed.
    pub oldest: Date,
}

impl QueuedTitle {
    /// How many more Items would bring the queue down to `long_past` holds for each; `None`
    /// when it is not long (item 61).
    #[must_use]
    pub fn to_buy(&self, long_past: HoldsPerItem) -> Option<u32> {
        items_to_buy(self.queued, self.copies, long_past)
    }
}

/// Every title with holds in its queue, read together with the number that calls one long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedTitles {
    /// The titles.
    pub titles: Vec<QueuedTitle>,
    /// The holds for each Item above which the library calls a queue long (item 61).
    pub long_past: HoldsPerItem,
}

impl QueuedTitles {
    /// How many of the queues are long.
    #[must_use]
    pub fn long(&self) -> usize {
        self.titles
            .iter()
            .filter(|title| title.to_buy(self.long_past).is_some())
            .count()
    }

    /// The titles, or only those whose queue is long.
    #[must_use]
    pub fn kept(self, only_long: bool) -> Vec<QueuedTitle> {
        let long_past = self.long_past;
        self.titles
            .into_iter()
            .filter(|title| !only_long || title.to_buy(long_past).is_some())
            .collect()
    }
}

/// The order of the titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleOrder {
    /// The longest queue first.
    #[default]
    Longest,
    /// The most holds for each Item in circulation first; a title with none leads.
    PerCopy,
    /// The hold waiting for the longest first.
    Oldest,
}

/// A page of a list, with the size of the whole list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageOf<T> {
    /// The rows of this page.
    pub rows: Vec<T>,
    /// The page shown, from 1.
    pub page: usize,
    /// How many pages the list has; at least 1.
    pub pages: usize,
    /// Every row of the list.
    pub total: usize,
}

impl<T> PageOf<T> {
    /// Page `asked` (from 1) of `rows`; the last one when `asked` is past the end.
    fn cut(rows: Vec<T>, asked: usize) -> Self {
        let total = rows.len();
        let pages = total.div_ceil(ROWS_PER_PAGE).max(1);
        let page = asked.clamp(1, pages);
        Self {
            rows: rows
                .into_iter()
                .skip((page - 1) * ROWS_PER_PAGE)
                .take(ROWS_PER_PAGE)
                .collect(),
            page,
            pages,
            total,
        }
    }
}

/// Page `asked` of `titles` in `order`. Titles that tie follow the other two orders, then
/// the title.
#[must_use]
pub fn titles_page(
    mut titles: Vec<QueuedTitle>,
    order: TitleOrder,
    asked: usize,
) -> PageOf<QueuedTitle> {
    let longest = |a: &QueuedTitle, b: &QueuedTitle| b.queued.cmp(&a.queued);
    // `a.queued / a.copies` against `b.queued / b.copies`, without a division: a title with
    // no Item in circulation is above any other, as its holds wait for nothing.
    let per_copy = |a: &QueuedTitle, b: &QueuedTitle| match (a.copies, b.copies) {
        (0, 0) => std::cmp::Ordering::Equal,
        (0, _) => std::cmp::Ordering::Less,
        (_, 0) => std::cmp::Ordering::Greater,
        _ => (u64::from(b.queued) * u64::from(a.copies))
            .cmp(&(u64::from(a.queued) * u64::from(b.copies))),
    };
    let oldest = |a: &QueuedTitle, b: &QueuedTitle| a.oldest.cmp(&b.oldest);
    titles.sort_by(|a, b| {
        let tie = a
            .title
            .cmp(&b.title)
            .then_with(|| a.instance.0.cmp(&b.instance.0));
        match order {
            TitleOrder::Longest => longest(a, b).then_with(|| per_copy(a, b)),
            TitleOrder::PerCopy => per_copy(a, b).then_with(|| longest(a, b)),
            TitleOrder::Oldest => oldest(a, b).then_with(|| longest(a, b)),
        }
        .then_with(|| oldest(a, b))
        .then(tie)
    });
    PageOf::cut(titles, asked)
}

/// The Items of a title at one branch, by where they stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiesAt {
    /// The branch's name.
    pub branch: String,
    /// On the shelf.
    pub on_shelf: u32,
    /// On loan, on order, or set aside for a hold.
    pub out: u32,
    /// Lost, withdrawn or not for loan: they fill no hold.
    pub out_of_circulation: u32,
}

/// One hold of a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleHold {
    /// Which hold.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The day it was placed.
    pub placed_on: Date,
    /// The pickup branch.
    pub pickup_id: BranchId,
    /// The pickup branch's name.
    pub pickup: String,
    /// Its place in the queue; 0 when set aside.
    pub position: u32,
    /// Set aside, or not yet.
    pub found: Option<Found>,
    /// Whether it is suspended, and until when.
    pub suspended: Option<Suspension>,
    /// Whether it asks for one Item, and not for any of the title.
    pub one_item: bool,
    /// The volume it asks for (docs/specs/circulation/volume-holds.md, item 15).
    pub volume: Option<VolumeWanted>,
    /// The barcode of the Item it asks for or that is set aside for it.
    pub barcode: Option<String>,
}

/// The volume a hold asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeWanted {
    /// As the Items say it.
    pub volume: String,
    /// Whether no Item of the title is of it any more: any Item answers the hold, and somebody
    /// should ask the patron (docs/specs/circulation/volume-holds.md, item 11).
    pub gone: bool,
}

/// The holds of a title: the queue, and the ones already set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleQueue {
    /// The Instance's title.
    pub title: String,
    /// The Work's main contributor.
    pub author: Option<String>,
    /// Its Items at each branch, by the branch's name.
    pub copies: Vec<CopiesAt>,
    /// The holds set aside, waiting or in transit: they left the queue.
    pub set_aside: Vec<TitleHold>,
    /// The queue, in order.
    pub queue: Vec<TitleHold>,
    /// The holds for each Item above which the library calls a queue long (item 61).
    pub long_past: HoldsPerItem,
}

impl TitleQueue {
    /// Items that may fill a hold, now or once they are back.
    #[must_use]
    pub fn in_circulation(&self) -> u32 {
        self.copies.iter().map(|at| at.on_shelf + at.out).sum()
    }

    /// Holds in the queue, suspended ones too, without those set aside.
    #[must_use]
    pub fn queued(&self) -> u32 {
        u32::try_from(self.queue.len()).unwrap_or(u32::MAX)
    }

    /// How many more Items would bring the queue down to [`Self::long_past`] holds for each;
    /// `None` when it is not long (item 61).
    #[must_use]
    pub fn to_buy(&self) -> Option<u32> {
        items_to_buy(self.queued(), self.in_circulation(), self.long_past)
    }

    /// Page `asked` of the queue, of every pickup branch or of `pickup` alone; each hold
    /// keeps its position in the whole queue (item 54).
    #[must_use]
    pub fn page(&self, pickup: Option<BranchId>, asked: usize) -> PageOf<TitleHold> {
        PageOf::cut(self.of(pickup).cloned().collect(), asked)
    }

    /// The page where [`Self::page`] shows `hold`, when it does.
    #[must_use]
    pub fn page_with(&self, pickup: Option<BranchId>, hold: HoldId) -> Option<usize> {
        self.of(pickup)
            .position(|row| row.hold == hold)
            .map(|index| index / ROWS_PER_PAGE + 1)
    }

    fn of(&self, pickup: Option<BranchId>) -> impl Iterator<Item = &TitleHold> {
        self.queue
            .iter()
            .filter(move |hold| pickup.is_none_or(|pickup| hold.pickup_id == pickup))
    }
}

/// A hold moved in the queue of its title (holds.md, items 55 to 58).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldMove {
    /// Which hold.
    pub hold: HoldId,
    /// The position the screen showed.
    pub from: u32,
    /// The position it gets.
    pub to: u32,
    /// Why, as the staff wrote it.
    pub reason: String,
}

impl HoldMove {
    /// The reason without the spaces around it.
    ///
    /// # Errors
    ///
    /// [`MoveReasonRefusal`] for an empty reason, or one over [`MAX_REASON_CHARS`].
    pub fn reason(&self) -> Result<&str, MoveReasonRefusal> {
        let reason = self.reason.trim();
        if reason.is_empty() {
            Err(MoveReasonRefusal::Missing)
        } else if reason.chars().count() > MAX_REASON_CHARS {
            Err(MoveReasonRefusal::TooLong)
        } else {
            Ok(reason)
        }
    }
}

/// Why the reason of a move is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MoveReasonRefusal {
    /// There is none.
    #[error("moving a hold needs a reason")]
    Missing,
    /// It is longer than [`MAX_REASON_CHARS`].
    #[error("the reason is longer than {MAX_REASON_CHARS} characters")]
    TooLong,
}

/// What a move did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldMoved {
    /// The hold's patron.
    pub patron: PatronId,
    /// The other holds whose position changed, by one each.
    pub passed: Vec<HoldId>,
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn title(id: i64, queued: u32, copies: u32, day: i8) -> QueuedTitle {
        QueuedTitle {
            instance: InstanceId(id),
            title: format!("Livro {id}"),
            author: None,
            queued,
            copies,
            oldest: date(2026, 12, day),
        }
    }

    #[test]
    fn titles_follow_the_order_asked_and_none_is_left_out() {
        let titles = vec![
            title(1, 4, 4, 9),
            title(2, 3, 1, 3),
            title(3, 1, 0, 20),
            title(4, 4, 2, 11),
        ];
        let order = |order| {
            titles_page(titles.clone(), order, 1)
                .rows
                .iter()
                .map(|title| title.instance.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(TitleOrder::Longest), [4, 1, 2, 3]);
        assert_eq!(order(TitleOrder::PerCopy), [3, 2, 4, 1]);
        assert_eq!(order(TitleOrder::Oldest), [2, 1, 4, 3]);
    }

    #[test]
    fn the_number_chosen_says_which_queues_are_long() {
        let read = |limit| QueuedTitles {
            titles: vec![title(1, 4, 4, 9), title(2, 3, 1, 3), title(3, 1, 0, 20)],
            long_past: HoldsPerItem::chosen(limit),
        };
        let long = |limit| {
            read(limit)
                .kept(true)
                .iter()
                .map(|title| title.instance.0)
                .collect::<Vec<_>>()
        };
        assert_eq!((long(3), read(3).long()), (vec![3], 1));
        assert_eq!((long(2), read(2).long()), (vec![2, 3], 2));
        assert_eq!(read(2).kept(false).len(), 3);
    }

    #[test]
    fn a_page_past_the_end_is_the_last_one() {
        let titles: Vec<_> = (1..=51).map(|id| title(id, 1, 1, 1)).collect();
        let last = titles_page(titles.clone(), TitleOrder::Longest, 9);
        assert_eq!((last.page, last.pages, last.total), (2, 2, 51));
        assert_eq!(last.rows.len(), 1);
        assert_eq!(titles_page(titles, TitleOrder::Longest, 0).page, 1);
        let none = titles_page(Vec::new(), TitleOrder::Longest, 1);
        assert_eq!((none.page, none.pages, none.total), (1, 1, 0));
    }

    fn hold(id: i64, position: u32, pickup: i64) -> TitleHold {
        TitleHold {
            hold: HoldId(id),
            patron: PatronId(id),
            surname: "Fictícia".to_owned(),
            first_name: None,
            placed_on: date(2026, 12, 1),
            pickup_id: BranchId(pickup),
            pickup: format!("Unidade {pickup}"),
            position,
            found: None,
            suspended: None,
            one_item: false,
            volume: None,
            barcode: None,
        }
    }

    #[test]
    fn one_pickup_branch_keeps_the_positions_of_the_whole_queue() {
        let queue = TitleQueue {
            title: "Livro".to_owned(),
            author: None,
            copies: Vec::new(),
            set_aside: Vec::new(),
            long_past: HoldsPerItem::chosen(3),
            queue: (1..=120)
                .map(|n| hold(i64::from(n), n, i64::from(2 - n % 2)))
                .collect(),
        };
        let second = queue.page(Some(BranchId(2)), 2);
        assert_eq!((second.total, second.pages, second.rows.len()), (60, 2, 10));
        assert_eq!(second.rows.first().map(|row| row.position), Some(102));
        assert_eq!(queue.page_with(None, HoldId(101)), Some(3));
        assert_eq!(queue.page_with(Some(BranchId(2)), HoldId(102)), Some(2));
        assert_eq!(queue.page_with(Some(BranchId(2)), HoldId(101)), None);
    }

    #[test]
    fn a_move_needs_a_reason_that_fits() {
        let with = |reason: &str| HoldMove {
            hold: HoldId(1),
            from: 2,
            to: 1,
            reason: reason.to_owned(),
        };
        assert_eq!(with(" prova amanhã ").reason(), Ok("prova amanhã"));
        assert_eq!(with(" \n ").reason(), Err(MoveReasonRefusal::Missing));
        let long = "á".repeat(MAX_REASON_CHARS);
        assert!(with(&long).reason().is_ok());
        assert_eq!(
            with(&format!("{long}á")).reason(),
            Err(MoveReasonRefusal::TooLong)
        );
    }
}
