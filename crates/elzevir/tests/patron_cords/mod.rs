// SPDX-License-Identifier: GPL-3.0-or-later
//! What the loan cards and their cords say, and the notice of a hold ready for pickup
//! (interface §24.3, items 5 and 6; docs/specs/circulation/patrons.md, item 47; W2-04).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::holds::{HoldAside, HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckoutRequest, LoanDesk as _};
use elzevir_app::patrons::PatronDesk as _;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};

use super::*;

fn circulate(store: &ElzevirStore, command: CirculationCommand) -> CirculationOutput {
    match submit(store, WriteCommand::Circulation(command)) {
        WriteOutput::Circulation(output) => output,
        other => panic!("{other:?}"),
    }
}

fn hold(store: &ElzevirStore, patron: PatronId, barcode: &str, desk: BranchId) {
    circulate(
        store,
        CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode: barcode.to_owned(),
            level: HoldLevel::Item,
            pickup: desk,
            at: Zoned::now(),
            send: None,
            by_patron: false,
            until: None,
            note: None,
            from: None,
        }),
    );
}

/// A time zone where it is about noon now. A loan on site is due at 23:59 of its day, so in
/// the last minute of a day the card of one just lent no longer says "Due today".
fn midday_zone() -> TimeZone {
    let ahead = 12 - i32::from(Zoned::now().with_time_zone(TimeZone::UTC).hour());
    // These names count the hours behind UTC.
    TimeZone::get(&format!("Etc/GMT{:+}", -ahead)).unwrap()
}

/// `0001` lent ten days ago for a week, `0002` lent now and held for another fictional
/// patron, `0003` on site; `0005` waits on the shelf for the patron.
fn states(data: &Path, patron: i64) {
    several_loans(data, patron);
    let zone = midday_zone();
    std::fs::write(
        data.join("elzevir.toml"),
        format!("[library]\ntime_zone = \"{}\"\n", zone.iana_name().unwrap()),
    )
    .unwrap();
    set_rules(
        data,
        &[
            ("reservesallowed", Some("5")),
            ("holds_per_record", Some("5")),
            // `0005` is on the shelf when it is held.
            ("onshelfholds", Some("1")),
        ],
    );
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let patron = PatronId(patron);
    let mut other = store.patron(patron).unwrap().unwrap().fields;
    "W0002".clone_into(&mut other.cardnumber);
    "Espera".clone_into(&mut other.surname);
    let desk = other.branch;
    let WriteOutput::Patrons(PatronOutput::Added(other)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(other))),
    ) else {
        panic!("no second patron");
    };
    let now = Zoned::now().with_time_zone(zone);
    let ten_days_ago = now.checked_sub(10.days()).unwrap();
    for (barcode, on_site, at) in [
        ("0001", false, &ten_days_ago),
        ("0002", false, &now),
        ("0003", true, &now),
    ] {
        circulate(
            &store,
            CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk,
                on_site,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at.clone(),
            }),
        );
    }
    hold(&store, other, "0002", desk);
    hold(&store, patron, "0005", desk);
    let ready = store
        .holds(patron, date(2026, 11, 20))
        .unwrap()
        .first()
        .unwrap()
        .id;
    circulate(
        &store,
        CirculationCommand::SetHoldAside(HoldAside {
            hold: ready,
            barcode: "0005".to_owned(),
            desk,
            branch_desk: None,
            at: now,
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn the_record_opens_with_the_ready_hold_and_the_state_of_each_loan() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    states(data.path(), patron);
    let (server, address) = start(data.path());
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{patron}"),
        &sign_in(address, "cir"),
        "",
    );
    drop(server);
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");

    // The first zone, before the checkout box, says the hold is ready, where, and leads to
    // it; the situation, which lists what stops or conditions the service, does not.
    let (first_zone, _) = page.split_once("patron-zone-operate").unwrap();
    let (_, notice) = first_zone.split_once("class=\"patron-ready\"").unwrap();
    let (notice, situation) = notice.split_once("</p>").unwrap();
    assert!(
        notice.contains("One hold ready for pickup at Central"),
        "{notice}"
    );
    assert!(notice.contains("?secao=reservas#holds-title"), "{notice}");
    assert!(!situation.contains("ready for pickup"), "{situation}");

    // Each card says in words what its cord shows.
    let (_, wall) = page.split_once("<ol class=\"loan-list\">").unwrap();
    let (wall, _) = wall.split_once("</ol>").unwrap();
    let card = |barcode: &str| {
        wall.split("<li ")
            .find(|card| card.contains(&format!("<code>{barcode}</code>")))
            .unwrap_or_else(|| panic!("{barcode}: {wall}"))
    };
    let late = card("0001");
    assert!(late.contains("urgency-late"), "{late}");
    assert!(late.contains("3 days overdue"), "{late}");
    assert!(!late.contains("loan-held"), "{late}");
    let held = card("0002");
    assert!(held.contains("urgency-ok loan-held"), "{held}");
    assert!(
        held.contains("Held for another patron: not renewed"),
        "{held}"
    );
    let on_site = card("0003");
    assert!(on_site.contains("urgency-soon loan-on-site"), "{on_site}");
    assert!(on_site.contains("Due today"), "{on_site}");
    // Who waits is never named, and three loans need no "more" card.
    assert!(!page.contains("Espera"), "{page}");
    assert!(!wall.contains("loan-more"), "{wall}");
}
