// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir auto-renew-koha`: the automatic renewals Koha made on a copy of the library
//! against those the Elzevir makes on the same copy after the switch
//! (docs/specs/circulation/automatic-renewal.md, items 21 to 23).

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_auto_renewals::{
    KohaAutoRenewalRun, KohaRenewedLoan, RenewedLoanCheck, compare_renewed_loans,
};
use elzevir_app::koha_due_notices::{DueNoticeCheck, KohaDueNotice, compare_due_notices};
use jiff::civil::DateTime;

use crate::open_store;

/// Largest recorded run read, far above the loans of a large library.
const MAX_RUN_BYTES: u64 = 64 * 1024 * 1024;

/// `elzevir auto-renew-koha`.
#[derive(Args)]
pub(crate) struct AutoRenewKohaArgs {
    /// Institution data directory that received the switch of the copy before Koha's run.
    #[arg(long)]
    data_dir: PathBuf,
    /// The JSON written by `tools/koha-parity/auto_renewals.py` after Koha's run.
    run: PathBuf,
}

/// Runs the Elzevir's automatic renewal at the moment of Koha's, prints the comparison,
/// and fails when any loan or notice differs or is on one side only.
pub(crate) fn run(args: &AutoRenewKohaArgs) -> Result<(), String> {
    let koha = read_run(&args.run)?;
    let config = crate::config::load(&args.data_dir)?;
    let at = koha
        .run_at
        .parse::<DateTime>()
        .map_err(|e| {
            format!(
                "{}: `run_at` is not a date and time: {e}",
                args.run.display()
            )
        })?
        .to_zoned(config.time_zone.clone())
        .map_err(|e| e.to_string())?;
    let data = open_store(&args.data_dir)?;
    let answer = data
        .store
        .submit(WriteCommand::Circulation(CirculationCommand::AutoRenew {
            at: at.clone(),
            base: config.automatic_renewal.base,
            notices: config.automatic_renewal.notices,
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    if !matches!(answer, WriteOutput::Circulation(_)) {
        return Err("unexpected answer from the store".to_owned());
    }
    let (loans, notices) = data
        .store
        .koha_auto_renewals(at.date(), &config.time_zone)
        .map_err(|e| e.to_string())?;
    let loan_checks = compare_renewed_loans(&koha.loans, &loans);
    let notice_checks = compare_due_notices(&koha.notices, &notices);
    print!("{}", report(&koha, &loan_checks, &notice_checks));
    if loan_checks.iter().all(RenewedLoanCheck::agrees)
        && notice_checks.iter().all(DueNoticeCheck::agrees)
    {
        Ok(())
    } else {
        Err("the automatic renewals differ from Koha's".to_owned())
    }
}

fn read_run(path: &PathBuf) -> Result<KohaAutoRenewalRun, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if size > MAX_RUN_BYTES {
        return Err(format!(
            "{}: larger than {MAX_RUN_BYTES} bytes",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn loan_line(loan: &KohaRenewedLoan) -> String {
    format!(
        "item {} of {}: {}, due {}, {} renewals",
        loan.itemnumber,
        loan.borrowernumber,
        loan.result.as_deref().unwrap_or("no result"),
        loan.due,
        loan.renewals
    )
}

fn notice_line(notice: &KohaDueNotice) -> String {
    let items: Vec<String> = notice.itemnumbers.iter().map(u64::to_string).collect();
    format!(
        "{} to {} from {}, items {}",
        notice.letter_code,
        notice.borrowernumber,
        notice.branchcode,
        items.join(" ")
    )
}

fn report(
    koha: &KohaAutoRenewalRun,
    loans: &[RenewedLoanCheck],
    notices: &[DueNoticeCheck],
) -> String {
    let mut text = format!("automatic renewals at {}\n", koha.run_at);
    for check in loans {
        // Writing to a String cannot fail.
        let _written = match check {
            RenewedLoanCheck::Same(loan) => writeln!(text, "same         {}", loan_line(loan)),
            RenewedLoanCheck::Differs { koha, elzevir } => writeln!(
                text,
                "DIFFERS      Koha {}; Elzevir {}",
                loan_line(koha),
                loan_line(elzevir)
            ),
            RenewedLoanCheck::OnlyKoha(loan) => {
                writeln!(text, "ONLY KOHA    {}", loan_line(loan))
            }
            RenewedLoanCheck::OnlyElzevir(loan) => {
                writeln!(text, "ONLY ELZEVIR {}", loan_line(loan))
            }
        };
    }
    for check in notices {
        // Writing to a String cannot fail.
        let _written = match check {
            DueNoticeCheck::Same(notice) => writeln!(text, "same         {}", notice_line(notice)),
            DueNoticeCheck::Differs { koha, elzevir } => writeln!(
                text,
                "DIFFERS      Koha {}; Elzevir {}",
                notice_line(koha),
                notice_line(elzevir)
            ),
            DueNoticeCheck::OnlyKoha(notice) => {
                writeln!(text, "ONLY KOHA    {}", notice_line(notice))
            }
            DueNoticeCheck::OnlyElzevir(notice) => {
                writeln!(text, "ONLY ELZEVIR {}", notice_line(notice))
            }
        };
    }
    // Writing to a String cannot fail.
    let _written = writeln!(
        text,
        "{} of {} loans and {} of {} notices the same; {} Koha notices by SMS or phone not \
         compared",
        loans.iter().filter(|check| check.agrees()).count(),
        loans.len(),
        notices.iter().filter(|check| check.agrees()).count(),
        notices.len(),
        koha.not_by_email
    );
    text
}
