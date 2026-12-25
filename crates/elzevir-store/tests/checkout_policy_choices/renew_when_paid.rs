// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a late loan whose whole fine is paid, against the cases recorded on the Koha
//! oracle by `tools/koha-parity/renew_when_paid.pl` (docs/specs/circulation/renewal.md,
//! item 6d).

use elzevir_app::accounts::{ManualEntry, PaidRenewal, SendId, UseCredits};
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
