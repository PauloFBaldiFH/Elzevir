// SPDX-License-Identifier: GPL-3.0-or-later
//! The additional fields of baskets and invoices of `switch-from-koha`
//! (docs/specs/acquisitions/purchase-fields.md, items 16 and 17).

use std::fmt::Write as _;

use elzevir_app::koha_migration::{KohaPlan, KohaPurchaseField};
use elzevir_app::purchase_fields::{
    BroughtCounts, BroughtField, FieldPlace, PurchaseFieldCommand, PurchaseFieldOutput,
    PurchaseFieldRefusal, PurchaseFields, PurchaseFieldsError,
};
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_store::ElzevirStore;

/// What the step did, for the report: counts only, never a value.
#[derive(Debug, Default, PartialEq, Eq)]
struct Done {
    created: usize,
    here: usize,
    values: usize,
    kept: usize,
    no_purchase: usize,
    unfit: usize,
    /// Fields past the most one place has, with their values.
    past: usize,
}

/// Brings the fields and their values, after the baskets and the invoices; the report.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = Done::default();
    if !plan.purchase_fields.is_empty() {
        let baskets = store.koha_basket_numbers().map_err(|e| e.to_string())?;
        let invoices = store.koha_invoice_numbers().map_err(|e| e.to_string())?;
        for koha in &plan.purchase_fields {
            let owner = |number: &u64| {
                let number = number.to_string();
                match koha.field.place {
                    FieldPlace::Basket => baskets.get(&number).copied().map(PurchaseOwner::Basket),
                    FieldPlace::Invoice => {
                        invoices.get(&number).copied().map(PurchaseOwner::Invoice)
                    }
                }
            };
            bring(store, koha, owner, &mut done)?;
        }
    }
    Ok(report(&done))
}

fn bring(
    store: &ElzevirStore,
    koha: &KohaPurchaseField,
    owner: impl Fn(&u64) -> Option<PurchaseOwner>,
    done: &mut Done,
) -> Result<(), String> {
    let mut values = Vec::with_capacity(koha.values.len());
    for (number, texts) in &koha.values {
        match owner(number) {
            Some(owner) => values.push((owner, texts.clone())),
            None => done.no_purchase += texts.len(),
        }
    }
    let command = PurchaseFieldCommand::BringKoha(BroughtField {
        field: koha.field.clone(),
        values,
    });
    match store.change_fields(None, command) {
        Ok(PurchaseFieldOutput::Brought(BroughtCounts {
            created,
            values,
            kept,
            unfit,
        })) => {
            if created {
                done.created += 1;
            } else {
                done.here += 1;
            }
            done.values += values;
            done.kept += kept;
            done.unfit += unfit;
            Ok(())
        }
        Ok(PurchaseFieldOutput::Changed) => Err("the writer answered with another result".into()),
        Err(PurchaseFieldsError::Refused(PurchaseFieldRefusal::TooManyFields)) => {
            done.past += 1;
            Ok(())
        }
        Err(error) => Err(error.to_string()),
    }
}

fn report(done: &Done) -> String {
    let mut text = format!(
        "fields of baskets and invoices: {} created, {} already here; {} values brought\n",
        done.created, done.here, done.values
    );
    let left = [
        (
            done.past,
            "fields left out, with their values",
            "their place has the most fields one keeps",
        ),
        (
            done.no_purchase,
            "values left out",
            "their basket or invoice did not come",
        ),
        (
            done.kept,
            "values left out",
            "the basket or invoice has a value in the field here",
        ),
        (
            done.unfit,
            "values left out",
            "the field that was here does not take them",
        ),
    ];
    for (count, what, why) in left {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "{what}: {count}: {why}").unwrap_or_default();
        }
    }
    text
}
