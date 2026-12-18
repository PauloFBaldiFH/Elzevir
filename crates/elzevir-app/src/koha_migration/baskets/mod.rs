// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's baskets and basket groups for the switch: `aqbasket`, `aqbasketusers` and
//! `aqbasketgroups` read and turned into what the writer adds
//! (docs/specs/acquisitions/orders.md, item 27).
//!
//! The plan keeps Koha's numbers and codes: the writer finds the vendor and the contract
//! through the vendors switch's keys, the branches through the switched branches and the
//! staff through their logins, and puts a basket in its group once the group is written.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::basket::{
    Basket, BasketDraft, ItemsMade, MAX_BASKET_NAME, MAX_BASKET_NOTE,
};
use elzevir_domain::acquisitions::basket_group::{
    BasketGroup, Delivery, GroupDraft, MAX_DELIVERY_COMMENT, MAX_DELIVERY_PLACE, MAX_GROUP_NAME,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};

#[cfg(test)]
mod tests;

/// A row of `aqbasket` as the dump has it, staff already as logins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaBasketRow {
    /// `basketno`, Koha's key.
    pub id: u64,
    /// `basketname`.
    pub name: Option<String>,
    /// `note`.
    pub note: Option<String>,
    /// `booksellernote`.
    pub vendor_note: Option<String>,
    /// `contractnumber`.
    pub contract: Option<u64>,
    /// `creationdate`.
    pub created: Option<Date>,
    /// `closedate`.
    pub closed: Option<Date>,
    /// `booksellerid`.
    pub vendor: Option<u64>,
    /// The login of `authorisedby`, when the switch brings that staff account.
    pub creator: Option<String>,
    /// The logins of its `aqbasketusers`, when the switch brings their accounts.
    pub users: BTreeSet<String>,
    /// Creator and users named whose staff account the switch does not bring.
    pub staff_missing: usize,
    /// `basketgroupid`.
    pub group: Option<u64>,
    /// `billingplace`, a branch code.
    pub billing: Option<String>,
    /// `deliveryplace`, a branch code.
    pub delivery: Option<String>,
    /// `branch`, the managing branch's code.
    pub managing: Option<String>,
    /// `is_standing`.
    pub standing: bool,
    /// `create_items`, as written.
    pub items_made: Option<String>,
}

/// A row of `aqbasketgroups` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaBasketGroupRow {
    /// `id`, Koha's key.
    pub id: u64,
    /// `name`.
    pub name: Option<String>,
    /// `closed`.
    pub closed: bool,
    /// `booksellerid`.
    pub vendor: Option<u64>,
    /// `deliveryplace`, a branch code.
    pub delivery: Option<String>,
    /// `freedeliveryplace`, a place typed out.
    pub free_delivery: Option<String>,
    /// `deliverycomment`.
    pub comment: Option<String>,
    /// `billingplace`, a branch code.
    pub billing: Option<String>,
}

/// A Koha basket, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBasket {
    /// Koha's `basketno`, kept at the edge.
    pub koha_id: u64,
    /// Koha's number of its vendor; the writer finds the switched vendor.
    pub vendor: u64,
    /// The basket, without branches, which the writer fills in.
    pub basket: Basket,
    /// Koha's code of the branch that pays.
    pub billing: Option<String>,
    /// Koha's code of the branch the Items go to.
    pub delivery: Option<String>,
    /// Koha's code of the branch that manages it.
    pub managing: Option<String>,
    /// Koha's number of its contract.
    pub contract: Option<u64>,
    /// The day it was created.
    pub created_on: Date,
    /// The day it was closed, if it was.
    pub closed_on: Option<Date>,
    /// The login of who created it.
    pub creator: Option<String>,
    /// The logins of its users.
    pub users: BTreeSet<String>,
    /// Koha's number of its group.
    pub group: Option<u64>,
}

/// A Koha basket group, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBasketGroup {
    /// Koha's `id`, kept at the edge.
    pub koha_id: u64,
    /// Koha's number of its vendor.
    pub vendor: u64,
    /// The group, without branches, which the writer fills in.
    pub group: BasketGroup,
    /// Koha's code of the branch billed.
    pub billing: Option<String>,
    /// Koha's code of the delivery branch.
    pub delivery: Option<String>,
    /// Whether it is closed.
    pub closed: bool,
}

/// Baskets and groups for one write: the groups come before the baskets that name them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBasketsBatch {
    /// The groups, by Koha number.
    pub groups: Vec<KohaBasketGroup>,
    /// The baskets, by Koha number.
    pub baskets: Vec<KohaBasket>,
}

