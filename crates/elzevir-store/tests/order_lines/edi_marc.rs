// SPDX-License-Identifier: GPL-3.0-or-later
//! MARC files of orders, which come as the quotes of a vendor
//! (docs/specs/acquisitions/order-files.md). Every file and every code is invented.
#![expect(
    clippy::indexing_slicing,
    reason = "integration test: a mismatch fails the test"
)]

use std::collections::BTreeSet;

use elzevir_app::edi::{
    Edi, EdiCommand, EdiConnectionId, EdiError, EdiKind, EdiMessageId, EdiOutput, EdiRefusal,
    FindsBy, LibraryTerms, LineTrouble, MarcTerms, OrderRule, OrderRuleId, Picked, QuoteSeen,
    QuotedTitle, ReceivedFile, RecordTrouble, SharedMarcTerms, WhyLeftOut,
};
use elzevir_app::matching::identifier_key;
use elzevir_app::order_file::MarcOrderMapping;
use elzevir_domain::catalog::IdentifierKind;

use super::edi_orders::for_real;
use super::edi_quotes::{lines, refused, terms, trading};
use super::*;

/// The file that the test Koha took, and what it made of it
/// (`tools/koha-parity/orders_marc_cron.pl`).
const FILE: &str = include_str!("../../../elzevir-app/tests/data/koha-marc-order.xml");
const ORACLE: &str = include_str!("../../../elzevir-app/tests/data/koha-marc-cron-oracle.tsv");
const CONNECTION: EdiConnectionId = EdiConnectionId(1);

/// The two preferences of the recording.
fn mapping() -> MarcOrderMapping {
    serde_json::from_value(serde_json::json!({
        "price": "947$a|947$c", "replacement_price": "947$r", "quantity": "969$q",
        "fund": "947$f", "discount": "947$d",
        "items": {
            "home_branch": "975$a", "holding_branch": "975$b", "policy": "975$y",
            "location": "975$c", "collection": "975$8", "call_number": "975$o",
            "barcode": "975$x", "copy_number": "975$t", "price": "975$p",
            "quantity": "975$q", "fund": "975$f",
        },
    }))
    .unwrap()
}

fn settled() -> LibraryTerms {
    LibraryTerms {
        marc: SharedMarcTerms::new(MarcTerms {
            mapping: mapping(),
            mark: DecimalMark::Point,
        }),
        ..terms(ItemsMade::Ordering)
    }
}

/// The records `wanted` of the file, by their place in it.
fn records(wanted: &[usize]) -> String {
    let (start, rest) = FILE.split_at(FILE.find("  <record>").unwrap());
    let all: Vec<&str> = rest.split_inclusive("</record>").collect();
    let wanted: String = wanted.iter().map(|at| all[*at]).collect();
    format!("{start}{wanted}</collection>")
}

fn trades() -> (Library, StaffId, StaffId) {
    let (library, clerk) = trading(EdiKind::Quote, for_real());
    library
        .connection()
        .execute_batch(
            "UPDATE vendor_purchasing SET list_currency = NULL, list_includes_tax = 0,
                 discount = 100000, tax_rate = 500;
             INSERT INTO branches (id, name) VALUES (6, 'BIBA'), (7, 'BIBB');
             UPDATE circulation_policies SET name = 'LIVRO' WHERE name = 'Livro';
             INSERT INTO sublocations (id, branch_id, name) VALUES (60, 6, 'ACERVO');
             INSERT INTO collections (id, branch_id, name) VALUES (60, 6, 'FICT');",
        )
        .unwrap();
    let keeper = account(
        &library.store,
        "regras",
        &[Permission::EdiConnections, Permission::System],
    );
    (library, clerk, keeper)
}

fn send(
    library: &Library,
    clerk: StaffId,
    name: &str,
    text: String,
) -> Result<EdiOutput, EdiError> {
    let file = ReceivedFile::of_marc(name, text.into_bytes(), CONNECTION).unwrap();
    library.store.change_edi(clerk, EdiCommand::Receive(file))
}

