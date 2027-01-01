// SPDX-License-Identifier: GPL-3.0-or-later
//! Publishes the library on the internet, with the server's own HTTPS
//! (docs/specs/operations/publishing.md) or through a tunnel in the library's own account
//! (docs/specs/operations/tunnel.md).

mod authority;
mod keys;
pub(crate) mod listener;
mod settings;
mod store;
#[cfg(test)]
mod tests;
mod tunnel;
mod visitor;

pub(crate) use settings::{Refusal, Settings, Via};
pub(crate) use tunnel::Token;

use crate::{access_config::StaffMode, logging, shutdown};
use keys::{Keys, Validity};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use store::{Attempts, Store};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot, watch},
};

/// Waits after each failure in a row, in seconds; the last one repeats.
const WAITS: [i64; 5] = [5 * 60, 20 * 60, 60 * 60, 4 * 60 * 60, 12 * 60 * 60];
/// The place in [`WAITS`] of the shortest wait after too many requests.
const TOO_MANY: usize = 3;
/// Attempts in an hour; the authority refuses after five failures.
const HOURLY: usize = 4;
const HOUR: i64 = 60 * 60;
/// How often the server asks the authority when to renew.
const ASK_RENEWAL: i64 = 12 * HOUR;
/// How often a port that is in use is tried again.
const PORT_RETRY: Duration = Duration::from_mins(1);

/// Where the publication stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    #[default]
    Off,
    Obtaining,
    Published,
    Waiting,
    PortBusy,
    PortRefused,
}

/// What stopped the last attempt, in the terms of what the operator can fix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Problem {
    /// The name does not lead to any address yet.
    NameNotFound,
    /// The authority's visit did not arrive.
    NotReached,
    /// Something else answered at the name.
    AnotherAnswer,
    /// The name's owner allows only other authorities.
    NameForbids,
    /// The authority does not certify this name.
    NameRefused,
    /// Too many requests.
    TooMany,
    /// The authority could not be reached from here.
    NoAuthority,
    /// Any other refusal.
    Refused,
    /// The certificate could not be kept on this computer.
    CannotSave,
    /// `publication.toml` cannot be read.
    Damaged,
    /// Cloudflare's program is missing from this computer, or was changed.
    NoConnector,
    /// Cloudflare does not know the code of the tunnel.
    TokenRefused,
    /// Cloudflare could not be reached from here.
    NoTunnel,
    /// The name does not lead through the tunnel to the port of this library.
    WrongRoute,
    /// The tunnel works, but the visit to the address did not end here.
    NotConfirmed,
}

/// What the panel and the command line show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct View {
    pub(crate) settings: Option<Settings>,
    pub(crate) phase: Phase,
    pub(crate) problem: Option<Problem>,
    /// When the server tries again, in seconds since the epoch.
    pub(crate) next: Option<i64>,
    /// End of the validity of the certificate in use.
    pub(crate) until: Option<i64>,
    /// Version of Cloudflare's program, once it ran.
    #[serde(default)]
    pub(crate) connector: Option<String>,
}

enum Ask {
    /// Publish as asked, with the code of a new tunnel, or stop publishing.
    Change(Option<Settings>, Option<Token>),
    /// Try again now.
    Retry,
    /// Stop using Cloudflare's program for a moment, so that it can be replaced.
    Release,
}

type Request = (Ask, oneshot::Sender<Result<(), String>>);

/// Reaches the publication from the administrative channel.
#[derive(Clone)]
pub(crate) struct Client {
    asks: mpsc::Sender<Request>,
    view: watch::Receiver<View>,
}

impl Client {
    pub(crate) fn view(&self) -> View {
        self.view.borrow().clone()
    }

    async fn ask(&self, ask: Ask) -> Result<View, String> {
        let (answer, answered) = oneshot::channel();
        let gone = || "the publication is not running".to_owned();
        self.asks.send((ask, answer)).await.map_err(|_| gone())?;
        answered.await.map_err(|_| gone())??;
        Ok(self.view())
    }

    pub(crate) async fn change(
        &self,
        settings: Option<Settings>,
        token: Option<Token>,
    ) -> Result<View, String> {
        self.ask(Ask::Change(settings, token)).await
    }

