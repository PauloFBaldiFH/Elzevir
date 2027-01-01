// SPDX-License-Identifier: GPL-3.0-or-later
//! The audit log keeps no reading history without consent
//! (docs/specs/circulation/lgpd.md, items 35 to 39): the lines of a loan or a hold that
//! ended lose the patron, and those of one still open keep them.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::holds::{
    HoldAside, HoldCancellation, HoldCancellationRequest, HoldId, HoldLevel, HoldPickupChange,
    HoldRequest,
};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, RenewRequest};
use elzevir_app::patron_account::PatronAccounts;
use elzevir_app::patrons::{
    CategoryChange, HistoryPart, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
    Retention, RetentionApplied,
};
use elzevir_app::trail::{TrailReader, What, describe};
use elzevir_app::undo_checkout::UndoCheckout;
use elzevir_app::waiting_holds::CollectWaitingHold;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};

/// Who returned each Item last (items 56 to 60).
mod last_borrowers;
/// The last day a patron was active (items 61 to 65).
mod patron_activity;
/// The notices that went out (items 35a, 39a and 39b).
mod sent_notices;

const DESK: BranchId = BranchId(1);

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// 10:00 of a day of March 2026.
fn day(day: u8) -> Zoned {
    format!("2026-03-{day:02}T10:00:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

/// A library with Items `0001` and `0002`, and two fictional patrons: Ana, who keeps no
/// reading history, and Bruno, who does.
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
    bruno: PatronId,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let rules = [
        ("maxissueqty", "5"),
        ("issuelength", "14"),
        ("renewalsallowed", "2"),
        ("renewalperiod", "7"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
        ("onshelfholds", "1"),
        ("waiting_hold_cancellation", "1"),
    ];
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let patron = |cardnumber: &str, name: &str, reading_history| {
        let WriteOutput::Patrons(PatronOutput::Added(id)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some(name.to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: DESK,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        id
    };
    let ana = patron("000501", "Ana", ReadingHistory::NotKept);
    let bruno = patron("000502", "Bruno", ReadingHistory::Kept);
    for barcode in ["0001", "0002"] {
        item(&store, barcode);
    }
    Library {
        dir,
        store,
        ana,
        bruno,
    }
}

/// A record of its own with one Item.
fn item(store: &ElzevirStore, barcode: &str) {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: barcode.to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: barcode.to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                barcode: Some(barcode.to_owned()),
                ..ItemData::new("B1", "P1")
            },
        }))),
    );
}

impl Library {
    fn circulate(&self, command: CirculationCommand) -> CirculationOutput {
        let WriteOutput::Circulation(output) =
            submit(&self.store, WriteCommand::Circulation(command))
        else {
            panic!("not circulation");
        };
        output
    }

    fn lend(&self, patron: PatronId, barcode: &str, on: u8) {
        self.lent(patron, barcode, on);
    }

