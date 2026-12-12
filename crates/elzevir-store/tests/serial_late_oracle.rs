// SPDX-License-Identifier: GPL-3.0-or-later
//! The late run against Koha's own job (docs/specs/serials/late-issues.md, item 9, test 6):
//! `tools/koha-parity/serials_late.pl` made fictional subscriptions on the oracle with
//! `NewSubscription`, ran `serialsUpdate.pl -c` and recorded every issue before and after
//! in `data/koha-late-issues-oracle.tsv`. Elzevir makes the same subscriptions, runs its
//! late run on the recorded day and must mark the same issues and make the same next
//! issues, apart from the note and "published on" text it keeps (item 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::serial_issues::{
    Issue, IssueCommand, IssueOutput, LanguageNumbering, LateNumbering, LateRun, SerialIssues,
};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::names::NameTable;
use elzevir_domain::serial::numbering::{CalendarNames, FactoryPattern};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;

const RECORDING: &str = include_str!("data/koha-late-issues-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const IRREGULAR: FrequencyId = FrequencyId(13);
const NUMBER: PatternId = PatternId(1);

/// One issue as Koha's `serial` row has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KohaIssue {
    number: i64,
    state: IssueState,
    planned: Option<Date>,
    published: Option<Date>,
    published_on: String,
    note: String,
}

/// One subscription of the recording.
#[derive(Debug, Default)]
struct Scenario {
    irregular: bool,
    first: Option<Date>,
    grace: u16,
    closed: bool,
    end: Option<Date>,
    before: Vec<KohaIssue>,
    before_missing: String,
    after: Vec<KohaIssue>,
    after_missing: String,
}

struct Recording {
    today: Date,
    carry_notes: bool,
    scenarios: BTreeMap<String, Scenario>,
}

fn date_of(text: &str) -> Option<Date> {
    (!text.is_empty()).then(|| text.parse().unwrap())
}

/// Koha's `serialseq` for the pattern "No. {X}".
fn number_of(serialseq: &str) -> i64 {
    serialseq.strip_prefix("No. ").unwrap().parse().unwrap()
}

fn issue_of(fields: &[&str]) -> KohaIssue {
    let [number, status, planned, published, published_on, note] = fields else {
        panic!("an issue has six fields: {fields:?}")
    };
    KohaIssue {
        number: number_of(number),
        state: match *status {
            "1" => IssueState::Expected,
            "3" => IssueState::Late,
            other => panic!("unexpected Koha status {other}"),
        },
        planned: date_of(planned),
        published: date_of(published),
        published_on: (*published_on).to_owned(),
        note: (*note).to_owned(),
    }
}

fn recording() -> Recording {
    let mut today = None;
    let mut carry_notes = None;
    let mut scenarios: BTreeMap<String, Scenario> = BTreeMap::new();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["today", day] => today = date_of(day),
            ["preserve-notes", value] => carry_notes = Some(*value == "1"),
            ["subscription", name, frequency, first, grace, closed, end] => {
                let scenario = scenarios.entry((*name).to_owned()).or_default();
                scenario.irregular = *frequency == "irregular";
                scenario.first = date_of(first);
                scenario.grace = grace.parse().unwrap();
                scenario.closed = *closed == "1";
                scenario.end = date_of(end);
            }
            ["before", name, issue @ ..] => scenarios
                .get_mut(*name)
                .unwrap()
                .before
                .push(issue_of(issue)),
            ["after", name, issue @ ..] => scenarios
                .get_mut(*name)
                .unwrap()
                .after
                .push(issue_of(issue)),
            ["before-missing", name, missing] => {
                (*missing).clone_into(&mut scenarios.get_mut(*name).unwrap().before_missing);
            }
            ["after-missing", name, missing] => {
                (*missing).clone_into(&mut scenarios.get_mut(*name).unwrap().after_missing);
            }
            other => panic!("unexpected line {other:?}"),
        }
    }
    Recording {
        today: today.unwrap(),
        carry_notes: carry_notes.unwrap(),
        scenarios,
    }
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Biblioteca Ficticia');
         INSERT INTO works (id, title) VALUES (1, 'Periodico ficticio');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Periodico ficticio');",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

