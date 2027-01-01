// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff and patron sessions, held in memory. A restart signs everyone out; persisting
//! sessions comes with the institution lifecycle work (open on demand, close when idle).

pub(crate) mod capture;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use std::collections::BTreeSet;

use elzevir_app::desk_exceptions::Authorizer;
use elzevir_app::sign_in_providers::{ProviderId, SESSION_AT_MOST};
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_app::staff_preferences::{ListView, ListViews, Preferences};
use elzevir_domain::language::Language;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;

use crate::after_post::Kept;
use crate::assistant::Talk;
use crate::security::{random_token, tokens_match};
use crate::undo_checkout::LentNow;

/// Active sessions of one kind, keyed by an unguessable id stored in a cookie.
pub struct SessionStore<T> {
    active: Mutex<HashMap<String, Session<T>>>,
    /// Milliseconds without requests that end a session.
    idle: AtomicU64,
    /// The longest a session lasts, used or not; `None` while use keeps it open.
    longest: Option<Duration>,
}

/// The staff's sessions.
pub type Sessions = SessionStore<StaffIdentity>;

type PendingCorrection = Option<(String, Vec<elzevir_app::batch::identifiers::Correction>)>;

/// An author table comparison awaiting publication (docs/specs/catalog/call-number.md,
/// section 19). Only the server holds the reviewed mapping and provenance: the
/// publication request resends the file bytes alone.
pub(crate) struct HeldReview {
    /// One-use token that names this comparison in the publication request.
    pub(crate) token: String,
    /// Fingerprint of the reviewed bytes, baseline, provenance and profile impact.
    pub(crate) review: elzevir_app::call_number::preview::Review,
    /// The parsing choices and destination section that were reviewed.
    pub(crate) mapping: elzevir_app::call_number::preview::Mapping,
    /// Declared source of the reviewed publication.
    pub(crate) source: String,
    /// Declared edition of the reviewed publication.
    pub(crate) edition: String,
    /// Declared notation system of the reviewed publication.
    pub(crate) system: Option<elzevir_app::call_number::System>,
    /// After this instant the comparison must be made again.
    pub(crate) until: Instant,
}

type PendingReview = Option<Box<HeldReview>>;

/// How many answers wait for their page in one session: one for each tab in use at once,
/// and an answer whose page never came gives way to newer ones.
const KEPT_ANSWERS: usize = 8;

/// The institution's sign-in that opened a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenedBy {
    pub(crate) provider: ProviderId,
    /// Where the provider ends its own session, when leaving Elzevir is leaving it too.
    pub(crate) leaves_at: Option<String>,
}

/// What the person of a session, or somebody beside them, proved again at the institution's
/// sign-in, for one act (docs/specs/operations/institutional-login.md, items 36 to 38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProvedAgain {
    /// The patron, to download their data.
    Download,
    /// The patron, to ask for the erasure of their data.
    Erasure,
    /// Who authorizes the next desk exception of the session.
    Exception(Authorizer),
}

/// How long it waits for the act.
pub(crate) const PROVED_AGAIN_LASTS: Duration = Duration::from_mins(5);

struct Session<T> {
    identity: T,
    csrf: String,
    /// The staff session's active branch, once chosen; patron sessions have none.
    branch: Option<i64>,
    /// The provider of the institution's sign-in that opened it; `None` for a password.
    provider: Option<OpenedBy>,
    /// The provider the person signed in to for an act, in a session of a password.
    also_signed_in: Option<OpenedBy>,
    /// What was proved again and waits for its act, once, until this moment.
    proved_again: Option<(ProvedAgain, Instant)>,
    /// How the staff account likes its interface; the standard for patron sessions.
    preferences: Preferences,
    /// How it sees each list it changed (account-preferences.md, item 20).
    lists: ListViews,
    /// The patron being served, for a staff session with a service in progress. It is kept
    /// here alone: the browser never receives it.
    serving: Option<Service>,
    /// The last patrons it opened, the latest first, while the library keeps any
    /// (docs/specs/circulation/lgpd.md, items 66 to 69). Kept here alone, as the one above.
    opened: Vec<PatronId>,
    /// The due date kept for the readings of that service (checkout.md, item 35).
    kept_due: Option<Date>,
    /// What was lent in that service, to undo it (checkout.md, item 44).
    lent: Vec<LentNow>,
    started: Instant,
    last_seen: Instant,
    /// What operations left for the pages they send the browser to, by page.
    answers: Vec<(String, Kept)>,
    capture: Option<Box<capture::Held>>,
    correction: PendingCorrection,
    author_review: PendingReview,
    capture_generation: u64,
    reading: Option<capture::Reading>,
    /// The conversation with the assistant, which is never stored.
    talk: Option<Arc<Talk>>,
}

impl<T> Session<T> {
    fn opened_by(&self, provider: ProviderId) -> bool {
        let opened_by = self.provider.as_ref();
        opened_by.is_some_and(|one| one.provider == provider)
    }

