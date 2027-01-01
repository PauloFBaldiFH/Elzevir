// SPDX-License-Identifier: GPL-3.0-or-later
//! The Item of an expired hold passed at once to the next one in the queue
//! (docs/specs/circulation/holds.md, item 18b).

use elzevir_app::waiting_holds::PassedOnHold;
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};

use super::desk_statuses::with_status;
use super::hold_end::choose;
use super::*;

/// The run after the first hold's last day.
const RUN: &str = "2026-11-24T10:00:00-03:00";

/// How many holds the run ended, and the holds that took an Item.
fn expire(library: &Library) -> (usize, Vec<elzevir_app::holds::PassedOn>) {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ExpireHolds {
            at: format!("{RUN}[America/Sao_Paulo]").parse().unwrap(),
        }),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldsExpired {
            cancelled,
            passed_on,
            ..
        })) => (cancelled, passed_on),
        other => panic!("{other:?}"),
    }
}

/// The Item "0001" waiting for a first hold whose last day is 2026-11-23, and another Item of
/// the record. The Item has `status`, written as the recording wrote it: the desk neither sets
/// such an Item aside nor leaves the hold with it (holds.md, items 15 and 16b), but a hold that
/// came from Koha may have one.
fn waiting_item(dir: &tempfile::TempDir, status: ItemStatus, passes: bool) -> Library {
    let library = library(dir);
    library.rules(&[("reservesallowed", "5"), ("holds_pickup_period", "3")]);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    for (choice, value) in [
        (ChoiceKey::ExpireWaitingHolds, true),
        (ChoiceKey::PassExpiredHoldOn, passes),
        (ChoiceKey::LaterDay, true),
    ] {
        choose(&library, choice, ChoiceValue::Boolean(value));
    }
    let first = library
        .hold(library.patron, "0002", HoldLevel::Record, library.central)
        .unwrap();
    let there = (library.central, "2026-11-20T11:00:00-03:00");
    library.set_aside(first.hold, "0001", there).unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE items SET lost = ?1, withdrawn = ?2, damaged = ?3, not_for_loan = ?4
             WHERE barcode = '0001'",
            [
                status.lost,
                status.withdrawn,
                status.damaged,
                status.not_for_loan,
            ],
        )
        .unwrap();
    library
}

/// The patron of the next hold, who asked to be told when a hold is ready.
fn next_patron(library: &Library) -> PatronId {
    let patron = library.another_patron("000124", library.central);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron,
            notices: DueNotices {
                hold: Some(DueNotice {
                    digest: false,
                    by: Transports {
                        email: false,
                        sms: true,
                    },
                }),
                ..DueNotices::default()
            },
            read: None,
        }),
    )
    .unwrap();
    patron
}

/// Places the next hold as the recording names it.
fn place(library: &Library, patron: PatronId, name: &str) {
    let day = |day| Some(date(2026, 11, day));
    let days = match name {
        "starts later" => (day(29), None),
        "expires too" => (None, day(22)),
        _ => (None, None),
    };
    *library.hold_days.lock().unwrap() = days;
    let (barcode, level) = match name {
        "this Item" => ("0001", HoldLevel::Item),
        "another Item" => ("0002", HoldLevel::Item),
        _ => ("0002", HoldLevel::Record),
    };
    let pickup = if name == "elsewhere" {
        library.annex
    } else {
        library.central
    };
    let placed = library.hold(patron, barcode, level, pickup).unwrap();
    if name == "suspended" {
        let change = SuspensionChange::Suspend(Suspension::Indefinite);
        suspend(library, patron, placed.hold, change).unwrap();
    }
}