    fn lent(&self, patron: PatronId, barcode: &str, on: u8) -> CirculationOutput {
        self.circulate(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: DESK,
            on_site: false,
            confirmed: true,
            exception: None,
            later_in_list: false,
            chosen_due: None,
            keep_loan_period: false,
            automatic_renewal: false,
            at: day(on),
        }))
    }

    fn renew(&self, barcode: &str, by_patron: Option<PatronId>, on: u8) {
        self.circulate(CirculationCommand::Renew(RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: false,
            exception: None,
            desk: None,
            at: day(on),
            by_patron,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }));
    }

    fn take_back(&self, barcode: &str, on: u8) {
        self.circulate(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: DESK,
            at: day(on),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }));
    }

    fn hold(&self, patron: PatronId, barcode: &str, on: u8) -> HoldId {
        let CirculationOutput::HoldPlaced(placed) =
            self.circulate(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Item,
                pickup: DESK,
                from: None,
                until: None,
                note: None,
                at: day(on),
                send: None,
                by_patron: false,
            }))
        else {
            panic!("no hold");
        };
        placed.hold
    }

    fn cancel(&self, patron: PatronId, hold: HoldId, on: u8) {
        self.circulate(CirculationCommand::CancelHold(HoldCancellation {
            patron,
            hold,
            reason: None,
            at: day(on),
            by_patron: false,
        }));
    }

    /// A hold set aside for `patron`, who asks to cancel it.
    fn asked(&self, patron: PatronId, barcode: &str, on: u8) -> HoldId {
        let hold = self.hold(patron, barcode, on);
        self.circulate(CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: barcode.to_owned(),
            desk: DESK,
            branch_desk: None,
            at: day(on),
        }));
        self.circulate(CirculationCommand::RequestHoldCancellation(
            HoldCancellationRequest {
                at_terminal: false,
                patron,
                hold,
                at: day(on),
            },
        ));
        hold
    }

    /// The daily run of `today`.
    fn retain(&self, today: Date, reading_history_days: Option<u32>) -> RetentionApplied {
        let WriteOutput::Patrons(PatronOutput::RetentionApplied(applied)) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::ApplyRetention {
                today,
                retention: Retention {
                    reading_history_days,
                    ..Retention::default()
                },
            }),
        ) else {
            panic!("no retention");
        };
        applied
    }

    /// What an entity's History says, oldest first: the kind, the barcode and the patron.
    fn said(&self, entity: AuditEntity, id: i64) -> Vec<(String, Option<String>, Option<i64>)> {
        let page = self.store.trail(entity, id, 0, 50).unwrap();
        assert_eq!(page.total, page.entries.len());
        let mut lines: Vec<_> = page
            .entries
            .iter()
            .map(|entry| match describe(entry, None) {
                What::Done {
                    kind,
                    barcode,
                    patron,
                    ..
                } => (kind, barcode, patron),
                _ => (entry.kind.clone(), None, None),
            })
            .collect();
        lines.reverse();
        lines
    }

    /// The kinds of the lines of a patron's History.
    fn kinds(&self, patron: PatronId) -> Vec<String> {
        let lines = self.said(AuditEntity::Patron, patron.0);
        lines.into_iter().map(|(kind, ..)| kind).collect()
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// How many logged loan and hold commands still name a patron in their own text.
    fn naming(&self) -> i64 {
        self.database()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE coalesce(
                     json_extract(command, '$.Circulation.Checkout.patron'),
                     json_extract(command, '$.Circulation.UndoCheckout.patron'),
                     json_extract(command, '$.Circulation.Renew.by_patron'),
                     json_extract(command, '$.Circulation.PlaceHold.patron'),
                     json_extract(command, '$.Circulation.CancelHold.patron'),
                     json_extract(command, '$.Circulation.RequestHoldCancellation.patron'),
                     json_extract(command, '$.Circulation.ChangeHoldPickup.patron')) IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }
}

#[test]
fn the_next_day_ended_loans_and_holds_lose_the_patron_who_keeps_no_history() {
    let library = library();
    library.lend(library.ana, "0001", 2);
    library.renew("0001", Some(library.ana), 3);
    library.take_back("0001", 5);
    let ended = library.hold(library.ana, "0002", 5);
    library.cancel(library.ana, ended, 6);
    // The same Item again, renewed, and a hold: both still open.
    library.lend(library.ana, "0001", 9);
    library.renew("0001", Some(library.ana), 10);
    library.hold(library.ana, "0002", 10);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::View(library.ana)),
    );
    // Until the first run of the next day the desk still finds who had the Item.
    assert_eq!(library.kinds(library.ana).len(), 10);

    let applied = library.retain(date(2026, 3, 11), None);
    assert_eq!((applied.ran, applied.log_lines), (true, 5));
    assert_eq!(
        library.kinds(library.ana),
        [
            "patrons.add",
            "circ.checkout",
            "circ.renew",
            "circ.place_hold",
            "patrons.view",
        ]
    );
    // The open loan's two lines and the open hold's one; nothing else names Ana.
    assert_eq!(library.naming(), 3);
    // The Item's History keeps every line, the ended loan's without the patron.
    let item: i64 = library
        .database()
        .query_row("SELECT id FROM items WHERE barcode = '0001'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let ana = Some(library.ana.0);
    let line = |kind: &str, patron| (kind.to_owned(), Some("0001".to_owned()), patron);
    assert_eq!(
        library.said(AuditEntity::Item, item)[1..],
        [
            line("circ.checkout", None),
            line("circ.renew", None),
            line("circ.checkin", None),
            line("circ.checkout", ana),
            line("circ.renew", ana),
        ]
    );
    // Once a day; and the open loan's lines go after it ends.
    library.take_back("0001", 11);
    assert!(!library.retain(date(2026, 3, 11), None).ran);
    assert_eq!(library.retain(date(2026, 3, 12), None).log_lines, 3);
    assert_eq!(
        library.kinds(library.ana),
        ["patrons.add", "circ.place_hold", "patrons.view"]
    );
}

