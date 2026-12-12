// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's lists for the switch: `virtualshelves`, `virtualshelfcontents` and
//! `virtualshelfshares` read and fitted (docs/specs/opac/lists.md, items 30 to 36).
//!
//! Here each list gets its kind, a name that fits, a known sort, its titles without
//! repeats and its accepted shares; the writer finds the patrons and records the switch
//! brought, tells names apart within each account and counts what it could not find. The
//! report names lists only by count: a list's name says something about its owner.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::record_list::{ListName, ListSort, MAX_NAME};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// Whose a Koha list becomes (items 31 and 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaListOwner {
    /// A public list: a library list, published.
    Library,
    /// A private list: the list of the patron with this `borrowernumber`.
    Patron(u64),
}

/// A title of a Koha list (item 33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaListEntry {
    /// `biblionumber`.
    pub biblionumber: u64,
    /// `dateadded`, in seconds; `None` when the dump has no valid one.
    pub added_at: Option<i64>,
    /// `borrowernumber`, the patron who added it.
    pub added_by: Option<u64>,
}

/// An accepted share of a private Koha list (item 35).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaListShare {
    /// `borrowernumber`, the patron who accepted.
    pub borrowernumber: u64,
    /// `sharedate`, in seconds; `None` when the dump has no valid one.
    pub accepted_at: Option<i64>,
}

/// A Koha list, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaList {
    /// `shelfnumber`, kept at the edge.
    pub koha_id: u64,
    /// Whose it becomes.
    pub owner: KohaListOwner,
    /// `shelfname`, cut to 100 characters; the writer numbers it when the account has the
    /// name already (item 34).
    pub name: ListName,
    /// `sortfield`, title when unknown.
    pub sort: ListSort,
    /// `allow_change_from_others`, for a private list (item 32).
    pub sharees_change: bool,
    /// `created_on`, in seconds.
    pub created_at: Option<i64>,
    /// `lastmodified`, in seconds.
    pub changed_at: Option<i64>,
    /// Its titles, each once, in the dump's order.
    pub entries: Vec<KohaListEntry>,
    /// The patrons who accepted it, each once; always empty for a public list.
    pub shares: Vec<KohaListShare>,
}

/// What the writer did with one Koha list (items 30 and 32 to 35).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaListWritten {
    /// An earlier switch brought it; it stays as it is.
    Again,
    /// Its owner did not come or was anonymized, so it did not come either.
    OwnerMissing,
    /// It came.
    Brought(KohaListBrought),
}

/// A Koha list the switch brought, and what of it could not come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaListBrought {
    /// Its name was taken in its account and got a number.
    pub renamed: bool,
    /// Titles brought.
    pub entries: usize,
    /// Titles whose record did not come.
    pub records_missing: usize,
    /// Titles whose patron who added them did not come, brought without them.
    pub adders_missing: usize,
    /// Patrons it is shared with.
    pub shares: usize,
    /// Shares whose patron did not come.
    pub sharees_missing: usize,
    /// It holds more than 5,000 titles.
    pub over_entries: bool,
    /// Its owner now has more than 100 lists.
    pub over_lists: bool,
}

/// What reading the lists fitted or left out, by count (item 36).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListsRead {
    /// Lists read.
    pub lists: usize,
    /// Public lists, which become library lists.
    pub public: usize,
    /// Private lists without an owner, left out.
    pub ownerless: usize,
    /// Lists without a name, left out.
    pub nameless: usize,
    /// Names cut to 100 characters.
    pub names_cut: usize,
    /// Sorts Elzevir does not know, made title.
    pub sorts_unknown: usize,
    /// Titles read.
    pub entries: usize,
    /// Titles of a list that does not come, or listed twice, left out.
    pub entries_left: usize,
    /// Shares read.
    pub shares: usize,
    /// Invitations no one accepted, left out: their links point at Koha.
    pub invitations: usize,
    /// Shares of a public list, left out.
    pub public_shares: usize,
    /// Shares of a list that does not come, or repeated, left out.
    pub shares_left: usize,
}

/// A Koha `DATETIME`, in the library's zone, as seconds.
fn local(value: Option<String>, zone: &TimeZone) -> Option<i64> {
    let at: DateTime = value?.parse().ok()?;
    Some(at.to_zoned(zone.clone()).ok()?.timestamp().as_second())
}

/// A Koha `TIMESTAMP`, which `mysqldump` writes in UTC, as seconds.
fn utc(value: Option<String>) -> Option<i64> {
    let at: DateTime = value?.parse().ok()?;
    Some(at.to_zoned(TimeZone::UTC).ok()?.timestamp().as_second())
}