fn receive(library: &Library, clerk: StaffId, name: &str, text: String) -> EdiMessageId {
    match send(library, clerk, name, text) {
        Ok(EdiOutput::Received { kept, .. }) => kept[0],
        other => panic!("{other:?}"),
    }
}

fn say(library: &Library, keeper: StaffId, id: Option<i64>, says: OrderRule) {
    let connection = library.store.connections().unwrap().remove(0);
    let command = EdiCommand::SetRule {
        connection: connection.id,
        row_version: connection.row_version,
        rule: id.map(OrderRuleId),
        says,
    };
    library.store.change_edi(keeper, command).unwrap();
}

fn rule(description: &str) -> OrderRule {
    OrderRule {
        description: description.to_owned(),
        fund: Some(FundId(1)),
        ..OrderRule::default()
    }
}

fn look(library: &Library, clerk: StaffId, message: EdiMessageId, picked: &Picked) -> QuoteSeen {
    (library.store.quote(message, clerk, picked, &settled()))
        .unwrap()
        .unwrap()
}

fn order(
    library: &Library,
    clerk: StaffId,
    message: EdiMessageId,
    picked: Picked,
) -> Result<EdiOutput, EdiError> {
    let command = EdiCommand::MakeBasket {
        message,
        row_version: 1,
        picked,
        terms: settled(),
    };
    library.store.change_edi(clerk, command)
}

/// What the recording says of `case` in the rows of `kind`: the title, the fund and the
/// values of `wanted`, in no order, since Koha goes by the funds in none.
fn recorded(case: &str, kind: &str, wanted: &[&str]) -> Vec<String> {
    let mut rows: Vec<String> = (ORACLE.lines())
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|line| line[0] == kind && line[1] == case)
        .map(|line| {
            let value = |name: &str| {
                let (_, rest) = line[4].split_once(&format!("{name}=")).unwrap();
                match rest.strip_prefix('\'') {
                    Some(rest) => rest.split_once('\'').unwrap().0,
                    None => "-",
                }
            };
            let values: Vec<&str> = wanted.iter().map(|name| value(name)).collect();
            format!("{} {} {}", line[2], line[3], values.join(" | "))
        })
        .collect();
    rows.sort();
    rows
}

fn stored(library: &Library, sql: &str) -> Vec<String> {
    let db = library.connection();
    let mut query = db.prepare(sql).unwrap();
    let mut rows = query
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<String>>>()
        .unwrap();
    rows.sort();
    rows
}

