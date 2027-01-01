// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a late loan whose whole fine is paid, against the cases recorded on the Koha
//! oracle by `tools/koha-parity/renew_when_paid.pl` (docs/specs/circulation/renewal.md,
//! item 6d).

use elzevir_app::accounts::{ManualEntry, PaidRenewal, SendId, UseCredits};
use elzevir_app::loans::RenewalChannel;
use elzevir_domain::account::ManualKind;

use super::debt::{limit, save_money};
use super::hold_end::choose;
use super::renewal_fines::{DUE, LENT, after, cents, counting_from_now};
use super::*;

const ORACLE: &str = include_str!("../data/koha-renew-when-paid-oracle.tsv");

/// What Koha calls the outcome of the renewal.
fn answer(outcome: &Result<Renewed, RenewRefusal>) -> &'static str {
    match outcome {
        Ok(_) => "ok",
        Err(RenewRefusal::Refused(refusal)) => {
            elzevir_app::koha_parity::renewal_answer(Err(refusal))
        }
        Err(other) => panic!("{other:?}"),
    }
}

impl Library {
    fn circulate(&self, command: CirculationCommand) -> CirculationOutput {
        match submit(&self.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => output,
            other => panic!("{other:?}"),
        }
    }

    /// Pays, writes off or uses a credit of `amount` for `patron`: the renewals it tried.
    fn settle_by(
        &self,
        (patron, kind): (PatronId, &str),
        amount: Money,
        lines: Vec<AccountLineId>,
        at: &Zoned,
    ) -> Vec<PaidRenewal> {
        let desk = self.central;
        let kind = match kind {
            "PAYMENT" => PaymentKind::Payment,
            "WRITEOFF" => PaymentKind::Writeoff,
            _ => {
                self.circulate(CirculationCommand::PostManual(ManualEntry {
                    patron,
                    kind: ManualKind::Credit,
                    amount,
                    reason: "Crédito fictício".to_owned(),
                    barcode: None,
                    desk,
                    at: at.clone(),
                    send: SendId::parse(&format!("{:064x}", patron.0)).unwrap(),
                }));
                let at = at.clone();
                let used = CirculationCommand::UseCredits(UseCredits { patron, desk, at });
                let CirculationOutput::CreditsUsed(used) = self.circulate(used) else {
                    panic!("no credit used");
                };
                return used.renewals;
            }
        };
        let CirculationOutput::Paid(paid) =
            self.circulate(CirculationCommand::Pay(PaymentRequest {
                patron,
                kind,
                amount,
                lines,
                desk,
                at: at.clone(),
                send: None,
                method: None,
                register: None,
                terminal: None,
            }))
        else {
            panic!("not paid");
        };
        paid.renewals
    }

    /// The account as the recorder writes it, with the names of `items`.
    fn account_of(&self, patron: PatronId, items: &[(&str, String)]) -> String {
        let mut lines = self.read::<String>(&format!(
            "SELECT group_concat(printf('%s:%s%d.%02d/%s%d.%02d/%s',
                        coalesce((SELECT barcode FROM items WHERE id = l.item_id), 'credit'),
                        iif(amount < 0, '-', ''), abs(amount) / 100, abs(amount) % 100,
                        iif(outstanding < 0, '-', ''), abs(outstanding) / 100,
                        abs(outstanding) % 100, coalesce(status, '')), ';')
             FROM (SELECT * FROM account_lines WHERE patron_id = {} ORDER BY id) l",
            patron.0
        ));
        for (name, barcode) in items {
            lines = lines.replace(barcode, name);
        }
        lines
    }
}

/// Puts in place what keeps the loan of the Item with `barcode` from being renewed.
fn stop(library: &Library, dir: &tempfile::TempDir, stopped: &str, barcode: &str) {
    match stopped {
        "count" => library.rules(&[("renewalsallowed", "0")]),
        "hold" => {
            let other = library.another_patron("FICT9999", library.central);
            library
                .hold(other, barcode, HoldLevel::Item, library.central)
                .unwrap();
        }
        "closed" => {
            rusqlite::Connection::open(dir.path().join("elzevir.db"))
                .unwrap()
                .execute(
                    "UPDATE account_lines SET status = 'RETURNED'
                     WHERE item_id = (SELECT id FROM items WHERE barcode = ?1)",
                    [barcode],
                )
                .unwrap();
        }
        _ => {}
    }
}

