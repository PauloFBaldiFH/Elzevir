// SPDX-License-Identifier: GPL-3.0-or-later
//! Which branch supplies the rules of a loan, through the store, replayed against the
//! recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, items 2 to 5).
//!
//! The Item belongs to one branch and is at a second, the patron is of a third, the desk is a
//! fourth and the loan was made at a fifth. Each has a value of its own for each rule.

use elzevir_app::calendar::{CalendarAction, CalendarChange};
use elzevir_app::circulation_rules::RuleBook as _;
use elzevir_app::loan_simulator::{Answer, Borrower, Lent, Simulated, SimulatedLoan};

use super::closed_days::closing;
use super::hold_end::choose;
use super::*;

const RECORDING: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-which-branch-rules-oracle.tsv");

pub(super) const PLACES: [&str; 5] = ["home", "holding", "patron", "desk", "loan"];

/// Days or renewals of the first branch; each one after has one more.
const LOAN_DAYS: i64 = 11;
const RENEWAL_DAYS: i64 = 21;
const RENEWALS: i64 = 31;
const FINE_CENTS: i64 = 110;
const SUSPENSION_DAYS: i64 = 41;

pub(super) const DAY: &str = "2026-11-12T10:00:00-03:00";

pub(super) fn moment(text: &str) -> Zoned {
    format!("{text}[America/Sao_Paulo]").parse().unwrap()
}

pub(super) struct Network {
    pub(super) library: Library,
    branches: Vec<BranchId>,
    database: std::path::PathBuf,
}

/// The branch whose value is `value`, counted from the first branch's.
pub(super) fn whose(value: i64, first: i64) -> &'static str {
    (first..)
        .zip(PLACES)
        .find(|(theirs, _)| *theirs == value)
        .unwrap()
        .1
}

