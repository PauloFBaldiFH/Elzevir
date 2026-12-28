// SPDX-License-Identifier: GPL-3.0-or-later
//! The due date told before the checkout (evolution roadmap item W2-16, PR 1;
//! docs/specs/circulation/checkout.md, items 30 to 32) is the one the checkout gives.

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::loans::DuePreview;

use super::*;

const AT: &str = "2026-12-15T10:00:00-03:00";

fn preview(library: &Library, barcode: Option<&str>) -> Option<DuePreview> {
    let now: Zoned = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
    library
        .store
        .due_preview(library.patron, library.annex, barcode, &now)
        .unwrap()
}

/// The date told for `barcode`, then the date its checkout gives.
fn told_and_given(library: &Library, barcode: &str) -> [String; 2] {
    let told = preview(library, Some(barcode)).unwrap().due;
    let given = library.lend(barcode, AT, false).unwrap().due;
    [told, given].map(|due| due.to_string())
}

#[test]
fn oversized_imported_periods_leave_the_desk_available() {
    use elzevir_app::koha_migration::{KohaRule, KohaRulesBatch};

    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("daysmode", "Datedue"), ("reservesallowed", "5")]);
    let period = |id, name: &str| KohaRule {
        id,
        branch: None,
        category: None,
        item_type: None,
        name: name.into(),
        value: i32::MAX.to_string(),
    };
    let batch = KohaRulesBatch {
        rules: vec![period(1, "issuelength"), period(2, "holds_pickup_period")],
        ..KohaRulesBatch::default()
    };
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::MigrateKohaRules(Box::new(batch))),
    )
    .unwrap();
    assert_eq!(preview(&library, Some("0001")), None);
    assert_eq!(
        library.lend("0001", AT, false),
        Err(CheckoutRefusal::NoDueDate)
    );

    let reader = library.another_patron("000124", library.central);
    let hold = library
        .hold(reader, "0002", HoldLevel::Record, library.annex)
        .unwrap();
    let waiting = library
        .set_aside(hold.hold, "0002", (library.annex, AT))
        .unwrap();
    assert_eq!(waiting.expires_on, Some(jiff::civil::Date::MAX));

    library.rules(&[("issuelength", "14")]);
    let [told, given] = told_and_given(&library, "0001");
    assert_eq!(told, given);
    assert!(given.starts_with("2026-12-29T23:59"), "{given}");
}

#[test]
fn the_date_told_is_the_date_the_checkout_gives() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let [told, given] = told_and_given(&library, "0001");
    assert_eq!(told, given);
    assert!(told.starts_with("2027-01-05T23:59"), "{told}");

    // A closed day at the branch that holds the Item, then the end of the enrolment.
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
            branch: library.central,
            action: CalendarAction::CloseWeekday {
                weekday: 2,
                text: HolidayText {
                    title: "Tuesdays".to_owned(),
                    description: None,
                },
            },
        })),
    )
    .unwrap();
    let [told, given] = told_and_given(&library, "0002");
    assert_eq!(told, given);
    assert!(told.starts_with("2027-01-08T23:59"), "{told}");
    save(&library, true, 1).unwrap();
    let [told, given] = told_and_given(&library, "0003");
    assert_eq!(told, given);
    assert!(told.starts_with("2026-12-31T23:59"), "{told}");
}

/// Before any reading the date is of the policy lent most lately, or of most Items while
/// nothing was lent.
#[test]
fn before_a_reading_the_date_is_of_the_policy_lent_most() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    assert_eq!(preview(&library, None).unwrap().policy, "Livros");
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            code: "P2".to_owned(),
            name: "Filmes".to_owned(),
        }])),
    )
    .unwrap();
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance: library.instance,
            item: ItemData {
                barcode: Some("0009".to_owned()),
                ..ItemData::new("B2", "P2")
            },
        }))),
    )
    .unwrap();
    assert_eq!(preview(&library, None).unwrap().policy, "Livros");
    library.lend("0009", AT, false).unwrap();
    assert_eq!(preview(&library, None).unwrap().policy, "Filmes");
}

#[test]
fn there_is_no_date_to_tell_without_a_patron_or_an_item() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    assert_eq!(preview(&library, None), None, "no Item yet");
    assert_eq!(preview(&library, Some("9999")), None);
    library.item("0001", ItemStatus::default());
    let now: Zoned = format!("{AT}[America/Sao_Paulo]").parse().unwrap();
    assert_eq!(
        library
            .store
            .due_preview(PatronId(9_999), library.annex, Some("0001"), &now)
            .unwrap(),
        None
    );
}
