// SPDX-License-Identifier: GPL-3.0-or-later
//! The harvests people ask for on the screen, one after the other while Elzevir is up
//! (docs/specs/catalog/oai-harvesting.md, section 3). A harvest that a stop of the server
//! interrupted starts again from the beginning.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::harvest_sources::{
    HarvestEnd, HarvestProblem, HarvestRun, HarvestSource, HarvestSourceCommand,
    HarvestSourceError, HarvestSourceId, HarvestSources, seen,
};
use elzevir_app::import::batches::{BatchCommand, BatchError, BatchReply, FormatChoice};
use elzevir_app::import::harvest::{
    Follower, HarvestError, PAUSE, Repository, first_recipe, harvest, numbered, same,
};
use elzevir_marc::Record;
use elzevir_sources::OaiRepository;
use jiff::Timestamp;
use tokio::sync::watch::Receiver;

use crate::draft_search::HttpTransport;

/// How long between two looks for a harvest to do.
const IDLE: Duration = Duration::from_secs(3);
/// How long between two accounts of how far a harvest is: each is a write.
const TOLD: Duration = Duration::from_secs(15);

/// Follows a harvest: stops it when a person or the server does.
struct Following<'a, S> {
    store: &'a S,
    run: &'a HarvestRun,
    closing: &'a Receiver<bool>,
    pause: Duration,
    told: Instant,
}

impl<S: HarvestSources> Following<'_, S> {
    /// Whether nobody stopped it. A database that does not answer now may answer at the
    /// next page.
    fn goes_on(&self) -> bool {
        let stopped = || {
            matches!(self.store.harvest_runs(self.run.source), Ok(runs)
                if !runs.iter().any(|run| run.id == self.run.id && run.state.is_open()))
        };
        !*self.closing.borrow() && !stopped()
    }
}

impl<S: HarvestSources> Follower for Following<'_, S> {
    fn next(&mut self, pages: usize, records: usize) -> bool {
        if !self.goes_on() {
            return false;
        }
        if self.told.elapsed() >= TOLD {
            self.told = Instant::now();
            // Only the page of the repository reads it; the next account says the same.
            drop(self.store.change_harvest(
                None,
                HarvestSourceCommand::Progress {
                    run: self.run.id,
                    pages,
                    records,
                },
            ));
        }
        std::thread::sleep(self.pause);
        true
    }

    fn has(&mut self, record: &Record) -> bool {
        if self.run.again {
            return false;
        }
        // Without an answer it comes again, which the preview shows.
        numbered(record, "")
            .and_then(|own| self.store.record_numbered(&own.number, &own.agency).ok()?)
            .is_some_and(|stored| same(&stored, record))
    }
}

/// Makes the batch of a harvest, of the person who asked for it: its identifier.
trait Stage {
    fn stage(&self, operator: i64, marcxml: String) -> Result<String, BatchError>;
}

/// The batches of this installation.
struct Batches(PathBuf);

impl Stage for Batches {
    fn stage(&self, operator: i64, marcxml: String) -> Result<String, BatchError> {
        let operator = u64::try_from(operator)
            .map_err(|_| BatchError::Missing("invalid import operator".into()))?;
        let execute =
            |command| crate::import_service::execute(&self.0, operator, None, false, command);
        let file = Box::new(Cursor::new(marcxml.into_bytes()));
        let BatchReply::Batch(view) = execute(BatchCommand::Stage(file, None))? else {
            return Err(BatchError::Unavailable("another reply".into()));
        };
        let id = view.batch.id;
        execute(BatchCommand::Edit(
            id.clone(),
            view.batch.revision,
            first_recipe(),
            FormatChoice::Keep,
        ))?;
        Ok(id)
    }
}