/// A checkout undone the same minute is a loan that ended: neither line keeps the patron,
/// and the Item's History keeps both, with the reason of the undo.
#[test]
fn an_undone_checkout_loses_the_patron_with_its_undo() {
    let library = library();
    let CirculationOutput::CheckedOut(lent) = library.lent(library.ana, "0001", 2) else {
        panic!("not lent");
    };
    library.circulate(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
        patron: library.ana,
        desk: DESK,
        barcode: "0001".to_owned(),
        loan: lent.loan,
        before: lent.before,
        reason: DeskException {
            reason: None,
            note: "Wrong book".to_owned(),
            authorized_by: None,
        },
        at: day(2),
    })));
    assert_eq!(library.naming(), 2);
    assert_eq!(library.retain(date(2026, 3, 3), None).log_lines, 2);
    assert_eq!(library.naming(), 0);
    assert_eq!(library.kinds(library.ana), ["patrons.add"]);
    let item: i64 = library
        .database()
        .query_row("SELECT id FROM items WHERE barcode = '0001'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let line = |kind: &str| (kind.to_owned(), Some("0001".to_owned()), None);
    assert_eq!(
        library.said(AuditEntity::Item, item)[1..],
        [line("circ.checkout"), line("circ.undo_checkout")]
    );
}

/// A checkout that returned the Item from another patron (desk-exceptions.md, item 31) is a
/// line of both: forgetting who gave it back leaves the borrower's loan as it was.
#[test]
fn whoever_gave_the_item_back_at_a_checkout_is_forgotten_and_the_borrower_is_not() {
    let library = library();
    library.lend(library.ana, "0001", 2);
    library.lend(library.bruno, "0001", 3);
    assert_eq!(
        library.kinds(library.ana),
        ["patrons.add", "circ.checkout", "circ.checkout"]
    );
    assert_eq!(library.retain(date(2026, 3, 4), None).log_lines, 2);
    assert_eq!(library.kinds(library.ana), ["patrons.add"]);
    let bruno = Some(library.bruno.0);
    assert_eq!(
        library.said(AuditEntity::Patron, library.bruno.0).last(),
        Some(&("circ.checkout".to_owned(), Some("0001".to_owned()), bruno))
    );
    assert_eq!(library.naming(), 1);
}

#[test]
fn a_hold_its_patron_asked_to_cancel_ends_without_them_in_the_log() {
    let library = library();
    // One ends at the check-in, another when the staff read it on the list; Bruno's waits.
    library.asked(library.ana, "0001", 2);
    library.take_back("0001", 3);
    library.asked(library.ana, "0002", 2);
    library.circulate(CirculationCommand::CollectWaitingHold(CollectWaitingHold {
        barcode: "0002".to_owned(),
        at: day(3),
    }));
    library.asked(library.bruno, "0001", 4);
    let lines = [
        "patrons.add",
        "circ.place_hold",
        "circ.request_hold_cancellation",
    ];
    assert_eq!(
        library.kinds(library.ana),
        [
            &lines[..],
            &["circ.checkin"],
            &lines[1..],
            &["circ.collect_waiting_hold"]
        ]
        .concat()
    );

    let applied = library.retain(date(2026, 3, 5), None);
    assert_eq!(applied.log_lines, 6);
    assert_eq!(library.kinds(library.ana), lines[..1]);
    assert_eq!(library.kinds(library.bruno), lines);
    // Only the hold that still waits names its patron, in its two commands.
    assert_eq!(library.naming(), 2);
    let left: i64 = library
        .database()
        .query_row(
            "SELECT count(*) FROM hold_cancellation_requests",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 1);
}

/// Moving a hold to another pickup branch is one more line of the hold: it goes with it.
#[test]
fn a_hold_its_patron_moved_ends_without_them_in_the_log() {
    let library = library();
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::PatronChangesPickup),
                ChoiceValue::OptionSet(OptionSet::from_text("pending").unwrap()),
            )],
        }),
    );
    let hold = library.hold(library.ana, "0001", 2);
    library.circulate(CirculationCommand::ChangeHoldPickup(HoldPickupChange {
        patron: library.ana,
        hold,
        pickup: DESK,
        at: day(2),
    }));
    let lines = ["patrons.add", "circ.place_hold", "circ.change_hold_pickup"];
    assert_eq!(library.retain(date(2026, 3, 3), None).log_lines, 0);
    assert_eq!(library.kinds(library.ana), lines);
    library.cancel(library.ana, hold, 3);
    assert_eq!(library.retain(date(2026, 3, 4), None).log_lines, 3);
    assert_eq!(library.kinds(library.ana), lines[..1]);
    assert_eq!(library.naming(), 0);
}