    /// Whether `patron` is the one being served.
    fn serves(&self, patron: PatronId) -> bool {
        self.serving.is_some_and(|service| service.patron == patron)
    }
}

/// A service in progress (interface §24.4, item 5).
#[derive(Clone, Copy)]
struct Service {
    patron: PatronId,
    /// How long it lasts without any request of the session: shorter than the session,
    /// because it points at a patron. The library's choice when the service began
    /// (docs/specs/operations/policy-choices.md, item 32).
    idle: Duration,
}

/// A live session as seen by a request.
#[derive(Debug, Clone)]
pub(crate) struct Live<T> {
    pub(crate) identity: T,
    pub(crate) csrf: String,
    /// The active branch the session chose or started at (docs/specs/operations/
    /// staff-profiles.md, items 50 to 55); `None` until it has one, when the first branch
    /// stands in.
    pub(crate) branch: Option<i64>,
    /// The desk its browser says it is at (docs/specs/circulation/branch-desks.md, item 5);
    /// it may be of another branch, or no longer exist.
    pub(crate) desk: Option<elzevir_app::branch_desks::BranchDeskId>,
    /// How the account likes its interface
    /// (docs/specs/interface/account-preferences.md, item 4).
    pub(crate) preferences: Preferences,
    /// How it sees each list it changed (the same specification, item 20).
    pub(crate) lists: ListViews,
    /// The patron being served (interface §24.4, item 5). No page may show it outside the
    /// patron's own record.
    pub(crate) serving: Option<PatronId>,
    /// The due date kept for the readings of that service.
    pub(crate) kept_due: Option<Date>,
}

/// A live staff session.
pub(crate) type ActiveSession = Live<StaffIdentity>;

fn milliseconds(idle: Duration) -> u64 {
    u64::try_from(idle.as_millis()).unwrap_or(u64::MAX)
}