/// Every recorded case answers as Koha, but the three of DEV-0035: the Item that is lost or
/// withdrawn, and the next hold that is past its own day too.
#[test]
fn the_item_goes_where_koha_sends_it() {
    let recorded = include_str!("../data/koha-expired-hold-next-oracle.tsv");
    let (mut same, mut apart) = (0, Vec::new());
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let [passes, name, item, state, has, last, sent, told, _staff] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let status = match item {
            "lost" => ItemStatus {
                lost: 1,
                ..ItemStatus::default()
            },
            "withdrawn" => ItemStatus {
                withdrawn: 1,
                ..ItemStatus::default()
            },
            "damaged" => ItemStatus {
                damaged: 1,
                ..ItemStatus::default()
            },
            "not for loan" => with_status(1),
            "on order" => with_status(-1),
            _ => ItemStatus::default(),
        };
        let dir = tempfile::tempdir().unwrap();
        let library = waiting_item(&dir, status, passes == "yes");
        let patron = next_patron(&library);
        if name != "none" {
            place(&library, patron, name);
        }
        expire(&library);
        let of = format!("FROM holds WHERE patron_id = {}", patron.0);
        let shown: String = library.read(&format!(
            "SELECT coalesce((SELECT coalesce(found, '-') || ' '
                 || CASE WHEN item_id = (SELECT id FROM items WHERE barcode = '0001')
                         THEN 'yes' ELSE 'no' END || ' '
                 || CASE WHEN found = 'W' AND expires_on IS NOT NULL THEN 'yes' ELSE 'no' END
                 {of}), 'gone no no')"
        ));
        let transfers: i64 =
            library.read("SELECT count(*) FROM transfers WHERE arrived_at IS NULL");
        let notices: i64 = library.read(&format!(
            "SELECT count(*) FROM notices WHERE patron_id = {}",
            patron.0
        ));
        let here = (
            shown,
            if transfers == 1 {
                "from here to elsewhere"
            } else {
                "-"
            },
            notices.to_string(),
        );
        if here == (format!("{state} {has} {last}"), sent, told.to_owned()) {
            same += 1;
        } else {
            apart.push(format!("{passes} {name} {item}"));
        }
    }
    assert_eq!(
        apart,
        [
            "yes here lost",
            "yes here withdrawn",
            "yes expires too on the shelf"
        ]
    );
    assert_eq!(same, 23);
}

/// The hold that took the Item is on the list of the branch that has it until the staff read
/// the Item, and its History shows how it was set aside.
#[test]
fn a_hold_that_took_an_item_waits_for_the_staff_to_see_it() {
    for name in ["here", "elsewhere"] {
        let dir = tempfile::tempdir().unwrap();
        let library = waiting_item(&dir, ItemStatus::default(), true);
        let patron = next_patron(&library);
        place(&library, patron, name);
        let hold: i64 = library.read("SELECT max(id) FROM holds");
        let item: i64 = library.read("SELECT id FROM items WHERE barcode = '0001'");
        let (cancelled, passed_on) = expire(&library);
        assert_eq!(cancelled, 1);
        assert_eq!(
            passed_on,
            [elzevir_app::holds::PassedOn {
                hold: HoldId(hold),
                patron,
                item: ItemId(item),
            }]
        );
        let shown = |branch| library.store.passed_on_holds(branch).unwrap();
        let [
            PassedOnHold {
                hold: listed,
                barcode,
                send_to,
                since,
                ..
            },
        ] = &shown(Some(library.central))[..]
        else {
            panic!("{:?}", shown(None));
        };
        assert_eq!(*listed, HoldId(hold));
        assert_eq!(barcode.as_deref(), Some("0001"));
        assert_eq!(send_to.is_some(), name == "elsewhere");
        assert_eq!(*since, date(2026, 11, 24));
        assert_eq!(shown(None).len(), 1);
        assert!(shown(Some(library.annex)).is_empty());
        let linked: i64 = library.read(
            "SELECT count(DISTINCT e.entity_kind)
             FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE l.kind = 'circ.expire_holds'",
        );
        assert_eq!(linked, 3);
        // The next run passes nothing on again.
        assert_eq!(expire(&library), (0, Vec::new()));

        library
            .give_back("0001", library.central, "2026-11-24T11:00:00-03:00")
            .unwrap();
        assert!(shown(None).is_empty());
        let found: String = library.read("SELECT found FROM holds");
        assert_eq!(found, if name == "here" { "W" } else { "T" });
    }
}
