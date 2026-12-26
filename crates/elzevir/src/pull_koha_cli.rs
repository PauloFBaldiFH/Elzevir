// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir pull-koha`: Koha's list of holds to pull on a copy of the library against the
//! Elzevir's on the same copy after the switch (docs/specs/circulation/holds-to-pull.md,
//! section 4).

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::holds_to_pull::{
    KohaPullList, KohaPullRow, PullCheck, PullFilter, PullListRow, PullOrder, PullPart,
    compare_pull_lists,
};
use elzevir_app::loans::LoanDesk;
use elzevir_store::ElzevirStore;
use jiff::civil::Date;

use crate::open_store;

/// Largest recorded list read, far above the rows of a large library.
const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;

/// `elzevir pull-koha`.
#[derive(Args)]
pub(crate) struct PullKohaArgs {
    /// Institution data directory that received the switch.
    #[arg(long)]
    data_dir: PathBuf,
    /// The JSON written by `tools/holds-recorder/pull.py` for the same copy.
    list: PathBuf,
}

/// Prints the comparison and fails when any record's row differs or is on one side only.
pub(crate) fn run(args: &PullKohaArgs) -> Result<(), String> {
    let koha = read_list(&args.list)?;
    let day = |name: &str, text: &str| {
        text.parse::<Date>()
            .map_err(|e| format!("{}: `{name}` is not YYYY-MM-DD: {e}", args.list.display()))
    };
    let filter = PullFilter {
        first: day("first", &koha.first)?,
        last: day("last", &koha.last)?,
        branch: None,
    };
    let data = open_store(&args.data_dir)?;
    let ours = data
        .store
        // The list of Koha is of the day it ends on.
        .holds_to_pull(filter, filter.last, PullOrder::Shelf, PullPart::Whole)
        .map_err(|e| e.to_string())?
        .rows
        .iter()
        .map(|row| in_koha_keys(&data.store, row))
        .collect::<Result<Vec<_>, _>>()?;
    let checks = compare_pull_lists(&koha.rows, &ours);
    print!("{}", report(&koha, &checks));
    if checks.iter().all(PullCheck::agrees) {
        Ok(())
    } else {
        Err("the list differs from Koha's".to_owned())
    }
}

fn read_list(path: &PathBuf) -> Result<KohaPullList, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if size > MAX_LIST_BYTES {
        return Err(format!(
            "{}: larger than {MAX_LIST_BYTES} bytes",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The Elzevir's row put in Koha's keys.
fn in_koha_keys(store: &ElzevirStore, row: &PullListRow) -> Result<KohaPullRow, String> {
    let (biblionumber, borrowernumber) = store
        .koha_pull_keys(row.instance, row.first_hold.patron)
        .map_err(|e| e.to_string())?;
    let key = |text: Option<String>, what: &str| {
        text.and_then(|text| text.parse::<u64>().ok())
            .ok_or_else(|| {
                format!(
                    "{what} of the row of \"{}\" did not come from Koha",
                    row.title
                )
            })
    };
    Ok(KohaPullRow {
        biblionumber: key(biblionumber, "the record")?,
        pull: row.to_pull,
        available: u32::try_from(row.items.len()).unwrap_or(u32::MAX),
        patrons: row.patrons,
        borrowernumber: key(borrowernumber, "the patron of the first hold")?,
        placed_on: row.first_hold.placed_on.to_string(),
        pickup: row.first_hold.pickup.clone(),
    })
}

fn line(row: &KohaPullRow) -> String {
    format!(
        "pull {} of {} available, {} patrons, first hold {} on {} at {}",
        row.pull, row.available, row.patrons, row.borrowernumber, row.placed_on, row.pickup
    )
}

fn report(koha: &KohaPullList, checks: &[PullCheck]) -> String {
    let mut text = format!("holds placed from {} to {}\n", koha.first, koha.last);
    for check in checks {
        // Writing to a String cannot fail.
        let _written = match check {
            PullCheck::Same(row) => writeln!(text, "same     {}: {}", row.biblionumber, line(row)),
            PullCheck::Differs { koha, elzevir } => writeln!(
                text,
                "DIFFERS  {}: Koha {}; Elzevir {}",
                koha.biblionumber,
                line(koha),
                line(elzevir)
            ),
            PullCheck::OnlyKoha(row) => {
                writeln!(text, "ONLY KOHA {}: {}", row.biblionumber, line(row))
            }
            PullCheck::OnlyElzevir(row) => {
                writeln!(text, "ONLY ELZEVIR {}: {}", row.biblionumber, line(row))
            }
        };
    }
    let same = checks.iter().filter(|check| check.agrees()).count();
    // Writing to a String cannot fail.
    let _written = writeln!(text, "{same} of {} records the same", checks.len());
    text
}
