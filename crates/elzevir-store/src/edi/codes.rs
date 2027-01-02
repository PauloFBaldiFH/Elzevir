// SPDX-License-Identifier: GPL-3.0-or-later
//! What the codes in the messages of vendors stand for in the library
//! (docs/specs/acquisitions/edifact.md, items 62, 63 and 74).

use elzevir_app::edi::{CopyAsked, CopyPlace, LibraryTerms, OrdersBy, Picked};
use elzevir_app::item_list::MAX_FIELD_CHARS;
use elzevir_app::items::ItemFields;
use elzevir_app::order_line_items::LineCopies;
use elzevir_app::rotations::RotationId;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::fund::{FundCode, FundId};
use elzevir_domain::catalog::{BranchId, CollectionId, Money, PolicyId, SublocationId};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::places::Coded;

/// A copy with its codes looked up.
#[derive(Debug, Clone, Default)]
pub(super) struct CopyFound {
    /// The branch said; none when none was, or it is not known.
    pub(super) branch: Option<BranchId>,
    policy: Option<PolicyId>,
    sublocation: Option<SublocationId>,
    collection: Option<CollectionId>,
    shelfmark: Option<String>,
    /// The branch it is at, its number and its price, which only a MARC file says.
    holding: Option<BranchId>,
    number: Option<String>,
    price: Option<Amount>,
    /// The barcode the vendor put in it.
    pub(super) barcode: Option<String>,
    /// The rotation it goes on.
    pub(super) rotation: Option<RotationId>,
    /// What is not known, as it was written.
    pub(super) unknown: Vec<String>,
}

impl CopyFound {
    /// Looks up the codes of `asked`, with its places as `by` says of each. A place is looked
    /// up in the branch said, or else in `branch`.
    pub(super) fn of(
        db: &Connection,
        asked: &CopyAsked,
        by: OrdersBy,
        branch: Option<BranchId>,
    ) -> rusqlite::Result<Self> {
        let mut unknown = Vec::new();
        let mut known = |coded, within, text: &str| -> rusqlite::Result<Option<i64>> {
            if text.is_empty() {
                return Ok(None);
            }
            let id = id_of(db, coded, within, text)?;
            if id.is_none() {
                unknown.push(text.to_owned());
            }
            Ok(id)
        };
        let said = known(Coded::Branch, None, &asked.branch)?.map(BranchId);
        let holding = known(Coded::Branch, None, &asked.holding)?.map(BranchId);
        let policy = known(Coded::Policy, None, &asked.kind)?.map(PolicyId);
        let (mut sublocation, mut collection) = (None, None);
        if let Some(branch) = said.or(branch) {
            for (place, text) in [
                (by.sequence, &asked.sequence),
                (by.sublocation, &asked.sublocation),
            ] {
                match place {
                    Some(CopyPlace::Sublocation) => {
                        let id = known(Coded::Sublocation, Some(branch), text)?;
                        sublocation = sublocation.or(id.map(SublocationId));
                    }
                    Some(CopyPlace::Collection) => {
                        let id = known(Coded::Collection, Some(branch), text)?;
                        collection = collection.or(id.map(CollectionId));
                    }
                    None => {}
                }
            }
        }
        let rotation = match asked.rotation.as_str() {
            "" => None,
            name => crate::rotations::named(db, name)?,
        };
        if rotation.is_none() && !asked.rotation.is_empty() {
            unknown.push(asked.rotation.clone());
        }
        let some = |text: &str| {
            let text: String = text.trim().chars().take(MAX_FIELD_CHARS).collect();
            (!text.is_empty()).then_some(text)
        };
        Ok(Self {
            branch: said,
            policy,
            sublocation,
            collection,
            holding,
            number: some(&asked.number),
            price: asked.price,
            shelfmark: some(&asked.shelfmark),
            barcode: some(&asked.barcode),
            rotation,
            unknown,
        })
    }

    /// The Item to make of it, or what it lacks: with the branch and the kind picked when it
    /// has none of its own.
    pub(super) fn item(
        &self,
        picked: &Picked,
        terms: &LibraryTerms,
        barcode: Option<String>,
    ) -> Result<LineCopies, Lacks> {
        let branch = self.branch.or(picked.branch).ok_or(Lacks::Branch)?;
        let policy = self.policy.or(picked.policy).ok_or(Lacks::Policy)?;
        Ok(LineCopies {
            fields: ItemFields {
                barcode,
                inventory_number: None,
                home_branch: branch,
                holding_branch: self.holding.unwrap_or(branch),
                policy,
                call_number: self.shelfmark.clone(),
                location: self.sublocation,
                collection: self.collection,
                copy_number: self.number.clone(),
                price: self.price.map(|price| Money(price.cents())),
            },
            auto_barcode: terms.auto_barcode,
            acquired_on: terms.today,
        })
    }

