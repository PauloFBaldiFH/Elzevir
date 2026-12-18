// SPDX-License-Identifier: GPL-3.0-or-later
//! The invoices and adjustments of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/receiving.md, item 21).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::invoices::{InvoiceCommand, InvoiceOutput};
use elzevir_app::koha_migration::{InvoiceLeftOut, InvoicesRead, KohaPlan};
use elzevir_store::ElzevirStore;

/// What writing the invoices did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct InvoicesDone {
    /// Reasons added to the library's list.
    reasons: usize,
    /// Invoices brought.
    invoices: usize,
    /// Invoices an earlier switch brought, left as they are.
    again: usize,
    /// Adjustments brought.
    adjustments: usize,
    /// Invoices whose vendor did not come, left out, by Koha number.
    vendor_missing: Vec<u64>,
    /// Invoices whose shipping fund did not come, by Koha number.
    shipping_fund_missing: Vec<u64>,
    /// Adjustments whose fund did not come, kept without one.
    adjustment_funds_missing: usize,
}

fn submit(store: &ElzevirStore, command: InvoiceCommand) -> Result<InvoiceOutput, String> {
    match store
        .submit(WriteCommand::Invoices(command))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?
    {
        WriteOutput::Invoices(output) => Ok(output),
        _ => Err("unexpected answer from the store".to_owned()),
    }
}

/// The reasons, then the invoices, one command each, after the vendors and funds they
/// name; the report.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let (batch, read) = plan.invoices_batch();
    let mut done = InvoicesDone::default();
    let InvoiceOutput::ReasonsSwitched(reasons) =
        submit(store, InvoiceCommand::MigrateKohaReasons(batch.reasons))?
    else {
        return Err("unexpected answer from the store".to_owned());
    };
    done.reasons = reasons;
    for invoice in batch.invoices {
        let koha_id = invoice.koha_id;
        let InvoiceOutput::Switched(switched) =
            submit(store, InvoiceCommand::MigrateKoha(Box::new(invoice)))?
        else {
            return Err("unexpected answer from the store".to_owned());
        };
        if switched.vendor_missing {
            done.vendor_missing.push(koha_id);
            continue;
        }
        if switched.again {
            done.again += 1;
        } else {
            done.invoices += 1;
        }
        if switched.shipping_fund_missing {
            done.shipping_fund_missing.push(koha_id);
        }
        done.adjustments += switched.adjustments_added;
        done.adjustment_funds_missing += switched.adjustment_funds_missing;
    }
    Ok(report(&done, &read))
}

/// Koha numbers, joined by commas.
fn numbers(ids: impl IntoIterator<Item = u64>) -> String {
    ids.into_iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Why an invoice or adjustment did not come, for the report.
pub(crate) const fn leftover(why: InvoiceLeftOut) -> &'static str {
    match why {
        InvoiceLeftOut::NoVendor => "no vendor",
        InvoiceLeftOut::NoInvoice => "its invoice did not come",
        InvoiceLeftOut::BadAmount => "unreadable or too large amount",
        InvoiceLeftOut::Empty => "neither amount nor reason",
        InvoiceLeftOut::Unreadable => "unreadable",
    }
}

/// The report: counts, and the Koha numbers of what needs a look. An invoice's number
/// never appears, only Koha's key.
fn report(done: &InvoicesDone, read: &InvoicesRead) -> String {
    let mut text = format!(
        "invoices: {} brought with {} adjustments, {} already here\n",
        done.invoices, done.adjustments, done.again
    );
    let counts = [
        (done.reasons, "adjustment reasons added to the list"),
        (
            done.adjustment_funds_missing,
            "adjustments whose fund did not come, kept without a fund",
        ),
        (
            read.numbers_given,
            "invoices without a number, numbered with Koha's",
        ),
        (
            read.numbers_cut,
            "invoice numbers cut to 100 characters or with control characters made spaces",
        ),
        (
            read.shipping_dropped,
            "negative or unreadable shipping costs, left empty",
        ),
        (
            read.messages,
            "invoices with an EDIFACT message, not brought",
        ),
        (
            read.reasons_fitted,
            "adjustment reasons cut to 100 characters or named by their code",
        ),
        (read.notes_cut, "adjustment notes cut to 2,000 characters"),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    let listed = [
        (
            "invoices whose vendor did not come, left out",
            done.vendor_missing.clone(),
        ),
        (
            "invoices whose shipping fund did not come, cost kept without a fund",
            done.shipping_fund_missing.clone(),
        ),
    ];
    for (what, ids) in listed {
        if !ids.is_empty() {
            writeln!(text, "{what}: {}", numbers(ids)).unwrap_or_default();
        }
    }
    for (what, left) in [
        ("invoices left out", &read.invoices_left),
        ("adjustments left out", &read.adjustments_left),
    ] {
        if !left.is_empty() {
            let named: Vec<String> = left
                .iter()
                .map(|(id, why)| format!("{id} ({})", leftover(*why)))
                .collect();
            writeln!(text, "{what}: {}", named.join(", ")).unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_names_invoices_by_koha_number_only() {
        let done = InvoicesDone {
            reasons: 2,
            invoices: 3,
            again: 1,
            adjustments: 4,
            vendor_missing: vec![9],
            shipping_fund_missing: vec![3, 5],
            adjustment_funds_missing: 1,
        };
        let read = InvoicesRead {
            adjustments_left: vec![(13, InvoiceLeftOut::Empty), (15, InvoiceLeftOut::NoInvoice)],
            messages: 1,
            ..InvoicesRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "invoices: 3 brought with 4 adjustments, 1 already here\n\
             adjustment reasons added to the list: 2\n\
             adjustments whose fund did not come, kept without a fund: 1\n\
             invoices with an EDIFACT message, not brought: 1\n\
             invoices whose vendor did not come, left out: 9\n\
             invoices whose shipping fund did not come, cost kept without a fund: 3, 5\n\
             adjustments left out: 13 (neither amount nor reason), 15 (its invoice did not come)\n"
        );
    }
}
