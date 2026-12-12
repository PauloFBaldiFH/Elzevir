// SPDX-License-Identifier: GPL-3.0-or-later
//! The label batches of `migrate-koha` and `switch-from-koha`
//! (docs/specs/catalog/labels.md, items 67 to 69).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaBatchOutcome, KohaBatchWritten, KohaPlan, LabelBatchesRead};
use elzevir_store::ElzevirStore;

/// The batches, all in one command, after the Items they hold.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(Vec<KohaBatchWritten>, LabelBatchesRead), String> {
    let read = plan.label_batches_read.clone();
    if plan.label_batches.is_empty() {
        return Ok((Vec::new(), read));
    }
    let answer = store
        .submit(WriteCommand::MigrateKohaLabelBatches(
            plan.label_batches.clone(),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::KohaLabelBatchesMigrated(written) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((written, read))
}

/// The report: counts, then each batch renumbered, left out or shortened by Koha number
/// (items 67 and 68). A batch's description is not printed: Koha's numbers are enough to
/// find it.
pub(crate) fn report(written: &[KohaBatchWritten], read: &LabelBatchesRead) -> String {
    let mut added = 0;
    let mut updated = 0;
    let mut unchanged = 0;
    let mut entries = 0;
    for batch in written {
        match batch.outcome {
            KohaBatchOutcome::Added(_) => added += 1,
            KohaBatchOutcome::Updated(_) => updated += 1,
            KohaBatchOutcome::Unchanged(_) => unchanged += 1,
            KohaBatchOutcome::Empty => continue,
        }
        entries += batch.entries;
    }
    let mut text = format!(
        "label batches: {} read, {added} brought, {updated} updated, {unchanged} already here\n\
         label batch entries: {} read, {entries} brought\n",
        read.batches, read.entries,
    );
    // Writing to a String cannot fail.
    for batch in written {
        let id = batch.koha_id;
        if let Some(number) = batch.renumbered() {
            writeln!(
                text,
                "label batch {id}: number taken, brought as {}",
                number.0
            )
            .unwrap_or_default();
        }
        if batch.outcome == KohaBatchOutcome::Empty {
            writeln!(text, "label batch {id}: no Item came, left out").unwrap_or_default();
        } else if batch.left_out > 0 {
            writeln!(
                text,
                "label batch {id}: {} entries without an Item that came, left out",
                batch.left_out
            )
            .unwrap_or_default();
        }
        if batch.cut > 0 {
            writeln!(
                text,
                "label batch {id}: past 5,000 entries, the last {} left out",
                batch.cut
            )
            .unwrap_or_default();
        }
    }
    let counts = [
        (
            read.descriptions_cut,
            "label batch descriptions cut to 500 characters",
        ),
        (
            read.rows_left,
            "label batch rows without a number, left out",
        ),
        (
            read.card_rows,
            "patron card batch rows (they come with patron card batches)",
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
    use elzevir_app::label_batches::LabelBatchId;

    use super::*;

    fn written(koha_id: u64, outcome: KohaBatchOutcome, entries: usize) -> KohaBatchWritten {
        KohaBatchWritten {
            koha_id,
            outcome,
            entries,
            left_out: 0,
            cut: 0,
        }
    }

    #[test]
    fn the_report_counts_and_names_batches_by_koha_number() {
        let mut gaps = written(3, KohaBatchOutcome::Added(LabelBatchId(3)), 2);
        gaps.left_out = 3;
        let mut long = written(8, KohaBatchOutcome::Updated(LabelBatchId(8)), 5_000);
        long.cut = 12;
        let mut empty = written(9, KohaBatchOutcome::Empty, 0);
        empty.left_out = 1;
        let batches = [
            gaps,
            written(7, KohaBatchOutcome::Added(LabelBatchId(13)), 1),
            long,
            empty,
            written(12, KohaBatchOutcome::Unchanged(LabelBatchId(12)), 4),
        ];
        let read = LabelBatchesRead {
            batches: 5,
            entries: 5_024,
            numberless: 2,
            descriptions_cut: 1,
            rows_left: 0,
            card_rows: 6,
        };
        assert_eq!(
            report(&batches, &read),
            "label batches: 5 read, 2 brought, 1 updated, 1 already here\n\
             label batch entries: 5024 read, 5007 brought\n\
             label batch 3: 3 entries without an Item that came, left out\n\
             label batch 7: number taken, brought as 13\n\
             label batch 8: past 5,000 entries, the last 12 left out\n\
             label batch 9: no Item came, left out\n\
             label batch descriptions cut to 500 characters: 1\n\
             patron card batch rows (they come with patron card batches): 6\n"
        );
    }

    #[test]
    fn a_dump_without_batches_reports_zeros() {
        assert_eq!(
            report(&[], &LabelBatchesRead::default()),
            "label batches: 0 read, 0 brought, 0 updated, 0 already here\n\
             label batch entries: 0 read, 0 brought\n"
        );
    }
}