/// Why a Koha basket does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BasketLeftOut {
    /// It names no vendor.
    NoVendor,
    /// It has no creation day and no closing day.
    NoDay,
    /// A field the Elzevir cannot keep even after fitting it.
    Unreadable,
}

/// What reading the baskets found, for the report (item 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketsRead {
    /// Baskets that do not come, by Koha number.
    pub baskets_left: Vec<(u64, BasketLeftOut)>,
    /// Groups that name no vendor or cannot be kept, by Koha number.
    pub groups_left: Vec<u64>,
    /// Baskets and groups without a name, given their Koha number.
    pub named_by_number: usize,
    /// Names, notes, places and comments cut to what the Elzevir keeps.
    pub texts_cut: usize,
    /// Baskets without a creation day, given their closing day.
    pub created_on_closing: usize,
    /// Baskets whose `create_items` the Elzevir does not know, given the library's
    /// default.
    pub moments_unknown: usize,
    /// Creators and users named whose staff account the switch does not bring.
    pub staff_missing: usize,
}

/// Whether a flag column is set; NULL is not.
fn flag(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// The staff logins the switch brings, by Koha `borrowernumber`.
fn staff_logins(tables: &BTreeMap<Table, Vec<Row>>, plan: &KohaPlan) -> BTreeMap<u64, String> {
    let logins: BTreeSet<&str> = plan
        .staff_accounts
        .accounts
        .iter()
        .map(|account| account.login.as_str())
        .collect();
    tables
        .get(&Table::Borrowers)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|row| {
            let login = text(row, "userid").filter(|login| logins.contains(login.as_str()))?;
            Some((number(text(row, "borrowernumber").as_deref())?, login))
        })
        .collect()
}

/// Reads the basket tables into the plan, after the staff (item 27).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let staff = staff_logins(tables, plan);
    let mut users: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for row in rows(Table::BasketUsers) {
        let basket = number(text(row, "basketno").as_deref());
        let borrower = number(text(row, "borrowernumber").as_deref());
        if let (Some(basket), Some(borrower)) = (basket, borrower) {
            users.entry(basket).or_default().push(borrower);
        }
    }
    for row in rows(Table::Baskets) {
        let Some(id) = number(text(row, "basketno").as_deref()) else {
            continue;
        };
        let mut koha = KohaBasketRow {
            id,
            name: text(row, "basketname"),
            note: text(row, "note"),
            vendor_note: text(row, "booksellernote"),
            contract: number(text(row, "contractnumber").as_deref()),
            created: date(text(row, "creationdate").as_deref()),
            closed: date(text(row, "closedate").as_deref()),
            vendor: number(text(row, "booksellerid").as_deref()),
            group: number(text(row, "basketgroupid").as_deref()),
            billing: text(row, "billingplace"),
            delivery: text(row, "deliveryplace"),
            managing: text(row, "branch"),
            standing: flag(row, "is_standing"),
            items_made: text(row, "create_items"),
            ..KohaBasketRow::default()
        };
        let mut login = |borrower: u64| {
            let found = staff.get(&borrower).cloned();
            koha.staff_missing += usize::from(found.is_none());
            found
        };
        koha.creator = number(text(row, "authorisedby").as_deref()).and_then(&mut login);
        koha.users = users
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|borrower| login(*borrower))
            .collect();
        plan.baskets.push(koha);
    }
    for row in rows(Table::BasketGroups) {
        let Some(id) = number(text(row, "id").as_deref()) else {
            continue;
        };
        plan.basket_groups.push(KohaBasketGroupRow {
            id,
            name: text(row, "name"),
            closed: flag(row, "closed"),
            vendor: number(text(row, "booksellerid").as_deref()),
            delivery: text(row, "deliveryplace"),
            free_delivery: text(row, "freedeliveryplace"),
            comment: text(row, "deliverycomment"),
            billing: text(row, "billingplace"),
        });
    }
    plan.baskets.sort_by_key(|row| row.id);
    plan.basket_groups.sort_by_key(|row| row.id);
}

/// `text` with control characters turned to spaces and cut to `limit` characters, and
/// whether it was cut. `keep_lines` keeps line breaks, which notes may hold.
fn fitted(text: &str, limit: usize, keep_lines: bool, read: &mut BasketsRead) -> String {
    let clean: String = text
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() && !(keep_lines && (c == '\n' || c == '\r' || c == '\t')) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let cut: String = clean.chars().take(limit).collect();
    read.texts_cut += usize::from(cut.len() < clean.len());
    cut.trim().to_owned()
}

