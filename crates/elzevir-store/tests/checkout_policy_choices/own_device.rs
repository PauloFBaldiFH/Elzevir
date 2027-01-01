// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron borrows by themselves, on a device of their own and at a station
//! (docs/specs/circulation/self-service.md, items 8a, 11 and 18 to 21), beside what Koha answered
//! on the oracle (`tools/koha-parity/trusted_checkout.pl`).

use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::self_service::{
    Accepted, AtStationError, Counter, LendAnswer, Place, SelfService as _, StationAct,
    StationCommand, StationEntry, StationId, StationRefusal, StationSecret, Why,
};
use elzevir_app::staff::StaffId;
use elzevir_data::module::Module;
use elzevir_domain::policy::MoneyLimit;

use super::hold_end::choose;
use super::*;

const ORACLE: &str = include_str!("../data/koha-trusted-checkout-oracle.tsv");

const DAY: &str = "2026-11-20T10:00:00-03:00";

fn at(day: &str) -> Zoned {
    format!("{day}[America/Sao_Paulo]").parse().unwrap()
}

/// What Koha answered: whether it lent at once, and for how many days.
fn koha(case: &str) -> (bool, Option<i32>) {
    let line = (ORACLE.lines())
        .find_map(|line| line.strip_prefix(case)?.strip_prefix('\t'))
        .unwrap_or_else(|| panic!("{case}"));
    let fields: Vec<&str> = line.split('\t').collect();
    let [_, _, _, lent, _, _, _, days] = fields[..] else {
        panic!("{line}");
    };
    (lent == "201", days.parse().ok())
}

fn write(dir: &tempfile::TempDir, sql: &str) {
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database.execute_batch(sql).unwrap();
}

/// The branch of the patron lends for 7 days and the other for 21, as in the recording. "HH" is
/// of the first and there, "AA" is of the other and there, and "HA" is of the first and at the
/// other.
fn two_branches(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    for barcode in ["HH", "AA", "HA", "0004"] {
        library.item(barcode, ItemStatus::default());
    }
    let (home, away) = (library.central.0, library.annex.0);
    write(
        dir,
        &format!(
            "UPDATE items SET home_branch = {away}, holding_branch = {away} WHERE barcode = 'AA';
             UPDATE items SET holding_branch = {away} WHERE barcode = 'HA';
             UPDATE items SET home_branch = {home}, holding_branch = {home}
             WHERE barcode IN ('HH', '0004');"
        ),
    );
    library.rules(&[("maxissueqty", "9"), ("reservesallowed", "9")]);
    for (branch, days) in [(library.central, "7"), (library.annex, "21")] {
        let values = vec![("issuelength".to_owned(), Some(days.to_owned()))];
        let change = CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                branch: Some(branch),
                ..RuleScopeKey::default()
            },
            values,
        });
        submit(&library.store, WriteCommand::Circulation(change)).unwrap();
    }
    switch(&library, true);
    library
}

fn switch(library: &Library, on: bool) {
    let states = library.store.modules().unwrap();
    let kept = states.iter().find(|one| one.module == Module::SelfService);
    let command = ModuleCommand::Switch {
        module: Module::SelfService,
        on,
        row_version: kept.unwrap().row_version,
    };
    library.store.change_module(StaffId(1), command).unwrap();
}

fn lets(library: &Library, whose: &'static str) {
    let value = ChoiceValue::Option(OptionName(whose));
    choose(library, ChoiceKey::OwnDeviceLoans, value);
}

/// What the patron is answered on their own device; `None` while the library does not let it.
fn borrowed(library: &Library, patron: PatronId, barcode: &str) -> Option<LendAnswer> {
    saying_yes(library, patron, barcode, Accepted::default())
}

/// The same, by a patron who already accepted that.
fn saying_yes(
    library: &Library,
    patron: PatronId,
    barcode: &str,
    accepted: Accepted,
) -> Option<LendAnswer> {
    let store = &library.store;
    let item = store.item_at_the_desk(barcode).unwrap().unwrap().item;
    let branch = store.own_device_branch(patron, item).unwrap()?;
    let policy = store.circulation_policy_for(patron, branch).unwrap();
    let counter = Counter {
        place: Place::OwnDevice,
        branch,
        stations: store,
        loans: store,
        items: store,
    };
    Some(
        counter
            .lend((patron, barcode), accepted, &policy, &at(DAY))
            .unwrap(),
    )
}

