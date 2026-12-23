// SPDX-License-Identifier: GPL-3.0-or-later
//! The rehearsal of the renewal of a patron's loans, and the renewal of each as it was
//! shown (docs/specs/circulation/renewal.md, items 22 to 26).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::renewal_rehearsal::{
    MAX_LOANS, RehearsalRefusal, RehearsedRenewal, RenewalRehearsal,
};
use elzevir_app::trail::{TrailReader as _, What, describe};
use jiff::civil::Date;

use super::debt::{limit, save_money};
use super::renewal_fines::{LENT, after, counting_from_now};
use super::*;

/// Three days after the loans of [`three_late`] were due.
fn now() -> Zoned {
    let due = "2026-11-09T23:59:00-03:00[America/Sao_Paulo]";
    after(&due.parse().unwrap(), 3)
}

/// Three loans, three days late at 1.00 a day, and a fourth one due later.
fn three_late(dir: &tempfile::TempDir) -> Library {
    let library = counting_from_now(dir);
    for barcode in ["0001", "0002", "0003", "0004"] {
        library.item(barcode, ItemStatus::default());
        let lent = if barcode == "0004" {
            "2026-11-10T10:00:00-03:00"
        } else {
            LENT
        };
        library.lend(barcode, lent, true).unwrap();
    }
    library
}

fn asked(library: &Library, due_until: Option<Date>, at: Zoned) -> RenewalRehearsal {
    RenewalRehearsal {
        patron: library.patron,
        due_until,
        desk: Some(library.central),
        at,
    }
}

fn rehearsed(library: &Library, asked: RenewalRehearsal) -> Vec<RehearsedRenewal> {
    let command = WriteCommand::Circulation(CirculationCommand::RehearseRenewals(asked));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::RenewalsRehearsed(loans))) => loans,
        other => panic!("{other:?}"),
    }
}

fn confirmed(library: &Library, one: &RehearsedRenewal, at: &Zoned) -> Result<Renewed, String> {
    let request = one.renewal(Some(library.central), at).unwrap();
    let command = WriteCommand::Circulation(CirculationCommand::Renew(request));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::Renewed(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => {
            Err(refusal.message_key().to_owned())
        }
        other => panic!("{other:?}"),
    }
}

/// Everything a renewal writes, as text.
fn written(library: &Library) -> String {
    let all = |table: &str, columns: &str| -> String {
        library.read(&format!(
            "SELECT coalesce(group_concat(concat_ws('|', {columns}), ';'), '') FROM {table}"
        ))
    };
    [
        all("loans", "id, due, renewals, renewed_at"),
        all("account_lines", "id, amount, outstanding, status"),
        all("patron_restrictions", "id, kind"),
        all("notices", "id"),
    ]
    .join("\n")
}

#[test]
fn a_rehearsal_says_what_the_renewals_then_do_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = three_late(&dir);
    // Two fines of 3.00 pass this limit, so the first renewals decide about the last ones.
    save_money(
        &library,
        Choice(ChoiceKey::RenewalDebtLimit),
        limit(500),
        Some("fictional limit"),
    )
    .unwrap();
    let before = written(&library);
    let shown = rehearsed(&library, asked(&library, None, now()));
    assert_eq!(written(&library), before);

    let barcodes: Vec<&str> = shown.iter().map(|one| one.barcode.as_str()).collect();
    assert_eq!(barcodes, ["0001", "0002", "0003", "0004"]);
    let fines: Vec<Option<i64>> = shown
        .iter()
        .filter_map(|one| one.outcome.as_ref().ok())
        .map(|renewal| renewal.fine.map(|fine| fine.0))
        .collect();
    assert_eq!(fines, [Some(300), Some(300)]);
    for refused in &shown[2..] {
        assert!(
            matches!(
                refused.outcome,
                Err(RenewRefusal::Refused(RenewalRefusal::TooMuchOwing { .. }))
            ),
            "{refused:?}"
        );
    }

    for one in &shown[..2] {
        let done = confirmed(&library, one, &now()).unwrap();
        let shown = one.outcome.as_ref().unwrap();
        assert_eq!((done.due.date(), done.fine), (shown.after, shown.fine));
    }
    assert_eq!(
        library.fines(library.patron),
        "3.00/3.00/RENEWED;3.00/3.00/RENEWED"
    );
}

#[test]
fn a_renewal_is_as_it_was_shown_or_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = three_late(&dir);
    let shown = rehearsed(&library, asked(&library, None, now()));
    let changed = Err("renew-error-changed".to_owned());

    // Sent twice, it renews once.
    assert!(confirmed(&library, &shown[0], &now()).is_ok());
    let once = written(&library);
    assert_eq!(confirmed(&library, &shown[0], &now()), changed);
    // The next day the fine is another, and what the command had written is taken back.
    let tomorrow = now().tomorrow().unwrap();
    assert_eq!(confirmed(&library, &shown[1], &tomorrow), changed);
    assert_eq!(written(&library), once);

    // Given back and lent to someone else, it is not the loan that was shown.
    library
        .give_back("0004", library.central, "2026-11-12T10:00:00-03:00")
        .unwrap();
    let other = library.another_patron("FICT0002", library.central);
    library
        .lend_to(other, "0004", "2026-11-12T10:01:00-03:00", true)
        .unwrap();
    assert_eq!(confirmed(&library, &shown[3], &now()), changed);
}

#[test]
fn only_the_loans_due_up_to_the_day_enter_and_not_too_many() {
    let dir = tempfile::tempdir().unwrap();
    let library = three_late(&dir);
    let until = |day: &str| {
        let day = Some(day.parse().unwrap());
        rehearsed(&library, asked(&library, day, now())).len()
    };
    assert_eq!(until("2026-11-08"), 0);
    assert_eq!(until("2026-11-09"), 3);
    assert_eq!(until("2026-11-17"), 4);

    for number in 5..=MAX_LOANS + 1 {
        let barcode = format!("{number:04}");
        library.item(&barcode, ItemStatus::default());
        library.lend(&barcode, LENT, true).unwrap();
    }
    let command = CirculationCommand::RehearseRenewals(asked(&library, None, now()));
    let refused = submit(&library.store, WriteCommand::Circulation(command));
    let expected = CirculationRefusal::Rehearsal(RehearsalRefusal::TooMany {
        loans: MAX_LOANS + 1,
    });
    assert!(
        matches!(&refused, Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal)))
            if *refusal == expected),
        "{refused:?}"
    );
}

#[test]
fn the_rehearsal_is_in_the_history_of_the_patron_and_names_no_item() {
    let dir = tempfile::tempdir().unwrap();
    let library = three_late(&dir);
    rehearsed(&library, asked(&library, None, now()));
    let kept: String = library.read(
        "SELECT command FROM audit_log WHERE kind = 'circ.rehearse_renewals' ORDER BY seq DESC",
    );
    assert!(!kept.contains("000"), "{kept}");
    let page = library
        .store
        .trail(AuditEntity::Patron, library.patron.0, 0, 50)
        .unwrap();
    let last = page.entries.first().unwrap();
    assert!(
        matches!(describe(last, None), What::Done { kind, barcode: None, .. }
            if kind == "circ.rehearse_renewals")
    );
}