impl<T: Clone> SessionStore<T> {
    /// Sessions expire after `idle` without requests.
    #[must_use]
    pub fn new(idle: Duration) -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            idle: AtomicU64::new(milliseconds(idle)),
            longest: None,
        }
    }

    /// The same sessions, none of which lasts more than `longest`, however much it is used.
    #[must_use]
    pub(crate) fn at_most(self, longest: Duration) -> Self {
        Self {
            longest: Some(longest),
            ..self
        }
    }

    /// Whether `session` still stands at `now`.
    fn stands(&self, session: &Session<T>, now: Instant) -> bool {
        // Whoever left the institution stops entering here (institutional-login.md, item 22).
        let of_provider = session.provider.as_ref().map(|_| SESSION_AT_MOST);
        let lasted = now.saturating_duration_since(session.started);
        now.saturating_duration_since(session.last_seen) < self.idle()
            && self.longest.is_none_or(|longest| lasted < longest)
            && of_provider.is_none_or(|longest| lasted < longest)
    }

    /// Changes how long a session lasts without requests, the open ones included.
    pub(crate) fn last_for(&self, idle: Duration) {
        self.idle.store(milliseconds(idle), Ordering::Relaxed);
    }

    fn idle(&self) -> Duration {
        Duration::from_millis(self.idle.load(Ordering::Relaxed))
    }

    /// Starts a session and returns its id.
    pub(crate) fn start(&self, identity: T) -> Result<String, getrandom::Error> {
        self.start_at(identity, None)
    }

    /// Starts a session at `branch` and returns its id.
    pub(crate) fn start_at(
        &self,
        identity: T,
        branch: Option<i64>,
    ) -> Result<String, getrandom::Error> {
        self.start_by(identity, branch, None)
    }

    /// Starts a session at `branch`, opened by `provider` when it is not by a password, and
    /// returns its id.
    pub(crate) fn start_by(
        &self,
        identity: T,
        branch: Option<i64>,
        provider: Option<OpenedBy>,
    ) -> Result<String, getrandom::Error> {
        let id = random_token()?;
        let csrf = random_token()?;
        let mut active = self.lock();
        let now = Instant::now();
        active.retain(|_, session| self.stands(session, now));
        active.insert(
            id.clone(),
            Session {
                identity,
                csrf,
                branch,
                provider,
                also_signed_in: None,
                proved_again: None,
                preferences: Preferences::default(),
                lists: ListViews::new(),
                serving: None,
                opened: Vec::new(),
                kept_due: None,
                lent: Vec::new(),
                started: now,
                last_seen: now,
                answers: Vec::new(),
                capture: None,
                correction: None,
                author_review: None,
                reading: None,
                capture_generation: 0,
                talk: None,
            },
        );
        Ok(id)
    }

    /// The session with `id`, if it exists and has not expired; refreshes its idle timer.
    pub(crate) fn touch(&self, id: &str) -> Option<Live<T>> {
        self.touch_at(id, Instant::now())
    }

    fn touch_at(&self, id: &str, now: Instant) -> Option<Live<T>> {
        let mut active = self.lock();
        if !self.stands(active.get(id)?, now) {
            active.remove(id);
            return None;
        }
        let session = active.get_mut(id)?;
        let quiet = now.saturating_duration_since(session.last_seen);
        session.serving = session.serving.filter(|service| quiet < service.idle);
        session.last_seen = now;
        Some(Live {
            identity: session.identity.clone(),
            csrf: session.csrf.clone(),
            branch: session.branch,
            desk: None,
            preferences: session.preferences.clone(),
            lists: session.lists.clone(),
            serving: session.serving.map(|service| service.patron),
            kept_due: session.kept_due.filter(|_| session.serving.is_some()),
        })
    }

    /// Whether the institution's sign-in opened the session `id`, and not a password kept here.
    pub(crate) fn by_provider(&self, id: &str) -> bool {
        self.lock()
            .get(id)
            .is_some_and(|session| session.provider.is_some())
    }

    /// Keeps `what` for the next act of the open session with the token `csrf`; `false` when
    /// it has ended. Leaving a session opened by a password then leaves the provider `at` which
    /// it was proved, too.
    pub(crate) fn prove_again(
        &self,
        csrf: &str,
        what: ProvedAgain,
        (at, now): (Option<OpenedBy>, Instant),
    ) -> bool {
        self.with_token(csrf, now, |session| {
            session.proved_again = Some((what, now + PROVED_AGAIN_LASTS));
            if session.also_signed_in.is_none() {
                session.also_signed_in = at;
            }
        })
        .is_some()
    }

    /// What was proved again and still waits, in the open session with the token `csrf`.
    pub(crate) fn proved_again(&self, csrf: &str, now: Instant) -> Option<ProvedAgain> {
        self.with_token(csrf, now, |session| {
            session.proved_again.take_if(|(_, until)| *until <= now);
            session.proved_again.as_ref().map(|(what, _)| what.clone())
        })?
    }

    /// Takes what was proved again, when `of` accepts it: it counts for one act.
    pub(crate) fn take_proved_again<R>(
        &self,
        csrf: &str,
        now: Instant,
        of: impl FnOnce(&ProvedAgain) -> Option<R>,
    ) -> Option<R> {
        self.with_token(csrf, now, |session| {
            let (what, until) = session.proved_again.as_ref()?;
            let given = if now < *until { Some(of(what)?) } else { None };
            session.proved_again = None;
            given
        })?
    }

    /// Runs `change` on the open session with the token `csrf`, which is of one session alone.
    fn with_token<R>(
        &self,
        csrf: &str,
        now: Instant,
        change: impl FnOnce(&mut Session<T>) -> R,
    ) -> Option<R> {
        let mut active = self.lock();
        let session = active
            .values_mut()
            .find(|session| tokens_match(&session.csrf, csrf))?;
        self.stands(session, now).then(|| change(session))
    }

    /// Who the open session `id` belongs to, without refreshing its idle timer.
    pub(crate) fn peek(&self, id: &str) -> Option<T> {
        self.lock()
            .get(id)
            .filter(|session| self.stands(session, Instant::now()))
            .map(|session| session.identity.clone())
    }

    /// Ends a session.
    pub(crate) fn end(&self, id: &str) {
        self.lock().remove(id);
    }

    /// Ends a session, and tells where its person leaves the provider that opened it, when
    /// that one ends its own.
    pub(crate) fn leave(&self, id: &str) -> Option<String> {
        let session = self.lock().remove(id)?;
        let opened_by = session.provider.and_then(|one| one.leaves_at);
        opened_by.or_else(|| session.also_signed_in?.leaves_at)
    }

    /// Ends every session that `provider` opened (institutional-login.md, items 20 and 30).
    pub(crate) fn end_of_provider(&self, provider: ProviderId) {
        self.lock()
            .retain(|_, session| !session.opened_by(provider));
    }

    /// Counts unexpired sessions without returning identities or extending idle time.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count_at(Instant::now())
    }

    fn count_at(&self, now: Instant) -> usize {
        let mut active = self.lock();
        active.retain(|_, session| self.stands(session, now));
        active.len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session<T>>> {
        // A poisoned lock means a request panicked mid-update of one entry; the map is
        // still a valid map, and the worst case is one stale session.
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SessionStore<elzevir_app::patron_account::PatronIdentity> {
    /// Ends every open session of `patron`, or of everybody without one, but the one with id
    /// `keep` (docs/specs/opac/patron-account.md, item 63).
    pub(crate) fn end_of(&self, patron: Option<PatronId>, keep: Option<&str>) {
        self.lock().retain(|id, session| {
            patron.is_some_and(|patron| session.identity.id != patron) || keep == Some(id)
        });
    }

    /// Ends the sessions of `patron` that `provider` opened (institutional-login.md, item 30).
    pub(crate) fn end_linked(&self, patron: PatronId, provider: ProviderId) {
        self.lock()
            .retain(|_, session| session.identity.id != patron || !session.opened_by(provider));
    }
}

impl Sessions {
    /// Moves the session `id` of `operator` to `branch`; `false` when the session has
    /// ended or belongs to someone else, and nothing changes.
    pub(crate) fn set_branch(&self, id: &str, operator: &StaffIdentity, branch: i64) -> bool {
        let mut active = self.lock();
        match active.get_mut(id) {
            Some(session)
                if session.last_seen.elapsed() < self.idle() && session.identity == *operator =>
            {
                session.branch = Some(branch);
                true
            }
            _ => false,
        }
    }

    /// Gives every open session of `staff`, on any computer, the preferences the account
    /// has now (docs/specs/interface/account-preferences.md, item 4).
    pub(crate) fn prefer(&self, staff: StaffId, preferences: &Preferences) {
        for session in self.lock().values_mut() {
            if session.identity.id == staff {
                session.preferences.clone_from(preferences);
            }
        }
    }

    /// The language the account of the open session `id` chose, without refreshing its idle
    /// timer.
    pub(crate) fn language(&self, id: &str) -> Option<Language> {
        self.lock()
            .get(id)
            .filter(|session| session.last_seen.elapsed() < self.idle())?
            .preferences
            .language
    }

    /// Gives every open session of `staff` the lists the account changed.
    pub(crate) fn see_lists(&self, staff: StaffId, lists: &ListViews) {
        for session in self.lock().values_mut() {
            if session.identity.id == staff {
                session.lists.clone_from(lists);
            }
        }
    }

    /// Gives every open session of `staff` how the account sees the list `list` now.
    pub(crate) fn see_list(&self, staff: StaffId, list: &str, view: &ListView) {
        for session in self.lock().values_mut() {
            if session.identity.id != staff {
                continue;
            }
            if *view == ListView::default() {
                session.lists.remove(list);
            } else {
                session.lists.insert(list.to_owned(), view.clone());
            }
        }
    }

    /// Leaves `kept` for the next opening of `page` in the session `id` of `operator`,
    /// over what waited there.
    ///
    /// # Errors
    ///
    /// Gives `kept` back when the session has ended or belongs to someone else.
    pub(crate) fn keep_answer(
        &self,
        id: &str,
        operator: &StaffIdentity,
        page: &str,
        kept: Kept,
    ) -> Result<(), Kept> {
        let mut active = self.lock();
        match active.get_mut(id) {
            Some(session)
                if session.last_seen.elapsed() < self.idle() && session.identity == *operator =>
            {
                session.answers.retain(|(waiting, _)| waiting != page);
                if session.answers.len() >= KEPT_ANSWERS {
                    session.answers.remove(0);
                }
                session.answers.push((page.to_owned(), kept));
                Ok(())
            }
            _ => Err(kept),
        }
    }

    /// Takes what an operation left for `page` in the session `id` of `operator`.
    pub(crate) fn take_answer(
        &self,
        id: &str,
        operator: &StaffIdentity,
        page: &str,
    ) -> Option<Kept> {
        let mut active = self.lock();
        let session = active.get_mut(id)?;
        if session.last_seen.elapsed() >= self.idle() || session.identity != *operator {
            return None;
        }
        let at = session
            .answers
            .iter()
            .position(|(waiting, _)| waiting == page)?;
        Some(session.answers.remove(at).1)
    }

    /// Makes a patron the service in progress of the session `id` of `operator`, in place of
    /// the one before, for as long as no request of the session is `Duration` away from the
    /// last, or ends it with `None` (interface §24.4, item 5). Nothing changes when the
    /// session has ended or belongs to someone else.
    pub(crate) fn serve(
        &self,
        id: &str,
        operator: &StaffIdentity,
        service: Option<(PatronId, Duration)>,
    ) {
        let mut active = self.lock();
        if let Some(session) = active.get_mut(id)
            && session.last_seen.elapsed() < self.idle()
            && session.identity == *operator
        {
            if session.serving.map(|service| service.patron) != service.map(|(patron, _)| patron) {
                session.kept_due = None;
                session.lent.clear();
            }
            session.serving = service.map(|(patron, idle)| Service { patron, idle });
        }
    }

    /// Puts `patron` first among the last ones the session `id` of `operator` opened, and
    /// keeps the first `most` of them (docs/specs/circulation/lgpd.md, items 66 to 69).
    pub(crate) fn note_opened(
        &self,
        id: &str,
        operator: &StaffIdentity,
        patron: PatronId,
        most: usize,
    ) {
        let mut active = self.lock();
        if let Some(session) = active.get_mut(id)
            && session.identity == *operator
        {
            session.opened.retain(|kept| *kept != patron);
            session.opened.insert(0, patron);
            session.opened.truncate(most);
        }
    }

    /// The last patrons it opened, the latest first.
    pub(crate) fn opened(&self, id: &str, operator: &StaffIdentity) -> Vec<PatronId> {
        self.lock()
            .get(id)
            .filter(|session| session.identity == *operator)
            .map_or_else(Vec::new, |session| session.opened.clone())
    }

    /// Forgets the patrons it opened.
    pub(crate) fn forget_opened(&self, id: &str, operator: &StaffIdentity) {
        let mut active = self.lock();
        if let Some(session) = active.get_mut(id)
            && session.identity == *operator
        {
            session.opened.clear();
        }
    }

    /// Keeps `due` for the next readings of the service of `patron`, or stops keeping one
    /// (checkout.md, item 35). It goes with that service: nothing changes when the session
    /// serves someone else.
    pub(crate) fn keep_due(
        &self,
        id: &str,
        operator: &StaffIdentity,
        patron: PatronId,
        due: Option<Date>,
    ) {
        let mut active = self.lock();
        if let Some(session) = active.get_mut(id)
            && session.identity == *operator
            && session.serves(patron)
        {
            session.kept_due = due;
        }
    }

    /// Keeps a checkout of the service of `patron`. The latest one of an Item takes the
    /// place of an earlier one, which was returned or undone.
    pub(crate) fn note_lent(
        &self,
        id: &str,
        operator: &StaffIdentity,
        patron: PatronId,
        lent: LentNow,
    ) {
        let mut active = self.lock();
        if let Some(session) = active.get_mut(id)
            && session.identity == *operator
            && session.serves(patron)
        {
            session.lent.retain(|kept| kept.barcode != lent.barcode);
            session.lent.push(lent);
        }
    }

    /// What was lent in the service of `patron`, in order; nothing when the session serves
    /// someone else.
    pub(crate) fn lent(
        &self,
        id: &str,
        operator: &StaffIdentity,
        patron: PatronId,
    ) -> Vec<LentNow> {
        self.lock()
            .get(id)
            .filter(|session| session.identity == *operator && session.serves(patron))
            .map_or_else(Vec::new, |session| session.lent.clone())
    }

    /// Replace or consume the pending selection under the same lock as logout.
    pub(crate) fn with_correction<T>(
        &self,
        id: &str,
        operator: &StaffIdentity,
        action: impl FnOnce(&mut PendingCorrection) -> T,
    ) -> Option<T> {
        let mut active = self.lock();
        let session = active.get_mut(id)?;
        if session.last_seen.elapsed() >= self.idle()
            || session.identity != *operator
            || !operator.can(Permission::StaffInterface)
            || !operator.can(Permission::Cataloguing)
        {
            return None;
        }
        Some(action(&mut session.correction))
    }

    /// Replace or consume the author table comparison under the same lock as logout. Only
    /// the administrator who holds the session reaches it.
    pub(crate) fn with_author_review<T>(
        &self,
        id: &str,
        operator: &StaffIdentity,
        action: impl FnOnce(&mut PendingReview) -> T,
    ) -> Option<T> {
        let mut active = self.lock();
        let session = active.get_mut(id)?;
        if session.last_seen.elapsed() >= self.idle()
            || session.identity != *operator
            || !operator.can(Permission::StaffInterface)
            || !operator.can(Permission::CatalogPolicy)
        {
            return None;
        }
        Some(action(&mut session.author_review))
    }

    /// Reaches the conversation of the session under the same lock as logout, while its
    /// operator may use the assistant.
    pub(crate) fn with_talk<T>(
        &self,
        id: &str,
        operator: &StaffIdentity,
        action: impl FnOnce(&mut Option<Arc<Talk>>) -> T,
    ) -> Option<T> {
        let mut active = self.lock();
        let session = active.get_mut(id)?;
        if session.last_seen.elapsed() >= self.idle()
            || session.identity != *operator
            || !operator.can(Permission::Assistant)
        {
            return None;
        }
        Some(action(&mut session.talk))
    }

    /// Ends every open session of the `accounts` (docs/specs/operations/staff-profiles.md,
    /// items 14 and 15).
    pub(crate) fn end_accounts(&self, accounts: &[StaffId]) {
        if !accounts.is_empty() {
            self.lock()
                .retain(|_, session| !accounts.contains(&session.identity.id));
        }
    }

    /// Ends every open session of the account but the one with id `keep`, after it changed its
    /// own password there (docs/specs/operations/staff-profiles.md, item 15b).
    pub(crate) fn end_others(&self, account: StaffId, keep: Option<&str>) {
        self.lock()
            .retain(|id, session| session.identity.id != account || keep == Some(id));
    }

    /// Gives the open sessions of the `changed` accounts their new permissions, and ends
    /// those whose account lost the staff interface (docs/specs/operations/staff-profiles.md,
    /// item 7).
    pub(crate) fn follow(&self, changed: &[(StaffId, BTreeSet<Permission>)]) {
        if changed.is_empty() {
            return;
        }
        self.lock().retain(|_, session| {
            let Some((_, permissions)) = changed
                .iter()
                .find(|(staff, _)| *staff == session.identity.id)
            else {
                return true;
            };
            if !permissions.contains(&Permission::Cataloguing) {
                session.capture = None;
                session.correction = None;
                session.reading = None;
                session.capture_generation += 1;
            }
            if !permissions.contains(&Permission::CatalogPolicy) {
                session.author_review = None;
            }
            if !permissions.contains(&Permission::Assistant) {
                session.talk = None;
            }
            if !permissions.contains(&Permission::OperateDesk) {
                session.serving = None;
            }
            session.identity.permissions.clone_from(permissions);
            permissions.contains(&Permission::StaffInterface)
        });
    }
}

#[cfg(test)]
mod operational_tests {
    use elzevir_app::patron_account::PatronIdentity;

    use super::*;

    fn patron(id: i64) -> PatronIdentity {
        PatronIdentity {
            id: PatronId(id),
            greeting: "Ana".to_owned(),
        }
    }

    #[test]
    fn use_keeps_a_token_open_only_until_its_longest_life() {
        let (idle, longest) = (Duration::from_mins(30), Duration::from_hours(12));
        let tokens = SessionStore::new(idle).at_most(longest);
        let start = Instant::now();
        let token = tokens.start(patron(1)).unwrap();
        // Used every 20 minutes, it never goes 30 without a request.
        let used = |minutes: u32| {
            let at = start + Duration::from_mins(1) * minutes;
            tokens.touch_at(&token, at).is_some()
        };
        assert!((20..12 * 60).step_by(20).all(used));
        assert!(!used(12 * 60 + 1));
        assert_eq!(tokens.count_at(start), 0);
        // A session without a longest life goes on while it is used.
        let sessions = SessionStore::new(idle);
        let session = sessions.start(patron(1)).unwrap();
        assert!((20..=48 * 60).step_by(20).all(|minutes| {
            let at = start + Duration::from_mins(1) * minutes;
            sessions.touch_at(&session, at).is_some()
        }));
    }

    #[test]
    fn the_sessions_of_a_patron_end_and_the_others_go_on() {
        let sessions = SessionStore::new(Duration::from_mins(30));
        let open = |id| sessions.start(patron(id)).unwrap();
        let (here, there, other) = (open(1), open(1), open(2));
        sessions.end_of(Some(PatronId(1)), Some(&here));
        assert!(sessions.touch(&here).is_some() && sessions.touch(&other).is_some());
        assert!(sessions.touch(&there).is_none());
        sessions.end_of(Some(PatronId(1)), None);
        assert!(sessions.touch(&here).is_none() && sessions.touch(&other).is_some());
        sessions.end_of(None, None);
        assert_eq!(sessions.count(), 0);
    }

    #[test]
    fn what_was_proved_again_waits_five_minutes_for_one_act_of_one_session() {
        let sessions = SessionStore::new(Duration::from_mins(30));
        let (here, there) = (
            sessions.start(patron(1)).unwrap(),
            sessions.start(patron(1)).unwrap(),
        );
        let token = |id: &str| sessions.touch(id).unwrap().csrf;
        let (here, there) = (token(&here), token(&there));
        let now = Instant::now();
        let download = |waits: &ProvedAgain| (*waits == ProvedAgain::Download).then_some(());
        let erasure = |waits: &ProvedAgain| (*waits == ProvedAgain::Erasure).then_some(());

        assert!(sessions.prove_again(&here, ProvedAgain::Download, (None, now)));
        assert_eq!(sessions.proved_again(&there, now), None);
        assert_eq!(sessions.take_proved_again(&there, now, download), None);
        // Asked for by another act, it goes on waiting for its own, which spends it.
        assert_eq!(sessions.take_proved_again(&here, now, erasure), None);
        assert_eq!(sessions.take_proved_again(&here, now, download), Some(()));
        assert_eq!(sessions.take_proved_again(&here, now, download), None);

        assert!(sessions.prove_again(&here, ProvedAgain::Erasure, (None, now)));
        let late = now + PROVED_AGAIN_LASTS;
        assert_eq!(sessions.take_proved_again(&here, late, erasure), None);
        assert_eq!(sessions.proved_again(&here, late), None);
        // A session that ended keeps nothing.
        assert!(!sessions.prove_again("ended", ProvedAgain::Erasure, (None, now)));
    }

    #[test]
    fn operational_count_does_not_extend_session_idle_time() {
        let sessions = Sessions::new(Duration::from_mins(1));
        let now = Instant::now();
        sessions.lock().insert(
            "fictional-token".to_owned(),
            Session {
                identity: StaffIdentity {
                    id: StaffId(1),
                    login: "fictional".to_owned(),
                    permissions: BTreeSet::default(),
                },
                csrf: "fictional-csrf".to_owned(),
                branch: None,
                provider: None,
                also_signed_in: None,
                proved_again: None,
                preferences: Preferences::default(),
                lists: ListViews::new(),
                serving: None,
                opened: Vec::new(),
                kept_due: None,
                lent: Vec::new(),
                started: now,
                last_seen: now,
                answers: Vec::new(),
                capture: None,
                correction: None,
                author_review: None,
                reading: None,
                talk: None,
                capture_generation: 0,
            },
        );
        assert_eq!(sessions.count_at(now + Duration::from_secs(59)), 1);
        assert_eq!(sessions.count_at(now + Duration::from_mins(1)), 0);
    }

    fn operator(permissions: &[Permission]) -> StaffIdentity {
        StaffIdentity {
            id: StaffId(1),
            login: "fictional".to_owned(),
            permissions: permissions.iter().copied().collect(),
        }
    }

    #[test]
    fn the_last_patrons_opened_are_of_one_session_and_as_many_as_the_library_keeps() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let desk = operator(&[Permission::StaffInterface, Permission::OperateDesk]);
        let (here, there) = (
            sessions.start(desk.clone()).unwrap(),
            sessions.start(desk.clone()).unwrap(),
        );
        for patron in [7, 8, 7, 9] {
            sessions.note_opened(&here, &desk, PatronId(patron), 2);
        }
        // The latest first, each once, and the oldest one left out.
        assert_eq!(sessions.opened(&here, &desk), [PatronId(9), PatronId(7)]);
        assert_eq!(sessions.opened(&there, &desk), []);
        let other = StaffIdentity {
            id: StaffId(2),
            ..desk.clone()
        };
        assert_eq!(sessions.opened(&here, &other), []);
        sessions.forget_opened(&here, &other);
        assert_eq!(sessions.opened(&here, &desk).len(), 2);
        sessions.forget_opened(&here, &desk);
        assert_eq!(sessions.opened(&here, &desk), []);
        sessions.note_opened(&here, &desk, PatronId(7), 2);
        sessions.end(&here);
        assert_eq!(sessions.opened(&here, &desk), []);
    }

    #[test]
    fn a_service_ends_after_its_quiet_time_and_the_session_goes_on() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let desk = operator(&[Permission::StaffInterface, Permission::OperateDesk]);
        let id = sessions.start(desk.clone()).unwrap();
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        let start = Instant::now();
        let serving = |at: Duration| sessions.touch_at(&id, start + at).unwrap().serving;
        // Each request starts the time again.
        assert_eq!(serving(Duration::from_mins(14)), Some(PatronId(7)));
        assert_eq!(serving(Duration::from_mins(28)), Some(PatronId(7)));
        assert_eq!(serving(Duration::from_mins(44)), None);
        assert_eq!(serving(Duration::from_mins(45)), None);
        // The next service keeps the time it began with.
        sessions.serve(&id, &desk, Some((PatronId(8), Duration::from_mins(30))));
        assert_eq!(serving(Duration::from_mins(74)), Some(PatronId(8)));
        assert_eq!(serving(Duration::from_mins(104)), None);
    }

    #[test]
    fn a_service_belongs_to_one_session_and_to_who_operates_the_desk() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let desk = operator(&[Permission::StaffInterface, Permission::OperateDesk]);
        let here = sessions.start(desk.clone()).unwrap();
        let there = sessions.start(desk.clone()).unwrap();
        let serving = |id: &str| sessions.touch(id).unwrap().serving;
        sessions.serve(&here, &desk, Some((PatronId(7), Duration::from_mins(15))));
        assert_eq!((serving(&here), serving(&there)), (Some(PatronId(7)), None));
        // The next patron takes the place of the one before.
        sessions.serve(&here, &desk, Some((PatronId(8), Duration::from_mins(15))));
        assert_eq!(serving(&here), Some(PatronId(8)));
        let other = StaffIdentity {
            id: StaffId(2),
            ..desk.clone()
        };
        sessions.serve(&here, &other, Some((PatronId(9), Duration::from_mins(15))));
        assert_eq!(serving(&here), Some(PatronId(8)));
        // Losing the desk drops the pointer with the permission.
        let without = BTreeSet::from([Permission::StaffInterface]);
        sessions.follow(&[(StaffId(1), without)]);
        sessions.follow(&[(StaffId(1), desk.permissions)]);
        assert_eq!(serving(&here), None);
    }

    #[test]
    fn preferences_reach_every_session_of_the_account_and_no_other() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let ana = operator(&[Permission::StaffInterface]);
        let rui = StaffIdentity {
            id: StaffId(2),
            ..ana.clone()
        };
        let (here, there) = (
            sessions.start(ana.clone()).unwrap(),
            sessions.start(ana.clone()).unwrap(),
        );
        let other = sessions.start(rui).unwrap();
        let chosen = Preferences {
            first_screen: Some("/equipe/acervo".to_owned()),
            ..Preferences::default()
        };
        sessions.prefer(ana.id, &chosen);
        let preferences = |id: &str| sessions.touch(id).unwrap().preferences;
        assert_eq!(preferences(&here), chosen);
        assert_eq!(preferences(&there), chosen);
        assert_eq!(preferences(&other), Preferences::default());
    }

    #[test]
    fn a_kept_due_date_goes_with_its_service() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let desk = operator(&[Permission::StaffInterface, Permission::OperateDesk]);
        let id = sessions.start(desk.clone()).unwrap();
        let start = Instant::now();
        let kept = |at: Duration| sessions.touch_at(&id, start + at).unwrap().kept_due;
        let due = Some(jiff::civil::date(2027, 1, 15));
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        sessions.keep_due(&id, &desk, PatronId(7), due);
        // The same patron's record opened again keeps it; another patron's drops it.
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        assert_eq!(kept(Duration::ZERO), due);
        sessions.serve(&id, &desk, Some((PatronId(8), Duration::from_mins(15))));
        sessions.keep_due(&id, &desk, PatronId(7), due);
        assert_eq!(kept(Duration::ZERO), None);
        // The quiet time that ends the service drops it too, even for the same patron.
        sessions.keep_due(&id, &desk, PatronId(8), due);
        assert_eq!(kept(Duration::from_mins(16)), None);
        sessions.serve(&id, &desk, Some((PatronId(8), Duration::from_mins(15))));
        assert_eq!(kept(Duration::from_mins(17)), None);
    }

    fn lent(barcode: &str, loan: i64) -> LentNow {
        LentNow {
            desk: elzevir_domain::catalog::BranchId(1),
            loan: elzevir_app::loans::LoanId(loan),
            barcode: barcode.to_owned(),
            at: "2026-12-22T10:00:00[UTC]".parse().unwrap(),
            before: elzevir_app::undo_checkout::BeforeCheckout {
                holding_branch: elzevir_domain::catalog::BranchId(1),
                lost: 0,
                lost_on: None,
                put_back: None,
                transfer: None,
                loss: None,
                on_site: None,
                settled: false,
                last_issued_on: None,
                hold: None,
                stood: elzevir_app::undo_checkout::Stood::default(),
            },
        }
    }

    #[test]
    fn what_was_lent_goes_with_its_service() {
        let sessions = Sessions::new(Duration::from_hours(8));
        let desk = operator(&[Permission::StaffInterface, Permission::OperateDesk]);
        let id = sessions.start(desk.clone()).unwrap();
        let start = Instant::now();
        let kept = |patron: i64| -> Vec<i64> {
            sessions
                .lent(&id, &desk, PatronId(patron))
                .iter()
                .map(|lent| lent.loan.0)
                .collect()
        };
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        sessions.note_lent(&id, &desk, PatronId(7), lent("0001", 1));
        sessions.note_lent(&id, &desk, PatronId(7), lent("0002", 2));
        // Lent again after its return: only the latest checkout counts.
        sessions.note_lent(&id, &desk, PatronId(7), lent("0001", 3));
        sessions.note_lent(&id, &desk, PatronId(8), lent("0003", 4));
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        assert_eq!((kept(7), kept(8)), (vec![2, 3], vec![]));
        // Another patron, and back: that is another service.
        sessions.serve(&id, &desk, Some((PatronId(8), Duration::from_mins(15))));
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        assert!(kept(7).is_empty());
        // So is the same patron after the quiet time.
        sessions.note_lent(&id, &desk, PatronId(7), lent("0001", 5));
        assert_eq!(kept(7), [5]);
        sessions.touch_at(&id, start + Duration::from_mins(16));
        assert!(kept(7).is_empty());
        sessions.serve(&id, &desk, Some((PatronId(7), Duration::from_mins(15))));
        assert!(kept(7).is_empty());
    }

    fn held() -> Box<HeldReview> {
        use elzevir_app::call_number::preview::{Baseline, Mapping, Submission};
        let mapping: Mapping =
            serde_json::from_str(r#"{"encoding":"utf8","section":"kids"}"#).unwrap();
        let profiles = std::collections::BTreeMap::new();
        let (review, _) = Submission {
            bytes: b"Ab 101",
            mapping: &mapping,
            baseline: Baseline::New(None),
            source: "Synthetic",
            edition: "1",
            system: None,
            profiles: &profiles,
        }
        .review()
        .unwrap();
        Box::new(HeldReview {
            token: "fictional-review".to_owned(),
            review,
            mapping,
            source: "Synthetic".to_owned(),
            edition: "1".to_owned(),
            system: None,
            until: Instant::now(),
        })
    }

    #[test]
    fn only_the_administrator_of_the_session_reaches_the_author_table_review() {
        let sessions = Sessions::new(Duration::from_mins(1));
        let admin = StaffIdentity {
            id: StaffId(1),
            login: "fictional".to_owned(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::CatalogPolicy]),
        };
        let id = sessions.start(admin.clone()).unwrap();
        let other = StaffIdentity {
            id: StaffId(2),
            ..admin.clone()
        };
        assert!(sessions.with_author_review(&id, &other, |_| ()).is_none());
        let desk = StaffIdentity {
            permissions: BTreeSet::from([Permission::StaffInterface]),
            ..admin.clone()
        };
        assert!(sessions.with_author_review(&id, &desk, |_| ()).is_none());
        sessions
            .with_author_review(&id, &admin, |slot| *slot = Some(held()))
            .unwrap();
        let kept = |sessions: &Sessions| sessions.with_author_review(&id, &admin, |s| s.is_some());
        assert_eq!(kept(&sessions), Some(true));
        // Losing administration drops the held comparison with the permission.
        sessions.follow(&[(StaffId(1), desk.permissions.clone())]);
        sessions.follow(&[(StaffId(1), admin.permissions.clone())]);
        assert_eq!(kept(&sessions), Some(false));
        sessions.end(&id);
        assert!(sessions.with_author_review(&id, &admin, |_| ()).is_none());
    }
}
