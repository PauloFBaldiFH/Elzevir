// SPDX-License-Identifier: GPL-3.0-or-later
//! The hourly lookup of covers in the outside sources while the server is up
//! (docs/specs/catalog/covers.md, items 20 to 31). The first run waits ten minutes after
//! the server starts, so a server opened for a moment, as in a test, asks nobody.

use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::cover_lookup::search::{SearchCandidates, Searched, search};
use elzevir_app::cover_lookup::{
    Answer, CoverCandidates, Fetch, LOOKUP_BATCH, OutsideSource, REQUESTS_PER_RUN, RunStop,
    StoppedSources, look_up,
};
use elzevir_app::covers::{CoverCommand, CoverOutput};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::ElzevirStore;

use crate::covers_config::CoverSettings;

/// How long after the start the first run waits.
const FIRST: Duration = Duration::from_mins(10);
/// How long between runs.
const EVERY: Duration = Duration::from_hours(1);
/// The least time between two requests (item 23).
const PACE: Duration = Duration::from_secs(1);
/// How long one request may take (item 23).
pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);
/// The most requests of one look of a staff member: the Works, two of their editions,
/// the Archive, and the chosen picture (item 33).
const REQUESTS_PER_LOOK: usize = 6;
/// Instances read from the store at a time while looking for due ones.
const PAGE: usize = 500;

/// The network for the run: one request a second, at most [`REQUESTS_PER_RUN`]; for a
/// staff member's look, no wait and at most [`REQUESTS_PER_LOOK`].
pub(crate) struct Network {
    agent: ureq::Agent,
    user_agent: String,
    pace: Duration,
    budget: usize,
    last: Option<Instant>,
    made: usize,
}

impl Network {
    /// The network for one run of the hourly lookups.
    fn for_run(agent: ureq::Agent, user_agent: String) -> Self {
        Self {
            agent,
            user_agent,
            pace: PACE,
            budget: REQUESTS_PER_RUN,
            last: None,
            made: 0,
        }
    }

    /// The network for one look or one choice of a staff member (item 33).
    pub(crate) fn for_look(agent: ureq::Agent, user_agent: String) -> Self {
        Self {
            agent,
            user_agent,
            pace: Duration::ZERO,
            budget: REQUESTS_PER_LOOK,
            last: None,
            made: 0,
        }
    }
}

impl Fetch for Network {
    fn get(&mut self, url: &str, limit: usize) -> Result<Answer, RunStop> {
        if self.made >= self.budget {
            return Err(RunStop::Spent);
        }
        if let Some(wait) = self
            .last
            .and_then(|last| self.pace.checked_sub(last.elapsed()))
        {
            std::thread::sleep(wait);
        }
        self.made += 1;
        self.last = Some(Instant::now());
        let mut answer = self
            .agent
            .get(url)
            .header("User-Agent", &self.user_agent)
            .call()
            .map_err(|_| RunStop::Unreachable)?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(u64::try_from(limit).unwrap_or(u64::MAX))
            .read_to_vec()
            .map_err(|_| RunStop::Unreachable)?;
        Ok(Answer { status, body })
    }
}

/// `Elzevir/{version}`, with the contact when the library set one (item 23).
pub(crate) fn user_agent(contact: Option<&str>) -> String {
    let version = env!("CARGO_PKG_VERSION");
    match contact {
        Some(contact) => format!("Elzevir/{version} ({contact})"),
        None => format!("Elzevir/{version}"),
    }
}

/// What one run did.
#[derive(Default)]
struct Ran {
    looked: usize,
    kept: usize,
    /// The sources that failed, and whether the requests were used (item 23).
    stopped: StoppedSources,
    /// Whether the catalog could not be read or written, which ends the run.
    storage_failed: bool,
}

impl Ran {
    /// Whether nothing more can be asked of any of `sources`.
    fn over(&self, sources: &[OutsideSource]) -> bool {
        self.storage_failed || !sources.iter().any(|source| self.stopped.asks(*source))
    }

    /// How the run ended, for the log.
    fn outcome(&self, sources: &[OutsideSource]) -> &'static str {
        if self.storage_failed {
            "storage"
        } else if self.stopped.spent() {
            "spent"
        } else if self.stopped.reasons().next().is_none() {
            "done"
        } else if self.over(sources) {
            "stopped"
        } else {
            "partial"
        }
    }

    /// The sources that failed and why, as `amazon:refused google:unreachable`.
    fn failures(&self) -> String {
        let failures: Vec<String> = self
            .stopped
            .reasons()
            .map(|(source, stop)| format!("{}:{}", source.as_str(), stop_name(stop)))
            .collect();
        failures.join(" ")
    }
}

