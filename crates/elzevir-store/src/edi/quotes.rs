// SPDX-License-Identifier: GPL-3.0-or-later
//! Baskets of the quotes of vendors (docs/specs/acquisitions/edifact.md, items 58 to 68).
//! One plan is made of a quote, for its page to show and for the writer to follow.

use elzevir_app::baskets::{BasketCommand, BasketHeader, BasketId, BasketOutput};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::edi::{
    Asks, EdiKind, EdiMessage, EdiMessageId, EdiOutput, EdiRefusal, LibraryTerms, LineTrouble,
    OrderNumber, OrdersBy, Picked, QuoteLine, QuoteRead, QuoteSeen, QuotedLine, QuotedOrder,
    QuotedTitle, VendorRef,
};
use elzevir_app::matching::identifier_key;
use elzevir_app::order_line_items::{LineCopies, OrderItems, made_on_ordering};
use elzevir_app::order_lines::{FundCheck, LineCommand, LineId, LineOrder, LineOutput};
use elzevir_app::rotations::RotationId;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::{BasketDraft, MAX_BASKET_NAME};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::distribution::{BranchCopies, Distribution};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{LineDraft, MAX_QUANTITY};
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::codes::{self, CopyFound, Lacks};
use super::response::{applied, to_apply};
use super::{Failed, read, refused, storage};
use crate::cached::CachedStatements;
use crate::{CommandFailed, WriteTx};

/// An order line to make.
struct Order {
    fund: FundId,
    fund_code: String,
    copies: u16,
    /// The branches of the copies that say one.
    branches: Vec<BranchCopies>,
    /// The Items to make now; none when the basket makes them later.
    items: Vec<LineCopies>,
    /// The rotation each of them goes on.
    rotations: Vec<Option<RotationId>>,
}

/// What a line of a quote becomes.
struct Planned {
    title: Option<(InstanceId, String, bool)>,
    orders: Result<Vec<Order>, LineTrouble>,
    unknown: Vec<String>,
}

/// A quote, and what becomes of it.
struct Plan {
    name: String,
    asks: Asks,
    /// The currency it says, when the registry does not offer it.
    bad_currency: Option<String>,
    currency: Option<CurrencyCode>,
    lines: Vec<(QuoteLine, Planned)>,
}

/// The name a basket takes from a quote (item 59).
fn name(message: &EdiMessage, read: &QuoteRead, by: OrdersBy) -> String {
    let order = (read.order_number.as_deref()).filter(|_| by.number == OrderNumber::Name);
    let name = [
        order.unwrap_or_default(),
        &message.number,
        &message.file_name,
    ]
    .into_iter()
    .map(str::trim)
    .find(|name| !name.is_empty())
    .unwrap_or("EDIFACT");
    let printable = name.chars().filter(|one| !one.is_control());
    printable.take(MAX_BASKET_NAME).collect()
}

/// What is read once to plan every line.
struct Planner<'a> {
    db: &'a Connection,
    actor: Option<StaffId>,
    by: OrdersBy,
    picked: &'a Picked,
    picked_fund: Option<(FundId, String)>,
    terms: &'a LibraryTerms,
    /// Whether the basket makes its Items on ordering.
    makes_items: bool,
}

