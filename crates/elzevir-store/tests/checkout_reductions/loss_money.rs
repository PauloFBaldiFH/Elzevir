// SPDX-License-Identifier: GPL-3.0-or-later
//! The money of a lost Item, when its charge was voided, discounted, refunded or made by a
//! claim before (docs/specs/circulation/lost-items.md, items 4, 11, 13 and 16; findings DIN-2
//! and DIN-4 to DIN-10 of the audit of rules), against the cases recorded on the Koha oracle
//! by `tools/koha-parity/money_of_a_loss.pl`.

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::item_status::{LostFound, NoRefund};
use elzevir_app::loans::{LoanId, ReturnDate};
use elzevir_app::return_claims::{
    ClaimDone, ClaimSettlement, MakeClaim, ReturnClaimCommand, SettleClaim,
};
use elzevir_domain::policy::MoneyLimit;
use jiff::ToSpan;
use jiff::civil::date;

use super::super::checkout_voids::void;
use super::*;

const ORACLE: &str = include_str!("../data/koha-loss-money-oracle.tsv");

/// What Elzevir leaves on the account where it differs from Koha, and the deviation.
const DIFFERS: [(&str, &str); 11] = [
    // DEV-0059: only money that was given and did not come back is given back.
    (
        "discounted whole",
        "PROCESSING FOUND 300 0, LOST FOUND 4500 0, DISCOUNT - -4500 0, PROCESSING_FOUND - -300 0",
    ),
    (
        "discounted in part and paid",
        "PROCESSING FOUND 300 0, LOST FOUND 4500 0, DISCOUNT - -2000 0, PAYMENT - -2500 0, \
         LOST_FOUND - -2500 -2500, PROCESSING_FOUND - -300 0",
    ),
    (
        "paid and refunded before",
        "PROCESSING FOUND 300 0, LOST FOUND 4500 0, PAYMENT - -4500 0, REFUND - -4500 -4500, \
         PROCESSING_FOUND - -300 0",
    ),
    (
        "paid and refunded in part",
        "PROCESSING FOUND 300 0, LOST FOUND 4500 0, PAYMENT - -4500 0, REFUND - -1000 -1000, \
         LOST_FOUND - -3500 -3500, PROCESSING_FOUND - -300 0",
    ),
    // DEV-0060: the cap on fines does not hold a fine that goes down.
    ("fine at the cap, back in time", "-"),
    // DEV-0061: the processing fee is charged once for the loan.
    ("no price, claimed and then lost", "PROCESSING - 300 300"),
    // DEV-0062: the fine that the loss stopped goes on, and no day is charged twice.
    (
        "fine charged when found",
        "OVERDUE RETURNED 1000 1000, PROCESSING FOUND 300 0, LOST FOUND 4500 0, \
         LOST_FOUND - -4500 0, PROCESSING_FOUND - -300 0",
    ),
    (
        "fine charged when found, paid",
        "OVERDUE RETURNED 1000 200, PROCESSING FOUND 300 0, LOST FOUND 4500 0, PAYMENT - -800 0, \
         LOST_FOUND - -4500 0, PROCESSING_FOUND - -300 0",
    ),
    (
        "fine charged when found, forgiven",
        "OVERDUE RETURNED 1000 1000, FORGIVEN VOID -800 0, PROCESSING FOUND 300 0, \
         LOST FOUND 4500 0, LOST_FOUND - -4500 0, VOID - 800 0, PROCESSING_FOUND - -300 0",
    ),
    // DEV-0063: a finding settles the charge that it does not give back.
    (
        "back after the term, lost again",
        "PROCESSING FOUND 300 300, LOST FOUND 4500 4500",
    ),
    (
        "no refund by the rule, lost again",
        "PROCESSING FOUND 300 0, LOST FOUND 4500 4500, PROCESSING_FOUND - -300 0",
    ),
];

/// One library for every case: each has a patron and an Item of its own.
struct Cases {
    library: Library,
    made: u32,
}

