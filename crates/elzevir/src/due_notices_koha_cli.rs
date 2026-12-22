// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir due-notices-koha`: the notices before and on the due date Koha queued on a copy
//! of the library against those the Elzevir gives on the same copy after the switch
//! (docs/specs/circulation/due-notices.md, items 18 to 20).

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::koha_due_notices::{
    DueNoticeCheck, KohaDueNotice, KohaDueNoticeList, compare_due_notices,
};
use jiff::civil::{Date, Time};

use crate::open_store_with;

/// Largest recorded list read, far above the notices of a large library's day.
const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;

/// `elzevir due-notices-koha`.
#[derive(Args)]
pub(crate) struct DueNoticesKohaArgs {
    /// Institution data directory that received the switch.
    #[arg(long)]
    data_dir: PathBuf,
    /// The JSON written by `tools/koha-parity/due_notices.py` on the same copy.
    list: PathBuf,
}

/// Prints the comparison and fails when any notice differs or is on one side only.
pub(crate) fn run(args: &DueNoticesKohaArgs) -> Result<(), String> {
    let koha = read_list(&args.list)?;
    let day: Date = koha
        .day
        .parse()
        .map_err(|e| format!("{}: `day` is not YYYY-MM-DD: {e}", args.list.display()))?;
    let loaded = crate::config::load(&args.data_dir)?;
    let zone = loaded.time_zone.clone();
    // The run counts calendar days, so any moment of the day gives the same notices.
    let at = day
        .to_datetime(Time::midnight())
        .to_zoned(zone)
        .map_err(|e| e.to_string())?;
    let data = open_store_with(&args.data_dir, loaded.choices())?;
    let ours = data
        .store
        .koha_due_notices(&at)
        .map_err(|e| e.to_string())?;
    let checks = compare_due_notices(&koha.notices, &ours);
    print!("{}", report(&koha, &checks));
    if checks.iter().all(DueNoticeCheck::agrees) {
        Ok(())
    } else {
        Err("the notices differ from Koha's".to_owned())
    }
}

fn read_list(path: &PathBuf) -> Result<KohaDueNoticeList, String> {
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

fn line(notice: &KohaDueNotice) -> String {
    let items: Vec<String> = notice.itemnumbers.iter().map(u64::to_string).collect();
    format!(
        "{} by {} to {} from {}, items {}",
        notice.letter_code,
        notice.message_transport_type,
        notice.borrowernumber,
        notice.branchcode,
        items.join(" ")
    )
}

fn report(koha: &KohaDueNoticeList, checks: &[DueNoticeCheck]) -> String {
    let mut text = format!("notices before and on the due date on {}\n", koha.day);
    for check in checks {
        // Writing to a String cannot fail.
        let _written = match check {
            DueNoticeCheck::Same(notice) => writeln!(text, "same         {}", line(notice)),
            DueNoticeCheck::Differs { koha, elzevir } => writeln!(
                text,
                "DIFFERS      Koha {}; Elzevir {}",
                line(koha),
                line(elzevir)
            ),
            DueNoticeCheck::OnlyKoha(notice) => writeln!(text, "ONLY KOHA    {}", line(notice)),
            DueNoticeCheck::OnlyElzevir(notice) => {
                writeln!(text, "ONLY ELZEVIR {}", line(notice))
            }
        };
    }
    let same = checks.iter().filter(|check| check.agrees()).count();
    // Writing to a String cannot fail.
    let _written = writeln!(
        text,
        "{same} of {} notices the same; {} Koha notices by phone or print not compared",
        checks.len(),
        koha.not_compared
    );
    text
}