    /// Whether it has no branch, and whether no kind, of its own.
    pub(super) const fn lacks(&self) -> (bool, bool) {
        (self.branch.is_none(), self.policy.is_none())
    }
}

/// What an Item cannot be made without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lacks {
    /// Its branch.
    Branch,
    /// Its kind.
    Policy,
}

/// What `text` stands for, by its code in Koha or else by its name, as it is written to a
/// vendor (item 43); a place only among those of its branch.
fn id_of(
    db: &Connection,
    coded: Coded,
    within: Option<BranchId>,
    text: &str,
) -> rusqlite::Result<Option<i64>> {
    let (by_code, by_name) = match coded {
        Coded::Branch => (
            "SELECT local_id FROM koha_codes
             WHERE kind = 1 AND code = ?1 COLLATE NOCASE AND ?2 IS NULL ORDER BY local_id LIMIT 1",
            "SELECT id FROM branches WHERE name = ?1 COLLATE NAMES AND ?2 IS NULL
             ORDER BY id LIMIT 1",
        ),
        Coded::Policy => (
            "SELECT local_id FROM koha_codes
             WHERE kind = 4 AND code = ?1 COLLATE NOCASE AND ?2 IS NULL ORDER BY local_id LIMIT 1",
            "SELECT id FROM circulation_policies WHERE name = ?1 COLLATE NAMES AND ?2 IS NULL
             ORDER BY id LIMIT 1",
        ),
        Coded::Sublocation => (
            "SELECT p.id FROM sublocations p JOIN koha_codes k ON k.kind = 2 AND k.local_id = p.id
             WHERE k.code = ?1 COLLATE NOCASE AND p.branch_id = ?2 ORDER BY p.id LIMIT 1",
            "SELECT id FROM sublocations WHERE name = ?1 COLLATE NAMES AND branch_id = ?2
             ORDER BY id LIMIT 1",
        ),
        Coded::Collection => (
            "SELECT p.id FROM collections p JOIN koha_codes k ON k.kind = 3 AND k.local_id = p.id
             WHERE k.code = ?1 COLLATE NOCASE AND p.branch_id = ?2 ORDER BY p.id LIMIT 1",
            "SELECT id FROM collections WHERE name = ?1 COLLATE NAMES AND branch_id = ?2
             ORDER BY id LIMIT 1",
        ),
    };
    for sql in [by_code, by_name] {
        let found = (db.prepare_cached(sql)?)
            .query_row(params![text, within.map(|branch| branch.0)], |row| {
                row.get(0)
            })
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The fund of `code` among those of the open budgets that `actor` may order from, in the
/// budget that began last, with its code; the command line may order from any.
///
/// Koha: `C4::Budgets::GetBudgetByCode`
pub(super) fn fund(
    db: &Connection,
    actor: Option<StaffId>,
    code: &str,
) -> rusqlite::Result<Option<(FundId, String)>> {
    let Ok(code) = FundCode::parse(code) else {
        return Ok(None);
    };
    let found: Vec<(FundId, String)> = db
        .prepare_cached(
            "SELECT f.id, f.code FROM funds f JOIN budgets b ON b.id = f.budget_id
             WHERE f.code_key = ?1 AND b.active AND NOT b.locked
             ORDER BY b.first_day DESC, b.id DESC",
        )?
        .query_map([code.key()], |row| Ok((FundId(row.get(0)?), row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (fund, code) in found {
        let may = match actor {
            Some(actor) => crate::funds::may_order_from(db, fund, actor)? == Some(true),
            None => true,
        };
        if may {
            return Ok(Some((fund, code)));
        }
    }
    Ok(None)
}

/// The code of the fund picked, when there is such a fund.
pub(super) fn code_of_fund(db: &Connection, fund: FundId) -> rusqlite::Result<Option<String>> {
    db.prepare_cached("SELECT code FROM funds WHERE id = ?1")?
        .query_row([fund.0], |row| row.get(0))
        .optional()
}

/// Whether the registry offers the currency `code` to lines (item 64), and whether it is the
/// library's own.
pub(super) fn currency(db: &Connection, code: &str) -> rusqlite::Result<Option<bool>> {
    db.query_row_cached(
        "SELECT state = 'active' FROM currencies WHERE code = ?1 AND state <> 'archived'",
        [code],
        |row| row.get(0),
    )
    .optional()
}
