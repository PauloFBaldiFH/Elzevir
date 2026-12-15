// SPDX-License-Identifier: GPL-3.0-or-later
//! The card batches of `migrate-koha` and `switch-from-koha`
//! (docs/specs/circulation/patron-cards.md, item 47).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    CardBatchesRead, KohaCardBatchOutcome, KohaCardBatchWritten, KohaPlan,
};
use elzevir_store::ElzevirStore;

/// The batches, all in one command, after the patrons they hold; then the report.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let written = migrate(store, plan)?;
    Ok(report(&written, &plan.card_batches_read))
}

fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<Vec<KohaCardBatchWritten>, String> {
    if plan.card_batches.is_empty() {
        return Ok(Vec::new());
    }
    let answer = store
        .submit(WriteCommand::MigrateKohaCardBatches(
            plan.card_batches.clone(),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::KohaCardBatchesMigrated(written) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok(written)
}

/// The report: counts, then each batch renumbered, left out or shortened by Koha number.
/// No patron is named: Koha's batch numbers are enough to find a batch.
fn report(written: &[KohaCardBatchWritten], read: &CardBatchesRead) -> String {
    let mut added = 0;
    let mut updated = 0;
    let mut unchanged = 0;
    let mut entries = 0;
    for batch in written {
        match batch.outcome {
            KohaCardBatchOutcome::Added(_) => added += 1,
            KohaCardBatchOutcome::Updated(_) => updated += 1,
            KohaCardBatchOutcome::Unchanged(_) => unchanged += 1,
            KohaCardBatchOutcome::Empty => continue,
        }
        entries += batch.entries;
    }
    let mut text = format!(
        "patron card batches: {} read, {added} brought, {updated} updated, {unchanged} \
         already here\n\
         patron card batch entries: {} read, {entries} brought\n",
        read.batches, read.entries,
    );
    // Writing to a String cannot fail.
    for batch in written {
        let id = batch.koha_id;
        if let Some(number) = batch.renumbered() {
            writeln!(
                text,
                "patron card batch {id}: number taken, brought as {}",
                number.0
            )
            .unwrap_or_default();
        }
        if batch.outcome == KohaCardBatchOutcome::Empty {
            writeln!(text, "patron card batch {id}: no patron came, left out").unwrap_or_default();
        } else if batch.left_out > 0 {
            writeln!(
                text,
                "patron card batch {id}: {} entries without a patron that came, left out",
                batch.left_out
            )
            .unwrap_or_default();
        }
        if batch.cut > 0 {
            writeln!(
                text,
                "patron card batch {id}: past 1,000 entries, the last {} left out",
                batch.cut
            )
            .unwrap_or_default();
        }
    }
    let counts = [
        (
            read.descriptions_cut,
            "patron card batch descriptions cut to 500 characters",
        ),
        (
            read.rows_left,
            "patron card batch rows without a number, left out",
        ),
    ];
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use elzevir_app::card_batches::CardBatchId;

    use super::*;

    fn written(
        koha_id: u64,
        outcome: KohaCardBatchOutcome,
        entries: usize,
    ) -> KohaCardBatchWritten {
        KohaCardBatchWritten {
            koha_id,
            outcome,
            entries,
            left_out: 0,
            cut: 0,
        }
    }

    #[test]
    fn the_report_counts_and_names_card_batches_by_koha_number() {
        let mut gaps = written(3, KohaCardBatchOutcome::Added(CardBatchId(3)), 2);
        gaps.left_out = 3;
        let mut long = written(8, KohaCardBatchOutcome::Updated(CardBatchId(8)), 1_000);
        long.cut = 12;
        let mut empty = written(9, KohaCardBatchOutcome::Empty, 0);
        empty.left_out = 1;
        let batches = [
            gaps,
            written(7, KohaCardBatchOutcome::Added(CardBatchId(13)), 1),
            long,
            empty,
            written(12, KohaCardBatchOutcome::Unchanged(CardBatchId(12)), 4),
        ];
        let read = CardBatchesRead {
            batches: 5,
            entries: 1_024,
            numberless: 2,
            descriptions_cut: 1,
            rows_left: 2,
        };
        assert_eq!(
            report(&batches, &read),
            "patron card batches: 5 read, 2 brought, 1 updated, 1 already here\n\
             patron card batch entries: 1024 read, 1007 brought\n\
             patron card batch 3: 3 entries without a patron that came, left out\n\
             patron card batch 7: number taken, brought as 13\n\
             patron card batch 8: past 1,000 entries, the last 12 left out\n\
             patron card batch 9: no patron came, left out\n\
             patron card batch descriptions cut to 500 characters: 1\n\
             patron card batch rows without a number, left out: 2\n"
        );
    }

    #[test]
    fn a_dump_without_card_batches_reports_zeros() {
        assert_eq!(
            report(&[], &CardBatchesRead::default()),
            "patron card batches: 0 read, 0 brought, 0 updated, 0 already here\n\
             patron card batch entries: 0 read, 0 brought\n"
        );
    }
}