impl Planner<'_> {
    /// What `line` becomes, and what is asked for it.
    fn line(&self, line: &QuoteLine, asks: &mut Asks) -> rusqlite::Result<Planned> {
        let title = record_with(self.db, &line.numbers)?;
        let mut unknown = Vec::new();
        let orders = if title.is_none() && line.record.title.is_empty() {
            Err(LineTrouble::NoTitle)
        } else if title.is_none() && line.record.record().is_err() {
            Err(LineTrouble::BadRecord)
        } else if !(1..=MAX_QUANTITY).contains(&line.quantity) {
            Err(LineTrouble::BadQuantity(line.quantity))
        } else {
            self.orders(line, asks, &mut unknown)?
        };
        unknown.sort();
        unknown.dedup();
        Ok(Planned {
            title,
            orders,
            unknown,
        })
    }

    /// The order lines of `line`, one for each fund of its copies (item 62).
    fn orders(
        &self,
        line: &QuoteLine,
        asks: &mut Asks,
        unknown: &mut Vec<String>,
    ) -> rusqlite::Result<Result<Vec<Order>, LineTrouble>> {
        let copies = match &line.copies {
            Ok(copies) => copies,
            Err(described) => {
                return Ok(Err(LineTrouble::CopiesDiffer {
                    said: line.quantity,
                    described: *described,
                }));
            }
        };
        let (mut orders, mut trouble): (Vec<Order>, _) = (Vec::new(), None);
        for alike in copies.chunk_by(|one, next| one == next) {
            let Some(asked) = alike.first() else { continue };
            let fund = codes::fund(self.db, self.actor, &asked.fund)?;
            if fund.is_none() {
                asks.fund = true;
                unknown.extend((!asked.fund.is_empty()).then(|| asked.fund.clone()));
            }
            let copy = CopyFound::of(self.db, asked, self.by, self.picked.branch)?;
            unknown.extend(copy.unknown.iter().cloned());
            let item = if self.makes_items {
                let (branch, policy) = copy.lacks();
                asks.branch |= branch;
                asks.policy |= policy;
                match copy.item(self.picked, self.terms, None) {
                    Ok(item) => Some(item),
                    Err(lacks) => {
                        trouble = trouble.or(Some(match lacks {
                            Lacks::Branch => LineTrouble::NoBranch(asked.branch.clone()),
                            Lacks::Policy => LineTrouble::NoPolicy(asked.kind.clone()),
                        }));
                        None
                    }
                }
            } else {
                None
            };
            let Some((fund, code)) = fund.or_else(|| self.picked_fund.clone()) else {
                trouble = trouble.or_else(|| Some(LineTrouble::NoFund(asked.fund.clone())));
                continue;
            };
            let before = orders.iter().position(|order| order.fund == fund);
            let at = before.unwrap_or_else(|| {
                orders.push(Order {
                    fund,
                    fund_code: code,
                    copies: 0,
                    branches: Vec::new(),
                    items: Vec::new(),
                    rotations: Vec::new(),
                });
                orders.len() - 1
            });
            let Some(order) = orders.get_mut(at) else {
                continue;
            };
            let count = u16::try_from(alike.len()).unwrap_or(u16::MAX);
            order.copies = order.copies.saturating_add(count);
            add_branch(&mut order.branches, copy.branch, count);
            if let Some(item) = item {
                order.items.extend(std::iter::repeat_n(item, alike.len()));
                order
                    .rotations
                    .extend(std::iter::repeat_n(copy.rotation, alike.len()));
            }
        }
        Ok(trouble.map_or(Ok(orders), Err))
    }
}

/// Adds `copies` of `branch`, when they say one.
fn add_branch(branches: &mut Vec<BranchCopies>, branch: Option<BranchId>, copies: u16) {
    let Some(branch) = branch else { return };
    let before = Distribution::new(branches, MAX_QUANTITY).unwrap_or_default();
    let more = Distribution::new(&[BranchCopies { branch, copies }], MAX_QUANTITY);
    *branches = before.with(&more.unwrap_or_default()).shares().to_vec();
}