/// A loan due on Thursday, 2026-11-26.
struct Loss<'a> {
    library: &'a Library,
    barcode: String,
    claim: Option<ClaimDone>,
    now: Zoned,
    lost: i64,
}

impl Cases {
    fn new(dir: &tempfile::TempDir) -> Self {
        let library = library(dir);
        library.rules(&[
            ("maxissueqty", "9"),
            ("issuelength", "7"),
            ("fine", "1.00"),
            ("chargeperiod", "1"),
            ("lost_item_processing_fee", "3.00"),
        ]);
        Self { library, made: 0 }
    }

    /// A loan ten days late under `settings`, with 45.00 the price of the Item.
    fn loss(&mut self, settings: &str) -> Loss<'_> {
        self.made += 1;
        let barcode = format!("{:04}", self.made);
        let mut price = Some(Money(4500));
        let (mut rule, mut cap, mut term) = ("refund", MoneyLimit::NoLimit, 0);
        let mut forgive = false;
        for setting in settings.split(' ').filter(|setting| *setting != "-") {
            match setting.split_once('=').unwrap() {
                ("rule", value) => rule = value,
                ("price", _) => price = None,
                ("cap", value) => cap = MoneyLimit::Above(cents(value)),
                ("forgive", _) => forgive = true,
                ("term", days) => term = days.parse().unwrap(),
                other => panic!("{other:?}"),
            }
        }
        for (choice, value) in [
            (ChoiceKey::OverdueFineCap, ChoiceValue::MoneyLimit(cap)),
            (
                ChoiceKey::ForgiveLostItemFine,
                ChoiceValue::Boolean(forgive),
            ),
            (ChoiceKey::LostRefundDays, ChoiceValue::WholeNumber(term)),
        ] {
            saved(&self.library, choice, value);
        }
        self.library.rules(&[("lostreturn", rule)]);
        self.library.patron = self
            .library
            .another_patron(&format!("FICT{barcode}"), self.library.central);
        self.library
            .priced_item(&barcode, ItemStatus::default(), price);
        self.library
            .lend(&barcode, "2026-11-19T10:00:00-03:00", false)
            .unwrap();
        Loss {
            library: &self.library,
            barcode,
            claim: None,
            now: "2026-12-06T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            lost: 0,
        }
    }
}

/// Makes the library's choice.
fn saved(library: &Library, choice: ChoiceKey, value: ChoiceValue) {
    let row_version = library.store.rows().unwrap().version(choice);
    let command = CirculationSettingsCommand::Save {
        choice: Choice(choice),
        value,
        row_version,
        reason: Some("Teste".to_owned()),
    };
    submit(&library.store, WriteCommand::CirculationSettings(command)).unwrap();
}

/// `45.00` in cents.
fn cents(amount: &str) -> Money {
    Money(amount.replace('.', "").parse().unwrap())
}

fn text(at: &Zoned) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S-03:00").to_string()
}