/// Koha's desk names the debits oldest first, as the account of Elzevir always pays them. The
/// one recorded case where naming them in another order changes what is renewed is left out.
const ANOTHER_ORDER: &str = "1\t1\t0\t2\t2\tPAYMENT\t4\tba";

#[test]
fn paying_the_whole_fine_renews_the_loan_as_koha_does() {
    let cases: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with(ANOTHER_ORDER))
        .map(|line| line.split('\t').collect())
        .collect();
    let mut replayed = 0;
    // One library for each run of cases with the same choices.
    for same in cases.chunk_by(|one, next| one[..3] == next[..3]) {
        let dir = tempfile::tempdir().unwrap();
        let library = counting_from_now(&dir);
        library.rules(&[("reservesallowed", "5"), ("holds_per_record", "5")]);
        let on = ChoiceValue::Boolean(same[0][0] == "1");
        choose(&library, ChoiceKey::RenewWhenFineIsPaid, on);
        for (choice, value) in [
            (ChoiceKey::RenewalDebtLimit, limit(cents(same[0][1]))),
            (
                ChoiceKey::CreditsLowerRenewalDebt,
                ChoiceValue::Boolean(same[0][2] == "1"),
            ),
        ] {
            save_money(&library, Choice(choice), value, Some("fictional")).unwrap();
        }
        for case in same {
            replayed += 1;
            replay(&library, &dir, &case[3..], replayed);
        }
    }
    assert_eq!(replayed, 64);
}

/// Replays the case `number` with a patron and Items of its own.
fn replay(library: &Library, dir: &tempfile::TempDir, case: &[&str], number: usize) {
    let [a, b, kind, amount, named, stopped, outcomes, account] = case[..] else {
        panic!("{case:?}");
    };
    let due: Zoned = DUE.parse().unwrap();
    let patron = library.another_patron(&format!("FICT{number:04}"), library.central);
    let mut items = Vec::new();
    for (name, fine) in [("a", a), ("b", b)] {
        if fine != "-" {
            let barcode = format!("FICT{number:04}{name}");
            library.item(&barcode, ItemStatus::default());
            library.lend_to(patron, &barcode, LENT, true).unwrap();
            items.push((name, barcode));
        }
    }
    library.daily_run(after(&due, a.parse().unwrap()));
    stop(library, dir, stopped, &items.first().unwrap().1);
    let lines = items
        .iter()
        .filter(|(name, _)| named.contains(name))
        .map(|(_, barcode)| {
            AccountLineId(library.read(&format!(
                "SELECT l.id FROM account_lines l JOIN items i ON i.id = l.item_id
                 WHERE i.barcode = '{barcode}'"
            )))
        })
        .collect();
    let (who, amount) = ((patron, kind), Money(cents(amount)));
    let tried = library.settle_by(who, amount, lines, &after(&due, 2));
    assert_eq!(library.account_of(patron, &items), account, "{case:?}");
    let mut said: Vec<String> = tried
        .iter()
        .map(|loan| {
            let own = items.iter().find(|(_, code)| *code == loan.barcode);
            format!("{}:{}", own.unwrap().0, answer(&loan.outcome))
        })
        .collect();
    let mut expected: Vec<&str> = outcomes.split(';').filter(|one| *one != "-").collect();
    if named == "ba" {
        said.sort();
        expected.sort_unstable();
    }
    // The recorder cannot ask Koha what using the credits renewed; the account says it.
    if outcomes != "?" {
        assert_eq!(said, expected, "{case:?}");
    }
    // Out of the way of the next case.
    library.rules(&[("renewalsallowed", "5")]);
    for (_, barcode) in &items {
        library
            .give_back(barcode, library.central, "2026-12-30T10:00:00-03:00")
            .unwrap();
    }
}

/// The History of the Item shows the payment that renewed its loan.
#[test]
fn a_payment_that_renews_is_in_the_history_of_the_item() {
    let due: Zoned = DUE.parse().unwrap();
    for on in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let library = counting_from_now(&dir);
        choose(
            &library,
            ChoiceKey::RenewWhenFineIsPaid,
            ChoiceValue::Boolean(on),
        );
        library.item("0001", ItemStatus::default());
        library.lend("0001", LENT, false).unwrap();
        library.daily_run(after(&due, 1));
        let tried = library.settle_by(
            (library.patron, "PAYMENT"),
            Money(100),
            Vec::new(),
            &after(&due, 1),
        );
        assert_eq!(tried.len(), usize::from(on));
        let touched: i64 = library.read(
            "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE a.kind = 'circ.pay' AND e.entity_kind = 4",
        );
        assert_eq!(touched, i64::from(on));
    }
}

