// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole serials switch proved on Koha's own rows (koha-verification.md, item 28):
//! `switch-from-koha` on the fictional serials recorded on the oracle, `verify-koha`
//! with no difference left without a cause, and then each open subscription's expected
//! issue received, which must make the issue Koha made next.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::serial_issues::{Issue, IssueAction, IssueChange, IssueCommand, SerialIssues};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::SerialSettings;
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{SubscriptionId, Subscriptions};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;

const RECORDING: &str = include_str!("data/koha-serials-whole-oracle.sql");

/// The one preference the switch needs and the recording, made of serials tables only,
/// does not carry: Koha's `PreserveSerialNotes` as the oracle has it. The rows of the
/// copy's own preferences stay out of the repository.
const PREFERENCES: &str = "CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, \
                           `value` mediumtext);\n\
                           INSERT INTO `systempreferences` VALUES ('PreserveSerialNotes','1');\n";

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_owned()
}

/// Every line of `wanted` is a line of `report`.
fn has_lines(report: &str, wanted: &[&str]) {
    for line in wanted {
        assert!(
            report.lines().any(|found| found == *line),
            "{line} not in\n{report}"
        );
    }
}

/// The issue Koha made after receiving a subscription's expected issue, from a
/// `-- next` line: subscription, expected number, next number, planned and published.
struct Next {
    subscription: String,
    expected: String,
    number: String,
    planned: Date,
    published: Date,
}

fn nexts() -> Vec<Next> {
    RECORDING
        .lines()
        .filter_map(|line| line.strip_prefix("-- next "))
        .map(|line| {
            let [subscription, expected, number, planned, published] =
                <[&str; 5]>::try_from(line.split('\t').collect::<Vec<_>>()).unwrap();
            Next {
                subscription: subscription.to_owned(),
                expected: expected.to_owned(),
                number: number.to_owned(),
                planned: planned.parse().unwrap(),
                published: published.parse().unwrap(),
            }
        })
        .collect()
}

/// The day the oracle recorded: Koha's `GetNextExpected` shows an issue without a date
/// as dated that day, and the receiving page sends what it shows.
fn recorded_on() -> Date {
    RECORDING
        .lines()
        .find_map(|line| line.strip_prefix("-- recorded "))
        .unwrap()
        .parse()
        .unwrap()
}

/// Names for patterns that print none: every pattern of the recording prints numbers.
struct NoNames;

impl CalendarNames for NoNames {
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

/// The switched library, opened as the server opens it.
struct Library {
    store: ElzevirStore,
    db: rusqlite::Connection,
}

impl Library {
    fn open(data: &str) -> Self {
        let file = Path::new(data).join("elzevir.db");
        Self {
            store: ElzevirStore::open(&file, &StoreConfig::default(), ElzevirHandler).unwrap(),
            db: rusqlite::Connection::open(&file).unwrap(),
        }
    }

    /// The subscription Koha numbered `koha`.
    fn subscription(&self, koha: &str) -> SubscriptionId {
        SubscriptionId(
            self.db
                .query_row(
                    "SELECT local_id FROM koha_keys WHERE kind = 12 AND koha_key = ?1",
                    [koha],
                    |row| row.get(0),
                )
                .unwrap(),
        )
    }

    /// A staff account the switch brought, to receive with.
    fn staff(&self) -> StaffId {
        StaffId(
            self.db
                .query_row("SELECT min(id) FROM staff_accounts", [], |row| row.get(0))
                .unwrap(),
        )
    }

    /// The expected issue of `id`.
    fn expected(&self, id: SubscriptionId) -> Issue {
        self.store
            .issues(id)
            .unwrap()
            .into_iter()
            .find(|issue| issue.state == IssueState::Expected)
            .unwrap()
    }

    /// `issue`'s number as the list of issues shows it: as typed, or the subscription's
    /// pattern for its values on its date.
    fn number(&self, id: SubscriptionId, issue: &Issue) -> String {
        if let Some(number) = &issue.number {
            return number.clone();
        }
        let subscription = self.store.subscription(id).unwrap().unwrap();
        let pattern = self
            .store
            .patterns()
            .unwrap()
            .into_iter()
            .find(|pattern| pattern.id == subscription.draft.pattern)
            .unwrap();
        let on = issue
            .published
            .or(issue.planned)
            .unwrap_or(subscription.draft.terms.first_issue);
        pattern.pattern.render(issue.values, on, &NoNames)
    }

