// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader's limits and the identical suggestion against Koha's OPAC form, recorded on
//! the oracle in `data/koha-suggestion-limits-oracle.tsv`
//! (docs/specs/acquisitions/suggestions.md, items 9 and 30): for the same limits, earlier
//! suggestions and form, the Elzevir accepts and refuses what Koha did.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::purchase_suggestions::{
    NewSuggestion, PurchaseSuggestions, SuggestionFields, SuggestionRefusal,
};
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::suggestion::{LimitRefusal, SuggestionLimits, SuggestionStatus};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-suggestion-limits-oracle.tsv");
const TODAY: Date = date(2026, 12, 7);

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with a branch and two readers: the one who suggests and another.
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    reader: PatronId,
    other: PatronId,
}

fn patron(
    store: &ElzevirStore,
    card: &str,
    branch: BranchId,
    category: PatronCategoryId,
) -> PatronId {
    let WriteOutput::Patrons(PatronOutput::Added(id)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: card.to_owned(),
            surname: "Fictícia".to_owned(),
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
            branch,
            category,
            enrolled: date(2026, 1, 10),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    id
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                code: "FIC".to_owned(),
                name: "Biblioteca Fictícia".to_owned(),
            }])),
        );
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Leitor fictício".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let reader = patron(&store, "FIC0001", branch, category);
        let other = patron(&store, "FIC0002", branch, category);
        Self {
            dir,
            store,
            reader,
            other,
        }
    }

    /// Replaces every suggestion with a scenario's earlier ones.
    fn seed(&self, earlier: &str) {
        let db = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        db.execute("DELETE FROM suggestions", []).unwrap();
        for made in earlier.split(';').filter(|made| !made.is_empty()) {
            let parts: Vec<&str> = made.split(',').collect();
            let field = |n: usize| parts.get(n).copied().filter(|text| !text.is_empty());
            let back: i64 = field(0).unwrap().parse().unwrap();
            let status = SuggestionStatus::from_koha(field(1).unwrap()).unwrap();
            let whose = if field(4) == Some("other") {
                self.other
            } else {
                self.reader
            };
            db.execute(
                "INSERT INTO suggestions (patron_id, title, author, status, suggested_on)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    whose.0,
                    field(2).unwrap(),
                    field(3),
                    status.as_str(),
                    (TODAY - back.days()).to_string()
                ],
            )
            .unwrap();
        }
    }
}

/// Koha's preference: empty is no limit.
fn limit(text: &str) -> Option<u32> {
    (!text.is_empty()).then(|| text.parse().unwrap())
}

/// The answer Koha's page gave, as the Elzevir names it.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Added,
    Period,
    Open,
    Identical,
}

fn koha(code: &str) -> Answer {
    match code {
        "success_on_inserted" => Answer::Added,
        "total_suggestions" => Answer::Period,
        "too_many" => Answer::Open,
        "already_exists" => Answer::Identical,
        other => panic!("unknown answer {other}"),
    }
}

fn elzevir<T>(answer: &Result<T, SuggestionRefusal>) -> Answer {
    match answer {
        Ok(_) => Answer::Added,
        Err(SuggestionRefusal::Limit(LimitRefusal::TooManyInPeriod { .. })) => Answer::Period,
        Err(SuggestionRefusal::Limit(LimitRefusal::TooManyOpen { .. })) => Answer::Open,
        Err(SuggestionRefusal::Identical(_)) => Answer::Identical,
        Err(other) => panic!("unexpected refusal {other:?}"),
    }
}

#[test]
fn the_form_accepts_and_refuses_what_koha_s_did() {
    let library = Library::open();
    let mut scenarios = 0;
    for line in RECORDING.lines().filter(|line| !line.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        let [name, total, days, open, earlier, form, answer] = columns[..] else {
            panic!("a line of seven columns: {line}");
        };
        library.seed(earlier);
        let mut form = form.split('|');
        let mut next = || {
            form.next()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let fields = SuggestionFields {
            title: next().unwrap(),
            author: next(),
            note: next(),
            ..SuggestionFields::default()
        };
        let limits = SuggestionLimits {
            max_open: limit(open),
            max_total: limit(total).map(|count| (count, limit(days).unwrap())),
        };
        let made = library.store.create(
            None,
            NewSuggestion {
                patron: Some(library.reader),
                fields,
                instance: None,
                today: TODAY,
                limits: Some(limits),
                cost: SuggestionCost::default(),
            },
        );
        let expected = if name == "same: accent left out" {
            // Koha's form misses this one, though the column's collation sets accents
            // aside; the Elzevir follows the collation (item 9, check 4).
            assert_eq!(koha(answer), Answer::Added, "{name}");
            Answer::Identical
        } else {
            koha(answer)
        };
        assert_eq!(elzevir(&made.unwrap()), expected, "{name}");
        scenarios += 1;
    }
    assert_eq!(scenarios, 18);
}
