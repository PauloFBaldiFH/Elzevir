// SPDX-License-Identifier: GPL-3.0-or-later
//! The harvests people ask for on the screen, one after the other while Elzevir is up
//! (docs/specs/catalog/oai-harvesting.md, section 3). A harvest that a stop of the server
//! interrupted starts again from the beginning.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::harvest_sources::{
    HarvestEnd, HarvestMail, HarvestProblem, HarvestRun, HarvestSource, HarvestSourceCommand,
    HarvestSourceError, HarvestSourceId, HarvestSources, Holds, seen,
};
use elzevir_app::import::authority::digest;
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, FormatChoice, SourceInput,
};
use elzevir_app::import::harvest::authorities::{self, AuthoritiesError, KnownAuthorities};
use elzevir_app::import::harvest::{
    Follower, HarvestError, Limit, PAUSE, Repository, first_recipe, harvest, numbered, same,
};
use elzevir_app::import::independent::Class;
use elzevir_app::reports::delivery::{ReportMail as _, ReportMessage};
use elzevir_app::tasks::TaskEnd;
use elzevir_marc::Record;
use elzevir_sources::OaiRepository;
use elzevir_web::harvest_message;
use elzevir_web_templates::I18n;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::sync::watch::Receiver;

use crate::draft_search::HttpTransport;
use crate::report_mail::ReportMailer;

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
        // The authorities are told apart once all of them came.
        if self.run.again || self.run.holds == Holds::Authorities {
            return false;
        }
        // Without an answer it comes again, which the preview shows.
        numbered(record, "")
            .and_then(|own| self.store.record_numbered(&own.number, &own.agency).ok()?)
            .is_some_and(|stored| same(&stored, record))
    }
}

/// What a harvest leaves for a person to confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Brought {
    /// Records, in MARCXML.
    Records(String),
    /// Files of authorities, in MARCXML, that came from the host `origin`.
    Authorities {
        /// Whose the numbers are when they do not say.
        origin: String,
        /// Each enters by itself.
        files: Vec<String>,
    },
}

/// Makes the batch of a harvest, of the person who asked for it: its identifier.
trait Stage {
    fn stage(&self, operator: i64, brought: Brought) -> Result<String, BatchError>;
}

/// The command that stages `files` of authorities from `origin`.
pub(crate) fn authority_set(origin: String, files: Vec<String>) -> BatchCommand {
    let inputs = (1..).zip(files).map(|(number, file)| {
        Ok(SourceInput {
            name: format!("autoridades-{number}.xml"),
            input: Box::new(Cursor::new(file.into_bytes())),
        })
    });
    BatchCommand::StageSet(origin, Box::new(inputs), Some(Class::Authorities))
}

/// The batches of this installation.
struct Batches(PathBuf);