/// A Koha `sortfield`, as its list form offers them.
///
/// Koha: `virtualshelves/shelves.tt`, whose sorts are `title`, `author`, `copyrightdate`,
/// `itemcallnumber` and `dateadded`.
fn koha_sort(code: &str) -> Option<ListSort> {
    match code {
        "title" => Some(ListSort::Title),
        "author" => Some(ListSort::Author),
        "copyrightdate" => Some(ListSort::PublicationDate),
        "itemcallnumber" => Some(ListSort::CallNumber),
        "dateadded" => Some(ListSort::DateAdded),
        _ => None,
    }
}

/// The name cut to 100 characters, counting the cut; `None` without one.
fn fitted_name(row: &Row, read: &mut ListsRead) -> Option<ListName> {
    let name = text(row, "shelfname")?;
    let short: String = name.chars().take(MAX_NAME).collect();
    read.names_cut += usize::from(short.len() < name.len());
    ListName::parse(&short).ok()
}

/// One row of `virtualshelves`, or `None` when it does not come.
fn list(row: &Row, zone: &TimeZone, read: &mut ListsRead) -> Option<KohaList> {
    let koha_id = number(text(row, "shelfnumber").as_deref())?;
    read.lists += 1;
    let public = text(row, "public").is_some_and(|value| value != "0");
    let owner = if public {
        read.public += 1;
        KohaListOwner::Library
    } else if let Some(owner) = number(text(row, "owner").as_deref()) {
        KohaListOwner::Patron(owner)
    } else {
        read.ownerless += 1;
        return None;
    };
    let Some(name) = fitted_name(row, read) else {
        read.nameless += 1;
        return None;
    };
    let sort = text(row, "sortfield").map_or(Some(ListSort::Title), |code| koha_sort(&code));
    read.sorts_unknown += usize::from(sort.is_none());
    Some(KohaList {
        koha_id,
        owner,
        name,
        sort: sort.unwrap_or(ListSort::Title),
        sharees_change: !public
            && text(row, "allow_change_from_others").is_some_and(|value| value != "0"),
        created_at: local(text(row, "created_on"), zone),
        changed_at: utc(text(row, "lastmodified")),
        entries: Vec::new(),
        shares: Vec::new(),
    })
}

/// Reads the three tables into the plan, lists by Koha number (items 30 to 35).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut read = ListsRead::default();
    let mut lists: BTreeMap<u64, KohaList> = rows(Table::Lists)
        .iter()
        .filter_map(|row| list(row, zone, &mut read))
        .map(|list| (list.koha_id, list))
        .collect();
    let mut seen = BTreeSet::new();
    for row in rows(Table::ListEntries) {
        read.entries += 1;
        let shelf = number(text(row, "shelfnumber").as_deref());
        let biblionumber = number(text(row, "biblionumber").as_deref());
        let (Some(shelf), Some(biblionumber)) = (shelf, biblionumber) else {
            read.entries_left += 1;
            continue;
        };
        match lists.get_mut(&shelf) {
            Some(list) if seen.insert((shelf, biblionumber)) => list.entries.push(KohaListEntry {
                biblionumber,
                added_at: utc(text(row, "dateadded")),
                added_by: number(text(row, "borrowernumber").as_deref()),
            }),
            _ => read.entries_left += 1,
        }
    }
    shares(rows(Table::ListShares), zone, &mut lists, &mut read);
    plan.lists = lists.into_values().collect();
    plan.lists_read = read;
}

/// The accepted shares of private lists, by `id` (item 35).
fn shares(
    rows: &[Row],
    zone: &TimeZone,
    lists: &mut BTreeMap<u64, KohaList>,
    read: &mut ListsRead,
) {
    let mut ordered: Vec<(u64, &Row)> = rows
        .iter()
        .filter_map(|row| Some((number(text(row, "id").as_deref())?, row)))
        .collect();
    ordered.sort_by_key(|(id, _)| *id);
    read.shares += rows.len();
    read.shares_left += rows.len() - ordered.len();
    for (_, row) in ordered {
        let Some(borrowernumber) = number(text(row, "borrowernumber").as_deref()) else {
            // Koha: an invitation keeps `invitekey` until someone accepts it.
            read.invitations += 1;
            continue;
        };
        let shelf = number(text(row, "shelfnumber").as_deref());
        match shelf.and_then(|shelf| lists.get_mut(&shelf)) {
            Some(list) if list.owner == KohaListOwner::Library => read.public_shares += 1,
            Some(list)
                if list.owner != KohaListOwner::Patron(borrowernumber)
                    && !list
                        .shares
                        .iter()
                        .any(|share| share.borrowernumber == borrowernumber) =>
            {
                list.shares.push(KohaListShare {
                    borrowernumber,
                    accepted_at: local(text(row, "sharedate"), zone),
                });
            }
            _ => read.shares_left += 1,
        }
    }
}

#[cfg(test)]
mod tests;
