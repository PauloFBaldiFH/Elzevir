// SPDX-License-Identifier: GPL-3.0-or-later
//! The orders of baskets as EDIFACT files (docs/specs/acquisitions/edifact.md, items 37 to 48).

use elzevir_app::basket_groups::GroupId;
use elzevir_app::baskets::BasketId;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::edi::{
    BasketOrders, CopyKnown, CopyPlace, EdiConnectionId, EdiOrder, EdiOrderId, EdiOutput,
    EdiRefusal, GivenBy, GroupOrdered, LineFacts, OrderFacts, OrderFile, OrderNumber, OrdersBy,
    OrdersGo, OwnCode,
};
use elzevir_app::order_lines::StoredLine;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::{BranchId, IdentifierKind};
use jiff::Zoned;
use jiff::civil::DateTime;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, read, refused, storage};
use crate::cached::CachedStatements;
use crate::places::Coded;
use crate::{CommandFailed, WriteTx};

/// Migration 540: how orders go by a connection (items 37 and 38), and which
/// messages were applied to the orders (item 52). None at first.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "edi_messages",
        &[(
            "applied",
            "ALTER TABLE edi_messages ADD COLUMN applied INTEGER NOT NULL DEFAULT 0
             CHECK (applied IN (0, 1))",
        )],
    )?;
    crate::circulation_columns::add_missing_to(
        connection,
        "edi_connections",
        &[
            (
                "orders",
                "ALTER TABLE edi_connections ADD COLUMN orders TEXT NOT NULL DEFAULT 'no'
                 CHECK (orders IN ('no', 'test', 'real'))",
            ),
            (
                "order_number",
                "ALTER TABLE edi_connections ADD COLUMN order_number TEXT NOT NULL
                 DEFAULT 'basket' CHECK (order_number IN ('basket', 'name'))",
            ),
            (
                "copy_sequence",
                "ALTER TABLE edi_connections ADD COLUMN copy_sequence TEXT
                 CHECK (copy_sequence IN ('sublocation', 'collection'))",
            ),
            (
                "copy_sublocation",
                "ALTER TABLE edi_connections ADD COLUMN copy_sublocation TEXT
                 CHECK (copy_sublocation IN ('sublocation', 'collection'))",
            ),
        ],
    )
}

/// Migration 541: whether an order that answers a quote is marked so (item 66), and the fund
/// that pays the delivery of an invoice (item 70). Neither at first.
pub(crate) fn add_quote_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "edi_connections",
        &[
            (
                "marks_answers",
                "ALTER TABLE edi_connections ADD COLUMN marks_answers INTEGER NOT NULL DEFAULT 0
                 CHECK (marks_answers IN (0, 1))",
            ),
            (
                "delivery_fund_id",
                "ALTER TABLE edi_connections ADD COLUMN delivery_fund_id INTEGER
                 REFERENCES funds (id) ON DELETE SET NULL",
            ),
        ],
    )
}

/// How orders go by a connection.
pub(super) fn by_of(db: &Connection, connection: EdiConnectionId) -> rusqlite::Result<OrdersBy> {
    db.prepare_cached(
        "SELECT orders, order_number, copy_sequence, copy_sublocation, marks_answers
         FROM edi_connections WHERE id = ?1",
    )?
    .query_row([connection.0], |row| orders_by(row, 0))
}

/// How orders go by a connection, from its five columns from `first` on.
pub(super) fn orders_by(row: &Row<'_>, first: usize) -> rusqlite::Result<OrdersBy> {
    let place = |column: usize| -> rusqlite::Result<Option<CopyPlace>> {
        let text: Option<String> = row.get(column)?;
        text.map(|text| CopyPlace::of(&text).ok_or_else(|| read::unknown(column, &text)))
            .transpose()
    };
    let (go, number): (String, String) = (row.get(first)?, row.get(first + 1)?);
    Ok(OrdersBy {
        go: OrdersGo::of(&go).ok_or_else(|| read::unknown(first, &go))?,
        number: OrderNumber::of(&number).ok_or_else(|| read::unknown(first + 1, &number))?,
        sequence: place(first + 2)?,
        sublocation: place(first + 3)?,
        marks_answers: row.get(first + 4)?,
    })
}