impl Stage for Batches {
    fn stage(&self, operator: i64, brought: Brought) -> Result<String, BatchError> {
        let operator = u64::try_from(operator)
            .map_err(|_| BatchError::Missing("invalid import operator".into()))?;
        let execute =
            |command| crate::import_service::execute(&self.0, operator, None, false, command);
        let marcxml = match brought {
            Brought::Records(marcxml) => marcxml,
            Brought::Authorities { origin, files } => {
                let BatchReply::Batch(view) = execute(authority_set(origin, files))? else {
                    return Err(BatchError::Unavailable("another reply".into()));
                };
                return Ok(view.batch.id);
            }
        };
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
fn carry_out<S: HarvestSources + KnownAuthorities>(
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
    let origin = request.host();
    let files = match run.holds {
        Holds::Records => Vec::new(),
        Holds::Authorities => match authorities::sort(&origin, &mut harvested, store) {
            Ok(files) => files,
            Err(AuthoritiesError::TooLarge) => {
                let error = HarvestError::TooLarge(Limit::Records);
                return failed(HarvestProblem::Harvest(error));
            }
            Err(AuthoritiesError::Unavailable(_)) => return failed(HarvestProblem::Batch),
        },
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
    let digests = files.iter().map(|file| digest(file.as_bytes())).collect();
    let batch = if harvested.brought == 0 {
        None
    } else {
        let brought = match run.holds {
            Holds::Records => Brought::Records(std::mem::take(&mut harvested.marcxml)),
            Holds::Authorities => Brought::Authorities { origin, files },
        };
        match stage.stage(run.operator.0, brought) {
            Ok(batch) => Some(batch),
            Err(_) => return failed(HarvestProblem::Batch),
        }
    };
    say(HarvestSourceCommand::End {
        end: HarvestEnd {
            files: digests,
            ..HarvestEnd::done(run.id, harvested, batch)
        },
        at: Timestamp::now(),
    })
}

/// Does the oldest harvest that waits, when there is one.
fn advance<S: HarvestSources + KnownAuthorities>(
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

/// What the message about a daily harvest needs.
pub(crate) struct Telling {
    /// The library's mail server, when it has one.
    pub mail: Option<ReportMailer>,
    /// The texts, in the library's language.
    pub texts: Arc<I18n>,
    /// The library's time zone.
    pub time_zone: TimeZone,
}

/// Sends the message about the oldest daily harvest that ended and was not told (item 20).
/// It goes once: a mail server that refuses it is said on the page of the repository.
fn tell<S: HarvestSources>(store: &S, telling: &Telling, send: impl Fn(&ReportMessage) -> bool) {
    let Ok(Some(run)) = store.harvest_to_tell() else {
        return;
    };
    let Ok(sources) = store.harvest_sources() else {
        return;
    };
    let source = sources.into_iter().find(|source| source.id == run.source);
    let message = source.as_ref().and_then(|source| {
        let to = source.fields.report_to.as_deref()?;
        let words = (&*telling.texts, &telling.time_zone);
        Some(harvest_message(words, source, &run, to))
    });
    // Noted before it goes, so that a server that stops here does not send it at every start.
    let note = |mail| {
        let told = HarvestSourceCommand::Told { run: run.id, mail };
        store.change_harvest(None, told).is_ok()
    };
    if note(HarvestMail::NotSent) && message.is_some_and(|message| send(&message)) {
        // It went; without the note the page says that it did not, and no other goes.
        note(HarvestMail::Sent);
    }
}

/// Asks for the harvest of each repository of every day (item 19); the harvests go on by
/// themselves, one after the other.
pub(crate) async fn ask_daily<S: HarvestSources + 'static>(
    store: &Arc<S>,
    at: Timestamp,
) -> TaskEnd {
    let store = Arc::clone(store);
    let asked = tokio::task::spawn_blocking(move || {
        let sources = store.harvest_sources()?;
        let (mut asked, mut left) = (0, 0);
        for source in sources.iter().filter(|source| source.is_daily()) {
            match store.change_harvest(
                None,
                HarvestSourceCommand::Daily {
                    source: source.id,
                    from: source.proposed_day(),
                    at,
                },
            ) {
                Ok(_) => asked += 1,
                // A harvest of it is going on, or somebody changed it meanwhile.
                Err(HarvestSourceError::Refused(_)) => left += 1,
                Err(error) => return Err(error),
            }
        }
        Ok(TaskEnd::done(asked).leaving(left))
    })
    .await;
    match asked {
        Ok(Ok(end)) => end,
        _ => TaskEnd::FAILED,
    }
}

/// Does each harvest people ask for, until `shutdown` turns true.
pub(crate) async fn run<S: HarvestSources + KnownAuthorities + 'static>(
    store: Arc<S>,
    data_dir: PathBuf,
    telling: Telling,
    mut shutdown: Receiver<bool>,
) {
    let telling = Arc::new(telling);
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
        let telling = Arc::clone(&telling);
        // A panic there ends that harvest's turn only.
        drop(
            tokio::task::spawn_blocking(move || {
                advance(&*store, data_dir, &transport, &closing);
                tell(&*store, &telling, |message| {
                    let mail = telling.mail.as_ref();
                    mail.is_some_and(|mail| mail.send_report(message).is_ok())
                });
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
    struct Shelf(Mutex<Vec<Brought>>, bool);

    impl Stage for Shelf {
        fn stage(&self, operator: i64, brought: Brought) -> Result<String, BatchError> {
            assert_eq!(operator, ANA.0);
            if !self.1 {
                return Err(BatchError::Unavailable("full disk".into()));
            }
            self.0.lock().unwrap().push(brought);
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
            holds: Holds::Records,
            format: "marcxml".to_owned(),
            set: None,
            own_network: false,
            paused: false,
            daily: true,
            report_to: Some("acervo@rede.example".to_owned()),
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

    /// Items 19 and 20: the day asks once, and its end is told once, without a title.
    #[test]
    fn the_harvest_of_the_day_is_asked_and_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let (store, source) = library(&dir);
        let store = Arc::new(store);
        let telling = Telling {
            mail: None,
            texts: Arc::new(I18n::english().unwrap()),
            time_zone: TimeZone::UTC,
        };
        let sent = Mutex::new(Vec::new());
        let told = |goes: bool| {
            tell(&*store, &telling, |message| {
                sent.lock().unwrap().push(message.clone());
                goes
            });
            store.harvest_runs(source).unwrap().remove(0).mail
        };
        let at = "2026-12-20T10:00:00Z".parse().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let ask = || runtime.block_on(ask_daily(&store, at));

        assert_eq!(ask(), TaskEnd::done(1));
        // It still waits: nothing is asked twice and nothing is told.
        assert_eq!(ask(), TaskEnd::done(0).leaving(1));
        assert_eq!(told(true), Some(HarvestMail::Waiting));

        let run = store.open_harvest().unwrap().unwrap();
        let end = HarvestEnd {
            run: run.id,
            counts: elzevir_app::harvest_sources::HarvestCounts {
                brought: 3,
                refused: 1,
                ..Default::default()
            },
            batch: Some("lote".to_owned()),
            files: Vec::new(),
            problem: None,
            refused: Vec::new(),
        };
        let end = HarvestSourceCommand::End { end, at };
        store.change_harvest(None, end).unwrap();
        assert_eq!(told(true), Some(HarvestMail::Sent));
        assert_eq!(told(true), Some(HarvestMail::Sent));

        ask();
        let run = store.open_harvest().unwrap().unwrap();
        let end = HarvestEnd::failed(run.id, HarvestProblem::Batch);
        let end = HarvestSourceCommand::End { end, at };
        store.change_harvest(None, end).unwrap();
        assert_eq!(told(false), Some(HarvestMail::NotSent));

        let sent = sent.into_inner().unwrap();
        let [done, failed] = sent.as_slice() else {
            panic!("{} messages", sent.len());
        };
        assert_eq!(done.to, "acervo@rede.example");
        assert_eq!(done.subject, "Daily harvest of Rede: done");
        for part in ["3 records for the batch", "waits for ana"] {
            assert!(done.body.contains(part), "{part}: {}", done.body);
        }
        assert_eq!(failed.subject, "Daily harvest of Rede: did not finish");
        assert!(failed.body.contains("See the page"), "{}", failed.body);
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