#[test]
fn a_file_makes_the_lines_and_the_items_that_it_makes_in_koha() {
    let (library, clerk, keeper) = trades();
    say(&library, keeper, None, rule("Todos"));
    // Each run of the recording had a barcode of its own.
    let file = records(&[0, 1, 2]).replace("FICT0002", "FICT0003");
    let message = receive(&library, clerk, "ficticio-3.marcxml", file);
    let picked = Picked {
        // Koha leaves the Items of a record that says none with neither.
        branch: Some(BranchId(1)),
        policy: Some(PolicyId(30)),
        ..lines(&[0, 1, 2])
    };
    let seen = look(&library, clerk, message, &picked);
    assert_eq!(seen.name, "ficticio-3.marcxml");
    assert!(!seen.asks.fund && !seen.no_rule);
    assert!(
        seen.lines.iter().all(|line| line.unknown.is_empty()),
        "{seen:?}"
    );
    order(&library, clerk, message, picked).unwrap();
    let mut koha = recorded(
        "three records",
        "line",
        &[
            "quantity",
            "listprice",
            "uncertainprice",
            "rrp_tax_included",
            "ecost_tax_included",
            "unitprice_tax_excluded",
        ],
    );
    // The job of Koha does not look at the price of `020$c`, which its page takes
    // (order-files.md, section 2).
    assert_eq!(
        std::mem::replace(
            &mut koha[2],
            "Guia fictício INF 1 | 25.900000 | 0 | 27.195000 | 25.835250 | 24.605000".to_owned()
        ),
        "Guia fictício INF 1 | 0.000000 | 1 | 0.000000 | 0.000000 | 0.000000"
    );
    assert_eq!(
        stored(
            &library,
            "SELECT w.title || ' ' || f.code || ' ' || l.quantity || ' | ' ||
                 printf('%.6f', l.list_price / 1e6) || ' | ' || l.uncertain || ' | ' ||
                 printf('%.6f', l.retail_tax_included / 1e6) || ' | ' ||
                 printf('%.6f', l.unit_tax_included / 1e6) || ' | ' ||
                 printf('%.6f', l.unit_tax_excluded / 1e6)
             FROM order_lines l JOIN funds f ON f.id = l.fund_id
                 JOIN instances i ON i.id = l.instance_id JOIN works w ON w.id = i.work_id"
        ),
        koha
    );
    let items = stored(
        &library,
        "SELECT w.title || ' ' || f.code || ' ' || h.name || ' | ' || a.name || ' | ' || p.name
             || ' | ' || ifnull(s.name, '-') || ' | ' || ifnull(c.name, '-') || ' | ' ||
             ifnull(m.call_number, '-') || ' | ' || ifnull(m.copy_number, '-') || ' | ' ||
             ifnull(m.barcode, '-') || ' | ' || ifnull(printf('%.2f', m.price_cents / 1e2), '-')
         FROM order_line_items o JOIN order_lines l ON l.id = o.line_id
             JOIN items m ON m.id = o.item_id JOIN funds f ON f.id = l.fund_id
             JOIN instances i ON i.id = l.instance_id JOIN works w ON w.id = i.work_id
             JOIN branches h ON h.id = m.home_branch JOIN branches a ON a.id = m.holding_branch
             JOIN circulation_policies p ON p.id = m.policy_id
             LEFT JOIN sublocations s ON s.id = m.sublocation_id
             LEFT JOIN collections c ON c.id = m.collection_id
         WHERE w.title LIKE 'Atlas%'",
    );
    let columns = [
        "homebranch",
        "holdingbranch",
        "itype",
        "location",
        "ccode",
        "itemcallnumber",
        "copynumber",
        "barcode",
        "price",
    ];
    let koha: Vec<String> = (recorded("three records", "item", &columns).into_iter())
        .filter(|item| item.starts_with("Atlas"))
        .collect();
    assert_eq!(items, koha);
}

#[test]
fn the_same_file_is_known_and_what_cannot_be_ordered_says_why() {
    let (library, clerk, _) = trades();
    let message = receive(&library, clerk, "um.xml", records(&[2, 2, 4]));
    let (kept, seen) = library.store.message(message).unwrap().unwrap();
    assert!(kept.marc && seen.marc);
    assert_eq!((kept.lines, &*seen.lines[2].title), (3, "Mapa fictício"));
    match send(&library, clerk, "outro nome.xml", records(&[2, 2, 4])) {
        Err(EdiError::Refused(EdiRefusal::NothingToKeep(left))) => {
            assert!(matches!(left[0].why, WhyLeftOut::CameBefore(_)));
        }
        other => panic!("{other:?}"),
    }
    let seen = look(&library, clerk, message, &lines(&[]));
    assert!(seen.lines[0].orders.is_ok());
    assert_eq!(
        seen.lines[1].orders,
        Err(LineTrouble::BarcodeTaken("FICT0002".to_owned()))
    );
    assert!(matches!(
        seen.lines[2].orders,
        Err(LineTrouble::Record(RecordTrouble::Fields(_)))
    ));
    assert!(matches!(
        order(&library, clerk, message, lines(&[0, 1])),
        Err(EdiError::Refused(EdiRefusal::LineInTrouble(2, _)))
    ));
    assert!(
        stored(
            &library,
            "SELECT title FROM works WHERE title LIKE 'Atlas%'"
        )
        .is_empty()
    );
}