    pub(crate) async fn release(&self) -> Result<View, String> {
        self.ask(Ask::Release).await
    }

    pub(crate) async fn retry(&self) -> Result<View, String> {
        self.ask(Ask::Retry).await
    }
}

/// Times that a test shortens.
#[derive(Clone, Copy)]
struct Pace {
    limits: listener::Limits,
    tick: Duration,
    link: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            limits: listener::Limits::default(),
            tick: Duration::from_secs(5),
            link: Duration::from_secs(2),
        }
    }
}

/// The task that owns the publication while the server runs.
pub(crate) struct Publisher {
    data: PathBuf,
    staff: StaffMode,
    app: axum::Router,
    instance: String,
    store: Store,
    asks: mpsc::Receiver<Request>,
    view: watch::Sender<View>,
    pace: Pace,
}

/// Whether what is published in `data` still holds with the staff area served this way.
pub(crate) fn allows(data: &std::path::Path, staff: &StaffMode) -> bool {
    settings::load(data, staff).is_ok()
}

/// Leaves a publication in `data`, as if an operator had confirmed it.
#[cfg(test)]
pub(crate) fn publish_for_test(data: &std::path::Path, chosen: &Settings) {
    assert!(settings::save(data, Some(chosen)).is_ok());
}

/// Prepares the publication of `app`; nothing listens until [`Publisher::run`].
pub(crate) fn prepare(
    data: PathBuf,
    staff: StaffMode,
    app: axum::Router,
    instance: String,
) -> (Publisher, Client) {
    let (asks, received) = mpsc::channel(4);
    let (view, seen) = watch::channel(View::default());
    let publisher = Publisher {
        store: Store::new(&data),
        data,
        staff,
        app,
        instance,
        asks: received,
        view,
        pace: Pace::default(),
    };
    (publisher, Client { asks, view: seen })
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// How a publication ended.
enum End {
    /// The server is stopping.
    Stopped,
    /// The operator changed it; the new choice is already kept.
    Changed(Option<Settings>),
}

impl Publisher {
    /// Publishes while the server runs. A failure here never ends the local server.
    pub(crate) async fn run(mut self, stop: watch::Receiver<bool>) {
        let loaded = settings::load(&self.data, &self.staff);
        if loaded.is_err() {
            self.show(|view| {
                view.phase = Phase::Waiting;
                view.problem = Some(Problem::Damaged);
            });
        }
        let mut chosen = loaded.unwrap_or_default();
        // A choice the operator has just made does not wait for the attempts of the last one.
        let mut asked = false;
        loop {
            let end = match chosen.take() {
                Some(settings) => self.publish((settings, asked), stop.clone()).await,
                None => self.idle(stop.clone()).await,
            };
            match end {
                End::Stopped => return,
                End::Changed(next) => {
                    self.view.send_replace(View {
                        phase: if next.is_some() {
                            Phase::Obtaining
                        } else {
                            Phase::Off
                        },
                        settings: next.clone(),
                        ..View::default()
                    });
                    chosen = next;
                    asked = true;
                }
            }
        }
    }

    fn show(&self, change: impl FnOnce(&mut View)) {
        self.view.send_modify(change);
    }

    /// Keeps a change the operator asked for, before it takes effect.
    fn keep(&self, settings: Option<&Settings>, token: Option<&Token>) -> Result<(), String> {
        let folder = tunnel::Folder::new(&self.data);
        let tunnel = settings.is_some_and(|settings| settings.via == Via::Tunnel);
        if tunnel {
            folder.keep(token)?;
        }
        settings::save(&self.data, settings)?;
        if tunnel { Ok(()) } else { folder.forget() }
    }

    /// Takes the next request; it ends the publication in force when it changes the choice.
    fn decide(&self, (ask, answer): Request) -> Option<End> {
        let (result, changed) = match ask {
            Ask::Retry => (Err("nothing is published".to_owned()), None),
            // Nothing here uses the program.
            Ask::Release => (Ok(()), None),
            Ask::Change(settings, token) => {
                let checked = settings
                    .map(|mut settings| settings.validate(&self.staff).map(|()| settings))
                    .transpose()
                    .map_err(|error| error.to_string());
                let kept = checked.and_then(|settings| {
                    self.keep(settings.as_ref(), token.as_ref())
                        .map(|()| settings)
                });
                match kept {
                    Ok(settings) => (Ok(()), Some(settings)),
                    Err(error) => (Err(error), None),
                }
            }
        };
        if let Some(settings) = &changed {
            // The answer carries the new state, not the one being replaced.
            self.show(|view| {
                view.settings.clone_from(settings);
                view.phase = if settings.is_some() {
                    Phase::Obtaining
                } else {
                    Phase::Off
                };
                view.problem = None;
            });
        }
        // Whoever asked may have given up waiting.
        drop(answer.send(result));
        changed.map(End::Changed)
    }

    async fn idle(&mut self, stop: watch::Receiver<bool>) -> End {
        let stopped = shutdown::wait(stop);
        tokio::pin!(stopped);
        loop {
            tokio::select! {
                () = &mut stopped => return End::Stopped,
                Some(request) = self.asks.recv() => {
                    if let Some(end) = self.decide(request) {
                        return end;
                    }
                }
            }
        }
    }

    /// Opens the port, trying again while another program holds it.
    async fn open(
        &mut self,
        (port, via): (u16, Via),
        stop: watch::Receiver<bool>,
    ) -> Result<Vec<TcpListener>, End> {
        loop {
            let error = match listener::open(port, via).await {
                Ok(listeners) => return Ok(listeners),
                Err(error) => error,
            };
            self.show(|view| {
                view.phase = if error.kind() == std::io::ErrorKind::PermissionDenied {
                    Phase::PortRefused
                } else {
                    Phase::PortBusy
                };
            });
            let again = tokio::time::sleep(PORT_RETRY);
            let stopped = shutdown::wait(stop.clone());
            tokio::pin!(again, stopped);
            loop {
                tokio::select! {
                    () = &mut stopped => return Err(End::Stopped),
                    () = &mut again => break,
                    Some(request) = self.asks.recv() => match request {
                        (Ask::Retry, answer) => {
                            drop(answer.send(Ok(())));
                            break;
                        }
                        request => if let Some(end) = self.decide(request) {
                            return Err(end);
                        }
                    }
                }
            }
        }
    }

    async fn publish(
        &mut self,
        (settings, asked): (Settings, bool),
        stop: watch::Receiver<bool>,
    ) -> End {
        self.show(|view| {
            *view = View {
                settings: Some(settings.clone()),
                phase: Phase::Obtaining,
                ..View::default()
            };
        });
        let listeners = match self.open((settings.port, settings.via), stop.clone()).await {
            Ok(listeners) => listeners,
            Err(end) => return end,
        };
        match settings.via {
            Via::Direct => self.direct((&settings, asked), listeners, stop).await,
            Via::Tunnel => self.tunnel(&settings, listeners, stop).await,
        }
    }

    /// The application as the internet may see it, whatever the way.
    fn public(&self, settings: &Settings, names: &[String]) -> axum::Router {
        elzevir_web::restrict_access(
            elzevir_web::encrypted_access(self.app.clone(), names),
            policy(settings, &self.staff),
        )
    }

    /// Ends a listener: visits in progress have a moment, for a change as for a stop.
    async fn close(
        &self,
        closing: &watch::Sender<bool>,
        server: tokio::task::JoinHandle<std::io::Result<()>>,
    ) {
        closing.send_replace(true);
        let abort = server.abort_handle();
        if tokio::time::timeout(Duration::from_secs(10), server)
            .await
            .is_err()
        {
            abort.abort();
        }
        logging::emit(&self.instance, logging::Event::PublicationStopped);
    }

    async fn direct(
        &mut self,
        (settings, asked): (&Settings, bool),
        listeners: Vec<TcpListener>,
        stop: watch::Receiver<bool>,
    ) -> End {
        let keys = Arc::new(Keys::default());
        let names = settings.names(&self.staff);
        let incoming = keys::server_config(Arc::clone(&keys)).and_then(|config| {
            listener::Incoming::new(listeners, &config, self.pace.limits)
                .map_err(|_| "cannot listen for visits".to_owned())
        });
        let Ok(incoming) = incoming else {
            self.show(|view| view.phase = Phase::PortBusy);
            return self.idle(stop).await;
        };
        let (closing, closed) = watch::channel(false);
        let router = self
            .public(settings, &names)
            .layer(axum::middleware::map_response(only_https))
            .layer(axum::middleware::map_request(known_peer));
        let server = axum::serve(
            incoming,
            router.into_make_service_with_connect_info::<listener::Peer>(),
        )
        .with_graceful_shutdown(shutdown::wait(closed))
        .into_future();
        logging::emit(&self.instance, logging::Event::PublicationStarted);
        let server = tokio::spawn(server);
        let end = self.certify((settings, asked), &names, &keys, stop).await;
        self.close(&closing, server).await;
        end
    }

    /// Answers the visits that Cloudflare's program brings, and keeps it running.
    async fn tunnel(
        &mut self,
        settings: &Settings,
        listeners: Vec<TcpListener>,
        stop: watch::Receiver<bool>,
    ) -> End {
        let names = settings.names(&self.staff);
        let (Some(listener), Ok(proof)) = (listeners.into_iter().next(), visitor::Proof::new())
        else {
            self.show(|view| view.phase = Phase::PortBusy);
            return self.idle(stop).await;
        };
        let (closing, closed) = watch::channel(false);
        let router = self
            .public(settings, &names)
            .layer(axum::middleware::from_fn_with_state(
                visitor::Visits::new(&names, proof.clone()),
                visitor::receive,
            ));
        let server = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown::wait(closed))
        .into_future();
        logging::emit(&self.instance, logging::Event::PublicationStarted);
        let server = tokio::spawn(server);
        let mut link = tunnel::Link::new(
            tunnel::Folder::new(&self.data),
            settings.name.clone(),
            proof,
        );
        let end = self.connect(&mut link, stop).await;
        link.stop().await;
        self.close(&closing, server).await;
        end
    }

    /// Keeps the tunnel until the publication changes or the server stops.
    async fn connect(&mut self, link: &mut tunnel::Link, stop: watch::Receiver<bool>) -> End {
        let stopped = shutdown::wait(stop);
        tokio::pin!(stopped);
        let mut tick = tokio::time::interval(self.pace.link);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            self.show(|view| link.describe(view, now()));
            tokio::select! {
                () = &mut stopped => return End::Stopped,
                Some(request) = self.asks.recv() => match request {
                    (Ask::Retry, answer) => {
                        link.restart().await;
                        self.show(|view| link.describe(view, now()));
                        drop(answer.send(Ok(())));
                        tick.reset_immediately();
                    }
                    (Ask::Release, answer) => {
                        link.release(now()).await;
                        drop(answer.send(Ok(())));
                    }
                    request => if let Some(end) = self.decide(request) {
                        return end;
                    }
                },
                _ = tick.tick() => link.step(now()).await,
            }
        }
    }

    /// Obtains and renews the certificate until the publication changes or the server stops.
    async fn certify(
        &mut self,
        (settings, asked): (&Settings, bool),
        names: &[String],
        keys: &Arc<Keys>,
        stop: watch::Receiver<bool>,
    ) -> End {
        let mut progress = Progress::resume(&self.store, settings, names, keys);
        if asked {
            // With no attempt left in this hour, the wait goes on and is shown.
            drop(progress.hurry(now()));
        }
        let stopped = shutdown::wait(stop);
        tokio::pin!(stopped);
        let mut tick = tokio::time::interval(self.pace.tick);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            self.show(|view| progress.describe(view));
            tokio::select! {
                () = &mut stopped => return End::Stopped,
                Some(request) = self.asks.recv() => match request {
                    (Ask::Retry, answer) => {
                        drop(answer.send(progress.hurry(now())));
                        tick.reset_immediately();
                    }
                    request => if let Some(end) = self.decide(request) {
                        return end;
                    }
                },
                _ = tick.tick() => {
                    if progress.due(now()) {
                        if progress.validity.is_none() {
                            self.show(|view| view.phase = Phase::Obtaining);
                        }
                        // A change or a stop does not wait for the authority.
                        let attempt = progress.attempt(&self.store, settings, names, keys);
                        tokio::pin!(attempt);
                        let interrupted = loop {
                            tokio::select! {
                                renewed = &mut attempt => {
                                    logging::emit(&self.instance, if renewed {
                                        logging::Event::CertificateObtained
                                    } else {
                                        logging::Event::CertificateFailed
                                    });
                                    break None;
                                }
                                () = &mut stopped => break Some(End::Stopped),
                                Some(request) = self.asks.recv() => match request {
                                    (Ask::Retry, answer) => drop(answer.send(Ok(()))),
                                    request => if let Some(end) = self.decide(request) {
                                        break Some(end);
                                    }
                                }
                            }
                        };
                        if let Some(end) = interrupted {
                            return end;
                        }
                    } else {
                        progress.ask_renewal(&self.store, settings, now()).await;
                    }
                }
            }
        }
    }
}

