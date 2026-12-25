// SPDX-License-Identifier: GPL-3.0-or-later
//! Which searches of the OPAC count as not found, and that the server writes them when it
//! stops (docs/specs/opac/searches-without-result.md, items 1 to 3, 9 and 10).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::missed_searches::MissedSearches;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_search::TantivyIndex;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use tower::ServiceExt;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// The OPAC over the 200 records of the staff export, and its counts.
fn opac() -> (tempfile::TempDir, Router, Arc<MissedSearches>) {
    let (dir, store) = common::imported();
    let store = Arc::new(store);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&*store, &*store, &*index, &options).unwrap();
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index: index as _,
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: store as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    );
    let missed = state.missed_searches();
    (dir, router(state), missed)
}

/// Asks for `uri` as a browser does, or as the form of the results page does.
async fn ask(app: &Router, uri: &str, list_only: bool) {
    let mut request = Request::get(uri);
    if list_only {
        request = request.header("hx-request", "true");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
}

/// The terms counted since the last time, with their counts.
fn counted(missed: &MissedSearches) -> Vec<(String, u32)> {
    missed
        .take()
        .into_iter()
        .map(|count| (count.term, count.searches))
        .collect()
}

#[test]
fn only_words_that_found_nothing_count() {
    let (_dir, app, missed) = opac();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        for uri in [
            // It finds.
            "/search?q=anuario+estatistico",
            // Nothing was searched, or not by its words alone.
            "/search",
            "/search?q=",
            "/search?q=zzquimera&f=language:eng",
            "/search?q=zzquimera&page=2",
            "/search?q=zzquimera&q2=zzoutra&in2=title",
            // The live count of the panel is not a search.
            "/search/contagem?q=zzquimera",
            // What looks like a document, a phone or an address.
            "/search?q=111.444.777-35",
            "/search?q=maria+71+99999-1212",
            "/search?q=maria%40example.org",
        ] {
            ask(&app, uri, false).await;
            assert_eq!(counted(&missed), [], "{uri}");
        }
        ask(&app, "/search?q=ZZQuimera++fict%C3%ADcia.", false).await;
        // The form of the results page asks only for the list, and is a search too.
        ask(&app, "/search?q=zzoutra", true).await;
        ask(&app, "/search?q=zzoutra", false).await;
        ask(&app, "/search?q=zztitulo&in=title", false).await;
    });
    assert_eq!(
        counted(&missed),
        [
            ("zzoutra".to_owned(), 1),
            ("zzquimera ficticia".to_owned(), 1),
            ("zztitulo".to_owned(), 1),
        ],
        "the page loaded again is the same search"
    );
}

/// Item 9: the server that stops writes what it had only in memory, and its log names no
/// term.
#[cfg(unix)]
#[test]
fn a_server_that_stops_writes_the_counts() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("output.log");
    let log = std::fs::File::create(&output).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["serve", "--listen", "127.0.0.1:0", "--data-dir"])
        .arg(dir.path())
        .stdin(Stdio::null())
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_mins(1);
    let address = loop {
        let text = std::fs::read_to_string(&output).unwrap();
        if let Some(address) = text
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            break address.to_owned();
        }
        assert!(Instant::now() < deadline, "{text}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut stream = std::net::TcpStream::connect(&address).unwrap();
    std::io::Write::write_all(
        &mut stream,
        format!("GET /search?q=zzquimera HTTP/1.0\r\nHost: {address}\r\n\r\n").as_bytes(),
    )
    .unwrap();
    let mut answer = String::new();
    std::io::Read::read_to_string(&mut stream, &mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.0 200"), "{answer}");

    let pid = rustix::process::Pid::from_raw(i32::try_from(server.id()).unwrap()).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    let status = loop {
        if let Some(status) = server.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the server did not stop");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}");
    let database = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .unwrap();
    let (term, searches): (String, i64) = rusqlite::Connection::open(database)
        .unwrap()
        .query_row("SELECT term, searches FROM missed_searches", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!((term.as_str(), searches), ("zzquimera", 1));
    let text = std::fs::read_to_string(&output).unwrap();
    assert!(!text.contains("zzquimera"), "{text}");
}
