// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines a fictional MARC file makes, read and planned as the basket's file page
//! does, against what Koha's own `Koha::MarcOrder` stored on the oracle
//! (docs/specs/acquisitions/orders.md, items 15 and 28;
//! `tools/koha-parity/orders_marc.pl`).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: a mismatch fails the test"
)]

use elzevir_app::file_ordering::{FileFund, PlanTerms, plan};
use elzevir_app::order_file::{FileOrderProblem, MarcOrderMapping, read};
use elzevir_app::order_line_items::FileCopy;
use elzevir_app::suggestion_cost::FundChoice;
use elzevir_domain::acquisitions::amount::{AMOUNT_SCALE, Amount, DecimalMark};
use elzevir_domain::acquisitions::currency::ExchangeRate;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::PriceSetting;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_marc::{MarcXmlReader, XmlLimits};

/// The file staged on the oracle.
const FILE: &str = include_str!("data/koha-marc-order.xml");
/// What Koha stored for it, per record, fund and value.
const ORACLE: &str = include_str!("data/koha-marc-order-oracle.tsv");
/// The recorder's names of the file's records, in order.
const NAMES: [&str; 5] = ["romance", "guia", "atlas", "revista", "mapa"];

/// The recorder's `MarcFieldsToOrder` and `MarcItemFieldsToOrder`.
const MAPPING: &str = r#"
price = "947$a|947$c"
replacement_price = "947$r"
quantity = "969$q"
fund = "947$f"
discount = "947$d"

[items]
home_branch = "975$a"
holding_branch = "975$b"
policy = "975$y"
location = "975$c"
collection = "975$8"
call_number = "975$o"
barcode = "975$x"
copy_number = "975$t"
price = "975$p"
quantity = "975$q"
fund = "975$f"
"#;

/// Millionths with six places, as Koha's decimal columns print.
fn six(amount: Amount) -> String {
    let millionths = amount.millionths();
    format!(
        "{}.{:06}",
        millionths / AMOUNT_SCALE,
        millionths % AMOUNT_SCALE
    )
}

/// A discount with four places, as the recorder prints Koha's.
fn percent(discount: Discount) -> String {
    let ten_thousandths = discount.ten_thousandths();
    format!(
        "{}.{:04}",
        ten_thousandths / 10_000,
        ten_thousandths % 10_000
    )
}

/// One Item as the recorder prints Koha's: an empty column is empty, a missing barcode
/// or price `-`.
fn item(copy: &FileCopy) -> String {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let price = copy.price.map_or_else(
        || "-".to_owned(),
        |money| format!("{}.{:02}", money.0 / 100, money.0 % 100),
    );
    [
        copy.home_branch.clone(),
        text(&copy.holding_branch),
        copy.policy.clone(),
        text(&copy.location),
        text(&copy.collection),
        text(&copy.call_number),
        text(&copy.copy_number),
        copy.barcode.clone().unwrap_or_else(|| "-".to_owned()),
        price,
    ]
    .join(", ")
}

/// The rows of one record's lines, as the recorder prints them.
fn rows(name: &str, record: &elzevir_marc::Record) -> Vec<String> {
    let mapping: MarcOrderMapping = toml::from_str(MAPPING).unwrap();
    let order = match read(record, &mapping) {
        Ok(order) => order,
        Err(FileOrderProblem::Uneven { .. }) => {
            return vec![format!(
                "{name}\t-\trefused\tInvalid number of fields detected"
            )];
        }
        Err(other) => panic!("{name}: {other}"),
    };
    // The recorder's vendor: list prices without tax, tax 5%, discount 10%.
    let mut vendor = Purchasing::new_vendor();
    vendor.list_includes_tax = false;
    vendor.tax_rate = Some(TaxRate::from_ten_thousandths(500).unwrap());
    vendor.discount = Some(Discount::from_ten_thousandths(100_000).unwrap());
    let funds: Vec<FundChoice> = [(1, "LIV"), (2, "INF")]
        .into_iter()
        .map(|(id, code)| FundChoice {
            id: FundId(id),
            code: code.to_owned(),
            name: code.to_owned(),
            budget: "Fictício".to_owned(),
            active: true,
        })
        .collect();
    let terms = PlanTerms {
        mark: DecimalMark::Point,
        vendor: &vendor,
        // The recorder's basket makes its Items on receiving.
        items_now: false,
    };
    let setting = PriceSetting {
        rate: ExchangeRate::ONE,
        list_includes_tax: false,
        rounding: PriceRounding::Exact,
    };
    let mut rows = Vec::new();
    for line in plan(&order, &funds, terms).unwrap() {
        // The default fund chosen on the page is LIV, as on the oracle.
        let fund = match line.fund {
            FileFund::Named(FundId(2)) => "INF",
            FileFund::Named(_) | FileFund::Page => "LIV",
            FileFund::NotOffered(code) => panic!("{name}: {code} not offered"),
        };
        let file_replacement = line.terms.replacement.is_some();
        let terms = line.terms.checked(false).unwrap();
        let prices = terms.prices(setting);
        let stored = prices.stored;
        // Koha stores a replacement price of 0 when the file gives none (its page fills
        // the empty field with 0.00); Elzevir takes the retail price, as the line form
        // does (orders.md, item 15).
        let replacement = if file_replacement {
            six(prices.form.replacement)
        } else {
            assert_eq!(prices.form.replacement, prices.form.retail, "{name}");
            "0.000000".to_owned()
        };
        let mut values = vec![
            ("quantity", terms.quantity.to_string()),
            ("discount", percent(terms.discount)),
            ("uncertain", u8::from(terms.uncertain).to_string()),
            ("replacement", replacement),
            (
                "retail",
                format!(
                    "{} / {}",
                    six(stored.retail.included),
                    six(stored.retail.excluded)
                ),
            ),
            (
                "estimated",
                format!(
                    "{} / {}",
                    six(stored.estimated.included),
                    six(stored.estimated.excluded)
                ),
            ),
            (
                "unit",
                format!(
                    "{} / {}",
                    six(stored.unit.included),
                    six(stored.unit.excluded)
                ),
            ),
            ("tax_value", six(stored.tax_value)),
        ];
        values.extend(line.copies.iter().map(|copy| ("item", item(copy))));
        rows.extend(
            values
                .into_iter()
                .map(|(field, value)| format!("{name}\t{fund}\t{field}\t{value}")),
        );
    }
    rows
}

#[test]
fn a_marc_file_makes_the_lines_koha_s_marc_order_made_on_the_oracle() {
    let records: Vec<elzevir_marc::Record> =
        MarcXmlReader::new(FILE.as_bytes(), XmlLimits::default())
            .map(Result::unwrap)
            .collect();
    assert_eq!(records.len(), NAMES.len());
    // The recorder staged the first four records in one batch and printed their rows
    // sorted, then the fifth alone.
    let mut recorded: Vec<String> = NAMES
        .iter()
        .zip(&records)
        .take(4)
        .flat_map(|(name, record)| rows(name, record))
        .collect();
    recorded.sort();
    recorded.extend(rows("mapa", records.last().unwrap()));
    assert_eq!(recorded, ORACLE.lines().collect::<Vec<_>>());
}