/// The days of the loan that was made, and where it was made.
fn lent(library: &Library, barcode: &str, answer: Option<LendAnswer>) -> (i32, BranchId) {
    let Some(LendAnswer::Lent { book, .. }) = answer else {
        panic!("{barcode}: {answer:?}");
    };
    let branch = library.read(&format!(
        "SELECT l.branch_id FROM loans l JOIN items i ON i.id = l.item_id
         WHERE i.barcode = '{barcode}'"
    ));
    let days = (book.due.date() - at(DAY).date()).get_days();
    (days, BranchId(branch))
}

fn refused(answer: Option<LendAnswer>) -> Why {
    match answer {
        Some(LendAnswer::Refused { why, .. }) => why,
        other => panic!("{other:?}"),
    }
}

/// The checkout of `barcode` at `desk`, as a browser that sends what it likes.
fn forged(library: &Library, desk: BranchId, patron: PatronId) -> Result<(), AtStationError> {
    let request = CheckoutRequest {
        patron: library.patron,
        barcode: "HH".to_owned(),
        desk,
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: at(DAY),
    };
    let command = CirculationCommand::CheckoutAtTerminal(request);
    let act = StationAct::new(Place::OwnDevice, Some(patron), command);
    library.store.at_station(act).map(|_| ())
}

#[test]
fn a_patron_borrows_on_their_own_device_only_where_the_library_lets_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    let (ana, other) = (
        library.patron,
        library.another_patron("000999", library.annex),
    );
    // Off in every library, as in Koha.
    assert_eq!(koha("off"), (false, None));
    assert_eq!(borrowed(&library, ana, "HH"), None);
    let not_here = |answer| matches!(answer, Err(AtStationError::NotHere));
    assert!(not_here(forged(&library, library.central, ana)));
    lets(&library, "patron_branch");
    // To nobody else, and at no other branch, whatever the browser sends.
    assert!(not_here(forged(&library, library.central, other)));
    assert!(not_here(forged(&library, library.annex, ana)));
    switch(&library, false);
    assert!(not_here(forged(&library, library.central, ana)));
    switch(&library, true);
    lent(&library, "HH", borrowed(&library, ana, "HH"));
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM self_service_acts WHERE station_id IS NULL"),
        1
    );
}

#[test]
fn the_loan_is_of_the_patrons_branch_as_in_koha_or_of_the_items() {
    for rules in ["ItemHomeLibrary", "PatronLibrary", "PickupLibrary"] {
        let dir = tempfile::tempdir().unwrap();
        let library = two_branches(&dir);
        let rules_of = ChoiceValue::Option(OptionName(rules));
        choose(&library, ChoiceKey::LoanRulesOf, rules_of);
        // As Koha was when it was recorded.
        let home = ChoiceValue::Option(OptionName("homebranch"));
        choose(&library, ChoiceKey::ItemBranch, home);
        lets(&library, "patron_branch");
        for (barcode, place) in [
            ("HH", "HOME at HOME"),
            ("AA", "AWAY at AWAY"),
            ("HA", "HOME at AWAY"),
        ] {
            let case = format!("{rules}, item of {place}");
            let (_, days) = koha(&case);
            let answer = borrowed(&library, library.patron, barcode);
            let made = lent(&library, barcode, answer);
            assert_eq!(made, (days.unwrap(), library.central), "{case}");
        }
    }
    // Where the Item is, the rules of the desk are of that branch.
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    let rules_of = ChoiceValue::Option(OptionName("PickupLibrary"));
    choose(&library, ChoiceKey::LoanRulesOf, rules_of);
    lets(&library, "item_branch");
    let answer = borrowed(&library, library.patron, "HA");
    assert_eq!(lent(&library, "HA", answer), (21, library.annex));
}

