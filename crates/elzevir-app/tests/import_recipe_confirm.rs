// SPDX-License-Identifier: GPL-3.0-or-later
//! Judging a confirmed row again when its turn comes (ADR 0048, item 7; spec
//! `import-recipe.md`, "Confirming everything at once").
#![expect(
    clippy::unwrap_used,
    reason = "a fixture that does not build fails the test"
)]
use std::collections::BTreeMap;

use elzevir_app::import::recipe::confirm::{ChangedRow, RowStop, Said, SaidRow, StoppedRow, judge};
use elzevir_app::import::recipe::item_write::{ItemOutcome, ItemRefusal};
use elzevir_app::import::recipe::project::{ProjectedItem, ProjectedRow, Projector};
use elzevir_app::import::recipe::write::{Outcome, Refusal};
use elzevir_app::import::recipe::{Engine, Recipe};
use elzevir_app::items::ItemFields;
use elzevir_domain::catalog::{BranchId, PolicyId};

/// The title of row 2, with its copies on rows 7 and 8 of another table.
fn title() -> ProjectedRow {
    let recipe: Recipe = serde_json::from_value(serde_json::json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": "a".repeat(64),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"},
                {"position": 2, "header": "titulo"}
            ],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "ignore"},
            {"position": 2, "target": "Work.title"}
        ]}
    }))
    .unwrap();
    let cells = ["1".to_owned(), "Iracema".to_owned()];
    let row = Projector::new(&recipe)
        .unwrap()
        .project(2, &cells)
        .unwrap()
        .unwrap();
    let copy = |row| ProjectedItem {
        row,
        external_id: format!(r#"[["tombo","{row}"]]"#),
        fields: BTreeMap::new(),
        lineage: None,
    };
    ProjectedRow {
        items: vec![copy(7), copy(8)],
        ..row
    }
}

fn outcomes() -> [(Said, Outcome); 4] {
    [
        (Said::New, Outcome::New),
        (Said::Imported, Outcome::Imported { instance: 1 }),
        (
            Said::Differs,
            Outcome::Differs {
                instance: 1,
                properties: vec!["Work.title".to_owned()],
                change: None,
            },
        ),
        (Said::Matched, Outcome::Matched { instance: 1 }),
    ]
}

fn stopped(why: RowStop) -> StoppedRow {
    StoppedRow {
        row: 2,
        item_row: None,
        why,
    }
}

#[test]
fn a_title_does_what_was_shown_or_less() {
    let mut row = title();
    row.items.clear();
    for (said, _) in outcomes() {
        let reviewed = [SaidRow {
            title: said,
            items: Vec::new(),
        }];
        let judged = |outcome| {
            judge(
                std::slice::from_ref(&row),
                &reviewed,
                &[outcome],
                &[Vec::new()],
            )
        };
        for (was, outcome) in outcomes() {
            let expected = if was == Said::New && said != Said::New {
                Err(stopped(RowStop::Deleted))
            } else if was == said {
                Ok(Vec::new())
            } else {
                Ok(vec![ChangedRow {
                    row: 2,
                    item_row: None,
                    said,
                    was,
                }])
            };
            assert_eq!(judged(outcome), expected, "{said:?} then {was:?}");
        }
        // One that repeats an earlier row of the source is matched too.
        assert!(judged(Outcome::Repeats { row: 1 }).is_ok());
        let refused = Outcome::Refused {
            reason: Refusal::Ambiguous,
            link: None,
        };
        assert_eq!(judged(refused), Err(stopped(RowStop::Refused)));
    }
}

#[test]
fn a_copy_is_judged_as_its_title_is() {
    let row = title();
    let reviewed = SaidRow {
        title: Said::Imported,
        items: vec![Said::New, Said::Imported],
    };
    let judged = |copies: [ItemOutcome; 2]| {
        judge(
            std::slice::from_ref(&row),
            std::slice::from_ref(&reviewed),
            &[Outcome::Imported { instance: 1 }],
            &[copies.into()],
        )
    };
    let new = || ItemOutcome::New {
        fields: Box::new(ItemFields {
            barcode: Some("1001".to_owned()),
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            call_number: None,
            location: None,
            collection: None,
            copy_number: None,
            price: None,
        }),
    };
    let imported = || ItemOutcome::Imported { item: 1 };
    assert_eq!(judged([new(), imported()]), Ok(Vec::new()));
    // Someone catalogued the first one meanwhile.
    assert_eq!(
        judged([ItemOutcome::Matched { item: 3 }, imported()]),
        Ok(vec![ChangedRow {
            row: 2,
            item_row: Some(7),
            said: Said::New,
            was: Said::Matched,
        }])
    );
    let at = |item, why| StoppedRow {
        row: 2,
        item_row: Some(item),
        why,
    };
    assert_eq!(judged([new(), new()]), Err(at(8, RowStop::Deleted)));
    assert_eq!(
        judged([ItemOutcome::Refused(ItemRefusal::BarcodeTaken), imported()]),
        Err(at(7, RowStop::Refused))
    );
}

#[test]
fn a_row_the_review_said_nothing_of_stops_the_import() {
    let row = title();
    let judged = judge(
        std::slice::from_ref(&row),
        &[],
        &[Outcome::New],
        &[Vec::new()],
    );
    assert_eq!(judged, Err(stopped(RowStop::Refused)));
}

#[test]
fn what_the_review_said_reads_back() {
    let copies = [
        ItemOutcome::Matched { item: 1 },
        ItemOutcome::Imported { item: 2 },
    ];
    let line = SaidRow::line(&Outcome::New, &copies);
    assert_eq!(line, "nmi\n");
    assert_eq!(
        SaidRow::read(line.trim_end()),
        Some(SaidRow {
            title: Said::New,
            items: vec![Said::Matched, Said::Imported],
        })
    );
    // A refused copy is never confirmed, and nothing reads it as another.
    let line = SaidRow::line(&Outcome::New, &[ItemOutcome::Refused(ItemRefusal::Title)]);
    assert_eq!(SaidRow::read(line.trim_end()), None);
    assert_eq!(SaidRow::read(""), None);
}
