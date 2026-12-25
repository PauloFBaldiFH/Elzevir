// SPDX-License-Identifier: GPL-3.0-or-later
//! Two reports run at once, and a third is refused with what to do
//! (docs/specs/operations/reports.md, "Report run").

use std::time::{Duration, Instant};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, sign_in, start};
use super::statements::{allow, send};
use super::{STUDIO, shelve};

const BUSY: &str = "Two reports are already running.";

#[test]
fn a_third_report_at_once_is_refused_and_runs_when_one_ends() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 2000);
    allow(&db, &["report_sql"], &["sender"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/sql");
    let quick = [("sql", "SELECT name FROM branch ORDER BY name")];
    assert_status(&send(addr, &sender, &blank, &quick), 200);

    // Eight billion rows to count: each runs until its deadline and keeps its place until then.
    let endless = [("sql", "SELECT count(*) FROM item a, item b, item c")];
    // The quick one below can be there first, and then the long one asks again.
    let long = || {
        loop {
            let answer = send(addr, &sender, &blank, &endless);
            if !answer.contains(BUSY) {
                break answer;
            }
        }
    };
    std::thread::scope(|scope| {
        let running = [(); 2].map(|()| scope.spawn(long));
        let began = Instant::now();
        let refused = loop {
            let answer = send(addr, &sender, &blank, &quick);
            if answer.contains(BUSY) {
                break answer;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "{answer}");
        };
        assert_status(&refused, 429);
        // What was written is still on the page.
        assert!(refused.contains("SELECT name FROM branch"), "{refused}");
        for one in running {
            assert_status(&one.join().unwrap(), 422);
        }
    });
    assert_status(&send(addr, &sender, &blank, &quick), 200);
}