#[test]
fn what_stops_a_loan_in_koha_stops_it_here() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    lets(&library, "patron_branch");
    let (ana, other) = (
        library.patron,
        library.another_patron("000999", library.central),
    );
    let refuses = |case: &str, barcode: &str, why: Why| {
        assert!(!koha(case).0, "{case}");
        let answer = borrowed(&library, ana, barcode);
        assert_eq!(refused(answer), why, "{case}");
    };
    write(
        &dir,
        "UPDATE items SET not_for_loan = 1 WHERE barcode = '0004'",
    );
    refuses("not for loan", "0004", Why::NotForLoan);
    write(
        &dir,
        "UPDATE items SET not_for_loan = 0 WHERE barcode = '0004'",
    );

    lent(&library, "AA", borrowed(&library, other, "AA"));
    refuses("lent to another", "AA", Why::OnLoan);

    let place = (HoldLevel::Item, library.central);
    library.hold(other, "HH", place.0, place.1).unwrap();
    refuses("holds 0, another one in the queue", "HH", Why::Held);

    // Koha asks the patron, who may say yes: here the debt goes to the desk
    // unless the library chose that (the next test, and DEV-0113).
    let limit = ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(500)));
    choose(&library, ChoiceKey::CheckoutDebtLimit, limit);
    let any_debt = ChoiceValue::Boolean(false);
    choose(&library, ChoiceKey::AllFinesNeedOverride, any_debt);
    let debt = |cents| owes(&library, &dir, cents);
    debt(1_000);
    refuses("owes more than the limit", "0004", Why::Owes);
    debt(200);
    assert!(koha("owes less than the limit").0);
    lent(&library, "0004", borrowed(&library, ana, "0004"));

    // What they have already is told, and renewed from the account.
    assert!(!koha("lent to the patron").0);
    let again = borrowed(&library, ana, "0004");
    assert!(matches!(again, Some(LendAnswer::Yours(_))), "{again:?}");

    library.rules(&[("maxissueqty", "1")]);
    refuses("as many loans as allowed", "HA", Why::Limit);
    library.rules(&[("maxissueqty", "9")]);
    write(&dir, "UPDATE patrons SET expires = '2026-11-01'");
    refuses("enrolment over", "HA", Why::Blocked);
}

/// A station at the branch of the patron, with a browser.
fn station(library: &Library, entry: StationEntry) -> StationId {
    let store = &library.store;
    let actor = Some(StaffId(1));
    store
        .change_stations(actor, StationCommand::Add(entry))
        .unwrap();
    let id = store.stations().unwrap().first().unwrap().id;
    let (code, key) = (
        StationSecret::of_code("ABCD2345"),
        StationSecret::of_key("the key"),
    );
    let give = StationCommand::GiveCode {
        id,
        name: "Entrada".to_owned(),
        code: Some(code.clone()),
    };
    store.change_stations(actor, give).unwrap();
    let authorize = StationCommand::Authorize {
        code: Some(code),
        key: Some(key),
    };
    store.change_stations(None, authorize).unwrap();
    id
}

fn entry(library: &Library) -> StationEntry {
    StationEntry {
        name: "Entrada".to_owned(),
        branch: library.central,
        lends: true,
        takes_back: true,
        card_alone: false,
        shows_loans: false,
        shows_holds: false,
        renews_owing: true,
        several: Vec::new(),
        idle_seconds: 60,
        active: true,
    }
}

/// Leaves the patron owing this, and nothing else.
fn owes(library: &Library, dir: &tempfile::TempDir, cents: i64) {
    let (patron, branch) = (library.patron.0, library.central.0);
    write(
        dir,
        &format!(
            "DELETE FROM account_lines;
             INSERT INTO account_lines
                 (patron_id, branch_id, debit_type, amount, outstanding, created_at, updated_at)
             VALUES ({patron}, {branch}, 'MANUAL', {cents}, {cents},
                     '2026-11-01T10:00:00-03:00', '2026-11-01T10:00:00-03:00')"
        ),
    );
}

