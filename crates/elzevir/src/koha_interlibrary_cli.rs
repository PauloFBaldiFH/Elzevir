// SPDX-License-Identifier: GPL-3.0-or-later
//! The interlibrary loans in `switch-from-koha` (docs/specs/circulation/interlibrary-loan.md,
//! section 10): the partners and then the requests, after the patrons and the Items they
//! name, and the module on when Koha had it on.

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaRequestsMigrated};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Brings them and tells what came.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let read = &plan.interlibrary;
    let mut done = KohaRequestsMigrated::default();
    for batch in read.batches() {
        let answer = store
            .submit(WriteCommand::BringKohaInterlibrary(Box::new(batch)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaInterlibraryBrought(write) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(write);
    }
    if read.used {
        crate::koha_cash_cli::turn_on(store, Module::InterlibraryLoan)?;
    }
    let mut text = format!(
        "requests to other libraries: {} brought; partner libraries: {}\n\
         the module of the interlibrary loans is {}\n",
        done.requests,
        done.partners,
        if read.used { "on" } else { "off, as in Koha" }
    );
    let counts = [
        (
            read.also_patrons,
            "partners that came as patrons too, for they have loans, holds or an account",
        ),
        (
            done.books,
            "books of partners that are here, which are told from the library's own",
        ),
        (
            read.records.saturating_sub(done.books),
            "records Koha made for a request and leaves when it ends, which are in the catalog as \
             there, hidden from the public",
        ),
        (
            read.other_status,
            "requests with a status of a program Koha uses, which go on from the approval, or \
             are ended when they were; their page says the status",
        ),
        (
            done.without_patron,
            "requests whose patron did not come, which name nobody",
        ),
        (
            done.without_branch,
            "requests of a branch that did not come, left out",
        ),
        (
            read.requests_left,
            "requests without a number, a branch or a day in Koha, left out",
        ),
        (read.cut, "texts past the limit, cut"),
    ];
    for (count, what) in counts {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    Ok(text)
}