/// A name, or "`fallback` `id`" when there is none.
fn name_of(
    name: Option<&str>,
    limit: usize,
    fallback: &str,
    id: u64,
    read: &mut BasketsRead,
) -> String {
    let name = name.map(|name| fitted(name, limit, false, read));
    match name {
        Some(name) if !name.is_empty() => name,
        _ => {
            read.named_by_number += 1;
            format!("{fallback} {id}")
        }
    }
}

impl KohaPlan {
    /// The basket groups and baskets that come, and what was left out or changed
    /// (item 27).
    #[must_use]
    pub fn baskets_batch(&self) -> (KohaBasketsBatch, BasketsRead) {
        let mut read = BasketsRead {
            staff_missing: self.baskets.iter().map(|row| row.staff_missing).sum(),
            ..BasketsRead::default()
        };
        let mut batch = KohaBasketsBatch::default();
        for row in &self.basket_groups {
            match group(row, &mut read) {
                Some(group) => batch.groups.push(group),
                None => read.groups_left.push(row.id),
            }
        }
        for row in &self.baskets {
            match basket(row, &mut read) {
                Ok(basket) => batch.baskets.push(basket),
                Err(why) => read.baskets_left.push((row.id, why)),
            }
        }
        (batch, read)
    }
}

/// A Koha basket group as the Elzevir keeps it; `None` without a vendor.
fn group(row: &KohaBasketGroupRow, read: &mut BasketsRead) -> Option<KohaBasketGroup> {
    let vendor = row.vendor?;
    let name = name_of(row.name.as_deref(), MAX_GROUP_NAME, "Group", row.id, read);
    // Koha's form keeps a branch or a place typed out; a branch wins when both are set.
    let delivery = match (&row.delivery, &row.free_delivery) {
        (None, Some(place)) => Delivery::Place(fitted(place, MAX_DELIVERY_PLACE, true, read)),
        _ => Delivery::Unsaid,
    };
    let comment = row
        .comment
        .as_deref()
        .map(|comment| fitted(comment, MAX_DELIVERY_COMMENT, false, read))
        .unwrap_or_default();
    let draft = GroupDraft {
        name,
        billing_branch: None,
        delivery,
        delivery_comment: comment,
    };
    // Fitted, every field passes the checks.
    let group = draft.checked().ok()?;
    Some(KohaBasketGroup {
        koha_id: row.id,
        vendor,
        group,
        billing: row.billing.clone(),
        delivery: row.delivery.clone(),
        closed: row.closed,
    })
}

/// A Koha basket as the Elzevir keeps it.
fn basket(row: &KohaBasketRow, read: &mut BasketsRead) -> Result<KohaBasket, BasketLeftOut> {
    let vendor = row.vendor.ok_or(BasketLeftOut::NoVendor)?;
    let created_on = match (row.created, row.closed) {
        (Some(created), _) => created,
        (None, Some(closed)) => {
            read.created_on_closing += 1;
            closed
        }
        (None, None) => return Err(BasketLeftOut::NoDay),
    };
    let items_made = row.items_made.as_deref().and_then(|name| {
        let made = ItemsMade::from_name(name);
        read.moments_unknown += usize::from(made.is_none());
        made
    });
    let note = |text: Option<&str>, read: &mut BasketsRead| {
        text.map(|text| fitted(text, MAX_BASKET_NOTE, true, read))
            .unwrap_or_default()
    };
    let draft = BasketDraft {
        name: name_of(row.name.as_deref(), MAX_BASKET_NAME, "Basket", row.id, read),
        note: note(row.note.as_deref(), read),
        vendor_note: note(row.vendor_note.as_deref(), read),
        billing_branch: None,
        delivery_branch: None,
        managing_branch: None,
        standing: row.standing,
        items_made,
    };
    // Fitted, every field passes the checks.
    let basket = draft.checked().map_err(|_| BasketLeftOut::Unreadable)?;
    Ok(KohaBasket {
        koha_id: row.id,
        vendor,
        basket,
        billing: row.billing.clone(),
        delivery: row.delivery.clone(),
        managing: row.managing.clone(),
        contract: row.contract,
        created_on,
        closed_on: row.closed,
        creator: row.creator.clone(),
        users: row.users.clone(),
        group: row.group,
    })
}