#[test]
fn who_owes_over_the_limit_confirms_it_only_where_the_library_lets_them() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    lets(&library, "patron_branch");
    let limit = ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(500)));
    choose(&library, ChoiceKey::CheckoutDebtLimit, limit);
    owes(&library, &dir, 1_000);
    let yes = Accepted {
        cost: None,
        debt: true,
    };
    let says_yes = |barcode| saying_yes(&library, library.patron, barcode, yes);
    // Here the desk may go over a debt, which it may not until the library says so.
    let desk_may = ChoiceValue::Boolean(true);
    choose(&library, ChoiceKey::AllowFineOverride, desk_may);
    let lets_debt = |on| {
        let value = ChoiceValue::Boolean(on);
        choose(&library, ChoiceKey::OwnDeviceWithDebt, value);
    };
    // A "yes" nobody asked for lends nothing.
    assert_eq!(refused(says_yes("0004")), Why::Owes);

    // As in Koha: asked first, and lent once they say yes.
    assert!(!koha("owes more than the limit").0);
    lets_debt(true);
    let asked = borrowed(&library, library.patron, "0004");
    assert!(
        matches!(asked, Some(LendAnswer::WithDebt { amount: None, .. })),
        "{asked:?}"
    );
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 0);
    lent(&library, "0004", says_yes("0004"));

    // A station never asks it, and nobody lets through what the desk may not.
    let counter = Counter {
        place: Place::Station(station(&library, entry(&library))),
        branch: library.central,
        stations: &library.store,
        loans: &library.store,
        items: &library.store,
    };
    let policy = library.store.circulation_policy().unwrap();
    let at_station = counter.lend((library.patron, "HH"), yes, &policy, &at(DAY));
    assert_eq!(refused(at_station.ok()), Why::Owes);
    let never = ChoiceValue::Boolean(false);
    choose(&library, ChoiceKey::AllowFineOverride, never);
    assert_eq!(refused(says_yes("HH")), Why::Owes);
}

#[test]
fn a_station_renews_for_who_owes_only_where_the_library_chose_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    library.rules(&[("renewalsallowed", "5"), ("renewalperiod", "7")]);
    let id = station(&library, entry(&library));
    let counter = Counter {
        place: Place::Station(id),
        branch: library.central,
        stations: &library.store,
        loans: &library.store,
        items: &library.store,
    };
    let policy = library.store.circulation_policy().unwrap();
    let ana = (library.patron, "HH");
    counter
        .lend(ana, Accepted::default(), &policy, &at(DAY))
        .unwrap();
    let limit = ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(100)));
    choose(&library, ChoiceKey::RenewalDebtLimit, limit);
    owes(&library, &dir, 900);
    let renewed = counter.renew(ana, &at(DAY)).unwrap();
    assert!(renewed.is_ok(), "{renewed:?}");
    let strict = StationCommand::Change {
        id,
        row_version: 1,
        entry: StationEntry {
            renews_owing: false,
            ..entry(&library)
        },
    };
    let store = &library.store;
    store.change_stations(Some(StaffId(1)), strict).unwrap();
    assert_eq!(
        counter.renew(ana, &at(DAY)).unwrap(),
        Err(elzevir_app::self_service::NotRenewed::Lending(Why::Owes))
    );
}

#[test]
fn several_books_in_one_go_are_for_the_categories_the_station_names() {
    let dir = tempfile::tempdir().unwrap();
    let library = two_branches(&dir);
    let category = PatronCategoryId(library.read("SELECT category_id FROM patrons LIMIT 1"));
    let unknown = StationEntry {
        several: vec![PatronCategoryId(999)],
        ..entry(&library)
    };
    let store = &library.store;
    let refused = store.change_stations(Some(StaffId(1)), StationCommand::Add(unknown));
    assert_eq!(refused, Err(StationRefusal::UnknownCategory.into()));
    let named = StationEntry {
        several: vec![category],
        ..entry(&library)
    };
    let id = station(&library, named);
    assert!(store.reads_several(id, library.patron).unwrap());
    let counter = Counter {
        place: Place::Station(id),
        branch: library.central,
        stations: store,
        loans: store,
        items: store,
    };
    let policy = store.circulation_policy().unwrap();
    let reads = ["HH", "nothing", "0004"].map(|read| (read.to_owned(), None));
    let answers = counter
        .lend_several(library.patron, &reads, &policy, &at(DAY))
        .unwrap();
    let lent = |answer: &LendAnswer| matches!(answer, LendAnswer::Lent { .. });
    let went: Vec<bool> = answers.iter().map(|(_, answer)| lent(answer)).collect();
    assert_eq!(went, [true, false, true], "{answers:?}");
}