#[test]
fn the_first_rule_that_takes_the_file_says_how_its_basket_is() {
    let (library, clerk, keeper) = trades();
    let guide = receive(&library, clerk, "guia.xml", records(&[1]));
    let without = look(&library, clerk, guide, &lines(&[]));
    assert!(!without.no_rule && without.rule.is_none());
    let only = |title: &str| OrderRule {
        field: " 245$a ".to_owned(),
        value: title.to_owned(),
        ..rule(title)
    };
    say(&library, keeper, None, only("Outro"));
    let none = look(&library, clerk, guide, &lines(&[]));
    assert!(none.no_rule && !none.is_clear());
    say(
        &library,
        keeper,
        None,
        OrderRule {
            name_field: "947$f".to_owned(),
            finds: Some(FindsBy::Isbn),
            ..only("Guia fictício")
        },
    );
    say(&library, keeper, None, rule("Todos"));
    let rules = library.store.order_rules(CONNECTION).unwrap();
    assert_eq!(rules[0].rule.field, "245$a");
    assert_eq!(rules[1].fund_name, "LIV · Livros");

    let key = identifier_key(IdentifierKind::Isbn, "9780000000002").unwrap();
    library
        .connection()
        .execute(
            "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, 10)",
            rusqlite::params![key.rule.code(), key.key],
        )
        .unwrap();
    let seen = look(&library, clerk, guide, &lines(&[]));
    assert_eq!(seen.rule.as_deref(), Some("Guia fictício"));
    assert_eq!(seen.name, "inf");
    assert!(matches!(
        seen.lines[0].title,
        QuotedTitle::Found {
            instance: NOVEL,
            ..
        }
    ));
    // The rule for every file finds nothing in the catalog, and gives its fund.
    let command = EdiCommand::RemoveRule {
        connection: CONNECTION,
        row_version: library.store.connections().unwrap()[0].row_version,
        rule: rules[1].id,
    };
    library.store.change_edi(keeper, command).unwrap();
    let seen = look(&library, clerk, guide, &lines(&[]));
    assert_eq!(seen.rule.as_deref(), Some("Todos"));
    assert_eq!(seen.lines[0].title, QuotedTitle::Made);

    let atlas = records(&[2])
        .replace(">INF<", ">NAO<")
        .replace("FICT0002", "FICT0009");
    let atlas = receive(&library, clerk, "atlas.xml", atlas);
    let seen = look(&library, clerk, atlas, &lines(&[]));
    let funds: BTreeSet<&str> = (seen.lines[0].orders.as_ref().unwrap().iter())
        .map(|order| &*order.fund_code)
        .collect();
    assert_eq!(funds, BTreeSet::from(["LIV"]));
    assert_eq!(seen.lines[0].unknown, ["NAO"]);
    assert!(!seen.asks.fund && !seen.is_clear());
}

#[test]
fn a_rule_that_says_half_or_is_of_another_time_is_refused() {
    let (library, clerk, keeper) = trades();
    let set = |actor, row_version, id: Option<i64>, says| {
        let command = EdiCommand::SetRule {
            connection: CONNECTION,
            row_version,
            rule: id.map(OrderRuleId),
            says,
        };
        library.store.change_edi(actor, command)
    };
    let version = library.store.connections().unwrap()[0].row_version;
    let half = OrderRule {
        field: "245$a".to_owned(),
        ..rule("Meia")
    };
    let wrong = OrderRule {
        name_field: "24a".to_owned(),
        ..rule("Errada")
    };
    let lost = OrderRule {
        fund: Some(FundId(999)),
        ..rule("Sem fundo")
    };
    for (id, says, why) in [
        (None, half, EdiRefusal::BadRuleValue),
        (None, wrong, EdiRefusal::BadField),
        (None, rule("  "), EdiRefusal::BadDescription),
        (None, lost, EdiRefusal::UnknownFund),
        (Some(7), rule("Nenhuma"), EdiRefusal::UnknownRule),
    ] {
        assert_eq!(set(keeper, version, id, says), refused(why));
    }
    assert_eq!(
        set(keeper, version + 1, None, rule("Tarde")),
        refused(EdiRefusal::Stale)
    );
    assert_eq!(
        set(clerk, version, None, rule("Nao")),
        Err(EdiError::Denied)
    );
    assert!(library.store.order_rules(CONNECTION).unwrap().is_empty());
}
