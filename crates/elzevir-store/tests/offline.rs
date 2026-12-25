// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desks did while the server was out, through the real store
//! (docs/specs/circulation/offline.md, items 17 to 26).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{ManualEntry, SendId};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemStatus, NewInstance, NewItem,
    NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldAside, HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::offline::{
    ActKind, LineDecision, LineResult, LineState, OfflineDesk, OfflineError, OfflineLineView,
    OfflineRefusal, PassedRule, ReceivedFile, SentFile, WaitReason, file_digest,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, ReadingHistory,
    Retention,
};
use elzevir_app::staff::StaffId;
use elzevir_app::trail::{TrailReader, What, describe};
use elzevir_domain::account::ManualKind;
use elzevir_domain::calendar::DatedEntry;
use elzevir_domain::catalog::{BranchId, InstanceId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::offline::{OfflineAct, OfflineLine, identified};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};

const ANA: &str = "A1";
const BIA: &str = "B2";
/// When the files are sent, unless a test says otherwise.
const NOW: &str = "2026-12-22 09:00:00";
const STAFF: StaffId = StaffId(1);

fn zoned(local: &str) -> Zoned {
    format!("{}[America/Sao_Paulo]", local.replace(' ', "T"))
        .parse()
        .unwrap()
}

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn lends(at: &str, card: &str, barcode: &str) -> OfflineLine {
    OfflineLine {
        at: at.replace(' ', "T").parse().unwrap(),
        act: OfflineAct::Checkout {
            card: card.to_owned(),
            barcode: barcode.to_owned(),
        },
    }
}

fn returns(at: &str, barcode: &str) -> OfflineLine {
    OfflineLine {
        at: at.replace(' ', "T").parse().unwrap(),
        act: OfflineAct::Return {
            barcode: barcode.to_owned(),
        },
    }
}

fn pays(at: &str, card: &str, cents: i64) -> OfflineLine {
    OfflineLine {
        at: at.replace(' ', "T").parse().unwrap(),
        act: OfflineAct::Payment {
            card: card.to_owned(),
            amount: Money(cents),
        },
    }
}

struct Library {
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
    ana: PatronId,
    bia: PatronId,
}