/// A basket, and the connection that takes the orders of its vendor.
struct Found {
    facts: OrderFacts,
    connection: EdiConnectionId,
    vendor: i64,
    closed: bool,
    /// The files of the connection go by themselves (item 83).
    by_itself: bool,
}

/// What the order of `basket` is written from, without its lines; `None` when there is no such
/// basket, or no connection that is on takes the orders of its vendor.
fn found(db: &Connection, basket: BasketId) -> rusqlite::Result<Option<Found>> {
    db.prepare_cached(
        "SELECT b.name, b.vendor_note, b.vendor_id, b.closed_on IS NOT NULL, c.id, c.code,
                c.given_by, c.orders, c.order_number, c.copy_sequence, c.copy_sublocation,
                c.marks_answers, o.branch_id, o.code, o.given_by,
                c.folder IS NOT NULL
                    OR EXISTS (SELECT 1 FROM edi_servers s WHERE s.connection_id = c.id)
         FROM baskets b
         JOIN edi_connections c ON c.vendor_id = b.vendor_id AND c.orders <> 'no' AND c.is_on = 1
         LEFT JOIN edi_own_codes o ON o.code = coalesce(
             (SELECT code FROM edi_own_codes WHERE branch_id = b.billing_branch_id),
             (SELECT code FROM edi_own_codes WHERE branch_id IS NULL))
         WHERE b.id = ?1",
    )?
    .query_row([basket.0], |row| {
        let buyer: Option<String> = row.get(13)?;
        let buyer = match buyer {
            Some(code) => Some(OwnCode {
                branch: row.get::<_, Option<i64>>(12)?.map(BranchId),
                code,
                given_by: row.get(14)?,
            }),
            None => None,
        };
        let given_by: String = row.get(6)?;
        let given_by = GivenBy::of(&given_by).ok_or_else(|| read::unknown(6, &given_by))?;
        Ok(Found {
            facts: OrderFacts {
                basket,
                name: row.get(0)?,
                note: row.get(1)?,
                vendor: (row.get(5)?, given_by),
                by: orders_by(row, 7)?,
                buyer,
                lines: Vec::new(),
            },
            connection: EdiConnectionId(row.get(4)?),
            vendor: row.get(2)?,
            closed: row.get(3)?,
            by_itself: row.get(15)?,
        })
    })
    .optional()
}

/// The lines of `basket` that wait to be received whole (item 42).
fn lines(db: &Connection, basket: BasketId) -> rusqlite::Result<Vec<LineFacts>> {
    let delivery: Option<i64> = db
        .prepare_cached("SELECT delivery_branch_id FROM baskets WHERE id = ?1")?
        .query_row([basket.0], |row| row.get(0))?;
    (crate::order_lines::read_lines(db, basket)?.into_iter())
        .filter(|line| line.status == LineStatus::Ordered)
        .map(|line| facts_of(db, line, delivery))
        .collect()
}