/// EMP-16 of the audit of 2026-12: the renewal that a payment makes left no line of its own and
/// told nobody (items 6c and 6d).
#[test]
fn a_renewal_by_payment_is_kept_and_told_as_the_desks() {
    let due: Zoned = DUE.parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let library = counting_from_now(&dir);
    for choice in [ChoiceKey::RenewWhenFineIsPaid, ChoiceKey::RenewalNotice] {
        choose(&library, choice, ChoiceValue::Boolean(true));
    }
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let renewals = || -> Vec<String> {
        database
            .prepare(
                "SELECT barcode || ' ' || r.channel || ' ' || b.name
                 FROM loan_renewals r JOIN items i ON i.id = r.item_id
                                      JOIN branches b ON b.id = r.branch_id ORDER BY r.id",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    database
        .execute(
            "UPDATE patrons SET email = 'reader@example.org' WHERE id = ?1",
            [library.patron.0],
        )
        .unwrap();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: library.patron,
            notices: elzevir_domain::due_notice::DueNotices {
                checkout: Some(elzevir_domain::due_notice::DueNotice::email(false)),
                ..elzevir_domain::due_notice::DueNotices::default()
            },
            read: None,
        }),
    )
    .unwrap();
    for barcode in ["0001", "0002"] {
        library.item(barcode, ItemStatus::default());
        library.lend(barcode, LENT, true).unwrap();
    }
    let at = after(&due, 1);
    library.daily_run(at.clone());
    // One fine is paid whole at the desk, and only a part of the other.
    let paid = library.settle_by((library.patron, "PAYMENT"), Money(150), Vec::new(), &at);
    assert_eq!(paid.len(), 1);
    assert_eq!(
        renewals(),
        [format!("0001 {} Central", RenewalChannel::Staff.code())]
    );
    assert_eq!(
        library.read::<String>(
            "SELECT i.barcode || ' ' || substr(x.due, 1, 10)
             FROM notices n JOIN notice_items x ON x.notice_id = n.id
                            JOIN items i ON i.id = x.item_id WHERE n.kind = 'RENEWED'"
        ),
        "0001 2026-11-17"
    );
    // The rest is paid at a terminal.
    library.circulate(CirculationCommand::Pay(PaymentRequest {
        patron: library.patron,
        kind: PaymentKind::Payment,
        amount: Money(50),
        lines: Vec::new(),
        desk: library.annex,
        at,
        send: None,
        method: None,
        register: None,
        terminal: Some(elzevir_app::accounts::AtTerminal {
            paid_by: "02".to_owned(),
            keeps_excess: false,
        }),
    }));
    assert_eq!(
        renewals()[1..],
        [format!("0002 {} Anexo", RenewalChannel::SelfCheck.code())]
    );
}

/// EMP-9 of the audit of 2026-12: with the renewals before the fines, as the night runs them, a
/// library that renews nothing for who owes still renews by itself.
#[test]
fn the_renewals_of_the_night_do_not_meet_the_fine_of_the_same_night() {
    let due: Zoned = DUE.parse().unwrap();
    let night = |renews_first: bool| {
        let dir = tempfile::tempdir().unwrap();
        let library = counting_from_now(&dir);
        library.rules(&[("auto_renew", "1")]);
        let low = limit(50);
        save_money(
            &library,
            Choice(ChoiceKey::RenewalDebtLimit),
            low,
            Some("low"),
        )
        .unwrap();
        library.item("0001", ItemStatus::default());
        library.lend("0001", LENT, false).unwrap();
        let at = after(&due, 1);
        let renew = || library.circulate(CirculationCommand::AutoRenew { at: at.clone() });
        if renews_first {
            renew();
        }
        library.daily_run(at.clone());
        if !renews_first {
            renew();
        }
        library.read::<i64>("SELECT renewals FROM loans")
    };
    assert_eq!(night(true), 1);
    assert_eq!(night(false), 0);
}