/// One run: the lookups by ISBN, then, while Open Library or the Internet Archive is on
/// and still answers, the searches without an ISBN (items 20 to 34).
fn run_once(store: &ElzevirStore, network: &mut dyn Fetch, sources: &[OutsideSource]) -> Ran {
    let mut ran = Ran::default();
    // The Archive takes no ISBN (item 32), so alone it has nothing to look up.
    let by_isbn: Vec<OutsideSource> = sources
        .iter()
        .copied()
        .filter(|source| *source != OutsideSource::InternetArchive)
        .collect();
    let searched: Vec<OutsideSource> = sources
        .iter()
        .copied()
        .filter(|source| {
            matches!(
                source,
                OutsideSource::OpenLibrary | OutsideSource::InternetArchive
            )
        })
        .collect();
    look_ups(store, network, &by_isbn, &mut ran);
    searches(store, network, &searched, &mut ran);
    ran
}

/// The due Instances in Instance order, 50 at a time, until the catalog ends or no source
/// can be asked (items 20 to 27), asking `sources` in their order.
fn look_ups(
    store: &ElzevirStore,
    network: &mut dyn Fetch,
    sources: &[OutsideSource],
    ran: &mut Ran,
) {
    let mut after: Option<InstanceId> = None;
    let mut batch: Vec<(InstanceId, String)> = Vec::with_capacity(LOOKUP_BATCH);
    while !ran.over(sources) {
        let Ok(page) = store.candidates(after, PAGE) else {
            ran.storage_failed = true;
            return;
        };
        let last_page = page.len() < PAGE;
        after = page.last().map(|candidate| candidate.instance).or(after);
        let now = jiff::Timestamp::now();
        batch.extend(
            page.iter()
                .filter_map(|candidate| Some((candidate.instance, candidate.due(now)?))),
        );
        while batch.len() >= LOOKUP_BATCH || (last_page && !batch.is_empty()) {
            if ran.over(sources) {
                return;
            }
            let take = batch.len().min(LOOKUP_BATCH);
            let chunk: Vec<_> = batch.drain(..take).collect();
            let results = look_up(network, sources, &mut ran.stopped, &chunk);
            let looked = results.len();
            let command = CoverCommand::Looked {
                results,
                at: jiff::Timestamp::now(),
            };
            if looked > 0 && !keep(store, command, looked, ran) {
                return;
            }
        }
        if last_page {
            return;
        }
    }
}

/// The due Instances without an ISBN in Instance order, each searched in `sources`, kept
/// 50 at a time, until the catalog ends or no source can be asked (items 30 to 34).
fn searches(
    store: &ElzevirStore,
    network: &mut dyn Fetch,
    sources: &[OutsideSource],
    ran: &mut Ran,
) {
    let mut after: Option<InstanceId> = None;
    let mut results: Vec<Searched> = Vec::with_capacity(LOOKUP_BATCH);
    while !ran.over(sources) {
        let Ok(page) = store.search_candidates(after, PAGE) else {
            ran.storage_failed = true;
            return;
        };
        let last_page = page.len() < PAGE;
        after = page.last().map(|candidate| candidate.instance).or(after);
        let now = jiff::Timestamp::now();
        for candidate in &page {
            if ran.over(sources) {
                break;
            }
            let Some(key) = candidate.due(now) else {
                continue;
            };
            if let Some(outcome) = search(network, sources, &mut ran.stopped, &key) {
                results.push(Searched {
                    instance: candidate.instance,
                    fingerprint: key.fingerprint(),
                    found: outcome.found,
                    partial: outcome.partial,
                });
            }
            if results.len() >= LOOKUP_BATCH && !keep_searches(store, &mut results, ran) {
                return;
            }
        }
        if last_page {
            break;
        }
    }
    keep_searches(store, &mut results, ran);
}

/// Keeps `results` and empties it; `false` when they could not be kept, which ends the
/// run.
fn keep_searches(store: &ElzevirStore, results: &mut Vec<Searched>, ran: &mut Ran) -> bool {
    if results.is_empty() {
        return true;
    }
    let looked = results.len();
    let command = CoverCommand::Searched {
        results: std::mem::take(results),
        at: jiff::Timestamp::now(),
    };
    keep(store, command, looked, ran)
}