/// The subscription Koha's `NewSubscription` made: from its first issue, 24 issues long
/// unless an end date was typed, numbered "No. {X}" from 1.
fn subscribe(library: &Library, scenario: &Scenario) -> SubscriptionId {
    let first = scenario.first.unwrap();
    let draft = SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: if scenario.irregular {
            IRREGULAR
        } else {
            MONTHLY
        },
        pattern: NUMBER,
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: scenario
                .end
                .is_none()
                .then(|| Length::Issues(NonZeroU16::new(24).unwrap())),
            typed_end: scenario.end.filter(|_| !scenario.irregular),
            grace_days: scenario.grace,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(&library.store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

/// Puts on the expected issue and the subscription what the script changed after
/// `NewSubscription`: closed, no published date, a note and text, a missing list.
fn prepare(library: &Library, id: SubscriptionId, scenario: &Scenario) {
    let [first] = scenario.before.as_slice() else {
        panic!("a new subscription has one issue")
    };
    let db = &library.db;
    if scenario.closed {
        db.execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id.0])
            .unwrap();
    }
    db.execute(
        "UPDATE serial_issues SET published = ?1, published_on = NULLIF(?2, ''),
             note = NULLIF(?3, '')
         WHERE subscription_id = ?4",
        rusqlite::params![
            first.published.map(|day| day.to_string()),
            first.published_on,
            first.note,
            id.0
        ],
    )
    .unwrap();
    if !scenario.before_missing.is_empty() {
        db.execute(
            "INSERT INTO subscription_history (subscription_id, received, missing)
             VALUES (?1, '', ?2)",
            rusqlite::params![id.0, scenario.before_missing],
        )
        .unwrap();
    }
}

struct Plain;

impl CalendarNames for Plain {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("d{index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("m{index}")
    }

    fn season(&self, index: u8, _short: bool) -> String {
        format!("s{index}")
    }
}

fn run(library: &Library, today: Date, carry_notes: bool) -> LateRun {
    let command = WriteCommand::Issues(IssueCommand::MarkLate {
        today,
        carry_notes,
        numbering: Box::new(LateNumbering {
            library: LanguageNumbering {
                names: NameTable::from_names(&Plain),
                // Koha's English factory formula of the pattern "Number".
                formulas: vec![(FactoryPattern::Number, "No. {X}".to_owned())],
            },
            languages: Vec::new(),
        }),
    });
    match library.store.submit(command).unwrap().wait().unwrap() {
        WriteOutput::Issues(IssueOutput::MarkedLate(run)) => run,
        other => panic!("expected a late run, got {other:?}"),
    }
}

/// The issues of `id` in the order they were made, as Koha's `serialid` orders them.
fn issues(library: &Library, id: SubscriptionId) -> Vec<Issue> {
    let mut issues = library.store.issues(id).unwrap();
    issues.sort_by_key(|issue| issue.id.0);
    issues
}

#[test]
fn the_late_run_marks_what_koha_marks() {
    let recording = recording();
    assert_eq!(recording.scenarios.len(), 8);
    let library = library();
    let ids: BTreeMap<&str, SubscriptionId> = recording
        .scenarios
        .iter()
        .map(|(name, scenario)| {
            let id = subscribe(&library, scenario);
            prepare(&library, id, scenario);
            (name.as_str(), id)
        })
        .collect();

    // Before: the subscriptions start as Koha's did.
    for (name, scenario) in &recording.scenarios {
        let made = issues(&library, ids[name.as_str()]);
        let [issue] = made.as_slice() else {
            panic!("{name}: one issue, got {made:?}")
        };
        let koha = &scenario.before[0];
        assert_eq!(
            (issue.state, issue.planned, issue.published, issue.values[0]),
            (koha.state, koha.planned, koha.published, koha.number),
            "{name} before"
        );
    }

    let day = run(&library, recording.today, recording.carry_notes);
    assert!(day.ran);
    assert!(day.failed.is_empty());

    for (name, scenario) in &recording.scenarios {
        let id = ids[name.as_str()];
        let made = issues(&library, id);
        let shown: Vec<_> = made
            .iter()
            .map(|issue| (issue.values[0], issue.state, issue.planned, issue.published))
            .collect();
        let koha: Vec<_> = scenario
            .after
            .iter()
            .map(|issue| (issue.number, issue.state, issue.planned, issue.published))
            .collect();
        assert_eq!(shown, koha, "{name} after");
        assert_eq!(
            library.store.history(id).unwrap().missing,
            scenario.after_missing,
            "{name} missing list"
        );
        assert_eq!(
            day.marked.iter().any(|(marked, _)| *marked == id),
            scenario.after.len() > scenario.before.len(),
            "{name} counted as marked"
        );
    }

    // Item 6: Koha writes its fixed note over the issue's and carries that, and drops
    // the "published on" text; Elzevir keeps what staff wrote and carries their note.
    let graced = &recording.scenarios["last-day-of-grace"];
    assert_eq!(graced.after[0].note, "Automatically set to late");
    assert_eq!(graced.after[1].note, "Automatically set to late");
    assert_eq!(graced.after[0].published_on, "");
    let made = issues(&library, ids["last-day-of-grace"]);
    assert_eq!(made[0].note.as_deref(), Some("Nota ficticia"));
    assert_eq!(made[0].published_on.as_deref(), Some("Primavera ficticia"));
    assert!(recording.carry_notes, "PreserveSerialNotes was on");
    assert_eq!(made[1].note.as_deref(), Some("Nota ficticia"));

    // As Koha's job, the next run that day leaves the new late issue for tomorrow.
    assert_eq!(
        run(&library, recording.today, recording.carry_notes),
        LateRun::default()
    );
}
