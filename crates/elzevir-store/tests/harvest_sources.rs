// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories to harvest in the database (docs/specs/catalog/oai-harvesting.md,
//! section 3): their changes and refusals, each harvest, and what a repository deleted.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::harvest_sources::{
    DailyResults, HarvestCounts, HarvestEnd, HarvestMail, HarvestProblem, HarvestRun,
    HarvestSource, HarvestSourceCommand, HarvestSourceError, HarvestSourceFields, HarvestSourceId,
    HarvestSourceRefusal, HarvestSources, HarvestState, Holds, SeenRecord,
};
use elzevir_app::import::harvest::{HarvestError, LeftOut, Limit, Numbered};
use elzevir_app::staff::StaffId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

/// Keeps the list and harvests.
const CHIEF: StaffId = StaffId(1);
/// Harvests only.
const CATALOGUER: StaffId = StaffId(2);
/// Neither.
const DESK: StaffId = StaffId(3);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

type Refused = Result<HarvestSourceId, HarvestSourceError>;

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
        let library = Self { dir, store };
        library.sql(
            "INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'chefe', 'x'), (2, 'acervo', 'x'), (3, 'balcao', 'x');
             INSERT INTO staff_permissions
             VALUES (1, 'staff_interface'), (1, 'cataloguing'), (1, 'catalog_servers'),
                    (2, 'staff_interface'), (2, 'cataloguing'), (3, 'staff_interface');",
        );
        library
    }

    fn sql(&self, batch: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(batch)
            .unwrap();
    }

    fn by(&self, who: StaffId, command: HarvestSourceCommand) -> Refused {
        self.store.change_harvest(Some(who), command)
    }

    fn server(&self, command: HarvestSourceCommand) -> Refused {
        self.store.change_harvest(None, command)
    }

    fn source(&self) -> HarvestSource {
        self.store.harvest_sources().unwrap().remove(0)
    }

    fn start(&self, at: &str) -> Refused {
        self.by(CATALOGUER, start(self.source().id, at))
    }

    fn open_run(&self) -> HarvestRun {
        self.store.open_harvest().unwrap().unwrap()
    }

    fn end(&self, problem: Option<HarvestProblem>) -> Refused {
        self.server(HarvestSourceCommand::End {
            end: HarvestEnd {
                run: self.open_run().id,
                counts: HarvestCounts {
                    brought: 2,
                    refused: 1,
                    ..HarvestCounts::default()
                },
                batch: problem.is_none().then(|| "lote-1".to_owned()),
                files: Vec::new(),
                problem,
                refused: vec![("oai:x:9".to_owned(), LeftOut::NoTitle)],
            },
            at: time("2026-12-20T10:30:00Z"),
        })
    }
}

fn time(at: &str) -> Timestamp {
    at.parse().unwrap()
}

fn start(source: HarvestSourceId, at: &str) -> HarvestSourceCommand {
    HarvestSourceCommand::Start {
        source,
        name: "Rede".to_owned(),
        from: None,
        again: false,
        at: time(at),
    }
}

fn fields(name: &str) -> HarvestSourceFields {
    HarvestSourceFields {
        name: name.to_owned(),
        address: "https://repositorio.example/oai".to_owned(),
        holds: Holds::Records,
        format: "marcxml".to_owned(),
        set: None,
        own_network: false,
        paused: false,
        daily: false,
        report_to: None,
    }
}

fn change(source: &HarvestSource, fields: HarvestSourceFields) -> HarvestSourceCommand {
    HarvestSourceCommand::Change {
        source: source.id,
        row_version: source.row_version,
        fields,
    }
}