/// What the internet may reach (docs/specs/operations/publishing.md, §1, item 5).
fn policy(settings: &Settings, staff: &StaffMode) -> elzevir_web::AccessPolicy {
    let public = SocketAddr::from(([0, 0, 0, 0], 443));
    let chosen = match staff {
        _ if !settings.staff => None,
        StaffMode::SameAddress {} | StaffMode::EncryptedNetwork { .. } => {
            Some(elzevir_web::AccessPolicy::default())
        }
        StaffMode::Hostname {
            catalog_host,
            staff_host,
        } => elzevir_web::AccessPolicy::hostnames(catalog_host, staff_host)
            .ok()
            .map(|policy| policy.with_listener_addresses(public, public)),
        StaffMode::SeparateListener { .. } => None,
    };
    chosen.unwrap_or_else(elzevir_web::AccessPolicy::catalog_only)
}

/// Gives the application the visitor's address in the form of the other listeners.
pub(crate) async fn known_peer(mut request: axum::extract::Request) -> axum::extract::Request {
    use axum::extract::ConnectInfo;
    if let Some(ConnectInfo(listener::Peer(address))) = request
        .extensions_mut()
        .remove::<ConnectInfo<listener::Peer>>()
    {
        request.extensions_mut().insert(ConnectInfo(address));
    }
    request
}

