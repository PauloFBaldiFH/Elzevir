// SPDX-License-Identifier: GPL-3.0-or-later
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::time::Duration;

use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::{Checked, open};
use elzevir_app::reports::model::{BRANCHES, EntityId, Kind, Pick};
use elzevir_app::reports::run::{
    Asked, DEADLINE, Keys, MAX_PAGE, Narrow, Piece, ReportPage, RunError,
};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::StaffId;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::run::{choices, listed, page, page_with, visit};

const AUTHOR: StaffId = StaffId(7);

struct Library {
    _dir: tempfile::TempDir,
    path: PathBuf,
    writer: Connection,
}

/// A library with this many Hubs and one account that may open the Studio.
fn library(hubs: u32) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run.db");
    let writer = crate::schema::open_writer(&path).unwrap();
    writer
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                (7, 'author', 'x'), (8, 'desk', 'x'), (9, 'reader', 'x');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                (7, 'staff_interface'), (7, 'report_studio'), (7, 'report_export'),
                (8, 'staff_interface'), (9, 'staff_interface'), (9, 'report_studio');",
        )
        .unwrap();
    writer
        .execute(
            "WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id+1 FROM n WHERE id<?1)
             INSERT INTO hubs (id, title) SELECT id, 'Hub ' || id FROM n",
            [hubs],
        )
        .unwrap();
    Library {
        _dir: dir,
        path,
        writer,
    }
}

impl Library {
    fn reader(&self) -> Connection {
        crate::schema::open_reader(&self.path).unwrap()
    }
}

fn hubs() -> Checked {
    let body = json!({
        "version": 2, "entity": "hub",
        "show": {"rows": {"columns": [{"field": "id"}, {"field": "title"}]}}
    });
    open(&body.to_string()).unwrap()
}

fn filled(report: &Checked) -> Filled<'_> {
    Filled {
        report,
        answers: &[],
        today: jiff::civil::date(2026, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    }
}

fn asked(report: &Checked, skip: u64, most: u64) -> Asked<'_> {
    Asked {
        filled: filled(report),
        skip,
        most,
    }
}

#[test]
fn a_page_comes_with_the_total_of_the_whole() {
    let library = library(450);
    let report = hubs();
    let run = |skip, most| {
        page(
            &mut library.reader(),
            AUTHOR,
            asked(&report, skip, most),
            DEADLINE,
        )
        .unwrap()
    };
    assert_eq!(
        run(448, 20),
        ReportPage {
            lines: [449, 450]
                .map(|id| vec![
                    Some(Cell::Integer(id)),
                    Some(Cell::Text(format!("Hub {id}")))
                ])
                .to_vec(),
            heads: Vec::new(),
            total: 450,
            totals: None,
            drawn: Vec::new(),
            keys: Keys::default(),
            branches: None,
            personal: Vec::new(),
        }
    );
    let ceiling = usize::try_from(MAX_PAGE).unwrap();
    assert_eq!(run(0, u64::MAX).lines.len(), ceiling);
    let beyond = run(900, 20);
    assert_eq!((beyond.lines.len(), beyond.total), (0, 450));
}

#[test]
fn a_write_between_the_page_and_its_total_does_not_make_them_disagree() {
    let library = library(3);
    let report = hubs();
    let write = || {
        library
            .writer
            .execute("INSERT INTO hubs (title) VALUES ('Written meanwhile')", [])
            .unwrap();
    };
    let before = page_with(
        &mut library.reader(),
        AUTHOR,
        asked(&report, 0, 20),
        DEADLINE,
        write,
    )
    .unwrap();
    assert_eq!((before.lines.len(), before.total), (3, 3));
    let after = page(
        &mut library.reader(),
        AUTHOR,
        asked(&report, 0, 20),
        DEADLINE,
    )
    .unwrap();
    assert_eq!((after.lines.len(), after.total), (4, 4));
}