impl Network {
    pub(super) fn new(dir: &tempfile::TempDir) -> Self {
        let library = library(dir);
        for (code, name) in [("B3", "Leitor"), ("B4", "Balcão"), ("B5", "Empréstimo")] {
            submit(
                &library.store,
                WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                    table: CodeTable::Branch,
                    code: code.to_owned(),
                    name: name.to_owned(),
                }])),
            )
            .unwrap();
        }
        let codes = library.store.codes().unwrap();
        let branches: Vec<BranchId> = ["Central", "Anexo", "Leitor", "Balcão", "Empréstimo"]
            .into_iter()
            .map(|name| codes.branches.iter().find(|b| b.name == name).unwrap().id)
            .collect();
        for barcode in ["0001", "0002", "0003", "0004"] {
            library.item(barcode, ItemStatus::default());
        }
        let network = Self {
            library,
            branches,
            database: dir.path().join("elzevir.db"),
        };
        // Where the recording put its Items: `home` and `holding` of each.
        for (barcode, home, holding) in [
            ("0001", "home", "holding"),
            ("0002", "home", "loan"),
            ("0003", "loan", "holding"),
            ("0004", "loan", "loan"),
        ] {
            network.write(&format!(
                "UPDATE items SET home_branch = {}, holding_branch = {} WHERE barcode = '{barcode}'",
                network.at(home).0,
                network.at(holding).0,
            ));
        }
        network.write(&format!(
            "UPDATE patrons SET branch_id = {}, expires = '2099-12-31'",
            network.at("patron").0
        ));
        network.library.rules(&[
            ("lengthunit", "days"),
            ("chargeperiod", "1"),
            ("firstremind", "0"),
            ("suspension_chargeperiod", "1"),
        ]);
        for (n, place) in (0..).zip(PLACES) {
            network.rule(place, "issuelength", Some((LOAN_DAYS + n).to_string()));
            network.rule(place, "renewalperiod", Some((RENEWAL_DAYS + n).to_string()));
            network.rule(place, "renewalsallowed", Some((RENEWALS + n).to_string()));
            network.rule(place, "fine", Some(format!("1.{}0", n + 1)));
            network.rule(place, "finedays", Some((SUSPENSION_DAYS + n).to_string()));
        }
        network
    }

    pub(super) fn at(&self, place: &str) -> BranchId {
        let mut places = PLACES.iter().zip(&self.branches);
        *places.find(|(name, _)| **name == place).unwrap().1
    }

    pub(super) fn write(&self, sql: &str) {
        rusqlite::Connection::open(&self.database)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    pub(super) fn rule(&self, place: &str, rule: &str, value: Option<String>) {
        let branch = (place != "every").then(|| self.at(place));
        submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey {
                    branch,
                    ..RuleScopeKey::default()
                },
                values: [(rule.to_owned(), value)].into_iter().collect(),
            })),
        )
        .unwrap();
    }

    /// Whether the loan passes the limit at the desk.
    pub(super) fn lend(&self, barcode: &str) -> Result<CheckedOut, CheckoutRefusal> {
        let request = CheckoutRequest {
            patron: self.library.patron,
            barcode: barcode.to_owned(),
            desk: self.at("desk"),
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
            at: moment(DAY),
        };
        match submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(request)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(done))) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// What the simulator says of lending the first Item at the desk.
    fn simulated(&self, borrower: Borrower) -> Simulated {
        (self.library.store)
            .simulate(&SimulatedLoan {
                borrower,
                lent: Lent::Item("0001".to_owned()),
                desk: self.at("desk"),
                by: None,
                at: moment(DAY),
            })
            .unwrap()
            .unwrap()
    }

    /// The first Item on loan since a month ago, made at the branch `loan` and due at `due`,
    /// while the Item stays at `holding`.
    pub(super) fn lent(&self, due: &str) {
        self.write(&format!(
            "DELETE FROM loans;
             UPDATE items SET holding_branch = {} WHERE barcode = '0001';
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, {}, {}, '{}', '{}', 0 FROM items WHERE barcode = '0001';",
            self.at("holding").0,
            self.library.patron.0,
            self.at("loan").0,
            moment("2026-10-12T10:00:00-03:00"),
            moment(due),
        ));
    }

    /// What `who` gets when renewing that loan: its days, by the branch they came from.
    fn renewed(&self, who: &str) -> &'static str {
        let due = "2026-11-20T23:59:00-03:00";
        self.lent(due);
        let Ok(WriteOutput::Circulation(CirculationOutput::Renewed(done))) = submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
                barcode: "0001".to_owned(),
                override_limit: false,
                exception: None,
                desk: (who == "desk").then(|| self.at("desk")),
                at: moment(DAY),
                by_patron: (who == "opac").then_some(self.library.patron),
                as_shown: None,
                self_check: false,
                at_desk: false,
                through_api: false,
                chosen_due: None,
            })),
        ) else {
            panic!("not renewed");
        };
        let days = (done.due.date() - moment(due).date()).get_days();
        whose(days.into(), RENEWAL_DAYS)
    }

    /// The renewals the loan has at the desk or in the OPAC, by the branch they came from.
    fn renewals_left(&self, who: &str) -> &'static str {
        self.lent("2026-11-20T23:59:00-03:00");
        let desk = (who == "desk").then(|| self.at("desk"));
        let loans = self
            .library
            .store
            .loans(self.library.patron, desk, moment(DAY).date())
            .unwrap();
        whose(loans.first().unwrap().renewals_left.into(), RENEWALS)
    }

    /// The fine of the daily run on a loan one day late: the branch whose rate it has and the
    /// one it is of.
    fn fined(&self) -> String {
        self.write("DELETE FROM account_lines");
        self.lent("2026-11-11T23:59:00-03:00");
        charge_overdues(&self.library, DAY);
        let amount: i64 = self.library.read("SELECT amount FROM account_lines");
        let branch: i64 = self.library.read("SELECT branch_id FROM account_lines");
        let of = PLACES
            .iter()
            .find(|place| self.at(place).0 == branch)
            .unwrap();
        format!("{}\tline of {of}", whose((amount - FINE_CENTS) / 10, 0))
    }

    /// Closes the Sundays of the branch at `place`.
    pub(super) fn close_sundays(&self, place: &str) {
        submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch: self.at(place),
                action: CalendarAction::CloseWeekday {
                    weekday: 0,
                    text: closing("Domingo"),
                },
            })),
        )
        .unwrap();
    }

    /// The return at the desk of the loan one day late.
    pub(super) fn late_return(&self) -> CheckedIn {
        self.lent("2026-11-11T23:59:00-03:00");
        self.library
            .give_back("0001", self.at("desk"), DAY)
            .unwrap()
    }

    /// The suspension of a return one day late at the desk, by the branch it came from.
    fn suspended(&self) -> &'static str {
        let done = self.late_return();
        self.write("DELETE FROM patron_restrictions");
        let days = (done.suspended_until().unwrap().unwrap() - moment(DAY).date()).get_days();
        whose(days.into(), SUSPENSION_DAYS)
    }
}

/// The recorded cases of `question` under the two preferences: what and the answer.
pub(super) fn recorded<'a>(question: &str, control: &str) -> Vec<(&'a str, &'a str)> {
    RECORDING
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(asked, _)| *asked == question)
        .filter_map(|(_, rest)| rest.split_once('\t'))
        .filter(|(preferences, _)| *preferences == control)
        .filter_map(|(_, rest)| rest.split_once('\t'))
        .collect()
}

