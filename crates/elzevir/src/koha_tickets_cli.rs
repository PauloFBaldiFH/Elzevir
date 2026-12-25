// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog concerns of `migrate-koha` and `switch-from-koha`
//! (docs/specs/opac/record-reports.md, items 19 to 21).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaTickets, KohaTicketsMigrated};
use elzevir_app::record_reports::RecordReportCommand;
use elzevir_store::ElzevirStore;

/// Writes the concerns that wait, after the records and the patrons they name; answers the
/// report, which only counts.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = KohaTicketsMigrated::default();
    if !plan.tickets.open.is_empty() {
        let command = RecordReportCommand::MigrateKoha(plan.tickets.open.clone());
        let answer = store
            .submit(WriteCommand::RecordReports(command))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::RecordReportsMigrated(written) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done = written;
    }
    Ok(report(&done, &plan.tickets))
}

fn report(done: &KohaTicketsMigrated, read: &KohaTickets) -> String {
    let mut text = format!(
        "catalog concerns: {} brought as mistakes reported, {} found again from an earlier switch\n",
        done.kept, done.again
    );
    for (count, what) in [
        (read.solved, "already solved, left out"),
        (done.record_missing, "whose record did not come, left out"),
        (
            read.unreadable,
            "without a record, words or a day, left out",
        ),
        (read.cut, "longer than 1,000 characters, cut"),
    ] {
        if count > 0 {
            // Writing to a String cannot fail.
            writeln!(text, "catalog concerns {what}: {count}").unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_says_nothing_of_what_was_written() {
        let done = KohaTicketsMigrated {
            kept: 2,
            again: 0,
            record_missing: 1,
        };
        let read = KohaTickets {
            solved: 4,
            ..KohaTickets::default()
        };
        assert_eq!(
            report(&done, &read),
            "catalog concerns: 2 brought as mistakes reported, 0 found again from an earlier \
             switch\n\
             catalog concerns already solved, left out: 4\n\
             catalog concerns whose record did not come, left out: 1\n"
        );
    }
}