fn facts_of(
    db: &Connection,
    line: StoredLine,
    delivery: Option<i64>,
) -> rusqlite::Result<LineFacts> {
    let copies = copies(db, &line, delivery)?;
    let kept = LineFacts {
        line: line.id.0,
        title: line.title,
        quantity: line.terms.quantity,
        fund: line.fund_code,
        note: line.terms.vendor_note,
        price: line.terms.list_price.millionths(),
        currency: line.currency.map(|currency| currency.as_str().to_owned()),
        copies,
        called: super::quotes::ref_of(db, line.id)?,
        ..LineFacts::default()
    };
    let Some(instance) = line.instance else {
        return Ok(kept);
    };
    db.prepare_cached(
        "SELECT (SELECT value FROM instance_identifiers
                 WHERE instance_id = i.id AND kind = ?2 ORDER BY position LIMIT 1),
                (SELECT value FROM instance_identifiers
                 WHERE instance_id = i.id AND kind = ?3 ORDER BY position LIMIT 1),
                (SELECT value FROM instance_identifiers
                 WHERE instance_id = i.id AND kind = ?4 ORDER BY position LIMIT 1),
                (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = i.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
                i.publisher, i.date
         FROM instances i WHERE i.id = ?1",
    )?
    .query_row(
        params![
            instance.0,
            IdentifierKind::Isbn.code(),
            IdentifierKind::Ean.code(),
            IdentifierKind::Issn.code()
        ],
        |row| {
            Ok(LineFacts {
                isbn: row.get(0)?,
                ean: row.get(1)?,
                issn: row.get(2)?,
                author: row.get(3)?,
                publisher: row.get(4)?,
                published: row.get(5)?,
                ..kept
            })
        },
    )
}