impl Loss<'_> {
    fn step(&mut self, step: &str) {
        let words: Vec<&str> = step.split(' ').collect();
        match words[..] {
            // The day the fine is worth it, at 1.00 a day.
            ["grow", amount] => {
                let days = cents(amount).0 / 100;
                let day = date(2026, 11, 26).checked_add(days.days()).unwrap();
                charge_overdues(self.library, &format!("{day}T10:00:00-03:00"));
            }
            ["claim"] => self.make_claim(),
            ["withdraw"] => self.withdraw(),
            ["lose" | "shelf"] => {
                let set = (StatusKind::Lost, self.lost, 1);
                set_status(self.library, &self.barcode, set, &text(&self.now)).unwrap();
                self.lost = 1;
            }
            ["pay", amount, kind] => self.settle(PaymentKind::Payment, amount, kind),
            ["writeoff", amount, kind] => self.settle(PaymentKind::Writeoff, amount, kind),
            ["replace", amount, kind] => self.settle(PaymentKind::Replacement, amount, kind),
            ["discount", amount, kind] => self.reduce(Reduction::Discount, amount, kind),
            ["refund", amount, kind] => self.reduce(CREDITED, amount, kind),
            ["void"] => {
                let line = self.library.read(&format!(
                    "SELECT max(id) FROM account_lines
                     WHERE patron_id = {} AND credit_type = 'PAYMENT'",
                    self.library.patron.0
                ));
                void(self.library, line, None).unwrap();
            }
            ["wait", days] => {
                let days = days.parse::<i64>().unwrap();
                self.now = self.now.checked_add(days.days()).unwrap();
            }
            ["rule", value] => self.library.rules(&[("lostreturn", value)]),
            ["find"] => {
                self.find();
            }
            ["early"] => self.early(),
            _ => panic!("no step {step}"),
        }
    }

    fn steps(&mut self, steps: &str) {
        for step in steps.split(", ") {
            self.step(step);
        }
    }

    fn settle(&self, kind: PaymentKind, amount: &str, of: &str) {
        let line = debit_of(self.library, &self.barcode, of);
        pay(self.library, kind, cents(amount).0, &[line]).unwrap();
    }

    fn reduce(&self, reduction: Reduction, amount: &str, of: &str) {
        let line = debit_of(self.library, &self.barcode, of);
        let form = u8::try_from(
            self.library
                .read::<i64>("SELECT count(*) FROM account_lines"),
        );
        let asked = asked(
            self.library,
            line,
            reduction,
            cents(amount).0,
            form.unwrap(),
        );
        reduce(self.library, asked).unwrap();
    }

    fn item(&self) -> ItemId {
        ItemId(self.library.read(&format!(
            "SELECT id FROM items WHERE barcode = '{}'",
            self.barcode
        )))
    }

    fn make_claim(&mut self) {
        let loan = self.library.read(&format!(
            "SELECT id FROM loans WHERE item_id = {}",
            self.item().0
        ));
        let done = self.claims(ReturnClaimCommand::Make(MakeClaim {
            patron: self.library.patron,
            loan: LoanId(loan),
            item: self.item(),
            note: None,
            charge: true,
            give_back: false,
            desk: self.library.central,
            at: self.now.clone(),
        }));
        self.lost = self.library.read(&format!(
            "SELECT lost FROM items WHERE id = {}",
            self.item().0
        ));
        self.claim = Some(done);
    }

    fn withdraw(&mut self) {
        let claim = self.claim.take().unwrap().claim;
        let done = self.claims(ReturnClaimCommand::Settle(SettleClaim {
            patron: self.library.patron,
            claim,
            item: self.item(),
            how: ClaimSettlement::Withdrawn,
            desk: self.library.central,
            at: self.now.clone(),
        }));
        self.lost = 0;
        self.claim = Some(done);
    }

    fn claims(&self, command: ReturnClaimCommand) -> ClaimDone {
        let command = WriteCommand::Circulation(CirculationCommand::ReturnClaim(command));
        match submit(&self.library.store, command) {
            Ok(WriteOutput::Circulation(CirculationOutput::ReturnClaim(done))) => *done,
            other => panic!("{other:?}"),
        }
    }

    fn find(&mut self) -> LostFound {
        self.lost = 0;
        self.library
            .give_back(&self.barcode, self.library.central, &text(&self.now))
            .unwrap()
            .found
    }

    /// The return dated on the day before the due date.
    fn early(&self) {
        let returned = "2026-11-25T23:59:00-03:00[America/Sao_Paulo]";
        let request = CheckinRequest {
            barcode: self.barcode.clone(),
            desk: self.library.central,
            at: self.now.clone(),
            returned: Some(ReturnDate::Given(returned.parse().unwrap())),
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        };
        let command = WriteCommand::Circulation(CirculationCommand::Checkin(request));
        submit(&self.library.store, command).unwrap();
    }

    /// The account as the recording writes it.
    fn account(&self) -> String {
        self.library.read(&format!(
            "SELECT coalesce(group_concat(coalesce(debit_type, credit_type) || ' '
                 || CASE WHEN credit_type IS NULL OR status = 'VOID' THEN coalesce(status, '-')
                         ELSE '-' END || ' ' || amount || ' ' || outstanding, ', '), '-')
             FROM (SELECT * FROM account_lines WHERE patron_id = {} ORDER BY id)",
            self.library.patron.0
        ))
    }
}