/// The library of the oracle's recording: closed on Sundays, 24 and 25 December, 14 days a
/// loan, 1.00 a day overdue.
fn library(dir: &tempfile::TempDir) -> Library {
    let path = dir.path().join("elzevir.db");
    let config = StoreConfig::default();
    let store = ElzevirStore::open(&path, &config, ElzevirHandler).unwrap();
    let names = [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ]
    .map(|(table, code, name)| NamedCode {
        table,
        code: code.to_owned(),
        name: name.to_owned(),
    });
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(names.to_vec())),
    )
    .unwrap();
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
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
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    let mut library = Library {
        store,
        branch,
        category,
        instance,
        ana: PatronId(0),
        bia: PatronId(0),
    };
    library.ana = library.patron(ANA, ReadingHistory::NotKept, None);
    library.bia = library.patron(BIA, ReadingHistory::NotKept, None);
    library.rules(&[
        ("issuelength", "14"),
        ("lengthunit", "days"),
        ("renewalsallowed", "5"),
        ("maxissueqty", "50"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
        ("onshelfholds", "1"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
        ("daysmode", "Datedue"),
    ]);
    library.close();
    library
}

impl Library {
    fn patron(&self, card: &str, kept: ReadingHistory, expires: Option<Date>) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Ficticia".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branch,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires,
                staff_note: None,
                reading_history: kept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    fn circulation(&self, command: CirculationCommand) -> CirculationOutput {
        match submit(&self.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => output,
            other => panic!("{other:?}"),
        }
    }

    fn rules(&self, values: &[(&str, &str)]) {
        let values = values
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        self.circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        }));
    }

    fn close(&self) {
        let text = HolidayText {
            title: "Fechado".to_owned(),
            description: None,
        };
        for action in [
            CalendarAction::CloseWeekday {
                weekday: 0,
                text: text.clone(),
            },
            CalendarAction::SetDates {
                first: date(2026, 12, 24),
                last: date(2026, 12, 25),
                entry: DatedEntry::Closed,
                text,
            },
        ] {
            submit(
                &self.store,
                WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                    branch: self.branch,
                    action,
                })),
            )
            .unwrap();
        }
    }

    fn item(&self, barcode: &str, status: ItemStatus) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    status,
                    ..ItemData::new("B1", "P1")
                },
            }))),
        )
        .unwrap();
    }

    /// Items on the shelf.
    fn items(&self, barcodes: &[&str]) {
        for barcode in barcodes {
            self.item(barcode, ItemStatus::default());
        }
    }

    /// A checkout at the desk, with the server on.
    fn lend(&self, patron: PatronId, barcode: &str, at: &str) {
        self.circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: self.branch,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
            at: zoned(at),
        }));
    }

    fn give_back(&self, barcode: &str, at: &str) {
        self.circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: self.branch,
            at: zoned(at),
            returned: None,
            at_desk: false,
            fill_hold: false,
        }));
    }

    fn hold(&self, patron: PatronId, barcode: &str) -> elzevir_app::holds::HoldId {
        let CirculationOutput::HoldPlaced(placed) =
            self.circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Item,
                pickup: self.branch,
                from: None,
                until: None,
                note: None,
                at: zoned("2026-12-01 09:00:00"),
                by_patron: false,
            }))
        else {
            panic!("no hold");
        };
        placed.hold
    }

    fn set_aside(&self, patron: PatronId, barcode: &str) {
        let hold = self.hold(patron, barcode);
        self.circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: barcode.to_owned(),
            desk: self.branch,
            at: zoned("2026-12-01 09:30:00"),
        }));
    }

    fn charge(&self, patron: PatronId, cents: i64) {
        self.circulation(CirculationCommand::PostManual(ManualEntry {
            patron,
            kind: ManualKind::Charge,
            amount: Money(cents),
            reason: "Taxa".to_owned(),
            barcode: None,
            desk: self.branch,
            at: zoned("2026-12-01 09:00:00"),
            send: SendId::parse(&"a".repeat(64)).unwrap(),
        }));
    }

    fn receive(&self, lines: Vec<OfflineLine>) -> ReceivedFile {
        let read = lines.len();
        let digest = file_digest(format!("{lines:?}").as_bytes());
        self.store
            .receive(
                STAFF,
                SentFile {
                    branch: self.branch,
                    digest,
                    lines: identified(self.branch, lines),
                    read,
                    unread: 0,
                    at: zoned(NOW),
                },
            )
            .unwrap()
    }

    /// Receives a file and applies all of it.
    fn send(&self, lines: Vec<OfflineLine>) {
        self.receive(lines);
        let done = self
            .store
            .apply_received(STAFF, &zoned(NOW), 10_000)
            .unwrap();
        assert_eq!(done.left, 0);
    }

    fn lines(&self, states: &[LineState]) -> Vec<OfflineLineView> {
        self.store.offline_lines(states, 0, 10_000).unwrap().0
    }

    /// Why the only line that waits does so.
    fn waits(&self) -> Vec<WaitReason> {
        let waiting = self.lines(&[LineState::Waiting]);
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        waiting.into_iter().next().unwrap().waits
    }

    fn only(&self) -> OfflineLineView {
        let mut lines = self.lines(LineState::ALL);
        assert_eq!(lines.len(), 1, "{lines:?}");
        lines.remove(0)
    }

    fn decide(&self, decision: LineDecision) -> Result<LineResult, OfflineError> {
        let line = self.lines(LineState::ALL).last().unwrap().id;
        self.store.decide(STAFF, line, decision, &zoned(NOW))
    }

    fn accept(&self, accepted: &[WaitReason]) -> LineResult {
        self.decide(LineDecision::Apply {
            card: None,
            barcode: None,
            accepted: accepted.to_vec(),
        })
        .unwrap()
    }

    fn read<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.store
            .readers()
            .read(|connection| connection.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.read(&format!("SELECT count(*) FROM {sql}"))
    }

    /// The open loan: the patron, when it began and when it is due, to the minute.
    fn loan(&self) -> (PatronId, String, String) {
        let patron: i64 = self.read("SELECT patron_id FROM loans");
        let cut = |column: &str| {
            self.read::<String>(&format!("SELECT substr({column}, 1, 16) FROM loans"))
                .replace('T', " ")
        };
        (PatronId(patron), cut("issued_at"), cut("due"))
    }

    fn returned_at(&self) -> String {
        self.read::<String>("SELECT substr(returned_at, 1, 16) FROM returned_loans")
            .replace('T', " ")
    }

    fn owed(&self) -> i64 {
        self.read("SELECT coalesce(sum(outstanding), 0) FROM account_lines")
    }
}

