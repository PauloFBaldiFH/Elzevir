// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's additional fields of baskets and invoices (`additional_fields` and
//! `additional_field_values`) for the switch
//! (docs/specs/acquisitions/purchase-fields.md, items 16 and 17).

use std::collections::BTreeMap;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::patron_fields::{MAX_OPTIONS, MAX_TEXT_VALUE};
use crate::patrons::MAX_NAME;
use crate::purchase_fields::{FieldPlace, PurchaseField, PurchaseFieldKind, PurchaseOption};

/// An additional field of Koha's and what fills it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaPurchaseField {
    /// The field as it comes, its options without numbers.
    pub field: PurchaseField,
    /// Its values, an option by its label, by Koha's number of the basket or invoice.
    pub values: BTreeMap<u64, Vec<String>>,
}

/// The place a Koha table's additional fields come to; none for the other tables, whose
/// fields stay in Koha.
#[must_use]
pub fn koha_field_place(table: &str) -> Option<FieldPlace> {
    match table {
        "aqbasket" => Some(FieldPlace::Basket),
        "aqinvoices" => Some(FieldPlace::Invoice),
        _ => None,
    }
}

/// Reads the additional fields of baskets and invoices into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut values: BTreeMap<u64, Vec<(u64, u64, String)>> = BTreeMap::new();
    for row in rows(Table::AdditionalFieldValues) {
        let of = |column| number(text(row, column).as_deref());
        if let (Some(field), Some(record), Some(value)) =
            (of("field_id"), of("record_id"), text(row, "value"))
        {
            let id = of("id").unwrap_or_default();
            values.entry(field).or_default().push((id, record, value));
        }
    }
    let mut fields: Vec<(u64, &Row, FieldPlace)> = rows(Table::AdditionalFields)
        .iter()
        .filter_map(|row| {
            let place = koha_field_place(&text(row, "tablename")?)?;
            Some((number(text(row, "id").as_deref())?, row, place))
        })
        .collect();
    fields.sort_by_key(|(id, _, _)| *id);
    for (id, row, place) in fields {
        let mut held = values.remove(&id).unwrap_or_default();
        held.sort();
        let options = text(row, "authorised_value_category")
            .map(|category| options(rows(Table::AuthorisedValues), &category))
            .unwrap_or_default();
        let name = text(row, "name").and_then(|name| one_line(&name, MAX_NAME));
        plan.purchase_fields.push(field(
            PurchaseField {
                place,
                name: name.unwrap_or_else(|| id.to_string()),
                kind: PurchaseFieldKind::Text,
                repeatable: text(row, "repeatable").as_deref() == Some("1"),
                searchable: text(row, "searchable").as_deref() == Some("1"),
            },
            options,
            held,
        ));
    }
}

/// The values of `category`, code and label, in their order; an equal label takes its code
/// beside it.
fn options(rows: &[Row], category: &str) -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = Vec::new();
    for row in rows {
        if text(row, "category").as_deref() != Some(category) {
            continue;
        }
        let Some(code) = text(row, "authorised_value") else {
            continue;
        };
        let label = text(row, "lib")
            .and_then(|label| one_line(&label, MAX_NAME))
            .unwrap_or_else(|| code.clone());
        let label = if options.iter().any(|(_, seen)| *seen == label) {
            format!("{label} ({code})")
        } else {
            label
        };
        options.push((code, label));
    }
    options
}

/// `base` with its kind and its values, none of them lost to a rule of Koha's (item 16).
fn field(
    base: PurchaseField,
    mut options: Vec<(String, String)>,
    held: Vec<(u64, u64, String)>,
) -> KohaPurchaseField {
    let list = !options.is_empty();
    let mut values: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for (_, record, value) in held {
        let Some(value) = one_line(&value, MAX_TEXT_VALUE) else {
            continue;
        };
        let text = if list {
            let known = options.iter().find(|(code, _)| *code == value);
            if let Some((_, label)) = known {
                label.clone()
            } else {
                if !options.iter().any(|(_, label)| *label == value) {
                    options.push((value.clone(), value.clone()));
                }
                value
            }
        } else {
            value
        };
        let of = values.entry(record).or_default();
        if !of.contains(&text) {
            of.push(text);
        }
    }
    let kind = if list && options.len() <= MAX_OPTIONS {
        PurchaseFieldKind::List(
            options
                .into_iter()
                .map(|(_, label)| PurchaseOption { id: None, label })
                .collect(),
        )
    } else {
        PurchaseFieldKind::Text
    };
    KohaPurchaseField {
        field: PurchaseField {
            kind,
            repeatable: base.repeatable || values.values().any(|of| of.len() > 1),
            ..base
        },
        values,
    }
}

/// `text` in one line, trimmed and cut to `most` characters; none when nothing is left.
fn one_line(text: &str, most: usize) -> Option<String> {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line: String = line.trim().chars().take(most).collect();
    let line = line.trim_end();
    (!line.is_empty()).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan as read_plan;

    #[test]
    fn fields_come_with_their_lists_and_no_value_is_lost() {
        let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `authorised_values` (`id` int, `category` varchar(32), \
             `authorised_value` varchar(80), `lib` varchar(200));\n\
             INSERT INTO `authorised_values` VALUES (1,'MODAL','PE','Preg\u{e3}o'),\
             (2,'MODAL','DI','Dispensa'),(3,'OTHER','X','Y');\n\
             CREATE TABLE `additional_fields` (`id` int, `tablename` varchar(255), \
             `name` varchar(255), `authorised_value_category` varchar(32), \
             `searchable` tinyint, `repeatable` tinyint);\n\
             INSERT INTO `additional_fields` VALUES (4,'aqbasket','Processo','',1,0),\
             (5,'aqinvoices','Modalidade','MODAL',0,0),(6,'subscription','Sala','',0,0);\n\
             CREATE TABLE `additional_field_values` (`id` int, `field_id` int, \
             `record_table` varchar(255), `record_id` varchar(80), `value` varchar(255));\n\
             INSERT INTO `additional_field_values` VALUES (2,4,'aqbasket','9','b/2'),\
             (1,4,'aqbasket','9','a/1'),(3,5,'aqinvoices','7','PE'),\
             (4,5,'aqinvoices','8','OLD'),(5,6,'subscription','1','B');\n\
             -- Dump completed on 2026-11-27\n";
        let plan = read_plan(
            dump.as_bytes(),
            jiff::civil::date(2026, 11, 27),
            &TimeZone::UTC,
        )
        .unwrap();
        let [process, kind] = plan.purchase_fields.as_slice() else {
            panic!("{:?}", plan.purchase_fields);
        };
        // Two values in one basket make the field repeatable, whatever Koha says.
        assert!(process.field.repeatable && process.field.searchable);
        assert_eq!(process.field.place, FieldPlace::Basket);
        assert_eq!(process.values[&9], ["a/1", "b/2"]);
        let PurchaseFieldKind::List(options) = &kind.field.kind else {
            panic!("not a list");
        };
        let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
        assert_eq!(labels, ["Preg\u{e3}o", "Dispensa", "OLD"]);
        assert_eq!(kind.values[&7], ["Preg\u{e3}o"]);
        assert_eq!(kind.values[&8], ["OLD"]);
    }
}