/// Runs `command`, which keeps what was found for `looked` Instances, and counts them;
/// `false` when it could not be kept, which ends the run.
fn keep(store: &ElzevirStore, command: CoverCommand, looked: usize, ran: &mut Ran) -> bool {
    if let Ok(Ok(WriteOutput::Cover(CoverOutput::Looked { kept }))) = store
        .submit(WriteCommand::Cover(command))
        .map(elzevir_store::Pending::wait)
    {
        ran.looked += looked;
        ran.kept += kept;
        true
    } else {
        ran.storage_failed = true;
        false
    }
}

const fn stop_name(stop: RunStop) -> &'static str {
    match stop {
        RunStop::Spent => "spent",
        RunStop::Refused => "refused",
        RunStop::Unreachable => "unreachable",
        RunStop::Unreadable => "unreadable",
    }
}

/// Runs the lookups every hour until shutdown; nothing when no source is on (edge case 16).
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    settings: CoverSettings,
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    if settings.sources.is_empty() {
        return;
    }
    let Ok(agent) = crate::http_client::secure_agent(5, TIMEOUT) else {
        crate::logging::covers_looked(&instance, 0, 0, "stopped", "");
        return;
    };
    let user_agent = user_agent(settings.contact.as_deref());
    let mut wait = FIRST;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        wait = EVERY;
        let store = Arc::clone(&store);
        let mut network = Network::for_run(agent.clone(), user_agent.clone());
        let sources = settings.sources.clone();
        let ran = tokio::task::spawn_blocking(move || {
            let ran = run_once(&store, &mut network, &sources);
            let outcome = ran.outcome(&sources);
            (ran, outcome)
        })
        .await;
        if let Ok((ran, outcome)) = ran {
            crate::logging::covers_looked(
                &instance,
                u64::try_from(ran.looked).unwrap_or(u64::MAX),
                u64::try_from(ran.kept).unwrap_or(u64::MAX),
                outcome,
                &ran.failures(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_name_the_program_and_the_contact() {
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(user_agent(None), format!("Elzevir/{version}"));
        assert_eq!(
            user_agent(Some("bib@example.org")),
            format!("Elzevir/{version} (bib@example.org)")
        );
    }

    /// A network where Open Library is down, Google Books has the first ISBN and Amazon
    /// has a cover for none.
    struct OpenLibraryDown {
        asked: Vec<String>,
    }

    impl Fetch for OpenLibraryDown {
        fn get(&mut self, url: &str, _limit: usize) -> Result<Answer, RunStop> {
            self.asked.push(url.to_owned());
            let body: &[u8] = if url.contains("openlibrary.org") {
                return Err(RunStop::Unreachable);
            } else if url.contains("books?bibkeys") {
                br#"x = {"ISBN:0306406152": {"thumbnail_url":
                    "https://books.google.com/books/content?id=Fict10n&img=1&zoom=5"}};"#
            } else {
                b"GIF89a"
            };
            Ok(Answer {
                status: 200,
                body: body.to_vec(),
            })
        }
    }

    #[test]
    fn a_run_goes_on_with_the_other_sources_when_one_is_down() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        let isbn = i64::from(elzevir_domain::catalog::IdentifierKind::Isbn.code());
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO works (id, title) VALUES (1, 'A fictional novel');
                 INSERT INTO instances (id, work_id, title)
                     VALUES (1, 1, 'A fictional novel'), (2, 1, 'A fictional novel');
                 INSERT INTO instance_identifiers (instance_id, position, kind, value)
                     VALUES (1, 1, {isbn}, '0306406152'), (2, 1, {isbn}, '8571647593');"
            ))
            .unwrap();
        let mut network = OpenLibraryDown { asked: Vec::new() };
        let ran = run_once(&store, &mut network, &OutsideSource::ALL);
        assert_eq!((ran.looked, ran.kept), (2, 1));
        assert_eq!(ran.outcome(&OutsideSource::ALL), "partial");
        assert_eq!(ran.failures(), "open_library:unreachable");
        // Both were asked for what they can give, so the second waits for the next day.
        let asked = network.asked.len();
        let again = run_once(&store, &mut network, &OutsideSource::ALL);
        assert_eq!(again.looked, 0);
        assert_eq!(network.asked.len(), asked);
    }
}
