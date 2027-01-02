// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.set_item_status` and `circ.change_status_name`: the lost, damaged and withdrawn
//! statuses of an Item, changed at the desk, and the names of their numbers
//! (docs/specs/circulation/lost-items.md, part a).

use elzevir_app::circulation_rules::{CirculationDeskError, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::desk_statuses::DeskStatusRule;
use elzevir_app::item_status::{
    ItemAtTheDesk, ItemStatusChange, ItemStatusChanged, ItemStatusDesk, ItemStatusLine,
    ItemStatusRefusal, NotCharged, StatusKind, StatusName, StatusNameChange, checked_change,
    checked_name,
};
use elzevir_domain::account::OverdueStatus;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::withdrawal::WithdrawalBlock;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{OverdueLoan, close_overdue};
use crate::circulation_rules::read_rules;
use crate::long_overdue::{charge_lost, charged_for_loss};
use crate::lost_credits::forgive_growing_fine;
use crate::lost_found::{FoundAt, found_by_rules, lost_on};
use crate::returns::{LoanEnd, close_loan};
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: ItemStatusRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::ItemStatus(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The columns of a status and its date. They come from this fixed list, never from data.
const fn columns(kind: StatusKind) -> (&'static str, &'static str) {
    match kind {
        StatusKind::Lost => ("lost", "lost_on"),
        StatusKind::Damaged => ("damaged", "damaged_on"),
        StatusKind::Withdrawn => ("withdrawn", "withdrawn_on"),
        StatusKind::NotForLoan => ("not_for_loan", "not_for_loan"),
        StatusKind::Restricted => ("restricted", "restricted"),
    }
}

/// Applies `circ.change_status_name` (item 2).
pub(crate) fn change_name(connection: &Connection, change: &StatusNameChange) -> Applied {
    match checked_name(change).map_err(refused)? {
        StatusNameChange::Set(name) => {
            let taken: bool = connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM item_status_names
                                    WHERE kind = ?1 AND label = ?2 AND number <> ?3)",
                    params![name.kind.code(), name.label, name.number],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            if taken {
                return Err(refused(ItemStatusRefusal::LabelTaken));
            }
            connection
                .execute(
                    "INSERT INTO item_status_names (kind, number, label) VALUES (?1, ?2, ?3)
                     ON CONFLICT (kind, number) DO UPDATE SET label = excluded.label",
                    params![name.kind.code(), name.number, name.label],
                )
                .map_err(storage)?;
        }
        StatusNameChange::Remove { kind, number } => {
            connection
                .execute(
                    "DELETE FROM item_status_names WHERE kind = ?1 AND number = ?2",
                    params![kind.code(), number],
                )
                .map_err(storage)?;
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::StatusNameChanged,
    ))
}

/// What the status change needs of the Item.
struct Item {
    current: i64,
    holding: BranchId,
    policy: PolicyId,
    replacement_price: Option<Money>,
    /// What it cost.
    price: Option<Money>,
}

/// Why losing the Item on `loan` charges no replacement, `None` when it charges one
/// (docs/specs/circulation/lost-items.md, item 4b). `typed` is what the desk says it is worth.
fn not_charged(
    connection: &Connection,
    loan: i64,
    item: &Item,
    typed: Option<Money>,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<NotCharged>> {
    if !policy.lost_items().charges {
        return Ok(Some(NotCharged::ByChoice));
    }
    if charged_for_loss(connection, loan)? {
        return Ok(Some(NotCharged::Already));
    }
    let known = crate::loss_charges::price(connection, item.policy, item.replacement_price)?;
    Ok(known.or(typed).is_none().then_some(NotCharged::NoPrice {
        bought_for: item.price.filter(|price| price.0 > 0),
    }))
}

fn find_item(
    connection: &Connection,
    item: ItemId,
    kind: StatusKind,
) -> rusqlite::Result<Option<Item>> {
    let (column, _) = columns(kind);
    connection
        .query_row(
            &format!(
                "SELECT {column}, holding_branch, policy_id, replacement_price_cents,
                        price_cents
                 FROM items WHERE id = ?1"
            ),
            [item.0],
            |row| {
                Ok(Item {
                    current: row.get(0)?,
                    holding: BranchId(row.get(1)?),
                    policy: PolicyId(row.get(2)?),
                    replacement_price: row.get::<_, Option<i64>>(3)?.map(Money),
                    price: row.get::<_, Option<i64>>(4)?.map(Money),
                })
            },
        )
        .optional()
}

/// Applies `circ.set_item_status` (items 3 to 8).
///
/// Koha: `catalogue/updateitem.pl`, `Koha::Item::store` and, for lost,
/// `C4::Circulation::LostItem` from `moredetail`.
pub(crate) fn set_status(
    connection: &Connection,
    change: &ItemStatusChange,
    policy: &CirculationPolicy,
) -> Applied {
    checked_change(change).map_err(refused)?;
    let item = find_item(connection, change.item, change.kind)
        .map_err(storage)?
        .ok_or_else(|| refused(ItemStatusRefusal::UnknownItem))?;
    if item.current != change.from {
        return Err(refused(ItemStatusRefusal::Stale));
    }
    let mut done = ItemStatusChanged::default();
    if change.to == change.from {
        return Ok(WriteOutput::Circulation(
            CirculationOutput::ItemStatusChanged(done),
        ));
    }
    if change.kind == StatusKind::Withdrawn
        && change.to != 0
        && let Some(found) =
            kept_from_withdrawal(connection, change.item, policy).map_err(storage)?
    {
        return Err(refused(ItemStatusRefusal::NotWithdrawn(found)));
    }
    let at = change.at.to_string();
    let (column, since) = columns(change.kind);
    let lost_on = lost_on(connection, change.item.0, &change.at).map_err(storage)?;
    // The moment is kept when the status goes from 0 to a number and cleared at 0
    // (Koha: the `*_on` columns of `Koha::Item::store`).
    connection
        .execute(
            &format!(
                "UPDATE items SET {column} = ?2,
                        {since} = CASE WHEN ?2 = 0 THEN NULL WHEN ?3 = 0 THEN ?4 ELSE {since} END,
                        row_version = row_version + 1
                 WHERE id = ?1"
            ),
            params![change.item.0, change.to, change.from, at],
        )
        .map_err(storage)?;
    if change.kind == StatusKind::Lost {
        lose(connection, change, &item, (&at, policy), &mut done).map_err(storage)?;
        if change.to == 0 {
            done.found = found_by_rules(
                connection,
                change.item.0,
                FoundAt::away(change.desk, lost_on),
                (&change.at, policy),
            )
            .map_err(storage)?;
        }
    } else if change.kind == StatusKind::Withdrawn {
        done.hold_back =
            crate::holds::put_back_out_of_use(connection, change.item, policy).map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::ItemStatusChanged(done),
    ))
}

/// What keeps `item` from being withdrawn, by the library's choice (item 6).
///
/// Koha: `Koha::Item::store`, with `items.onloan` and `get_transfer`.
pub(crate) fn kept_from_withdrawal(
    connection: &Connection,
    item: ItemId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<WithdrawalBlock>> {
    let (on_loan, in_transit) = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM items_out WHERE item_id = ?1),
                    EXISTS (SELECT 1 FROM transfers
                            WHERE item_id = ?1 AND arrived_at IS NULL)",
        )?
        .query_row([item.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(policy
        .block_withdrawing_when()
        .value
        .found(on_loan, in_transit))
}

/// What a batch change of the lost status does after the Item is written
/// (docs/specs/catalog/item-batches.md, item 16). Koha's `batch_update` calls `LostItem`
/// with `batchmod` only when the Item goes from 0 to lost, so a change from one lost
/// number to another does nothing more; going back to 0 finds the Item by the rules of
/// its branch, as `Koha::Item::store` does. `desk` is the branch of who changes the Items.
pub(crate) fn lost_in_batch(
    connection: &Connection,
    item: ItemId,
    (from, to): (i64, i64),
    (desk, lost_on): (Option<BranchId>, Option<Date>),
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<ItemStatusChanged> {
    let mut done = ItemStatusChanged::default();
    if from == 0 && to > 0 {
        let Some(found) = find_item(connection, item, StatusKind::Lost)? else {
            return Ok(done);
        };
        let change = ItemStatusChange {
            item,
            kind: StatusKind::Lost,
            from,
            to,
            desk,
            price: None,
            at: at.clone(),
        };
        lose(
            connection,
            &change,
            &found,
            (&at.to_string(), policy),
            &mut done,
        )?;
    } else if from > 0 && to == 0 {
        done.found = found_by_rules(
            connection,
            item.0,
            FoundAt::away(desk, lost_on),
            (at, policy),
        )?;
    }
    Ok(done)
}

/// What the desk giving up a claimed Item does after its status is written
/// (docs/specs/circulation/return-claims.md, item 11).
pub(crate) fn declare_lost(
    connection: &Connection,
    item: ItemId,
    desk: Option<BranchId>,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<ItemStatusChanged> {
    let mut done = ItemStatusChanged::default();
    if let Some(found) = find_item(connection, item, StatusKind::Lost)? {
        let change = ItemStatusChange {
            item,
            kind: StatusKind::Lost,
            from: found.current,
            to: found.current,
            desk,
            price: None,
            at: at.clone(),
        };
        lose(
            connection,
            &change,
            &found,
            (&at.to_string(), policy),
            &mut done,
        )?;
    }
    Ok(done)
}

/// What Koha's `LostItem` does when the desk changes the lost status (item 4): with a loan
/// and a status above 0, the fine stops, the patron is charged and the loan ends; the open
/// transfer is cancelled on any change, as `moredetail` calls `LostItem` on any change.
fn lose(
    connection: &Connection,
    change: &ItemStatusChange,
    item: &Item,
    (at, policy): (&str, &CirculationPolicy),
    done: &mut ItemStatusChanged,
) -> rusqlite::Result<()> {
    let loan: Option<(i64, PatronId)> = connection
        .query_row(
            "SELECT id, patron_id FROM loans WHERE item_id = ?1",
            [change.item.0],
            |row| Ok((row.get(0)?, PatronId(row.get(1)?))),
        )
        .optional()?;
    if let Some((loan, patron)) = loan.filter(|_| change.to > 0) {
        let of = (change.item.0, patron);
        let about = OverdueLoan {
            loan,
            patron,
            item: change.item.0,
            branch: crate::loan_branch::of_loss(connection, of, change.desk, policy)?,
        };
        let choices = policy.lost_items();
        if choices.forgives_fine {
            done.forgiven = forgive_growing_fine(connection, &about, change.desk, at)?;
        }
        close_overdue(connection, (&about).into(), OverdueStatus::Lost, at)?;
        done.not_charged = not_charged(connection, loan, item, change.price, policy)?;
        if choices.charges {
            let rules = read_rules(connection)?;
            // Only when neither the Item nor its policy has a price does the desk's count.
            let price =
                crate::loss_charges::price(connection, item.policy, item.replacement_price)?;
            done.charged = charge_lost(
                connection,
                &rules,
                &about,
                item.policy,
                price.or(change.price),
                at,
            )?;
        }
        let end = LoanEnd {
            returned: &change.at,
            now: &change.at,
            branch: item.holding,
            policy,
        };
        close_loan(connection, loan, &end)?;
        done.loan_ended = true;
    }
    if change.to > 0 {
        crate::return_claims::item_given_up(connection, change.item, at)?;
    }
    // Koha keeps the cancelled transfer with its reason (`ItemLost`); the Elzevir keeps no
    // cancelled transfers.
    done.transfer_cancelled = connection.execute(
        "DELETE FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
        [change.item.0],
    )? > 0;
    // A hold the Item no longer travels to, or is lost for, waits for an Item again (holds.md,
    // item 16b).
    if change.to > 0 || done.transfer_cancelled {
        done.hold_back = crate::holds::put_back(connection, change.item.0, None, policy)?.is_some();
    }
    Ok(())
}

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

fn moment(index: usize, text: Option<String>) -> rusqlite::Result<Option<Zoned>> {
    text.map(|text| {
        elzevir_domain::moment::stored(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into())
        })
    })
    .transpose()
}

impl ItemStatusDesk for ElzevirStore {
    fn status_names(&self) -> Result<Vec<StatusName>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT kind, number, label FROM item_status_names ORDER BY kind, number",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?;
                let mut names = Vec::new();
                for row in rows {
                    let (kind, number, label) = row?;
                    if let Some(kind) = StatusKind::from_code(&kind) {
                        names.push(StatusName {
                            kind,
                            number,
                            label,
                        });
                    }
                }
                names.sort_by_key(|name| (name.kind, name.number));
                Ok::<_, rusqlite::Error>(names)
            })
            .map_err(|error| unavailable(&error))
    }

    fn last_borrowers(
        &self,
        item: ItemId,
    ) -> Result<Vec<elzevir_app::item_status::LastBorrower>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::last_borrowers::of_item(c, item, &policy)
            })
            .map_err(|error| unavailable(&error))
    }

    fn desk_statuses(&self) -> Result<Vec<DeskStatusRule>, CirculationDeskError> {
        self.readers()
            .read(crate::desk_statuses::read)
            .map_err(|error| unavailable(&error))
    }

    fn no_renewals(&self) -> Result<Vec<elzevir_app::no_renewal::NoRenewal>, CirculationDeskError> {
        self.readers()
            .read(crate::no_renewal::read)
            .map_err(|error| unavailable(&error))
    }

    fn shelf_rules(
        &self,
    ) -> Result<Vec<elzevir_app::shelf_rules::ShelfRule>, CirculationDeskError> {
        self.readers()
            .read(crate::shelf_rules::read)
            .map_err(|error| unavailable(&error))
    }

    fn statuses_without_holds(&self) -> Result<Vec<i64>, CirculationDeskError> {
        self.readers()
            .read(crate::desk_statuses::without_holds)
            .map_err(|error| unavailable(&error))
    }

    fn statuses_read_here(&self) -> Result<Vec<i64>, CirculationDeskError> {
        self.readers()
            .read(crate::desk_statuses::read_here)
            .map_err(|error| unavailable(&error))
    }

    fn item_pieces(
        &self,
        item: ItemId,
    ) -> Result<Option<elzevir_app::kit_pieces::ItemPieces>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::kit_pieces::pieces_of_item(c, item))
            .map_err(|error| unavailable(&error))
    }

    fn incomplete_kits(
        &self,
        asked: elzevir_app::kit_pieces::KitsAsked,
    ) -> Result<elzevir_app::kit_pieces::IncompleteKits, CirculationDeskError> {
        self.readers()
            .read(|c| crate::kit_pieces::incomplete(c, asked))
            .map_err(|error| unavailable(&error))
    }

    fn item_at_the_desk(
        &self,
        barcode: &str,
    ) -> Result<Option<ItemAtTheDesk>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let found = c.query_row(
                    "SELECT i.id, i.barcode, n.title, i.call_number, i.holding_branch, b.name,
                            (SELECT o.due FROM items_out o WHERE o.item_id = i.id), i.lost, i.lost_on, i.damaged, i.damaged_on, i.withdrawn,
                            i.withdrawn_on, i.home_branch
                     FROM items i
                     JOIN instances n ON n.id = i.instance_id
                     JOIN branches b ON b.id = i.holding_branch
                     WHERE i.barcode = ?1",
                    [crate::policy::scanned_barcode(c, barcode)?],
                    |row| {
                        let line = |kind, number: usize| -> rusqlite::Result<ItemStatusLine> {
                            Ok(ItemStatusLine {
                                kind,
                                number: row.get(number)?,
                                since: moment(number + 1, row.get(number + 1)?)?,
                            })
                        };
                        Ok(ItemAtTheDesk {
                            item: ItemId(row.get(0)?),
                            barcode: row.get(1)?,
                            title: row.get(2)?,
                            call_number: row.get(3)?,
                            holding: BranchId(row.get(4)?),
                            home: BranchId(row.get(13)?),
                            holding_name: row.get(5)?,
                            due: moment(6, row.get(6)?)?,
                            statuses: vec![
                                line(StatusKind::Lost, 7)?,
                                line(StatusKind::Damaged, 9)?,
                                line(StatusKind::Withdrawn, 11)?,
                            ],
                            not_charged: None,
                        })
                    },
                )
                .optional()?;
                let Some(mut found) = found else {
                    return Ok(None);
                };
                let loan: Option<i64> = c
                    .query_row(
                        "SELECT id FROM loans WHERE item_id = ?1",
                        [found.item.0],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(loan) = loan
                    && let Some(item) = find_item(c, found.item, StatusKind::Lost)?
                {
                    let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                    found.not_charged = not_charged(c, loan, &item, None, &policy)?;
                }
                Ok::<_, rusqlite::Error>(Some(found))
            })
            .map_err(|error| unavailable(&error))
    }
}