/// Item 19: each checkout the oracle recorded by the queue, and what Elzevir makes of it.
#[test]
fn past_checkouts_are_due_when_koha_says() {
    let mut compared = 0;
    for row in include_str!("data/koha-offline-oracle.tsv").lines() {
        let cells: Vec<_> = row.split('\t').collect();
        let [
            "queue",
            case,
            at,
            _,
            "A",
            began,
            due,
            _,
            ended_of,
            ended,
            _,
            hold,
        ] = cells[..]
        else {
            continue;
        };
        // Koha renews these two; items 4 and 23 say why the line does not.
        if ["same_patron", "issue_twice"].contains(&case) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        library.items(&["0001"]);
        match case {
            "other_older" => library.lend(library.bia, "0001", "2026-12-01 10:00:00"),
            "other_newer" => library.lend(library.bia, "0001", "2026-12-20 10:00:00"),
            "set_aside" => library.set_aside(library.bia, "0001"),
            _ => {}
        }
        library.send(vec![lends(&format!("{at}:00"), ANA, "0001")]);
        compared += 1;
        if case == "other_newer" {
            // Koha ends a loan before it began; item 21c.
            assert_eq!(library.waits(), [WaitReason::LentSince]);
            continue;
        }
        if case == "set_aside" {
            assert_eq!(library.waits(), [WaitReason::SetAside]);
            // Once accepted, it goes as in Koha.
            library.accept(&[WaitReason::SetAside]);
            assert_eq!(hold, "queued");
            assert_eq!(library.count("holds WHERE found IS NULL"), 1);
        }
        assert_eq!(
            library.loan(),
            (library.ana, began.to_owned(), due.to_owned()),
            "{case}"
        );
        if ended_of == "B" {
            assert_eq!(library.returned_at(), ended, "{case}");
        }
    }
    assert_eq!(compared, 8);
}