/// What is known of each copy of a line: of the Items it made, then of the branches it is
/// shared out among, then of the branch of delivery (item 43).
fn copies(
    db: &Connection,
    line: &StoredLine,
    delivery: Option<i64>,
) -> rusqlite::Result<Vec<CopyKnown>> {
    let quantity = usize::from(line.terms.quantity);
    let mut copies = db
        .prepare_cached(
            "SELECT i.home_branch, i.policy_id, i.sublocation_id, i.collection_id, i.call_number
             FROM order_line_items l JOIN items i ON i.id = l.item_id
             WHERE l.line_id = ?1 ORDER BY i.id",
        )?
        .query_map([line.id.0], |row| {
            Ok(CopyKnown {
                branch: code(db, Coded::Branch, row.get(0)?)?,
                kind: code(db, Coded::Policy, row.get(1)?)?,
                sublocation: code(db, Coded::Sublocation, row.get(2)?)?,
                collection: code(db, Coded::Collection, row.get(3)?)?,
                shelfmark: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let of_branch = |branch: Option<i64>| -> rusqlite::Result<CopyKnown> {
        Ok(CopyKnown {
            branch: code(db, Coded::Branch, branch)?,
            ..CopyKnown::default()
        })
    };
    for share in &line.branches {
        let left = quantity.saturating_sub(copies.len());
        let copy = of_branch(Some(share.branch.0))?;
        copies.extend(std::iter::repeat_n(copy, left.min(share.copies.into())));
    }
    copies.resize(quantity, of_branch(delivery)?);
    Ok(copies)
}

/// What a vendor is told of a branch, a kind of Item, a shelving place or a collection: its
/// code in Koha, which is the one in the tables of the vendor, or its name.
fn code(db: &Connection, coded: Coded, id: Option<i64>) -> rusqlite::Result<Option<String>> {
    let Some(id) = id else { return Ok(None) };
    let name = match coded {
        Coded::Branch => "SELECT name FROM branches WHERE id = ?1",
        Coded::Sublocation => "SELECT name FROM sublocations WHERE id = ?1",
        Coded::Collection => "SELECT name FROM collections WHERE id = ?1",
        Coded::Policy => "SELECT name FROM circulation_policies WHERE id = ?1",
    };
    let code: Option<String> = db
        .prepare_cached("SELECT min(code) FROM koha_codes WHERE kind = ?1 AND local_id = ?2")?
        .query_row(params![coded as i64, id], |row| row.get(0))?;
    if code.is_some() {
        return Ok(code);
    }
    db.prepare_cached(name)?
        .query_row([id], |row| row.get(0))
        .optional()
}

/// The moment an order was made, in the time of the library then.
pub(super) fn moment(row: &Row<'_>, column: usize) -> rusqlite::Result<DateTime> {
    let text: String = row.get(column)?;
    let moment = elzevir_domain::moment::stored(&text);
    Ok(moment.map_err(|_| read::unknown(column, &text))?.datetime())
}

/// The newest order of `basket`, when one made now would be the same.
fn same(
    db: &Connection,
    found: &Found,
) -> rusqlite::Result<Option<Result<(EdiOrderId, OrderFile), ()>>> {
    let newest = db
        .prepare_cached(
            "SELECT id, made_at, bytes, connection_id FROM edi_orders WHERE basket_id = ?1
             ORDER BY id DESC LIMIT 1",
        )?
        .query_row([found.facts.basket.0], |row| {
            let id = EdiOrderId(row.get(0)?);
            Ok((
                id,
                moment(row, 1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .optional()?;
    Ok(newest.map(|(id, at, bytes, connection)| {
        (found.facts.file(id, at).ok())
            .filter(|file| file.bytes == bytes && connection == found.connection.0)
            .map(|file| (id, file))
            .ok_or(())
    }))
}

/// Makes the order of each basket of a closed group, or of none (item 99).
///
/// Koha: `acqui/basketgroup.pl::generate_edifact_orders`
pub(super) fn order_group(
    tx: &WriteTx<'_>,
    group: GroupId,
    another: bool,
    at: &Zoned,
) -> Result<EdiOutput, Failed> {
    let db = tx.connection();
    let closed: Option<bool> = db
        .prepare_cached("SELECT closed FROM basket_groups WHERE id = ?1")
        .and_then(|mut query| query.query_row([group.0], |row| row.get(0)).optional())
        .map_err(storage)?;
    match closed {
        None => return Err(refused(EdiRefusal::UnknownGroup)),
        Some(false) => return Err(refused(EdiRefusal::GroupOpen)),
        Some(true) => {}
    }
    let baskets: Vec<BasketId> = db
        .prepare_cached(
            "SELECT basket_id FROM basket_group_baskets WHERE group_id = ?1 ORDER BY basket_id",
        )
        .and_then(|mut query| {
            query
                .query_map([group.0], |row| row.get(0).map(BasketId))?
                .collect()
        })
        .map_err(storage)?;
    if baskets.is_empty() {
        return Err(refused(EdiRefusal::NothingOrdered));
    }
    let mut made = Vec::new();
    for basket in baskets {
        let output = order(tx, basket, another, at).map_err(|failed| match failed {
            CommandFailed::Rejected(WriteRefusal::Edi(why)) => {
                refused(EdiRefusal::OfBasket(basket, Box::new(why)))
            }
            failed => failed,
        })?;
        if let EdiOutput::Ordered {
            again, unnumbered, ..
        } = output
        {
            made.push(GroupOrdered {
                basket,
                again,
                unnumbered,
            });
        }
    }
    Ok(EdiOutput::GroupOrdered(made))
}

/// Makes the order of `basket`, or finds the one that is the same (items 39, 40 and 46).
pub(super) fn order(
    tx: &WriteTx<'_>,
    basket: BasketId,
    another: bool,
    at: &Zoned,
) -> Result<EdiOutput, Failed> {
    let db = tx.connection();
    managed(tx, basket)?;
    let mut found = (found(db, basket).map_err(storage)?)
        .ok_or_else(|| refused(EdiRefusal::NoOrdersConnection))?;
    if !found.closed {
        return Err(refused(EdiRefusal::BasketOpen));
    }
    if found.facts.by.number == OrderNumber::Name
        && let Some(other) = namesake(db, &found).map_err(storage)?
    {
        return Err(refused(EdiRefusal::NameTaken(other)));
    }
    found.facts.lines = lines(db, basket).map_err(storage)?;
    match same(db, &found).map_err(storage)? {
        Some(Ok((order, file))) => {
            return Ok(EdiOutput::Ordered {
                basket,
                order,
                again: true,
                unnumbered: file.unnumbered,
            });
        }
        // What is wrong with the basket now is said first.
        Some(Err(())) if !another => {
            (found.facts.file(EdiOrderId(0), at.datetime())).map_err(refused)?;
            return Err(refused(EdiRefusal::OrderChanged));
        }
        Some(Err(())) | None => {}
    }
    db.execute_cached(
        "INSERT INTO edi_orders (connection_id, basket_id, number, is_test, made_at, bytes, by_itself)
         VALUES (?1, ?2, '', 0, ?3, x'', ?4)",
        params![found.connection.0, basket.0, at.to_string(), found.by_itself],
    )
    .map_err(storage)?;
    let order = EdiOrderId(db.last_insert_rowid());
    let file = found.facts.file(order, at.datetime()).map_err(refused)?;
    db.execute_cached(
        "UPDATE edi_orders SET number = ?2, is_test = ?3, bytes = ?4 WHERE id = ?1",
        params![order.0, file.number, file.test, file.bytes],
    )
    .map_err(storage)?;
    Ok(EdiOutput::Ordered {
        basket,
        order,
        again: false,
        unnumbered: file.unnumbered,
    })
}

/// The basket is there, and who asks may manage it.
fn managed(tx: &WriteTx<'_>, basket: BasketId) -> Result<(), Failed> {
    let db = tx.connection();
    let creator: Option<Option<i64>> = db
        .prepare_cached("SELECT creator_id FROM baskets WHERE id = ?1")
        .and_then(|mut query| query.query_row([basket.0], |row| row.get(0)).optional())
        .map_err(storage)?;
    let Some(creator) = creator else {
        return Err(refused(EdiRefusal::UnknownBasket));
    };
    match crate::baskets::Manager::read(db, tx.actor())? {
        Some(manager) if !manager.manages(db, basket, creator.map(StaffId))? => {
            Err(refused(EdiRefusal::NotYours))
        }
        Some(_) | None => Ok(()),
    }
}

/// Another basket of the vendor with the same name.
///
/// Koha: `Koha::EDI::create_edi_order` (`duplicate_po_number`)
fn namesake(db: &Connection, found: &Found) -> rusqlite::Result<Option<BasketId>> {
    db.prepare_cached(
        "SELECT id FROM baskets WHERE vendor_id = ?1 AND id <> ?2
             AND name = ?3 COLLATE NAMES ORDER BY id LIMIT 1",
    )?
    .query_row(
        params![found.vendor, found.facts.basket.0, found.facts.name],
        |row| row.get(0).map(BasketId),
    )
    .optional()
}

/// What the page of a basket says of its orders (items 39 and 46).
pub(super) fn of_basket(db: &Connection, basket: BasketId) -> rusqlite::Result<BasketOrders> {
    let made: Vec<EdiOrder> = db
        .prepare_cached(
            "SELECT id, number, is_test, made_at, by_itself, sent_at,
                    id = max(id) OVER () FROM edi_orders WHERE basket_id = ?1
             ORDER BY id DESC",
        )?
        .query_map([basket.0], |row| {
            Ok(EdiOrder {
                id: EdiOrderId(row.get(0)?),
                number: row.get(1)?,
                test: row.get(2)?,
                made_at: moment(row, 3)?,
                goes: super::exchange::goes(row, 4, row.get(6)?)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let Some(mut found) = found(db, basket)? else {
        return Ok(BasketOrders {
            by: None,
            made,
            changed: false,
        });
    };
    let changed = if made.is_empty() {
        false
    } else {
        found.facts.lines = lines(db, basket)?;
        matches!(same(db, &found)?, Some(Err(())))
    };
    Ok(BasketOrders {
        by: Some((found.connection, found.facts.by.go == OrdersGo::AsTest)),
        made,
        changed,
    })
}

/// The number and the bytes of an order of `basket`.
pub(super) fn file(
    db: &Connection,
    basket: BasketId,
    order: EdiOrderId,
) -> rusqlite::Result<Option<(String, Vec<u8>)>> {
    db.prepare_cached("SELECT number, bytes FROM edi_orders WHERE id = ?1 AND basket_id = ?2")?
        .query_row([order.0, basket.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
}