/// Does `run` of `source`; an error is of the database, and the next look tries again.
fn carry_out<S: HarvestSources>(
    (store, stage): (&S, &impl Stage),
    repository: &impl Repository,
    (source, run): (&HarvestSource, &HarvestRun),
    (closing, pause): (&Receiver<bool>, Duration),
) -> Result<HarvestSourceId, HarvestSourceError> {
    let say = |command| store.change_harvest(None, command);
    let failed = |problem| {
        say(HarvestSourceCommand::End {
            end: HarvestEnd::failed(run.id, problem),
            at: Timestamp::now(),
        })
    };
    say(HarvestSourceCommand::Progress {
        run: run.id,
        pages: 0,
        records: 0,
    })?;
    let Ok(request) = source.fields.request(run.from) else {
        return failed(HarvestProblem::Request);
    };
    let mut following = Following {
        store,
        run,
        closing,
        pause,
        told: Instant::now(),
    };
    let mut harvested = match harvest(repository, &request, &mut following) {
        Ok(harvested) => harvested,
        // The one a person stopped has ended already, and the one the server stopped goes
        // on being asked for.
        Err(HarvestError::Stopped) => return Ok(source.id),
        Err(error) => return failed(HarvestProblem::Harvest(error)),
    };
    for records in seen(&mut harvested) {
        // Stopped while the last page came: there is nothing of it to keep.
        if !following.goes_on() {
            return Ok(source.id);
        }
        say(HarvestSourceCommand::Seen {
            run: run.id,
            records,
            at: Timestamp::now(),
        })?;
    }
    if !following.goes_on() {
        return Ok(source.id);
    }
    let batch = if harvested.brought == 0 {
        None
    } else {
        let marcxml = std::mem::take(&mut harvested.marcxml);
        match stage.stage(run.operator.0, marcxml) {
            Ok(batch) => Some(batch),
            Err(_) => return failed(HarvestProblem::Batch),
        }
    };
    say(HarvestSourceCommand::End {
        end: HarvestEnd::done(run.id, harvested, batch),
        at: Timestamp::now(),
    })
}

/// Does the oldest harvest that waits, when there is one.
fn advance<S: HarvestSources>(
    store: &S,
    data_dir: PathBuf,
    transport: &HttpTransport,
    closing: &Receiver<bool>,
) {
    let Ok(Some(run)) = store.open_harvest() else {
        return;
    };
    let Ok(sources) = store.harvest_sources() else {
        return;
    };
    let Some(source) = sources.into_iter().find(|source| source.id == run.source) else {
        return;
    };
    let repository =
        OaiRepository::new(transport, std::thread::sleep).in_own_network(source.fields.own_network);
    // What the database refused is tried again at the next look.
    drop(carry_out(
        (store, &Batches(data_dir)),
        &repository,
        (&source, &run),
        (closing, PAUSE),
    ));
}