/// Items 3, 17 and 18, and the card's criterion: 200 lines sent three times, once cut in half
/// and once joined with another file, give the loans and the payments of one time.
#[test]
fn a_file_sent_again_in_any_shape_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.charge(library.ana, 100_000);
    let mut file = Vec::new();
    for number in 0..50 {
        let barcode = format!("{number:04}");
        library.items(&[&barcode]);
        let second = number % 60;
        file.push(lends(
            &format!("2026-12-10 10:00:{second:02}"),
            ANA,
            &barcode,
        ));
        file.push(pays(&format!("2026-12-10 11:00:{second:02}"), ANA, 100));
        file.push(returns(&format!("2026-12-11 10:00:{second:02}"), &barcode));
        file.push(lends(
            &format!("2026-12-12 10:00:{second:02}"),
            BIA,
            &barcode,
        ));
    }
    assert_eq!(file.len(), 200);
    library.items(&["9999"]);
    let state = |library: &Library| {
        (
            library.count("loans"),
            library.count("returned_loans"),
            library.owed(),
            library.count("account_lines"),
            library.lines(&[LineState::Applied]).len(),
            library.lines(&[LineState::Waiting]).len(),
        )
    };
    library.send(file.clone());
    let once = state(&library);
    assert_eq!(
        (once.0, once.1, once.2, once.4, once.5),
        (50, 50, 95_000, 200, 0)
    );

    let again = library.receive(file.clone());
    assert_eq!((again.new, again.known), (0, 200));
    assert_eq!(
        again.sent_before.as_deref(),
        Some(zoned(NOW).to_string().as_str())
    );
    let (first, second) = file.split_at(97);
    library.send(first.to_vec());
    library.send(second.to_vec());
    assert_eq!(state(&library), once);

    let mut joined = vec![lends("2026-12-13 10:00:00", ANA, "9999")];
    joined.extend(file);
    library.send(joined);
    assert_eq!(library.count("loans"), 51);
    assert_eq!(library.owed(), once.2);
    assert_eq!(library.lines(LineState::ALL).len(), 201);
}

/// Item 18: a stop halfway, here by a limit of lines, goes on from there.
#[test]
fn applying_goes_on_from_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001", "0002", "0003"]);
    let file = vec![
        lends("2026-12-10 10:02:00", ANA, "0003"),
        lends("2026-12-10 10:00:00", ANA, "0001"),
        lends("2026-12-10 10:01:00", ANA, "0002"),
    ];
    library.receive(file.clone());
    let done = library.store.apply_received(STAFF, &zoned(NOW), 2).unwrap();
    assert_eq!((done.settled, done.waiting, done.left), (2, 0, 1));
    // The oldest go first.
    let left = library.lines(&[LineState::Received]);
    assert_eq!(left.first().unwrap().barcode, "0003");
    library.send(file);
    assert_eq!(library.count("loans"), 3);
}

/// Item 4: an equal line of the same file does nothing by itself.
#[test]
fn a_repeat_in_the_file_lends_once_and_pays_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.charge(library.ana, 1_000);
    let at = "2026-12-10 10:30:00";
    let file = vec![
        lends(at, ANA, "0001"),
        lends(at, ANA, "0001"),
        pays(at, ANA, 300),
        pays(at, ANA, 300),
    ];
    library.send(file);
    assert_eq!(library.loan().2, "2026-12-26 23:59");
    assert_eq!(library.lines(&[LineState::Known]).len(), 1);
    assert_eq!(library.owed(), 700);
    assert_eq!(library.waits(), [WaitReason::Repeat]);
    // They were two payments of the same second, and a person says so.
    let paid = library.accept(&[WaitReason::Repeat]);
    assert_eq!(paid.state, Some(LineState::Applied));
    assert_eq!(library.owed(), 400);
}

/// Item 21, a and b: a person gives what the file has wrong.
#[test]
fn an_unknown_card_or_barcode_waits_for_the_right_one() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.send(vec![lends("2026-12-10 10:30:00", "X9", "0009")]);
    assert_eq!(
        library.waits(),
        [WaitReason::UnknownCard, WaitReason::UnknownBarcode]
    );
    // Neither can be accepted as it is.
    let still = library.accept(&[WaitReason::UnknownCard, WaitReason::UnknownBarcode]);
    assert_eq!(still.state, Some(LineState::Waiting));
    let half = library.decide(LineDecision::Apply {
        card: Some(ANA.to_owned()),
        barcode: None,
        accepted: Vec::new(),
    });
    assert_eq!(half.unwrap().waits, [WaitReason::UnknownBarcode]);
    // The card given before is remembered.
    let done = library.decide(LineDecision::Apply {
        card: None,
        barcode: Some("0001".to_owned()),
        accepted: Vec::new(),
    });
    assert_eq!(done.unwrap().state, Some(LineState::Applied));
    assert_eq!(library.loan().0, library.ana);
    // Settled, it keeps no card, and nobody decides it again.
    assert_eq!(library.only().card, "");
    assert_eq!(
        library.decide(LineDecision::Discard {
            reason: "tarde".to_owned()
        }),
        Err(OfflineRefusal::Settled.into())
    );
    // The file as it was still finds its line.
    let again = library.receive(vec![lends("2026-12-10 10:30:00", "X9", "0009")]);
    assert_eq!((again.new, again.known), (0, 1));
}