#[test]
fn a_run_over_the_deadline_stops_and_says_what_to_narrow() {
    let library = library(20_000);
    let mut body = json!({
        "version": 2, "entity": "hub",
        "show": {"rows": {"columns": [{"field": "title"}],
                          "order": [{"by": "title", "descending": true}]}}
    });
    let mut slow = |filter: Option<Value>| {
        if let Some(filter) = filter {
            body["filter"] = filter;
        }
        let report = open(&body.to_string()).unwrap();
        page(
            &mut library.reader(),
            AUTHOR,
            asked(&report, 0, 20),
            Duration::ZERO,
        )
        .unwrap_err()
    };
    let refused = |advice| RunError::TooSlow {
        limit: Duration::ZERO,
        advice,
    };
    assert_eq!(slow(None), refused(Narrow::AddFilter));
    let title = json!({"where": {"field": "title", "is": {"not_equal": {"text": "x"}}}});
    assert_eq!(slow(Some(title)), refused(Narrow::TightenFilter));
}

#[test]
fn an_account_is_checked_each_time_it_runs_a_report() {
    let library = library(1);
    let report = hubs();
    let run = |operator| {
        page(
            &mut library.reader(),
            StaffId(operator),
            asked(&report, 0, 20),
            DEADLINE,
        )
    };
    assert!(run(7).is_ok());
    // Without the Studio, and without an account.
    assert_eq!(run(8), Err(RunError::NotAllowed));
    assert_eq!(run(99), Err(RunError::NotAllowed));
    library
        .writer
        .execute("INSERT INTO disabled_staff (staff_id) VALUES (7)", [])
        .unwrap();
    assert_eq!(run(7), Err(RunError::NotAllowed));
}

#[test]
fn an_answer_that_does_not_fit_is_refused_before_anything_is_read() {
    let library = library(1);
    let report = open(
        &json!({
            "version": 2, "entity": "hub", "questions": [{"name": "hub"}],
            "show": {"rows": {"columns": [{"field": "id"}]}},
            "filter": {"where": {"field": "id", "is": {"equal": {"question": "hub"}}}}
        })
        .to_string(),
    )
    .unwrap();
    let run = |answer| {
        let answers = [vec![answer]];
        let asked = Asked {
            filled: Filled {
                answers: &answers,
                ..filled(&report)
            },
            ..asked(&report, 0, 20)
        };
        page(&mut library.reader(), AUTHOR, asked, DEADLINE)
    };
    assert_eq!(run(Given::Number(1)).unwrap().total, 1);
    assert_eq!(
        run(Given::Text("1".into())),
        Err(RunError::Refused(CompileError::WrongAnswer("hub".into())))
    );
}

#[test]
fn every_list_of_the_model_offers_its_names_in_order() {
    let library = library(0);
    library
        .writer
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES
                (901, 'Zona Sul'), (902, 'Água Branca'), (903, 'bairro');
             INSERT INTO item_status_names (kind, number, label) VALUES
                ('lost', 71, 'Long overdue'), ('damaged', 71, 'Torn');
             INSERT INTO terms (id, vocabulary, code, label) VALUES
                (9001, 1, 'zxx', 'Aaa'), (9002, 1, 'not a code', 'Aab'), (9003, 2, 'zzz', 'Aac');",
        )
        .unwrap();
    let reader = library.reader();
    let ids = |list| -> Vec<i64> {
        let offered = choices(&reader, list).unwrap();
        offered.into_iter().map(|(id, _)| id).collect()
    };
    let of = |ids: Vec<i64>, some: &[i64]| -> Vec<i64> {
        ids.into_iter().filter(|id| some.contains(id)).collect()
    };
    // Accents and capitals do not count: Água Branca, bairro, Zona Sul.
    assert_eq!(of(ids(BRANCHES), &[901, 902, 903]), [902, 903, 901]);

    let mut seen = 0;
    for field in EntityId::ALL.iter().flat_map(|id| id.entity().fields) {
        let Kind::Coded(list) = field.kind else {
            continue;
        };
        seen += 1;
        let offered = ids(list);
        match list.only {
            Some((_, Pick::Text("lost"))) => assert_eq!(offered, [71]),
            Some((_, Pick::Number(1))) if list.like.is_some() => {
                assert_eq!(of(offered, &[9001, 9002, 9003]), [9001]);
            }
            Some((_, Pick::Number(1))) => {
                assert_eq!(of(offered, &[9001, 9002, 9003]), [9001, 9002]);
            }
            _ => {}
        }
    }
    assert!(seen > 8, "{seen} lists");
}

