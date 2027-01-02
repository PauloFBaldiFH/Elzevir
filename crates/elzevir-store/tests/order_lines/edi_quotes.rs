// SPDX-License-Identifier: GPL-3.0-or-later
//! A basket made of the quote of a vendor, through the real store
//! (docs/specs/acquisitions/edifact.md, items 58 to 68). Every code is invented.
#![expect(
    clippy::indexing_slicing,
    reason = "integration test: a mismatch fails the test"
)]

use elzevir_app::edi::{
    Asks, ConnectionDetails, Edi, EdiCommand, EdiError, EdiKind, EdiMessageId, EdiOutput,
    EdiRefusal, LibraryTerms, LineTrouble, Made, OrderNumber, OrdersBy, Picked, QuotedTitle,
    ReceivedFile, Standing,
};
use elzevir_app::matching::identifier_key;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::catalog::IdentifierKind;

use super::edi_orders::{for_real, make, taking, text};
use super::*;

/// What the library settled, with its Items made when `items_made` says.
pub(super) fn terms(items_made: ItemsMade) -> LibraryTerms {
    LibraryTerms {
        items_made,
        auto_barcode: AutoBarcode::Off,
        rounding: PriceRounding::Exact,
        item_status: ItemStatusChange::Available,
        today: TODAY,
        marc: elzevir_app::edi::SharedMarcTerms::default(),
    }
}

/// A file with one message of `kind`, number `number`, and these segments after its heading.
pub(super) fn file(
    (kind, code): (&str, &str),
    (number, test): (&str, bool),
    segments: &str,
) -> Vec<u8> {
    let mark = if test { "++++++1" } else { "" };
    let count = segments.matches('\'').count() + 4;
    format!(
        "UNB+UNOC:3+7890000000017:14+7890000000024:14+270110:1200+N{number}{mark}'\
         UNH+1+{kind}:D:96A:UN:EAN008'BGM+{code}+{number}+9'{segments}UNS+S'\
         UNT+{count}+1'UNZ+1+N{number}'"
    )
    .into_bytes()
}

pub(super) fn receive(library: &Library, actor: StaffId, bytes: Vec<u8>) -> EdiMessageId {
    let file = ReceivedFile::read("mensagem.edi", bytes).unwrap();
    match library.store.change_edi(actor, EdiCommand::Receive(file)) {
        Ok(EdiOutput::Received { kept, .. }) => kept[0],
        other => panic!("{other:?}"),
    }
}

/// A library whose vendor sends messages of `kind` and takes orders as `by` says, and who
/// reads them, orders and receives.
pub(super) fn trading(kind: EdiKind, by: OrdersBy) -> (Library, StaffId) {
    let (library, keeper, _) = taking(by);
    let kept = library.store.connections().unwrap().remove(0);
    let change = EdiCommand::Change {
        connection: kept.id,
        row_version: kept.row_version,
        details: ConnectionDetails {
            kinds: vec![kind],
            delivery_fund: Some(FundId(1)),
            ..kept.details
        },
    };
    library.store.change_edi(keeper, change).unwrap();
    let clerk = account(
        &library.store,
        "cotacoes",
        &[
            Permission::EdiMessages,
            Permission::Orders,
            Permission::ReceiveOrders,
        ],
    );
    let db = library.connection();
    db.execute_batch(
        "INSERT INTO circulation_policies (id, name) VALUES (30, 'Livro'), (31, 'Disco');
         INSERT INTO sublocations (id, branch_id, name) VALUES (5, 2, 'Sala de leitura');
         INSERT INTO rotations (id, name, starts_again, changes_home) VALUES (8, 'Ciranda', 1, 0);
         INSERT INTO rotation_stages (id, rotation_id, position, branch_id, days)
             VALUES (3, 8, 1, 2, 30);
         INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
             VALUES (4, 1, 'INF', 'inf', 'Infantil', 0, 'anyone', NULL);",
    )
    .unwrap();
    let key = identifier_key(IdentifierKind::Isbn, "9780000000026").unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, 10)",
        rusqlite::params![key.rule.code(), key.key],
    )
    .unwrap();
    (library, clerk)
}

/// A book of the catalog in three copies of two funds, one that is not there, and a line
/// with neither a number nor a title.
const LINES: &str = "RFF+ON:Compra de janeiro'CUX+2:USD:9'\
    LIN+1++9780000000026:EN'QTY+1:3'\
    GIR+001+LIV:LFN+NTE:LLO+Livro:LST+Sala de leitura:LSQ+869.3 I62:LSM'\
    GIR+002+LIV:LFN+NTE:LLO+Livro:LST+Sala de leitura:LSQ+869.3 I62:LSM'\
    GIR+003+INF:LFN+Norte:LLO+Livro:LST+Porao:LSQ+Ciranda:LRP'\
    FTX+LIN+++Capa dura'PRI+AAE:20.5'RFF+QLI:77/1'\
    LIN+2++9780000000033:EN'IMD+L+050+:::O livro inventado'IMD+L+010+:::Inventada'\
    QTY+1:1'GIR+001+XYZ:LFN+Lua:LLO'FTX+LNO+++Ver a sala'RFF+QLI:77/2'\
    LIN+3'QTY+1:1'";