/// Items 21 and 23: what the library saw after the line's moment is not undone by it.
#[test]
fn what_happened_since_makes_the_line_wait() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.lend(library.bia, "0001", "2026-12-15 10:00:00");
    library.give_back("0001", "2026-12-18 10:00:00");
    library.send(vec![lends("2026-12-10 10:30:00", ANA, "0001")]);
    assert_eq!(library.waits(), [WaitReason::SeenSince]);
    assert_eq!(library.count("loans"), 0);
    let done = library.accept(&[WaitReason::SeenSince]);
    assert_eq!(done.state, Some(LineState::Applied));
    assert_eq!(library.loan().0, library.ana);
}

/// Item 21c for a return: whoever has the Item now took it after the line's moment.
#[test]
fn an_old_return_does_not_end_a_newer_loan() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.lend(library.bia, "0001", "2026-12-15 10:00:00");
    library.send(vec![returns("2026-12-10 10:30:00", "0001")]);
    assert_eq!(library.waits(), [WaitReason::LentSince]);
    assert_eq!(library.count("loans"), 1);
    assert_eq!(
        library.accept(&[WaitReason::LentSince]).state,
        Some(LineState::Waiting)
    );
}

/// Item 23: Koha renews; here the line waits, unless it is the same act.
#[test]
fn a_loan_the_patron_already_has_waits_unless_it_is_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001", "0002"]);
    library.lend(library.ana, "0001", "2026-12-01 10:00:00");
    library.lend(library.ana, "0002", "2026-12-10 10:30:00");
    library.send(vec![
        lends("2026-12-10 10:30:00", ANA, "0001"),
        lends("2026-12-10 10:30:00", ANA, "0002"),
    ]);
    assert_eq!(library.waits(), [WaitReason::SamePatron]);
    assert_eq!(library.lines(&[LineState::Known]).len(), 1);
    assert_eq!(library.count("loans WHERE renewals > 0"), 0);
    assert_eq!(library.owed(), 0);
}

/// Item 21, g and h.
#[test]
fn a_moment_to_come_or_too_old_waits() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001", "0002", "0003"]);
    library.send(vec![
        lends("2026-11-21 10:00:00", ANA, "0001"),
        lends("2026-11-22 10:00:00", ANA, "0002"),
        lends("2026-12-22 09:00:01", ANA, "0003"),
    ]);
    let waiting: Vec<_> = library
        .lines(&[LineState::Waiting])
        .into_iter()
        .map(|line| (line.barcode, line.waits))
        .collect();
    assert_eq!(
        waiting,
        [
            ("0001".to_owned(), vec![WaitReason::TooOld]),
            ("0003".to_owned(), vec![WaitReason::Future]),
        ]
    );
}

/// Item 20: the patron already left with the book, so no rule refuses it, and each one that
/// it went past is written down.
#[test]
fn a_fact_goes_past_the_rules_and_says_which() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.patron("C3", ReadingHistory::NotKept, Some(date(2026, 6, 30)));
    library.rules(&[("maxissueqty", "0")]);
    library.item(
        "0001",
        ItemStatus {
            not_for_loan: 1,
            ..ItemStatus::default()
        },
    );
    library.send(vec![lends("2026-12-10 10:30:00", "C3", "0001")]);
    let line = library.only();
    assert_eq!(line.state, LineState::Applied, "{line:?}");
    for rule in [
        PassedRule::Expired,
        PassedRule::TooMany,
        PassedRule::NotForLoan,
    ] {
        assert!(line.passed.contains(&rule), "{rule:?} in {line:?}");
    }
    assert_eq!(library.count("loans"), 1);
}

