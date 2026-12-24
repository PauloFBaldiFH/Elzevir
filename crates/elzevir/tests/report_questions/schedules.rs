// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports on a schedule, at their screens and on the real server
//! (docs/specs/operations/reports.md, "Reports on a schedule").

use std::time::{Duration, Instant};

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, start};
use super::institution::{Who, only_runs, refuses};
use super::kept::led_to;
use super::{STUDIO, keep, stacks};

const ANSWERS: &str = "q.codes=C0001%0AC0002%0AC0003&q.branch=71&q.since=today&q.price=1";
const WEEK: &str = "quando=semana&dia=1&dia=2&dia=3&dia=4&dia=5&dia=6&dia=7&mes=1&hora=00:00";

#[test]
fn a_schedule_is_made_changed_paused_and_deleted_on_its_page() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Shelf");
    let list = format!("{STUDIO}/1/agendas");
    let run = sender.get(&format!("{STUDIO}/1/rodar"));
    assert!(run.contains(&format!("<a href=\"{list}\">")), "{run}");

    let page = sender.get(&list);
    assert_status(&page, 200);
    for words in [
        "<option value=\"last_month_start\">First day of last month</option>",
        "name=\"d.since\"",
        "name=\"q.codes\"",
        "Monday</label>",
    ] {
        assert!(page.contains(words), "{words}: {page}");
    }

    // Each thing left out is told, and what was typed stays.
    let refused = |fields: &str, words: &str| {
        let page = sender.post(&list, fields);
        refuses(&page, words);
        assert!(page.contains("data-unsaved=\"true\""), "{page}");
        page
    };
    refused(&format!("nome=&{WEEK}&{ANSWERS}"), "Write a name");
    let no_day = format!("nome=Weekly&quando=semana&hora=06:30&{ANSWERS}");
    let page = refused(&no_day, "Pick at least one day");
    assert!(
        page.contains("value=\"Weekly\"") && page.contains("C0003"),
        "{page}"
    );
    let no_time = format!("nome=Weekly&quando=mes&mes=31&hora=&{ANSWERS}");
    refused(&no_time, "Write the time");
    let no_answer = format!("nome=Weekly&{WEEK}&q.codes=C0001&q.since=&d.since=&q.price=1");
    let page = refused(&no_answer, "aria-describedby=\"m-since\"");
    assert!(page.contains("id=\"m-branch\""), "{page}");
    assert_eq!(count(&db), 0);

    let monthly = format!("nome=The+month&quando=mes&mes=31&hora=06:30&{ANSWERS}");
    let made = sender.post(&list, &monthly);
    let page = sender.get(&led_to(&made, &list));
    for words in [
        "The schedule was created.",
        "Day 31 of the month, at 06:30",
        "It has not run yet",
    ] {
        assert!(page.contains(words), "{words}: {page}");
    }
    let one = format!("{list}/1");
    let form = sender.get(&one);
    for words in [
        "<option value=\"31\" selected>",
        "<option value=\"today\" selected>",
        "value=\"06:30\"",
        "value=\"The month\"",
        "C0002",
    ] {
        assert!(form.contains(words), "{words}: {form}");
    }
    let weekly = "nome=Two+days&quando=semana&dia=1&dia=5&hora=07:15&q.codes=C0001&q.branch=72\
                  &q.since=&d.since=2026-02-01&q.price=2";
    led_to(&sender.post(&one, weekly), &list);
    let page = sender.get(&list);
    assert!(page.contains("Monday, Friday, at 07:15"), "{page}");
    let form = sender.get(&one);
    assert!(
        form.contains("name=\"d.since\" value=\"2026-02-01\""),
        "{form}"
    );

    led_to(&sender.post(&format!("{one}/pausar"), ""), &list);
    let page = sender.get(&list);
    assert!(page.contains("<td>Paused</td>"), "{page}");
    // Paused already, in another window.
    let again = sender.post(&format!("{one}/pausar"), "");
    assert_status(&again, 409);
    assert!(again.contains("Nothing changed"), "{again}");
    led_to(&sender.post(&format!("{one}/pausar"), "retomar=sim"), &list);
    assert!(!sender.get(&list).contains("<td>Paused</td>"));

    let history = sender.get(&format!("{STUDIO}/1/alteracoes"));
    for words in ["Created the schedule", "The month", "Paused a schedule"] {
        assert!(history.contains(words), "{words}: {history}");
    }
    led_to(&sender.post(&format!("{one}/apagar"), ""), &list);
    assert_eq!(count(&db), 0);
    assert_status(&sender.get(&one), 404);
}