/// Does each harvest people ask for, until `shutdown` turns true.
pub(crate) async fn run<S: HarvestSources + 'static>(
    store: Arc<S>,
    data_dir: PathBuf,
    mut shutdown: Receiver<bool>,
) {
    // Without TLS the server does not start at all, so this never happens here.
    let Ok(transport) = HttpTransport::new().map(Arc::new) else {
        return;
    };
    loop {
        tokio::select! {
            () = tokio::time::sleep(IDLE) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        let (store, transport) = (Arc::clone(&store), Arc::clone(&transport));
        let (data_dir, closing) = (data_dir.clone(), shutdown.clone());
        // A panic there ends that harvest's turn only.
        drop(
            tokio::task::spawn_blocking(move || {
                advance(&*store, data_dir, &transport, &closing);
            })
            .await,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use elzevir_app::harvest_sources::{HarvestSourceFields, HarvestState};
    use elzevir_app::import::harvest::{Content, HarvestRequest, Page, PageError, Sent};
    use elzevir_app::staff::StaffId;
    use elzevir_marc::{Field, Tag};
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    use super::*;

    const ANA: StaffId = StaffId(1);

    /// Two pages, doing `between` before the second.
    struct Pages<F>(F);

    impl<F: Fn() -> Result<(), PageError>> Repository for Pages<F> {
        fn page(&self, _: &HarvestRequest, token: Option<&str>) -> Result<Page, PageError> {
            let number = if token.is_some() {
                (self.0)()?;
                "2"
            } else {
                "1"
            };
            let control = |tag: [u8; 3], value: &str| Field::Control {
                tag: Tag::new(tag),
                value: value.as_bytes().to_vec(),
            };
            let record = Record {
                leader: *b"00000nam a2200000 a 4500",
                fields: vec![control(*b"001", number), control(*b"003", "rede")],
            };
            Ok(Page {
                records: vec![Sent {
                    identifier: Some(format!("oai:rede:{number}")),
                    deleted: false,
                    content: Content::Marc(record),
                }],
                token: token.is_none().then(|| "next".to_owned()),
            })
        }
    }

    /// The batches made, and whether another can be.
    struct Shelf(Mutex<Vec<String>>, bool);

    impl Stage for Shelf {
        fn stage(&self, operator: i64, marcxml: String) -> Result<String, BatchError> {
            assert_eq!(operator, ANA.0);
            if !self.1 {
                return Err(BatchError::Unavailable("full disk".into()));
            }
            self.0.lock().unwrap().push(marcxml);
            Ok("lote".to_owned())
        }
    }

    fn library(dir: &tempfile::TempDir) -> (ElzevirStore, HarvestSourceId) {
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'x');
                 INSERT INTO staff_permissions
                 VALUES (1, 'staff_interface'), (1, 'cataloguing'), (1, 'catalog_servers');",
            )
            .unwrap();
        let fields = HarvestSourceFields {
            name: "Rede".to_owned(),
            address: "https://repositorio.example/oai".to_owned(),
            format: "marcxml".to_owned(),
            set: None,
            own_network: false,
            paused: false,
        };
        let added = store.change_harvest(Some(ANA), HarvestSourceCommand::Add(fields));
        (store, added.unwrap())
    }

    /// Asks for a harvest, does it, and says how it was left and the batches it made.
    fn harvested(
        store: &ElzevirStore,
        source: HarvestSourceId,
        between: impl Fn() -> Result<(), PageError>,
        (closing, room): (bool, bool),
    ) -> (HarvestRun, usize) {
        let start = HarvestSourceCommand::Start {
            source,
            name: "Rede".to_owned(),
            from: None,
            again: false,
            at: Timestamp::now(),
        };
        store.change_harvest(Some(ANA), start).unwrap();
        let kept = store.harvest_sources().unwrap().remove(0);
        let run = store.open_harvest().unwrap().unwrap();
        let shelf = Shelf(Mutex::new(Vec::new()), room);
        let (_sender, closing) = tokio::sync::watch::channel(closing);
        carry_out(
            (store, &shelf),
            &Pages(between),
            (&kept, &run),
            (&closing, Duration::ZERO),
        )
        .unwrap();
        let left = store.harvest_runs(source).unwrap().remove(0);
        (left, shelf.0.into_inner().unwrap().len())
    }

    fn stop(store: &ElzevirStore, source: HarvestSourceId) {
        let stop = HarvestSourceCommand::Stop {
            source,
            name: "Rede".to_owned(),
            at: Timestamp::now(),
        };
        store.change_harvest(Some(ANA), stop).unwrap();
    }

    #[test]
    fn a_harvest_ends_in_one_batch_or_in_none() {
        let dir = tempfile::tempdir().unwrap();
        let (store, source) = library(&dir);
        let good = || Ok(());

        let (run, batches) = harvested(&store, source, good, (false, true));
        assert_eq!((run.state, batches), (HarvestState::Done, 1));
        assert_eq!((run.counts.pages, run.counts.brought), (2, 2));
        assert_eq!(run.batch.as_deref(), Some("lote"));

        let silent = || Err(PageError::NoResponse("timeout".to_owned()));
        let (run, batches) = harvested(&store, source, silent, (false, true));
        assert_eq!((run.state, batches), (HarvestState::Failed, 0));
        assert!(matches!(
            run.problem,
            Some(HarvestProblem::Harvest(HarvestError::Page { page: 2, .. }))
        ));

        let (run, _) = harvested(&store, source, good, (false, false));
        assert_eq!(
            (run.state, run.problem, run.batch),
            (HarvestState::Failed, Some(HarvestProblem::Batch), None)
        );

        // A person stops it while the last page comes.
        let stopping = || {
            stop(&store, source);
            Ok(())
        };
        let (run, batches) = harvested(&store, source, stopping, (false, true));
        assert_eq!((run.state, batches), (HarvestState::Stopped, 0));

        // The server stops: it is still asked for, and the next start of the server does it.
        let (run, batches) = harvested(&store, source, good, (true, true));
        assert_eq!((run.state, batches), (HarvestState::Running, 0));
        assert_eq!(store.open_harvest().unwrap().unwrap().id, run.id);
    }
}