    /// Receives the expected issue of `id` as Koha's receiving page sends it: its number
    /// and dates as shown, arrived.
    fn receive(&self, id: SubscriptionId, issue: &Issue, number: String) {
        let shown = recorded_on();
        let edit = IssueEdit {
            number,
            planned: Some(issue.planned.unwrap_or(shown)),
            published: Some(issue.published.unwrap_or(shown)),
            published_on: issue.published_on.clone(),
            note: issue.note.clone(),
            state: IssueState::Arrived,
        };
        let command = IssueCommand::Change {
            at: None,
            subscription: id,
            changes: vec![IssueChange {
                issue: issue.id,
                row_version: issue.row_version,
                action: IssueAction::Edit(edit),
            }],
            skipped: 0,
            carry_notes: true,
            added: None,
            items: ReceivedItems {
                blocks: Vec::new(),
                auto_barcode: AutoBarcode::Off,
                previous_loanable: false,
            },
        };
        SerialIssues::change(&self.store, self.staff(), command).unwrap();
    }
}

#[test]
fn koha_s_serials_switch_whole_and_go_on_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let data = path(dir.path(), "data");
    let dump = path(dir.path(), "dump.sql");
    std::fs::write(&dump, format!("{RECORDING}{PREFERENCES}")).unwrap();

    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        &data,
        &dump,
    ]);
    let report = text(&switch.stdout);
    assert!(switch.status.success(), "{report}{}", text(&switch.stderr));
    has_lines(
        &report,
        &[
            "serial frequencies: 13 as factory rows, 1 of the library; numbering patterns: 1 \
             as factory rows, 4 of the library; 0 found again from an earlier switch",
            "serial subscriptions: 5 written, 0 found again from an earlier switch, 0 left out",
            "serial alert requests: 4 written, 1 left out",
            "serial issues: 17 written, 0 subscriptions found again from an earlier switch, 0 \
             left out; 3 Items linked",
        ],
    );

    let verify = elzevir(&["verify-koha", "--data-dir", &data, &dump]);
    let report = text(&verify.stdout);
    assert!(verify.status.success(), "{report}{}", text(&verify.stderr));
    has_lines(
        &report,
        &[
            "serial frequencies: 14 in the dump, 14 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "numbering patterns: 5 in the dump, 5 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "serial subscriptions: 5 in the dump, 5 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "serial issues: 17 in the dump, 17 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "Items of serial issues: 3 in the dump, 3 in the Elzevir, 0 left out with a cause, \
             0 differences without a cause",
            "serial histories: 5 in the dump, 5 in the Elzevir, 0 left out with a cause, 0 \
             differences without a cause",
            "new-issue alerts: 6 in the dump, 4 in the Elzevir, 2 left out with a cause, 0 \
             differences without a cause",
            "  a request of another type: 1 (alertid 6)",
            "  an earlier request of the patron for the same subscription: 1 (alertid 3)",
            "serials permissions of staff: 3 in the dump, 3 in the Elzevir, 0 left out with a \
             cause, 0 differences without a cause",
            "vendors: 2 in the dump, 2 in the Elzevir, 0 left out with a cause, 0 differences \
             without a cause",
        ],
    );
    // Every other table of the dump, from branches to vendors, also matches.
    for line in report
        .lines()
        .filter(|line| line.ends_with("without a cause"))
    {
        assert!(
            line.ends_with(", 0 differences without a cause"),
            "{report}"
        );
    }

    let library = Library::open(&data);
    let nexts = nexts();
    assert_eq!(nexts.len(), 4, "one line per open subscription");
    for next in &nexts {
        let id = library.subscription(&next.subscription);
        let expected = library.expected(id);
        let number = library.number(id, &expected);
        assert_eq!(number, next.expected, "subscription {}", next.subscription);
        library.receive(id, &expected, number);
        let made = library.expected(id);
        // An issue without a date reads, as in Koha's `GetNextExpected`, as dated the
        // day the oracle recorded.
        let shown = recorded_on();
        assert_eq!(
            (
                library.number(id, &made),
                made.planned.unwrap_or(shown),
                made.published.unwrap_or(shown),
            ),
            (next.number.clone(), next.planned, next.published),
            "subscription {}",
            next.subscription
        );
    }
}