fn count(db: &rusqlite::Connection) -> i64 {
    db.query_row("SELECT count(*) FROM report_schedules", [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn each_one_has_its_own_schedules_of_a_report_of_the_institution() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    only_runs(&db, "recipient", &[]);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Shelf");
    let list = format!("{STUDIO}/1/agendas");
    let recipient = super::super::sign_in(addr, "recipient");
    let get = |path: &str| super::super::request(addr, "GET", path, &recipient, "");
    assert_status(&get(&list), 404);

    assert_status(&sender.give(1, "Shelf", "grupo=&subgrupo="), 303);
    led_to(
        &sender.post(&list, &format!("nome=Mine&{WEEK}&{ANSWERS}")),
        &list,
    );
    let page = get(&list);
    assert_status(&page, 200);
    assert!(!page.contains("Mine"), "{page}");
    assert_status(&get(&format!("{list}/1")), 404);
    let removal = sender.get("/equipe/relatorios/instituicao/1");
    assert!(removal.contains("A schedule goes with it."), "{removal}");
}

#[test]
fn a_report_that_asks_who_a_patron_is_takes_no_schedule() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'see_patrons' FROM staff_accounts WHERE login = 'sender';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let by_name = json!({
        "version": 2, "entity": "patron",
        "questions": [{"name": "who", "title": "Surname"}],
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"where": {"field": "surname", "is": {"equal": {"question": "who"}}}}
    });
    assert_status(&keep(addr, &sender.cookie, "By name", &by_name), 303);
    let list = format!("{STUDIO}/1/agendas");
    let page = sender.get(&list);
    assert!(
        page.contains("This report cannot have a schedule"),
        "{page}"
    );
    assert!(!page.contains("name=\"nome\""), "{page}");
    let sent = sender.post(&list, &format!("nome=Who&{WEEK}&q.who=Fictional"));
    assert_status(&sent, 422);
    assert_eq!(count(&db), 0);
}

#[test]
fn the_server_runs_what_was_missed_while_it_was_off() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Shelf");
    let list = format!("{STUDIO}/1/agendas");
    for name in ["Good", "Changed", "New"] {
        let made = sender.post(&list, &format!("nome={name}&{WEEK}&{ANSWERS}"));
        led_to(&made, &list);
    }
    drop(server);
    // Two were made long ago, and one of them answers what the report no longer asks.
    db.execute_batch(
        "UPDATE report_schedules SET since = '2020-01-01T00:00:00Z' WHERE name <> 'New';
         UPDATE report_schedules SET answers = '[[\"q.gone\",\"1\"]]' WHERE name = 'Changed';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let deadline = Instant::now() + Duration::from_mins(1);
    let page = loop {
        let page = sender.get(&list);
        if page.contains("asks something else") && page.contains("3 lines</a>") {
            break page;
        }
        assert!(Instant::now() < deadline, "{page}");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(page.contains("It has not run yet"), "{page}");
    let kept = page.split("/guardados/").nth(1).unwrap();
    let kept = kept.split('"').next().unwrap();
    let kept = sender.get(&format!("{STUDIO}/1/guardados/{kept}"));
    assert_status(&kept, 200);
    assert!(kept.contains("C0003"), "{kept}");
    let report = sender.get(&format!("{STUDIO}/1/rodar"));
    assert!(
        report.contains("sender, schedule &#34;Good&#34;"),
        "{report}"
    );
    let results: i64 = db
        .query_row("SELECT count(*) FROM report_results", [], |row| row.get(0))
        .unwrap();
    assert_eq!(results, 1);
    among_the_tasks(&db, &sender, &Who::new(addr, "recipient"));
}

/// The page of the tasks shows the round and the schedules, and a report only to who opens it
/// (docs/specs/operations/tasks.md, items 24 and 25).
fn among_the_tasks(db: &rusqlite::Connection, sender: &Who, recipient: &Who) {
    assert_status(&recipient.get("/equipe/admin/tarefas"), 403);
    db.execute_batch(
        "INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'tasks' FROM staff_accounts WHERE login IN ('sender', 'recipient');",
    )
    .unwrap();
    let schedules = |who: &Who| {
        let page = who.get("/equipe/admin/tarefas");
        assert_status(&page, 200);
        assert!(!page.contains("name=\"tarefa\" value=\"21\""), "{page}");
        page.split("id=\"reports\"").nth(1).unwrap().to_owned()
    };
    let mine = schedules(sender);
    assert!(
        mine.contains("/agendas/1\">Shelf</a>") && mine.contains("Good"),
        "{mine}"
    );
    assert!(mine.contains("3 lines"), "{mine}");
    let theirs = schedules(recipient);
    assert_eq!(
        theirs
            .matches("A report your account does not open")
            .count(),
        3
    );
    assert!(theirs.contains("sender"), "{theirs}");
    assert!(
        !theirs.contains("Shelf") && !theirs.contains("Good"),
        "{theirs}"
    );
    // One round ran one report and left another; the looks that found nothing are not there.
    let runs: Vec<(String, i64, i64)> = db
        .prepare(
            "SELECT outcome, handled, left_out FROM task_runs WHERE task = 'scheduled_reports'",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(runs, [("done".to_owned(), 1, 1)]);
    assert_status(&sender.get("/equipe/admin/tarefas/21"), 200);
}
