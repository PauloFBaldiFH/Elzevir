// SPDX-License-Identifier: GPL-3.0-or-later
//! The interlibrary loans in `switch-from-koha` (docs/specs/circulation/interlibrary-loan.md,
//! section 10): the partners and then the requests, after the patrons and the Items they
//! name, and the module on when Koha had it on.

use std::fmt::Write as _;

use elzevir_app::circulation_settings::CirculationSettingsCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaRequestsMigrated, KohaTerms};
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
    if read.copies_used {
        crate::koha_cash_cli::turn_on(store, Module::ArticleCopies)?;
    }
    let terms = &read.terms;
    if !terms.choices.is_empty() {
        let values = terms.choices.clone();
        store
            .submit(WriteCommand::CirculationSettings(
                CirculationSettingsCommand::MigrateKoha { values },
            ))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
    }
    let mut text = format!(
        "requests to other libraries: {} brought; partner libraries: {}; batches of requests: \
         {}\n\
         the module of the interlibrary loans is {}\n\
         copies of articles: {} brought, {} left out\n\
         the module of the copies of articles is {}\n",
        done.requests,
        done.partners,
        done.batches,
        if read.used { "on" } else { "off, as in Koha" },
        done.copies,
        done.copies_left + read.copies_left,
        if read.copies_used {
            "on"
        } else {
            "off, as in Koha"
        }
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
        (
            done.batches_without_branch,
            "batches of requests of no branch that came, left out",
        ),
        (
            read.batches_of_nobody,
            "batches of requests of a patron and with no request, whose patron is not said here",
        ),
        (read.cut, "texts past the limit, cut"),
    ];
    for (count, what) in counts {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    terms_told(&mut text, terms);
    Ok(text)
}

/// Tells what came of the terms, and what did not.
fn terms_told(text: &mut String, terms: &KohaTerms) {
    for (choice, _) in &terms.choices {
        writeln!(text, "policy choices: {} brought", choice.0.key()).unwrap_or_default();
    }
    for key in &terms.left {
        writeln!(
            text,
            "to write under Administration, for the text of Koha is too long: {key}"
        )
        .unwrap_or_default();
    }
    if !terms.other_types.is_empty() {
        writeln!(
            text,
            "types of request with other terms in Koha, which take here those of the books or \
             of the copies: {}",
            terms.other_types.join(", ")
        )
        .unwrap_or_default();
    }
}
