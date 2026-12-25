// SPDX-License-Identifier: GPL-3.0-or-later
//! A record of the staff export with everything of an Item that is the staff's
//! (docs/specs/catalog/opac-visibility.md, item 11a).

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogCommand, NewItem};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::{RecordSource, marc_record};
use elzevir_domain::catalog::{InstanceId, Money};
use elzevir_marc::{Field, Limits, Tag};
use elzevir_store::ElzevirStore;

/// What the staff's export says of the Items and no other catalog may read, by subfield.
pub(crate) const STAFFS: &[u8] = b"egvwx";

/// The Items of `instance` as the staff's export has them: each subfield and its text.
fn staff_items(store: &ElzevirStore, instance: InstanceId) -> Vec<(u8, String)> {
    let record = marc_record(store, instance, &Limits::default())
        .unwrap()
        .unwrap();
    record
        .fields
        .into_iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if tag == Tag::new(*b"952") => Some(subfields),
            _ => None,
        })
        .flatten()
        .map(|subfield| (subfield.code, String::from_utf8(subfield.value).unwrap()))
        .collect()
}

/// Gives a copy with a staff note and prices to a record that came with who sold a copy.
/// The record, the barcode of the new copy, and what of its Items must not go out.
pub(crate) fn record_with_staff_side(
    store: &ElzevirStore,
) -> (InstanceId, &'static str, Vec<String>) {
    const BARCODE: &str = "BALCAO-1";
    let mut after = None;
    let sold = loop {
        let records = store
            .records_after(after, NonZeroUsize::new(50).unwrap())
            .unwrap();
        after = Some(records.last().unwrap().instance);
        let sold = records.into_iter().find(|record| {
            staff_items(store, record.instance)
                .iter()
                .any(|(code, text)| *code == b'e' && !text.is_empty())
        });
        if let Some(sold) = sold {
            break sold;
        }
    };
    let instance = sold.instance;
    let mut item = sold.record.items.into_marc().remove(0);
    item.barcode = Some(BARCODE.to_owned());
    item.price = Some(Money(4321));
    item.replacement_price = Some(Money(8765));
    item.notes.staff = Some("Doado por pessoa sigilosa".to_owned());
    item.notes.public = Some("Com encarte".to_owned());
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem { instance, item },
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let kept: Vec<(u8, String)> = staff_items(store, instance)
        .into_iter()
        .filter(|(code, _)| STAFFS.contains(code))
        .collect();
    // The staff's export keeps everything.
    for code in STAFFS {
        assert!(
            kept.iter().any(|(kept, _)| kept == code),
            "{} in {kept:?}",
            char::from(*code)
        );
    }
    // The day of a price may be the day the copy came, which goes out in `$d`.
    let texts = kept.into_iter().filter(|(code, _)| *code != b'w');
    (instance, BARCODE, texts.map(|(_, text)| text).collect())
}