#[test]
fn every_line_is_visited_in_order_until_the_visitor_breaks() {
    let library = library(450);
    let report = hubs();
    let run = |stop: usize| {
        let mut seen = Vec::new();
        let mut push = |piece| {
            let line = match piece {
                Piece::Heads(heads) => {
                    assert!(seen.is_empty() && heads.is_empty());
                    return ControlFlow::Continue(());
                }
                Piece::Line(line) => line,
            };
            seen.extend(line.into_iter().next().flatten());
            if seen.len() == stop {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let mut db = library.reader();
        visit(&mut db, AUTHOR, filled(&report), DEADLINE, &mut push).unwrap();
        let sorts_in: i64 = db
            .pragma_query_value(None, "temp_store", |row| row.get(0))
            .unwrap();
        assert_eq!(sorts_in, 1, "a sort of many lines goes to a file");
        seen
    };
    assert_eq!(run(0), (1..=450).map(Cell::Integer).collect::<Vec<_>>());
    assert_eq!(run(3).len(), 3);

    let mut none = |_| panic!("a line was read");
    let mut db = library.reader();
    // This account opens reports and does not take them away.
    let reader = visit(&mut db, StaffId(9), filled(&report), DEADLINE, &mut none);
    assert_eq!(reader, Err(RunError::NotAllowed));
    // The time of the visitor counts, so a file that is slow to write ends as well.
    let mut slow = |_| {
        std::thread::sleep(Duration::from_millis(20));
        ControlFlow::Continue(())
    };
    let large = self::library(20_000);
    let mut large = large.reader();
    let slow = visit(
        &mut large,
        AUTHOR,
        filled(&report),
        Duration::from_millis(100),
        &mut slow,
    );
    assert!(matches!(slow, Err(RunError::TooSlow { .. })), "{slow:?}");
}

#[test]
fn a_report_gives_the_numbers_of_what_it_lists_in_its_own_order() {
    let library = library(5);
    library
        .writer
        .execute_batch(
            "INSERT INTO works (id, title, hub_id) VALUES
                (1, 'Zebra', 1), (2, 'Ant', 2), (3, 'Moth', 3);",
        )
        .unwrap();
    let numbers = |show: Value, limit: Option<u32>, most: u64| {
        let mut body = json!({"version": 2, "entity": "hub", "show": show});
        if let Some(limit) = limit {
            body["limit"] = limit.into();
        }
        let report = open(&body.to_string()).unwrap().numbered().unwrap();
        listed(
            &mut library.reader(),
            StaffId(9),
            filled(&report),
            most,
            DEADLINE,
        )
        .unwrap()
    };
    let titles = json!({"rows": {
        "columns": [{"field": "title"}], "order": [{"by": "title", "descending": true}]
    }});
    let all = numbers(titles.clone(), None, 10);
    assert_eq!((all.numbers, all.total), (vec![5, 4, 3, 2, 1], 5));
    let first = numbers(titles.clone(), Some(3), 10);
    assert_eq!((first.numbers, first.total), (vec![5, 4, 3], 3));
    let cut = numbers(titles, None, 2);
    assert_eq!((cut.numbers, cut.total), (vec![5, 4], 5));
    // Sorted by a column that reads a list, which the order names by its place.
    let of_works = json!({"rows": {
        "columns": [
            {"field": "title"},
            {"list": {"of": "works"}, "read": {"joined": "title"}}
        ],
        "order": [{"by": {"column": 2}, "descending": true}]
    }});
    let by_list = numbers(of_works, Some(3), 10);
    assert_eq!(by_list.numbers, [1, 3, 2]);
}