fn make_basket(
    library: &Library,
    actor: StaffId,
    (message, row_version): (EdiMessageId, i64),
    picked: &Picked,
) -> Result<EdiOutput, EdiError> {
    let command = EdiCommand::MakeBasket {
        message,
        row_version,
        picked: picked.clone(),
        terms: terms(ItemsMade::Ordering),
    };
    library.store.change_edi(actor, command)
}

pub(super) fn refused(refusal: EdiRefusal) -> Result<EdiOutput, EdiError> {
    Err(EdiError::Refused(refusal))
}

pub(super) fn lines(picked: &[usize]) -> Picked {
    Picked {
        lines: picked.iter().copied().collect(),
        ..Picked::default()
    }
}

/// An Item of an order line: the line, the branch, the sublocation, the mark and the policy.
type OrderedItem = (i64, i64, Option<i64>, Option<String>, i64);

fn ordered_items(db: &Connection) -> Vec<OrderedItem> {
    db.prepare(
        "SELECT l.line_id, i.home_branch, i.sublocation_id, i.call_number, i.policy_id
         FROM order_line_items l JOIN items i ON i.id = l.item_id ORDER BY i.id",
    )
    .unwrap()
    .query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        ))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one quote followed from the page to the order, each step with what it leaves"
)]
fn a_quote_makes_a_basket_and_the_order_answers_it() {
    let by = OrdersBy {
        number: OrderNumber::Name,
        marks_answers: true,
        ..for_real()
    };
    let (library, clerk) = trading(EdiKind::Quote, by);
    let message = receive(
        &library,
        clerk,
        file(("QUOTES", "31C"), ("70", false), LINES),
    );
    let settled = terms(ItemsMade::Ordering);
    let seen = (library.store)
        .quote(message, clerk, &lines(&[]), &settled)
        .unwrap()
        .unwrap();
    assert_eq!(seen.name, "Compra de janeiro");
    assert_eq!(
        seen.asks,
        Asks {
            fund: true,
            branch: true,
            policy: true
        }
    );
    assert_eq!((seen.namesake, seen.bad_currency), (None, None));
    let [known, new, empty] = &seen.lines[..] else {
        panic!("{:?}", seen.lines)
    };
    assert_eq!(
        known.title,
        QuotedTitle::Found {
            instance: NOVEL,
            title: "Romance fictício".to_owned(),
            others: false
        }
    );
    let orders = known.orders.as_ref().unwrap();
    let funds: Vec<(&str, u16)> = (orders.iter())
        .map(|order| (&*order.fund_code, order.copies))
        .collect();
    assert_eq!(funds, [("LIV", 2), ("INF", 1)]);
    assert_eq!(known.unknown, ["Porao"]);
    assert_eq!(new.title, QuotedTitle::Made);
    assert_eq!(new.orders, Err(LineTrouble::NoBranch("Lua".to_owned())));
    assert_eq!(new.unknown, ["Lua", "XYZ"]);
    assert_eq!(empty.orders, Err(LineTrouble::NoTitle));

    let picked = Picked {
        fund: Some(FundId(1)),
        branch: Some(BranchId(1)),
        policy: Some(PolicyId(31)),
        ..lines(&[0, 1])
    };
    let made = make_basket(&library, clerk, (message, 1), &picked).unwrap();
    let EdiOutput::BasketMade {
        basket,
        lines: orders,
        records,
        made,
        ..
    } = made
    else {
        panic!("{made:?}")
    };
    assert_eq!((orders.len(), records.len(), made), (3, 2, 1));
    let stored = library.store.lines(basket).unwrap();
    let said: Vec<_> = (stored.iter())
        .map(|line| {
            (
                line.fund,
                line.terms.quantity,
                line.terms.list_price,
                line.terms.uncertain,
                &*line.terms.note,
                &*line.terms.vendor_note,
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (FundId(1), 2, amount("20.5"), false, "", "Capa dura"),
            (FundId(4), 1, amount("20.5"), false, "", "Capa dura"),
            (FundId(1), 1, amount("0"), true, "Ver a sala", ""),
        ]
    );
    assert!(stored.iter().all(|line| line.creator == Some(clerk)));
    assert_eq!(stored[2].title, "O livro inventado");
    let db = library.connection();
    let items = ordered_items(&db);
    let mark = || Some("869.3 I62".to_owned());
    assert_eq!(
        items,
        [
            (orders[0].0, 2, Some(5), mark(), 30),
            (orders[0].0, 2, Some(5), mark(), 30),
            (orders[1].0, 2, None, mark(), 30),
            (orders[2].0, 1, None, None, 31),
        ]
    );

    let on: (i64, i64, String) = db
        .query_row(
            "SELECT l.line_id, r.stage_id, r.since FROM rotation_items r
             JOIN order_line_items l ON l.item_id = r.item_id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(on, (orders[1].0, 3, TODAY.to_string()));

    let (kept, _) = library.store.message(message).unwrap().unwrap();
    assert!(kept.applied && kept.standing == Standing::Done, "{kept:?}");
    assert_eq!(kept.made, Some(Made::Basket(basket)));
    assert_eq!(
        make_basket(&library, clerk, (message, kept.row_version), &picked),
        refused(EdiRefusal::Applied)
    );

    the_order_says_what_the_vendor_called_it(library, clerk, basket);
}

/// The order of `basket` answers the quote, with the vendor's numbers (item 66).
fn the_order_says_what_the_vendor_called_it(
    mut library: Library,
    clerk: StaffId,
    basket: BasketId,
) {
    library.basket = basket;
    // The price of the second book is looked over before the basket is closed.
    library
        .connection()
        .execute_batch(
            "UPDATE order_lines SET uncertain = 0;
             UPDATE baskets SET closed_on = '2027-03-10', row_version = row_version + 1;
             UPDATE order_lines SET status = 'ordered';",
        )
        .unwrap();
    let (order, _) = make(&library, clerk, false).unwrap();
    let text = text(&library, order);
    assert!(text.contains("BGM+22V+"), "{text}");
    for reference in ["RFF+QLI:77/1'", "RFF+QLI:77/2'"] {
        assert!(text.contains(reference), "{reference} in {text}");
    }
}

#[test]
fn a_quote_that_cannot_be_ordered_whole_makes_nothing() {
    let (library, clerk) = trading(EdiKind::Quote, for_real());
    let quote = |number, test, segments| {
        receive(
            &library,
            clerk,
            file(("QUOTES", "31C"), (number, test), segments),
        )
    };
    let message = quote("80", false, LINES);
    let go = |message, picked: &Picked| make_basket(&library, clerk, (message, 1), picked);
    let trouble = |at, why| refused(EdiRefusal::LineInTrouble(at, why));
    assert_eq!(
        go(message, &lines(&[])),
        refused(EdiRefusal::NothingToApply)
    );
    assert_eq!(
        go(message, &lines(&[7])),
        refused(EdiRefusal::NothingToApply)
    );
    assert_eq!(
        go(message, &lines(&[0, 2])),
        trouble(3, LineTrouble::NoTitle)
    );
    assert_eq!(
        go(message, &lines(&[0, 1])),
        trouble(2, LineTrouble::NoBranch("Lua".to_owned()))
    );
    // A fund that nobody has, and one of a budget that is closed.
    for (fund, nothing) in [(9, true), (3, false)] {
        let picked = Picked {
            fund: Some(FundId(fund)),
            branch: Some(BranchId(1)),
            policy: Some(PolicyId(30)),
            ..lines(&[0, 1])
        };
        let why = go(message, &picked);
        if nothing {
            assert_eq!(why, trouble(2, LineTrouble::NoFund("XYZ".to_owned())));
        } else {
            let closed = EdiRefusal::OrderLine(2, LineChangeRefusal::FundClosed);
            assert_eq!(why, refused(closed));
        }
    }
    let test = quote("81", true, LINES);
    assert_eq!(go(test, &lines(&[0])), refused(EdiRefusal::IsTest));
    let euros = quote(
        "82",
        false,
        "CUX+2:EUR:9'LIN+1++9780000000026:EN'GIR+001+LIV:LFN'",
    );
    assert_eq!(
        go(euros, &lines(&[0])),
        refused(EdiRefusal::CurrencyNotOffered("EUR".to_owned()))
    );
    let differ = quote(
        "83",
        false,
        "LIN+1++9780000000026:EN'QTY+1:3'GIR+001+LIV:LFN'GIR+002+LIV:LFN'",
    );
    assert_eq!(
        go(differ, &lines(&[0])),
        trouble(
            1,
            LineTrouble::CopiesDiffer {
                said: 3,
                described: 2
            }
        )
    );

    let reader = account(&library.store, "leitura", &[Permission::EdiMessages]);
    assert_eq!(
        make_basket(&library, reader, (message, 1), &lines(&[0])),
        Err(EdiError::Denied)
    );
    let left: (i64, i64, i64, i64) = library
        .connection()
        .query_row(
            "SELECT (SELECT count(*) FROM baskets), (SELECT count(*) FROM order_lines),
                    (SELECT count(*) FROM instances), (SELECT count(*) FROM items)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(left, (1, 0, 1, 0), "only what was there before");
}