/// Item 21e.
#[test]
fn a_payment_of_more_than_is_owed_waits_and_then_pays_what_is() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.charge(library.ana, 500);
    library.send(vec![pays("2026-12-10 10:30:00", ANA, 800)]);
    assert_eq!(library.waits(), [WaitReason::OverDebt]);
    assert_eq!(library.owed(), 500);
    let paid = library.accept(&[WaitReason::OverDebt]);
    assert_eq!(paid.state, Some(LineState::Applied));
    assert_eq!(library.owed(), 0);
    // Nothing is owed now, and accepting it pays nothing.
    library.send(vec![pays("2026-12-10 10:31:00", ANA, 100)]);
    assert_eq!(library.waits(), [WaitReason::OverDebt]);
    let still = library.accept(&[WaitReason::OverDebt]);
    assert_eq!(still.state, Some(LineState::Waiting));
}

/// Items 19 and 24: the loan ends at the line's moment, with the fine of that day.
#[test]
fn a_return_counts_from_its_own_moment() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.lend(library.ana, "0001", "2026-12-01 10:00:00");
    library.send(vec![returns("2026-12-18 12:00:00", "0001")]);
    assert_eq!(library.count("loans"), 0);
    assert_eq!(library.returned_at(), "2026-12-18 12:00");
    // Due on the 15th: 3 days, not the 7 until the file was sent.
    assert_eq!(library.owed(), 300);
}

/// Item 24: the Item nobody had is seen, and the one somebody waits for is set aside now when
/// the library fills holds at the check-in; else it stays among those to pull.
#[test]
fn a_return_without_a_loan_goes_on_to_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::FillHoldsAtCheckin),
            value: ChoiceValue::Boolean(true),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: None,
        }),
    )
    .unwrap();
    library.items(&["0001"]);
    let hold = library.hold(library.bia, "0001");
    library.receive(vec![returns("2026-12-18 12:00:00", "0001")]);
    library
        .store
        .apply_received(STAFF, &zoned(NOW), 10)
        .unwrap();
    assert_eq!(library.only().state, LineState::Applied);
    let waiting: i64 = library.read("SELECT id FROM holds WHERE found = 'W'");
    assert_eq!(waiting, hold.0);

    let dir = tempfile::tempdir().unwrap();
    let library = self::library(&dir);
    library.items(&["0001"]);
    library.hold(library.bia, "0001");
    library.send(vec![returns("2026-12-18 12:00:00", "0001")]);
    assert_eq!(library.only().state, LineState::Applied);
    assert_eq!(library.count("holds WHERE found IS NULL"), 1);
}

/// Item 25: a discarded line says why, and the reason is required.
#[test]
fn discarding_needs_a_reason_and_changes_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.send(vec![lends("2026-12-10 10:30:00", "X9", "0009")]);
    let discard = |reason: &str| {
        library.decide(LineDecision::Discard {
            reason: reason.to_owned(),
        })
    };
    assert_eq!(discard("  "), Err(OfflineRefusal::Reason.into()));
    assert_eq!(
        discard(&"x".repeat(501)),
        Err(OfflineRefusal::Reason.into())
    );
    assert!(discard(" Ficha de teste ").is_ok());
    let line = library.only();
    assert_eq!(
        (line.state, line.reason.as_str()),
        (LineState::Discarded, "Ficha de teste")
    );
    assert_eq!(library.count("loans"), 0);
}