/// Asks the browser to open this name by HTTPS alone from now on, so that a later visit typed
/// without `https://` never leaves unencrypted. Thirty days, renewed at each visit: a library
/// that gives its name to a site without HTTPS is not locked out for long.
async fn only_https(mut response: axum::response::Response) -> axum::response::Response {
    response.headers_mut().insert(
        axum::http::header::STRICT_TRANSPORT_SECURITY,
        axum::http::HeaderValue::from_static("max-age=2592000"),
    );
    response
}

/// The certificate in use and the attempts for the next one.
struct Progress {
    attempts: Attempts,
    validity: Option<Validity>,
    renewal: Option<i64>,
    asked: Option<i64>,
}

impl Progress {
    fn resume(store: &Store, settings: &Settings, names: &[String], keys: &Keys) -> Self {
        let saved = store.certificate().filter(|certificate| {
            certificate.names == names && certificate.directory == settings.directory()
        });
        let validity = keys
            .install(saved.as_ref())
            .ok()
            .flatten()
            .filter(|validity| validity.until > now());
        if validity.is_none() {
            // An expired or damaged certificate only frightens the visitor.
            drop(keys.install(None));
        }
        let mut attempts = store.attempts();
        if attempts.names != names || attempts.directory != settings.directory() {
            attempts = Attempts {
                names: names.to_vec(),
                directory: settings.directory().to_owned(),
                ..Attempts::default()
            };
        }
        Self {
            attempts,
            renewal: validity.as_ref().map(Validity::default_renewal),
            validity,
            asked: None,
        }
    }

