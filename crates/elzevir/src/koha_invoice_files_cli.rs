// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of invoices of `switch-from-koha`
//! (docs/specs/acquisitions/purchase-documents.md, items 12 and 13).

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use elzevir_app::koha_migration::KohaPlan;
use elzevir_app::purchase_files::{
    KeptPurchaseFiles, PurchaseFileRefusal, PurchaseFilesError, PurchaseOwner, SentDocument,
};
use elzevir_store::ElzevirStore;

use crate::repository_fs::{FsObjectStore, MIN_FREE};

/// What the step did, for the report: counts only, never a name.
#[derive(Debug, Default, PartialEq, Eq)]
struct Done {
    brought: usize,
    bytes: usize,
    again: usize,
    no_invoice: usize,
    empty: usize,
    too_large: usize,
    too_many: usize,
}

/// Brings the files, after the invoices they are attached to; the report.
pub(crate) fn run(
    store: &Arc<ElzevirStore>,
    (data_dir, lock): (&Path, Arc<crate::InstitutionLock>),
    plan: &KohaPlan,
) -> Result<String, String> {
    let mut done = Done::default();
    if !plan.invoice_files.files.is_empty() {
        let invoices = store.koha_invoice_numbers().map_err(|e| e.to_string())?;
        let objects = FsObjectStore::new(
            data_dir,
            lock,
            elzevir_app::purchase_files::MAX_DOCUMENT_BYTES as u64,
            MIN_FREE,
        )
        .map_err(|e| format!("repository: {e}"))?;
        let files = KeptPurchaseFiles::new(Arc::clone(store), objects);
        let now = jiff::Timestamp::now();
        for file in &plan.invoice_files.files {
            let Some(invoice) = invoices.get(&file.invoice.to_string()) else {
                done.no_invoice += 1;
                continue;
            };
            let brought = files.bring(
                PurchaseOwner::Invoice(*invoice),
                SentDocument {
                    name: file.name.clone(),
                    description: file.description.clone(),
                    bytes: file.bytes.clone(),
                },
                file.added_at.unwrap_or(now).as_second(),
            );
            match brought {
                Ok(()) => {
                    done.brought += 1;
                    done.bytes += file.bytes.len();
                }
                Err(PurchaseFilesError::Refused(refusal)) => match refusal {
                    PurchaseFileRefusal::AlreadyHere => done.again += 1,
                    PurchaseFileRefusal::Empty => done.empty += 1,
                    PurchaseFileRefusal::TooLarge => done.too_large += 1,
                    PurchaseFileRefusal::TooMany => done.too_many += 1,
                    other => return Err(other.to_string()),
                },
                Err(error) => return Err(error.to_string()),
            }
        }
    }
    Ok(report(&done, plan))
}

fn report(done: &Done, plan: &KohaPlan) -> String {
    let mut text = format!(
        "files of invoices: {} brought ({} bytes), {} already here\n",
        done.brought, done.bytes, done.again
    );
    let left = [
        (done.no_invoice, "their invoice did not come"),
        (done.empty, "empty"),
        (done.too_large, "larger than 20 MB"),
        (
            done.too_many,
            "their invoice has the most documents one keeps",
        ),
        (
            plan.invoice_files.unread,
            "past the bytes the switch reads from one dump",
        ),
        (
            plan.invoice_files.others,
            "of something other than an invoice",
        ),
    ];
    for (count, why) in left {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "files of invoices left out: {count}: {why}").unwrap_or_default();
        }
    }
    text
}
