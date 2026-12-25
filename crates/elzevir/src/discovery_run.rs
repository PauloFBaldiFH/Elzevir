// SPDX-License-Identifier: GPL-3.0-or-later
//! The discovery of servers while Elzevir is up (docs/specs/catalog/copy-cataloging.md,
//! items 41 to 41e): one step after another, each kept before the next begins, so that a
//! restart goes on from where it stopped.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use elzevir_app::server_discovery::{Discoveries, NextStep, PAUSE, ServerDirectory, take_step};
use elzevir_app::server_test::ServerTester;
use elzevir_app::source_servers::{ServerCommand, ServerEntry, SourceServers};
use elzevir_sources::WebDirectories;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::draft_search::{HttpTransport, Tester};

/// How long between two looks for something to do, while no discovery is running.
const IDLE: Duration = Duration::from_secs(15);

/// The directories and the servers, as this computer reaches them.
struct Outside {
    directories: WebDirectories<HttpTransport>,
    tester: Tester,
}

/// Takes the next step of the discovery `store` keeps, on `day`; `false` when there is
/// nothing to do or it could not be kept.
fn advance<S: Discoveries + SourceServers>(
    store: &S,
    outside: (&dyn ServerDirectory, &dyn ServerTester),
    day: Date,
    rest: impl FnMut(),
) -> bool {
    let Ok(Some(step)) = store.next_step() else {
        return false;
    };
    let limits = matches!(step, NextStep::Page(_)).then(|| {
        let known: Vec<ServerEntry> = store
            .servers()
            .ok()?
            .into_iter()
            .map(|server| server.entry)
            .collect();
        Some((known, store.progress().ok()??.countries))
    });
    let (known, countries) = match limits {
        Some(Some(limits)) => limits,
        Some(None) => return false,
        None => (Vec::new(), Vec::new()),
    };
    let done = take_step(&step, outside, (&known, &countries), day, rest);
    store
        .change_server(None, ServerCommand::Discovery(done))
        .is_ok()
        && step != NextStep::Finish
}