    fn describe(&self, view: &mut View) {
        view.phase = match (&self.validity, self.attempts.problem) {
            (Some(_), _) => Phase::Published,
            (None, Some(_)) => Phase::Waiting,
            (None, None) => Phase::Obtaining,
        };
        view.problem = self.attempts.problem;
        view.next = self.attempts.next;
        view.until = self.validity.as_ref().map(|validity| validity.until);
    }

    /// Whether the next certificate should be asked for now.
    fn due(&self, now: i64) -> bool {
        // A clock that went back does not hold an attempt longer than its own wait.
        let waiting = self.attempts.next.is_some_and(|next| {
            now < next && next - now <= WAITS.iter().copied().max().unwrap_or(0)
        });
        !waiting && self.renewal.is_none_or(|renewal| now >= renewal)
    }

    /// Brings the next attempt forward at the operator's request.
    fn hurry(&mut self, now: i64) -> Result<(), String> {
        if self.attempts.problem.is_none() {
            return Ok(());
        }
        self.forget_old(now);
        if self.attempts.recent.len() >= HOURLY {
            return Err("too many attempts in the last hour".to_owned());
        }
        self.attempts.next = None;
        self.attempts.problem = None;
        Ok(())
    }

    fn forget_old(&mut self, now: i64) {
        self.attempts
            .recent
            .retain(|at| (0..HOUR).contains(&now.saturating_sub(*at)));
    }