fn refusal(result: Refused) -> HarvestSourceRefusal {
    match result {
        Err(HarvestSourceError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn whoever_keeps_the_servers_keeps_the_list_and_a_change_of_another_is_not_lost() {
    let library = Library::new();
    let add = |name| HarvestSourceCommand::Add(fields(name));
    for who in [CATALOGUER, DESK] {
        assert_eq!(
            library.by(who, add("Rede")),
            Err(HarvestSourceError::Denied)
        );
    }
    library.by(CHIEF, add(" Rede ")).unwrap();
    assert_eq!(
        refusal(library.by(CHIEF, add("Rede"))),
        HarvestSourceRefusal::NameTaken
    );
    assert_eq!(
        refusal(library.by(CHIEF, add("  "))),
        HarvestSourceRefusal::BadName
    );

    let first = library.source();
    assert_eq!(first.fields.name, "Rede");
    library
        .by(CHIEF, change(&first, fields("Consórcio")))
        .unwrap();
    assert_eq!(
        refusal(library.by(CHIEF, change(&first, fields("Outro")))),
        HarvestSourceRefusal::Stale
    );
    let delete = |row_version| HarvestSourceCommand::Delete {
        source: first.id,
        row_version,
        name: "Consórcio".to_owned(),
    };
    assert_eq!(
        refusal(library.by(CHIEF, delete(1))),
        HarvestSourceRefusal::Stale
    );
    library.by(CHIEF, delete(2)).unwrap();
    assert!(library.store.harvest_sources().unwrap().is_empty());
    assert_eq!(
        refusal(library.by(CHIEF, delete(2))),
        HarvestSourceRefusal::Unknown
    );
}

/// Items 14 and 15.
#[test]
fn one_harvest_at_a_time_and_the_next_starts_where_the_last_good_one_did() {
    let library = Library::new();
    library
        .by(CHIEF, HarvestSourceCommand::Add(fields("Rede")))
        .unwrap();
    let source = library.source().id;
    let denied = library.by(DESK, start(source, "2026-12-20T10:00:00Z"));
    assert_eq!(denied, Err(HarvestSourceError::Denied));
    assert_eq!(library.store.open_harvest().unwrap(), None);

    library.start("2026-12-20T10:00:00Z").unwrap();
    assert_eq!(
        refusal(library.start("2026-12-20T10:01:00Z")),
        HarvestSourceRefusal::GoingOn
    );
    let waiting = library.open_run();
    assert_eq!(
        (waiting.state, waiting.operator, waiting.login.as_deref()),
        (HarvestState::Waiting, CATALOGUER, Some("acervo"))
    );
    // Nobody signed in says how a harvest goes.
    let progress = || HarvestSourceCommand::Progress {
        run: waiting.id,
        pages: 3,
        records: 40,
    };
    assert_eq!(
        library.by(CHIEF, progress()),
        Err(HarvestSourceError::Denied)
    );
    library.server(progress()).unwrap();
    let running = library.open_run();
    assert_eq!(
        (running.state, running.counts.pages, running.counts.brought),
        (HarvestState::Running, 3, 40)
    );
    let renamed = change(&library.source(), fields("Outro"));
    assert_eq!(
        refusal(library.by(CHIEF, renamed)),
        HarvestSourceRefusal::GoingOn
    );

    library.end(None).unwrap();
    let done = library.store.harvest_runs(source).unwrap().remove(0);
    assert_eq!(
        (done.state, done.batch.as_deref()),
        (HarvestState::Done, Some("lote-1"))
    );
    assert_eq!(done.refused, [("oai:x:9".to_owned(), LeftOut::NoTitle)]);
    assert_eq!(
        library.source().proposed_day(),
        Some("2026-12-19".parse().unwrap())
    );

    // One that failed or was stopped says nothing of what came.
    library.start("2026-12-25T10:00:00Z").unwrap();
    let large = HarvestProblem::Harvest(HarvestError::TooLarge(Limit::Records));
    library.end(Some(large.clone())).unwrap();
    library.start("2026-12-26T10:00:00Z").unwrap();
    let stop = || HarvestSourceCommand::Stop {
        source,
        name: "Rede".to_owned(),
        at: time("2026-12-26T10:05:00Z"),
    };
    library.by(CATALOGUER, stop()).unwrap();
    assert_eq!(
        refusal(library.by(CATALOGUER, stop())),
        HarvestSourceRefusal::Nothing
    );
    assert_eq!(
        refusal(library.server(progress())),
        HarvestSourceRefusal::Nothing
    );
    let runs = library.store.harvest_runs(source).unwrap();
    let states: Vec<_> = runs.iter().map(|run| run.state).collect();
    assert_eq!(
        states,
        [
            HarvestState::Stopped,
            HarvestState::Failed,
            HarvestState::Done
        ]
    );
    assert_eq!(runs.get(1).unwrap().problem, Some(large));
    assert_eq!(
        library.source().proposed_day(),
        Some("2026-12-19".parse().unwrap())
    );

    // Another set never came, so everything of it is asked for; another name is the same.
    let named = change(&library.source(), fields("Consórcio"));
    library.by(CHIEF, named).unwrap();
    assert!(library.source().proposed_day().is_some());
    let mut other = fields("Consórcio");
    other.set = Some("livros".to_owned());
    other.paused = true;
    library.by(CHIEF, change(&library.source(), other)).unwrap();
    assert_eq!(library.source().proposed_day(), None);
    assert_eq!(
        refusal(library.start("2026-12-27T10:00:00Z")),
        HarvestSourceRefusal::Paused
    );
}

/// Item 17: only what came from the repository and is still here is told, until somebody
/// keeps it or it comes back.
#[test]
fn what_a_repository_deleted_waits_for_a_person() {
    let library = Library::new();
    library
        .by(CHIEF, HarvestSourceCommand::Add(fields("Rede")))
        .unwrap();
    library.sql(
        "INSERT INTO works (id, title) VALUES (1, 'O farol'), (2, 'O cais');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'O farol'), (2, 2, 'O cais');
         INSERT INTO control_numbers VALUES (1, '10', 'rede'), (2, '20', 'rede');",
    );
    let source = library.source().id;
    library.start("2026-12-20T10:00:00Z").unwrap();
    let numbered = |number: &str| {
        SeenRecord::Numbered(Numbered {
            identifier: format!("oai:rede:{number}"),
            number: number.to_owned(),
            agency: "rede".to_owned(),
        })
    };
    let seen = |records| {
        library.server(HarvestSourceCommand::Seen {
            run: library.open_run().id,
            records,
            at: time("2026-12-20T10:10:00Z"),
        })
    };
    let deleted = |number: &str| SeenRecord::Deleted(format!("oai:rede:{number}"));
    let told = || -> Vec<String> {
        let (records, total) = library.store.deleted_there(source).unwrap();
        assert_eq!(records.len(), total);
        records.into_iter().map(|record| record.title).collect()
    };
    // The third is not here, and the fourth never came from it.
    seen(vec![numbered("10"), numbered("20"), numbered("30")]).unwrap();
    assert!(told().is_empty());
    seen(["10", "20", "30", "40"].map(deleted).to_vec()).unwrap();
    assert_eq!(told(), ["O cais", "O farol"]);

    let keep = |identifier: &str| HarvestSourceCommand::Keep {
        source,
        name: "Rede".to_owned(),
        identifier: identifier.to_owned(),
    };
    library.by(CATALOGUER, keep("oai:rede:10")).unwrap();
    assert_eq!(told(), ["O cais"]);
    assert_eq!(
        refusal(library.by(CATALOGUER, keep("oai:rede:40"))),
        HarvestSourceRefusal::Nothing
    );
    // The word comes again with each harvest of everything, and the decision stays.
    seen(vec![deleted("10")]).unwrap();
    assert_eq!(told(), ["O cais"]);
    // Back in the repository, a later deletion is another word.
    seen(vec![numbered("10"), numbered("20")]).unwrap();
    assert!(told().is_empty());
    seen(vec![deleted("10")]).unwrap();
    assert_eq!(told(), ["O farol"]);
}

/// The daily harvests: whose they are, what is told of them, and when the account may no
/// longer have a batch (items 19 to 20).
#[test]
fn a_daily_harvest_is_of_whoever_turned_it_on_and_says_when_it_cannot_be() {
    let library = Library::new();
    let every_day = |report_to: Option<&str>| HarvestSourceFields {
        daily: true,
        report_to: report_to.map(str::to_owned),
        ..fields("Rede")
    };
    library
        .by(
            CHIEF,
            HarvestSourceCommand::Add(every_day(Some("acervo@rede.example"))),
        )
        .unwrap();
    let source = library.source();
    assert_eq!(
        source.daily_by.as_ref().unwrap().login.as_deref(),
        Some("chefe")
    );
    let ask = || {
        library.server(HarvestSourceCommand::Daily {
            source: source.id,
            from: None,
            at: time("2026-12-20T10:00:00Z"),
        })
    };
    ask().unwrap();
    assert_eq!(refusal(ask()), HarvestSourceRefusal::GoingOn);
    let run = library.open_run();
    assert_eq!((run.operator, run.automatic), (CHIEF, true));
    assert_eq!(library.store.harvest_to_tell().unwrap(), None);
    library.end(None).unwrap();
    let told = library.store.harvest_to_tell().unwrap().unwrap();
    assert_eq!((told.id, told.mail), (run.id, Some(HarvestMail::Waiting)));
    let mail = HarvestMail::Sent;
    library
        .server(HarvestSourceCommand::Told { run: run.id, mail })
        .unwrap();
    assert_eq!(library.store.harvest_to_tell().unwrap(), None);
    let left = |who| library.store.daily_results(who).unwrap();
    assert_eq!(
        (left(CHIEF).batches, left(CHIEF).failed),
        (vec!["lote-1".to_owned()], 0)
    );
    assert_eq!(left(CATALOGUER), DailyResults::default());

    // Another person's change keeps whose it is, and who asks by hand has their own batch.
    library.sql("INSERT INTO staff_permissions VALUES (2, 'catalog_servers')");
    let changed = change(&library.source(), every_day(None));
    library.by(CATALOGUER, changed).unwrap();
    assert_eq!(library.source().daily_by.unwrap().id, CHIEF);
    library.start("2026-12-20T12:00:00Z").unwrap();
    library.end(None).unwrap();
    assert_eq!(library.store.harvest_to_tell().unwrap(), None);
    assert!(left(CATALOGUER).batches.is_empty());

    // Without the permission the day fails at once, and says why.
    library.sql("DELETE FROM staff_permissions WHERE staff_id = 1 AND permission = 'cataloguing'");
    ask().unwrap();
    let failed = library.store.harvest_runs(source.id).unwrap().remove(0);
    assert_eq!(
        (failed.state, failed.problem, failed.mail),
        (HarvestState::Failed, Some(HarvestProblem::Operator), None)
    );
    assert_eq!(left(CHIEF).failed, 1);

    // Turned off, there is nothing to ask; turned on again, it is of who did it.
    let off = change(&library.source(), fields("Rede"));
    library.by(CATALOGUER, off).unwrap();
    assert_eq!(library.source().daily_by, None);
    assert_eq!(refusal(ask()), HarvestSourceRefusal::Nothing);
    let on = change(&library.source(), every_day(None));
    library.by(CATALOGUER, on).unwrap();
    assert_eq!(library.source().daily_by.unwrap().id, CATALOGUER);
    ask().unwrap();
    assert_eq!(library.open_run().operator, CATALOGUER);
}

/// Only the server asks for the harvest of the day.
#[test]
fn nobody_asks_for_the_harvest_of_another() {
    let library = Library::new();
    library
        .by(
            CHIEF,
            HarvestSourceCommand::Add(HarvestSourceFields {
                daily: true,
                ..fields("Rede")
            }),
        )
        .unwrap();
    let daily = HarvestSourceCommand::Daily {
        source: library.source().id,
        from: None,
        at: time("2026-12-20T10:00:00Z"),
    };
    assert_eq!(library.by(CHIEF, daily), Err(HarvestSourceError::Denied));
}

/// The audit says how many records a step had, and never which.
#[test]
fn the_steps_of_a_harvest_are_audited_by_their_numbers() {
    let library = Library::new();
    library
        .by(CHIEF, HarvestSourceCommand::Add(fields("Rede")))
        .unwrap();
    library.start("2026-12-20T10:00:00Z").unwrap();
    let run = library.open_run().id;
    let sent = library
        .store
        .submit(WriteCommand::HarvestSources(HarvestSourceCommand::Seen {
            run,
            records: vec![SeenRecord::Deleted("oai:rede:segredo".to_owned())],
            at: time("2026-12-20T10:10:00Z"),
        }))
        .unwrap()
        .wait();
    assert!(matches!(sent, Ok(WriteOutput::HarvestSources(_))));
    let audited: String = rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'harvest.seen'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(audited.contains("\"records\":1"), "{audited}");
    assert!(!audited.contains("segredo"), "{audited}");
    let unasked = library
        .store
        .submit(WriteCommand::HarvestSources(start(
            library.source().id,
            "2026-12-20T10:00:00Z",
        )))
        .unwrap()
        .wait();
    assert!(matches!(
        unasked,
        Err(CommandFailed::Rejected(WriteRefusal::HarvestSources(
            HarvestSourceRefusal::Nothing
        )))
    ));
}