/// Takes the steps of a discovery, [`PAUSE`] apart, until `shutdown` turns true.
pub(crate) async fn run<S: Discoveries + SourceServers + 'static>(
    store: Arc<S>,
    folder: PathBuf,
    zone: TimeZone,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let outside = HttpTransport::new().and_then(|transport| {
        Ok(Outside {
            directories: WebDirectories::new(transport),
            tester: Tester::new(&folder)?,
        })
    });
    // Without TLS the server does not start at all, so this never happens here.
    let Ok(outside) = outside.map(Arc::new) else {
        return;
    };
    let mut wait = IDLE;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        let (store, outside, closing) =
            (Arc::clone(&store), Arc::clone(&outside), shutdown.clone());
        let day = Timestamp::now().to_zoned(zone.clone()).date();
        let advanced = tokio::task::spawn_blocking(move || {
            let rest = || {
                if !*closing.borrow() {
                    std::thread::sleep(PAUSE);
                }
            };
            advance(&*store, (&outside.directories, &outside.tester), day, rest)
        });
        wait = if advanced.await.unwrap_or(false) {
            PAUSE
        } else {
            IDLE
        };
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::server_discovery::{
        DiscoveryCommand, Outcome, PageProblem, Progress, Published, RunState, server_key,
    };
    use elzevir_app::server_test::{ServerTest, TestEnd};
    use elzevir_app::source_servers::{ServerPassword, read_list};
    use elzevir_app::staff::StaffId;
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    use super::*;

    /// A directory whose first page publishes two servers for three libraries, and servers
    /// of which one works.
    struct Made;

    impl ServerDirectory for Made {
        fn published_at(&self, address: &str) -> Result<Vec<Published>, PageProblem> {
            if address.ends_with("/c") {
                return Err(PageProblem::NoResponse);
            }
            if !address.ends_with("/b") {
                return Ok(Vec::new());
            }
            let list = r#"[
                {"name": "One", "kind": "z3950", "host": "a.example.br", "database": "x", "country": "BR"},
                {"name": "Two", "kind": "z3950", "host": "a.example.br", "database": "x", "country": "BR"},
                {"name": "Three", "kind": "z3950", "host": "b.example.br", "database": "x", "country": "BR"},
                {"name": "Four", "kind": "z3950", "host": "c.example.pt", "database": "x", "country": "PT"}
            ]"#;
            let lines = read_list(list.as_bytes()).unwrap().lines;
            Ok(lines
                .into_iter()
                .map(|line| Published {
                    entry: line.entry.unwrap(),
                    place: address.to_owned(),
                })
                .collect())
        }
    }

    impl ServerTester for Made {
        fn test(&self, server: &ServerEntry, word: &str, _: Option<&ServerPassword>) -> ServerTest {
            let works = server_key(server).contains("a.example.br") && word != "qzxwvkjqz";
            let end = if works {
                TestEnd::Read {
                    total: 3,
                    record: "Atlas".to_owned(),
                }
            } else {
                TestEnd::NothingFound
            };
            ServerTest {
                steps: Vec::new(),
                end,
                moved_to: None,
            }
        }
    }

    fn open(dir: &tempfile::TempDir) -> ElzevirStore {
        let path = dir.path().join("library.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap()
    }

    /// Somebody who keeps the list of servers.
    fn keeper(dir: &tempfile::TempDir) -> StaffId {
        let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
        db.execute_batch(
            "INSERT INTO staff_accounts (id,login,password_hash) VALUES (1,'ana','x');
             INSERT INTO staff_permissions VALUES (1,'staff_interface'), (1,'catalog_servers');",
        )
        .unwrap();
        StaffId(1)
    }

    fn progress(store: &ElzevirStore) -> Progress {
        store.progress().unwrap().unwrap()
    }

    /// Items 41 to 41e; the acceptance of roadmap card CC6-02.
    #[test]
    fn a_discovery_goes_on_after_a_restart_and_nothing_enters_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let day = jiff::civil::date(2026, 12, 23);
        let step = |store: &ElzevirStore| advance(store, (&Made, &Made), day, || {});
        let store = open(&dir);
        assert!(!step(&store), "nobody started one");

        // Only a person of the staff who keeps the list starts it.
        let start = |staff| {
            let countries = vec!["BR".to_owned()];
            let command = DiscoveryCommand::Start { countries };
            store.change_server(staff, ServerCommand::Discovery(command))
        };
        assert!(start(None).is_err());
        assert!(start(Some(StaffId(999))).is_err());
        let ana = keeper(&dir);
        start(Some(ana)).unwrap();
        for _ in 0..3 {
            assert!(step(&store));
        }
        drop(store);

        let store = open(&dir);
        let run = progress(&store);
        assert_eq!((run.pages, run.pages_failed, run.servers), (3, 1, 2));
        let say = |command| {
            let command = ServerCommand::Discovery(command);
            store.change_server(Some(ana), command).unwrap();
        };
        say(DiscoveryCommand::Pause);
        assert!(!step(&store), "it waits");
        assert_eq!(progress(&store).pages, 3);
        say(DiscoveryCommand::Resume);
        while step(&store) {}

        let run = progress(&store);
        assert_eq!(run.state, RunState::Finished);
        assert_eq!((run.pages, run.all_tested()), (Progress::all_pages(), 2));
        let usable = store.discovered(Outcome::Usable).unwrap();
        assert_eq!(usable.len(), 1);
        assert_eq!((usable[0].libraries, usable[0].checked), (2, day));
        assert_eq!(
            server_key(&usable[0].entry),
            "z3950 bibliographic a.example.br:210/x"
        );
        assert_eq!(store.discovered(Outcome::Useless).unwrap().len(), 1);
        assert!(
            store.servers().unwrap().is_empty(),
            "nothing enters by itself"
        );

        // Another takes its place.
        say(DiscoveryCommand::Start {
            countries: Vec::new(),
        });
        assert_eq!(progress(&store).servers, 0);
    }
}