#[test]
fn a_loan_follows_the_branch_the_network_chose_as_in_koha() {
    for rules in ["ItemHomeLibrary", "PatronLibrary", "PickupLibrary"] {
        for item in ["homebranch", "holdingbranch"] {
            let control = format!("CircControl={rules},HomeOrHoldingBranch={item}");
            let dir = tempfile::tempdir().unwrap();
            let network = Network::new(&dir);
            let word = |name| ChoiceValue::Option(OptionName(name));
            choose(&network.library, ChoiceKey::LoanRulesOf, word(rules));
            choose(&network.library, ChoiceKey::ItemBranch, word(item));
            for (limit, answer) in recorded("loan_limit", &control) {
                let (rule, loan) = limit.split_once(" loan at ").unwrap();
                let (lent_at, other) = loan.split_once(" of an Item of ").unwrap();
                let place = rule.strip_prefix("rule of ").unwrap();
                let barcode = match other {
                    "home loan" => "0002",
                    "loan holding" => "0003",
                    "loan loan" => "0004",
                    other => panic!("{other}"),
                };
                network.rule(place, "maxissueqty", Some("1".to_owned()));
                network.write(&format!(
                    "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                     SELECT id, {}, {}, '{}', '{}', 0 FROM items WHERE barcode = '{barcode}'",
                    network.library.patron.0,
                    network.at(lent_at).0,
                    moment("2026-11-11T10:00:00-03:00"),
                    moment("2026-11-20T23:59:00-03:00"),
                ));
                let ours = match network.lend("0001") {
                    Ok(_) => "free",
                    Err(CheckoutRefusal::NeedsConfirmation(asked))
                        if asked.iter().any(|ask| matches!(ask, Confirm::TooMany(_))) =>
                    {
                        "counted"
                    }
                    other => panic!("{other:?}"),
                };
                assert_eq!(ours, answer, "{control} {limit}");
                network.rule(place, "maxissueqty", None);
                network.write(&format!(
                    "DELETE FROM loans; UPDATE items SET holding_branch = {}
                     WHERE barcode = '0001'",
                    network.at("holding").0
                ));
            }
            network.rule("every", "maxissueqty", Some("50".to_owned()));
            let told = network.simulated(Borrower::Patron(network.library.patron));
            let of_category = network.simulated(Borrower::Category(told.scope.category.unwrap()));
            let due = network.lend("0001").unwrap().due;
            // The simulator said the same before the loan (loan-simulator.md, item 4).
            assert_eq!(told.answer, Answer::Lends, "{control}");
            assert_eq!(told.due.as_ref(), Some(&due), "{control}");
            // Any patron of a category is taken as one of the desk's branch.
            let expected = match rules {
                "ItemHomeLibrary" if item == "homebranch" => "home",
                "ItemHomeLibrary" => "holding",
                _ => "desk",
            };
            assert_eq!(
                of_category.scope.branch,
                Some(network.at(expected)),
                "{control}"
            );
            let due = due.date();
            let days = (due - moment(DAY).date()).get_days();
            let period = recorded("loan_period", &control);
            assert_eq!([("desk", whose(days.into(), LOAN_DAYS))], period[..]);
            for (who, answer) in recorded("renewal_period", &control) {
                assert_eq!(network.renewed(who), answer, "{control} {who}");
            }
            for (who, answer) in recorded("renewals_allowed", &control) {
                if who != "job" {
                    assert_eq!(network.renewals_left(who), answer, "{control} {who}");
                }
            }
            assert_eq!(
                network.fined(),
                recorded("fine", &control).first().unwrap().1,
                "{control}"
            );
            // The recording asked with the Item still away; a return brings it to the desk
            // before the suspension, so "where it is" is the desk.
            let answer = *recorded("suspension", &control).first().unwrap();
            assert_eq!(answer.0, "desk");
            let answer = answer.1.replace("holding", "desk");
            assert_eq!(network.suspended(), answer, "{control}");
        }
    }
}

/// EMP-11 of the audit of 2026-12: the notice of the loan went out in the name of the branch
/// where the Item was, whatever branch the library chose for the rules.
#[test]
fn the_notice_of_the_loan_is_of_the_branch_whose_rules_count() {
    for (option, place) in [
        ("ItemHomeLibrary", "holding"),
        ("PatronLibrary", "patron"),
        ("PickupLibrary", "desk"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let network = Network::new(&dir);
        let value = ChoiceValue::Option(OptionName(option));
        choose(&network.library, ChoiceKey::LoanRulesOf, value);
        network.write(
            "INSERT INTO due_notice_preferences (patron_id, kind, email, sms, digest)
                 SELECT id, 'CHECKOUT', 1, 0, 0 FROM patrons;
             DELETE FROM loans;",
        );
        network.rule("every", "maxissueqty", Some("9".to_owned()));
        network.lend("0001").unwrap();
        assert_eq!(
            network
                .library
                .read::<i64>("SELECT branch_id FROM notices WHERE kind = 'CHECKOUT'"),
            network.at(place).0,
            "{option}"
        );
    }
}