/// The oldest record with one of `numbers`, its title, and whether another has it too
/// (item 60).
fn record_with(
    db: &Connection,
    numbers: &[String],
) -> rusqlite::Result<Option<(InstanceId, String, bool)>> {
    for number in numbers {
        let found: Vec<i64> = match identifier_key(IdentifierKind::Isbn, number) {
            Some(key) => db
                .prepare_cached(
                    "SELECT DISTINCT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2
                     ORDER BY instance_id LIMIT 2",
                )?
                .query_map(params![key.rule.code(), key.key], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
            None => db
                .prepare_cached(
                    "SELECT DISTINCT instance_id FROM instance_identifiers
                     WHERE kind = ?1 AND value = ?2 ORDER BY instance_id LIMIT 2",
                )?
                .query_map(params![IdentifierKind::Ean.code(), number], |row| {
                    row.get(0)
                })?
                .collect::<rusqlite::Result<_>>()?,
        };
        if let Some(first) = found.first() {
            let title = db.query_row_cached(
                "SELECT w.title FROM instances i JOIN works w ON w.id = i.work_id WHERE i.id = ?1",
                [first],
                |row| row.get(0),
            )?;
            return Ok(Some((InstanceId(*first), title, found.len() > 1)));
        }
    }
    Ok(None)
}

/// What becomes of the quote `message`; `None` when its file no longer reads.
fn plan(
    db: &Connection,
    message: &EdiMessage,
    actor: Option<StaffId>,
    (picked, terms): (&Picked, &LibraryTerms),
) -> rusqlite::Result<Option<Plan>> {
    let file = read::file(db, message.id)?;
    let Some(quote) = file.and_then(|file| QuoteRead::of(&file.bytes, file.at)) else {
        return Ok(None);
    };
    let by = super::orders::by_of(db, message.connection)?;
    let picked_fund = match picked.fund {
        Some(fund) => codes::code_of_fund(db, fund)?.map(|code| (fund, code)),
        None => None,
    };
    let planner = Planner {
        db,
        actor,
        by,
        picked,
        picked_fund,
        terms,
        makes_items: made_on_ordering(None, terms.items_made, false),
    };
    let offered = quote.currency.is_empty() || codes::currency(db, &quote.currency)?.is_some();
    let mut asks = Asks::default();
    let name = name(message, &quote, by);
    let (currency, bad_currency) = if offered {
        (CurrencyCode::parse(&quote.currency).ok(), None)
    } else {
        (None, Some(quote.currency))
    };
    let mut lines = Vec::with_capacity(quote.lines.len());
    for line in quote.lines {
        let fate = planner.line(&line, &mut asks)?;
        lines.push((line, fate));
    }
    Ok(Some(Plan {
        name,
        asks,
        bad_currency,
        currency,
        lines,
    }))
}

/// What applying a quote does, for its page; `None` for another kind of message.
pub(super) fn seen(
    db: &Connection,
    id: EdiMessageId,
    actor: StaffId,
    settled: (&Picked, &LibraryTerms),
) -> rusqlite::Result<Option<QuoteSeen>> {
    let Some(message) = read::message(db, id)?.filter(|one| one.kind == EdiKind::Quote) else {
        return Ok(None);
    };
    let Some(plan) = plan(db, &message, Some(actor), settled)? else {
        return Ok(None);
    };
    let namesake = db
        .query_row_cached(
            "SELECT id FROM baskets WHERE vendor_id = ?1 AND name = ?2 COLLATE NAMES
             ORDER BY id LIMIT 1",
            params![message.vendor.0, plan.name],
            |row| row.get(0).map(BasketId),
        )
        .optional()?;
    Ok(Some(QuoteSeen {
        name: plan.name,
        asks: plan.asks,
        namesake,
        bad_currency: plan.bad_currency,
        lines: (plan.lines.into_iter())
            .map(|(_, line)| QuotedLine {
                title: match line.title {
                    Some((instance, title, others)) => QuotedTitle::Found {
                        instance,
                        title,
                        others,
                    },
                    None => QuotedTitle::Made,
                },
                orders: line.orders.map(|orders| {
                    (orders.into_iter())
                        .map(|order| QuotedOrder {
                            fund: order.fund,
                            fund_code: order.fund_code,
                            copies: order.copies,
                        })
                        .collect()
                }),
                unknown: line.unknown,
            })
            .collect(),
    }))
}

/// What a vendor charges, as the registry has it.
struct Usual {
    discount: Discount,
    tax_rate: TaxRate,
}

/// Makes a basket of a quote (items 58 to 68), whole or not at all.
///
/// Koha: `Koha::EDI::process_quote`, `quote_item`
pub(super) fn make_basket(
    tx: &WriteTx<'_>,
    read: (EdiMessageId, i64),
    picked: &Picked,
    terms: &LibraryTerms,
) -> Result<EdiOutput, Failed> {
    let db = tx.connection();
    let message = to_apply(db, read, EdiKind::Quote)?;
    let actor = tx.actor().map(StaffId);
    let plan = (plan(db, &message, actor, (picked, terms)).map_err(storage)?)
        .ok_or_else(|| refused(EdiRefusal::NothingToApply))?;
    if let Some(code) = plan.bad_currency {
        return Err(refused(EdiRefusal::CurrencyNotOffered(code)));
    }
    if (picked.lines.last()).is_none_or(|last| *last >= plan.lines.len()) {
        return Err(refused(EdiRefusal::NothingToApply));
    }
    let usual = {
        let vendor = crate::vendors::read_vendor(db, message.vendor).map_err(storage)?;
        let purchasing = vendor.map(|stored| stored.vendor.purchasing);
        let of = purchasing.as_ref();
        Usual {
            discount: of.and_then(|of| of.discount).unwrap_or(Discount::ZERO),
            tax_rate: of.and_then(|of| of.tax_rate).unwrap_or(TaxRate::ZERO),
        }
    };
    let basket = new_basket(tx, &message, &plan.name, terms)?;
    let (mut lines, mut records, mut made) = (Vec::new(), Vec::new(), 0);
    for (at, (line, planned)) in
        (plan.lines.into_iter().enumerate()).filter(|(at, _)| picked.lines.contains(at))
    {
        let trouble = |why| refused(EdiRefusal::LineInTrouble(at + 1, why));
        let orders = planned.orders.map_err(trouble)?;
        // A line before may have made the record.
        let mut instance = (record_with(db, &line.numbers).map_err(storage)?).map(|(id, ..)| id);
        for mut order in orders {
            let rotations = std::mem::take(&mut order.rotations);
            let what = of_line(&line, order, (&usual, plan.currency), terms);
            let command = match instance {
                Some(instance) => LineCommand::Add {
                    basket,
                    instance,
                    order: what,
                    rounding: terms.rounding,
                    today: terms.today,
                    suggestion: None,
                    subscription: None,
                    send: None,
                },
                None => LineCommand::AddWithRecord {
                    basket,
                    record: Box::new(
                        (line.record.record()).map_err(|_| trouble(LineTrouble::BadRecord))?,
                    ),
                    order: what,
                    rounding: terms.rounding,
                    today: terms.today,
                    suggestion: None,
                    send: None,
                },
            };
            let id = order_line(tx, at, &command)?;
            keep_ref(db, id, &line.vendor_ref).map_err(storage)?;
            rotate(db, id, &rotations, terms)?;
            lines.push(id);
            if instance.is_none() {
                made += 1;
                instance = record_of(db, id).map_err(storage)?;
            }
        }
        records.extend(instance);
    }
    applied(db, message.id).map_err(storage)?;
    db.execute_cached(
        "INSERT INTO edi_outcomes (message_id, basket_id) VALUES (?1, ?2)",
        params![message.id.0, basket.0],
    )
    .map_err(storage)?;
    Ok(EdiOutput::BasketMade {
        message: message.id,
        basket,
        lines,
        records,
        made,
    })
}

/// An open basket of the vendor, as the library makes them.
fn new_basket(
    tx: &WriteTx<'_>,
    message: &EdiMessage,
    name: &str,
    terms: &LibraryTerms,
) -> Result<BasketId, Failed> {
    let command = BasketCommand::Add {
        vendor: message.vendor,
        header: BasketHeader {
            basket: BasketDraft {
                name: name.to_owned(),
                ..BasketDraft::default()
            },
            contract: None,
        },
        today: terms.today,
        send: None,
    };
    match crate::baskets::apply(tx, &command) {
        Ok(WriteOutput::Baskets(BasketOutput::Saved { id, .. })) => Ok(id),
        Ok(_) => Err(refused(EdiRefusal::NothingToApply)),
        Err(CommandFailed::Rejected(WriteRefusal::Baskets(why))) => {
            Err(refused(EdiRefusal::Basket(why)))
        }
        Err(other) => Err(other),
    }
}

/// What is ordered for `order` of `line`: its prices, its notes and its Items (items 63 to
/// 65).
fn of_line(
    line: &QuoteLine,
    order: Order,
    (usual, currency): (&Usual, Option<CurrencyCode>),
    terms: &LibraryTerms,
) -> LineOrder {
    LineOrder {
        fund: order.fund,
        currency,
        terms: LineDraft {
            quantity: order.copies,
            list_price: line.price.or(line.unit).unwrap_or(Amount::ZERO),
            discount: usual.discount,
            tax_rate: usual.tax_rate,
            replacement: None,
            unit: line.unit,
            uncertain: line.price.or(line.unit).is_none(),
            note: line.note.clone(),
            vendor_note: line.vendor_note.clone(),
            delivery_on: None,
        },
        fund_check: FundCheck::Confirmed,
        items: OrderItems::Each {
            library: terms.items_made,
            copies: order.items,
        },
        branches: (!order.branches.is_empty()).then_some(order.branches),
    }
}

/// Adds the order line, of the line `at` of the message.
fn order_line(tx: &WriteTx<'_>, at: usize, command: &LineCommand) -> Result<LineId, Failed> {
    match crate::order_lines::apply(tx, command) {
        Ok(WriteOutput::OrderLines(LineOutput::Saved { id, .. })) => Ok(id),
        Ok(_) => Err(refused(EdiRefusal::NothingToApply)),
        Err(CommandFailed::Rejected(WriteRefusal::OrderLines(why))) => {
            Err(refused(EdiRefusal::OrderLine(at + 1, why)))
        }
        Err(other) => Err(other),
    }
}

/// Puts each Item of `line` on its rotation (item 63); they were made in this order.
fn rotate(
    db: &Connection,
    line: LineId,
    rotations: &[Option<RotationId>],
    terms: &LibraryTerms,
) -> Result<(), Failed> {
    if rotations.iter().all(Option::is_none) {
        return Ok(());
    }
    let items: Vec<i64> = db
        .prepare_cached("SELECT item_id FROM order_line_items WHERE line_id = ?1 ORDER BY item_id")
        .and_then(|mut query| query.query_map([line.0], |row| row.get(0))?.collect())
        .map_err(storage)?;
    for (item, rotation) in items.into_iter().zip(rotations) {
        if let Some(rotation) = rotation {
            crate::rotations::start(db, *rotation, item, terms.today)?;
        }
    }
    Ok(())
}

fn record_of(db: &Connection, line: LineId) -> rusqlite::Result<Option<InstanceId>> {
    db.query_row_cached(
        "SELECT instance_id FROM order_lines WHERE id = ?1",
        [line.0],
        |row| Ok(row.get::<_, Option<i64>>(0)?.map(InstanceId)),
    )
}

/// Keeps what the vendor calls a line (item 66).
pub(crate) fn keep_ref(db: &Connection, line: LineId, called: &VendorRef) -> rusqlite::Result<()> {
    if called.is_empty() {
        return Ok(());
    }
    db.execute_cached(
        "INSERT OR REPLACE INTO order_line_vendor_refs (line_id, qualifier, number, product)
         VALUES (?1, ?2, ?3, ?4)",
        params![line.0, called.qualifier, called.number, called.product],
    )?;
    Ok(())
}

/// What the vendor calls a line, if it calls it anything.
pub(super) fn ref_of(db: &Connection, line: LineId) -> rusqlite::Result<VendorRef> {
    let found = db
        .query_row_cached(
            "SELECT qualifier, number, product FROM order_line_vendor_refs WHERE line_id = ?1",
            [line.0],
            |row| {
                Ok(VendorRef {
                    qualifier: row.get(0)?,
                    number: row.get(1)?,
                    product: row.get(2)?,
                })
            },
        )
        .optional()?;
    Ok(found.unwrap_or_default())
}

/// Takes what the vendor calls a line to the one that it became in another basket.
pub(crate) fn copy_ref(db: &Connection, from: LineId, to: LineId) -> rusqlite::Result<()> {
    keep_ref(db, to, &ref_of(db, from)?)
}