    fn failed(&mut self, now: i64, problem: Problem) {
        let place = usize::try_from(self.attempts.failures).unwrap_or(usize::MAX);
        let place = if problem == Problem::TooMany {
            place.max(TOO_MANY)
        } else {
            place
        };
        let wait = WAITS.get(place).or(WAITS.last()).copied().unwrap_or(HOUR);
        self.attempts.failures = self.attempts.failures.saturating_add(1);
        self.attempts.next = Some(now.saturating_add(wait));
        self.attempts.problem = Some(problem);
    }

    /// Asks for a certificate once, and puts it in use.
    async fn attempt(
        &mut self,
        store: &Store,
        settings: &Settings,
        names: &[String],
        keys: &Keys,
    ) -> bool {
        let result = self.request(store, settings, names, keys).await;
        let renewed = match result {
            Ok(validity) => {
                self.renewal = Some(validity.default_renewal());
                self.validity = Some(validity);
                self.asked = None;
                self.attempts.failures = 0;
                self.attempts.next = None;
                self.attempts.problem = None;
                true
            }
            Err(problem) => {
                self.failed(now(), problem);
                false
            }
        };
        // Without this record a restart only asks again earlier.
        drop(store.save_attempts(&self.attempts));
        renewed
    }

    async fn request(
        &mut self,
        store: &Store,
        settings: &Settings,
        names: &[String],
        keys: &Keys,
    ) -> Result<Validity, Problem> {
        // Another authority may answer for names that only its own network knows.
        if settings.authority.is_none() {
            for name in names {
                let found = tokio::net::lookup_host((name.as_str(), 443)).await;
                if !found.is_ok_and(|mut addresses| addresses.next().is_some()) {
                    return Err(Problem::NameNotFound);
                }
            }
        }
        self.forget_old(now());
        self.attempts.recent.push(now());
        // Kept before the request, so that a crash loop cannot spend every attempt.
        store
            .save_attempts(&self.attempts)
            .map_err(|_| Problem::CannotSave)?;
        let replaced = self
            .validity
            .as_ref()
            .and_then(|validity| validity.identifier.clone());
        let certificate =
            authority::obtain(store, settings, names, keys, replaced.as_ref()).await?;
        store
            .save_certificate(&certificate)
            .map_err(|_| Problem::CannotSave)?;
        keys.install(Some(&certificate))
            .ok()
            .flatten()
            .ok_or(Problem::Refused)
    }

    /// Learns from the authority when to renew, twice a day.
    async fn ask_renewal(&mut self, store: &Store, settings: &Settings, now: i64) {
        let Some(validity) = &self.validity else {
            return;
        };
        if self
            .asked
            .is_some_and(|asked| (0..ASK_RENEWAL).contains(&now.saturating_sub(asked)))
        {
            return;
        }
        self.asked = Some(now);
        if let Some(suggested) = authority::suggested_renewal(store, settings, validity).await {
            self.renewal = Some(suggested.min(validity.latest_renewal()));
        }
    }
}