#[test]
fn the_money_of_a_lost_item_ends_as_koha_ends_it_but_never_twice() {
    let dir = tempfile::tempdir().unwrap();
    let mut cases = Cases::new(&dir);
    for case in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let [name, settings, steps, koha] = case.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        let mut loss = cases.loss(settings);
        loss.steps(steps);
        let ours = DIFFERS.iter().find(|(ours, _)| *ours == name);
        if let Some((_, lines)) = ours {
            assert_ne!(*lines, koha, "{name}: no deviation is left");
        }
        assert_eq!(
            loss.account(),
            ours.map_or(koha, |(_, lines)| lines),
            "{name}: {steps}"
        );
    }
    assert_eq!(cases.made, 15);
}

/// What the desk is told, and the claims, which Koha does not withdraw.
#[test]
fn a_claim_made_by_mistake_leaves_the_loss_to_charge_and_other_people_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut cases = Cases::new(&dir);
    // Claimed and withdrawn: the Item lost for good later on is charged, once.
    let mut loss = cases.loss("-");
    loss.steps("claim, withdraw, lose");
    assert_eq!(
        loss.account(),
        "PROCESSING FOUND 300 0, LOST FOUND 4500 0, LOST_FOUND - -4500 0, \
         PROCESSING_FOUND - -300 0, PROCESSING - 300 300, LOST - 4500 4500"
    );
    // The second charge is given back whole too: what came back of the first is not its own.
    loss.step("pay 45.00 LOST");
    assert_eq!(loss.find().lost_refunded, Some(Money(4500)));

    // The loss of one patron was kept by the rules; the next one's claim gives back only its
    // own charge.
    let mut loss = cases.loss("rule=0");
    loss.steps("lose, pay 45.00 LOST");
    let (first, before) = (loss.library.patron, loss.account());
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE items SET lost = 0, lost_on = NULL", [])
        .unwrap();
    let barcode = loss.barcode.clone();
    let mut other = cases.loss("price=0");
    other
        .library
        .lend(&barcode, "2026-12-07T10:00:00-03:00", true)
        .unwrap();
    other.barcode = barcode;
    other.now = "2026-12-20T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    other.steps("claim, withdraw");
    let given = other.claim.as_ref().unwrap().given_back;
    assert_eq!(given.lost_refunded, Some(Money(4500)));
    cases.library.patron = first;
    let untouched = cases.library.read::<String>(&format!(
        "SELECT group_concat(coalesce(debit_type, credit_type) || ' ' || amount || ' '
             || outstanding, ', ') FROM account_lines WHERE patron_id = {}",
        first.0
    ));
    assert_eq!(before.replace(" - ", " "), untouched);
}

#[test]
fn the_desk_is_told_what_was_settled_without_money_and_what_came_too_late() {
    let dir = tempfile::tempdir().unwrap();
    let mut cases = Cases::new(&dir);
    let mut loss = cases.loss("-");
    loss.steps("lose, replace 40.00 LOST, pay 5.00 LOST");
    let found = loss.find();
    assert_eq!(
        (found.lost_refunded, found.in_kind),
        (Some(Money(500)), Some(Money(4000)))
    );
    // The staff may still give it back.
    loss.step("refund 40.00 LOST");

    let mut loss = cases.loss("term=30");
    loss.steps("lose, wait 72");
    assert!(matches!(
        loss.find().no_refund,
        Some(NoRefund::CameBackLate {
            days: 72,
            limit: 30
        })
    ));
    loss.steps("shelf, wait 2");
    assert_eq!(loss.find(), LostFound::default());
}