/// Item 26: erasing a patron leaves no card of theirs on a line that nobody applied, and the
/// lines they had no longer say whose they were.
#[test]
fn erasing_a_patron_empties_their_lines() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.send(vec![
        lends("2026-12-10 10:00:00", ANA, "0001"),
        returns("2026-12-11 10:00:00", "0001"),
        lends("2026-12-12 10:00:00", ANA, "0009"),
    ]);
    let export = library.store.export(library.ana).unwrap().unwrap();
    assert_eq!(export["offline_lines"].as_array().unwrap().len(), 2);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    )
    .unwrap();
    assert_eq!(library.count("offline_lines WHERE card IS NOT NULL"), 0);
    assert_eq!(
        library.count("offline_lines WHERE patron_id IS NOT NULL"),
        0
    );
    // The one that waits still does, now without a card.
    assert_eq!(library.waits(), [WaitReason::UnknownBarcode]);
    let still = library.accept(&[]);
    assert_eq!(
        still.waits,
        [WaitReason::UnknownCard, WaitReason::UnknownBarcode]
    );
}

/// Items 22 and 29: the History says what was done and when, and whoever had the Item sees
/// only the return.
#[test]
fn the_history_tells_the_checkout_from_the_return_it_made() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.items(&["0001"]);
    library.lend(library.bia, "0001", "2026-12-01 10:00:00");
    library.send(vec![lends("2026-12-10 10:30:00", ANA, "0001")]);
    let last = |patron: PatronId| {
        let page = library.store.trail(AuditEntity::Patron, patron.0, 0, 1);
        let entry = page.unwrap().entries.remove(0);
        assert_eq!(entry.desk(), Some(library.branch));
        describe(&entry, None)
    };
    assert_eq!(
        last(library.ana),
        What::Offline {
            act: ActKind::Checkout,
            barcode: "0001".to_owned(),
            amount: None,
            moment: zoned("2026-12-10 10:30:00"),
        }
    );
    let What::Done { kind, patron, .. } = last(library.bia) else {
        panic!("not a return");
    };
    assert_eq!(
        (kind.as_str(), patron),
        ("offline.returned_at_checkout", None)
    );
}

/// A file of a branch that does not exist keeps nothing.
#[test]
fn a_file_of_an_unknown_branch_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let refused = library.store.receive(
        STAFF,
        SentFile {
            branch: BranchId(99),
            digest: String::new(),
            lines: identified(BranchId(99), vec![returns("2026-12-18 12:00:00", "0001")]),
            read: 1,
            unread: 0,
            at: zoned(NOW),
        },
    );
    assert_eq!(refused, Err(OfflineRefusal::UnknownBranch.into()));
    assert_eq!(library.count("offline_files"), 0);
}

/// Item 26: the log never has a card, and the daily run takes the patron off the line and the
/// log once the loan ends, except of who keeps a reading history.
#[test]
fn the_patron_goes_once_the_loan_ends() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.patron("K7", ReadingHistory::Kept, None);
    library.items(&["0001", "0002", "0003"]);
    library.send(vec![
        lends("2026-12-10 10:00:00", ANA, "0001"),
        lends("2026-12-10 10:01:00", "K7", "0002"),
        lends("2026-12-10 10:02:00", ANA, "0003"),
        returns("2026-12-11 10:00:00", "0001"),
        returns("2026-12-11 10:01:00", "0002"),
    ]);
    assert_eq!(
        library.count("audit_log WHERE kind LIKE 'offline.%' AND command LIKE '%K7%'"),
        0
    );
    assert_eq!(library.count("offline_lines WHERE card IS NOT NULL"), 0);
    let named = "offline_lines WHERE patron_id IS NOT NULL";
    let logged = &format!(
        "audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
         WHERE a.kind = 'offline.apply' AND e.entity_kind = {}",
        AuditEntity::Patron.number()
    );
    assert_eq!(library.count(named), 5);
    assert_eq!(library.count(logged), 5);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ApplyRetention {
            today: date(2026, 12, 23),
            retention: Retention::default(),
        }),
    )
    .unwrap();
    // The two of who keeps the history, and the loan still open.
    assert_eq!(library.count(named), 3);
    assert_eq!(library.count(logged), 3);
}