#[test]
fn who_keeps_a_history_keeps_the_lines_until_they_forget_it_or_the_period_ends() {
    let library = library();
    library.lend(library.bruno, "0001", 2);
    library.take_back("0001", 5);
    let hold = library.hold(library.bruno, "0002", 5);
    library.cancel(library.bruno, hold, 6);
    library.lend(library.bruno, "0002", 7);
    assert_eq!(library.retain(date(2026, 3, 8), None).log_lines, 0);
    assert_eq!(library.kinds(library.bruno).len(), 6);

    // A line written before the period loses the patron, once its loan has ended: the
    // first checkout and, of the open loan, nothing.
    library
        .database()
        .execute(
            "UPDATE audit_log SET at = '2026-01-10T13:00:00Z' WHERE kind = 'circ.checkout'",
            [],
        )
        .unwrap();
    assert_eq!(library.retain(date(2026, 3, 9), Some(30)).log_lines, 1);

    // Forgetting the loans leaves the holds, and the loan still open.
    let forget = |part| library.store.forget_history(library.bruno, part).unwrap();
    forget(HistoryPart::Loans);
    assert_eq!(
        library.kinds(library.bruno),
        [
            "patrons.add",
            "circ.place_hold",
            "circ.cancel_hold",
            "circ.checkout",
            "patrons.forget_own_history",
        ]
    );
    forget(HistoryPart::All);
    assert_eq!(
        library.kinds(library.bruno),
        [
            "patrons.add",
            "circ.checkout",
            "patrons.forget_own_history",
            "patrons.forget_own_history",
        ]
    );
    assert_eq!(library.naming(), 1);
}

#[test]
fn anonymizing_a_patron_takes_them_off_every_loan_and_hold() {
    let library = library();
    library.lend(library.bruno, "0001", 2);
    library.take_back("0001", 5);
    let hold = library.hold(library.bruno, "0002", 5);
    library.cancel(library.bruno, hold, 6);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.bruno)),
    );
    assert_eq!(library.naming(), 0);
    assert_eq!(
        library.kinds(library.bruno),
        ["patrons.add", "patrons.anonymize"]
    );
}

#[test]
fn a_line_without_its_item_stays_while_the_patron_has_a_loan() {
    let library = library();
    library.lend(library.ana, "0001", 2);
    // As a line from before the History could name its Item.
    library
        .database()
        .execute(
            "DELETE FROM audit_entities WHERE entity_kind = ?1 AND audit_seq IN
                 (SELECT seq FROM audit_log WHERE kind = 'circ.checkout')",
            [AuditEntity::Item.number()],
        )
        .unwrap();
    assert_eq!(library.retain(date(2026, 3, 3), None).log_lines, 0);
    library.take_back("0001", 3);
    assert_eq!(library.retain(date(2026, 3, 4), None).log_lines, 2);
    assert_eq!(library.naming(), 0);
}

#[test]
fn the_koha_switch_logs_how_many_and_the_run_counts_what_older_versions_logged() {
    let library = library();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::MigrateKohaHistory(Box::default())),
    );
    let logged = |kind: &str| -> String {
        library
            .database()
            .query_row(
                "SELECT command FROM audit_log WHERE kind = ?1 ORDER BY seq DESC LIMIT 1",
                [kind],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(logged("patrons.migrate_koha_history"), r#"{"rows":0}"#);
    for (kind, command) in [
        (
            "patrons.migrate_koha_history",
            r#"{"Patrons":{"MigrateKohaHistory":{"returned":[{"borrowernumber":7},{"borrowernumber":8}],"reasons":["r"],"ended_holds":[{"borrowernumber":7}]}}}"#,
        ),
        (
            "patrons.migrate_koha_circulation",
            r#"{"Patrons":{"MigrateKohaCirculation":{"loans":[{"borrowernumber":7}],"holds":[]}}}"#,
        ),
    ] {
        library
            .database()
            .execute(
                "INSERT INTO audit_log (kind, command) VALUES (?1, ?2)",
                [kind, command],
            )
            .unwrap();
    }
    library.retain(date(2026, 3, 3), None);
    assert_eq!(logged("patrons.migrate_koha_history"), r#"{"rows":3}"#);
    assert_eq!(logged("patrons.migrate_koha_circulation"), r#"{"rows":1}"#);
}
