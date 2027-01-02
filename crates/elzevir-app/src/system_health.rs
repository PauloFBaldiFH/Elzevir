// SPDX-License-Identifier: GPL-3.0-or-later
//! How the system is, for the staff page: what each part says of itself, and when it needs
//! attention (docs/specs/operations/system-health.md).
//!
//! Nothing here is measured for the page: the server and the store say what they already
//! record. No reading names a folder, an address, a patron or a record.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::notice::Transport;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};

use crate::search::SearchError;

/// A search index of the server (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndexName {
    /// The records and their Items.
    Records,
    /// The Works with no Instance.
    LoneWorks,
    /// The agents and the subjects.
    Authorities,
    /// The subscriptions.
    Subscriptions,
    /// Suggestions, vendors, order lines and invoices.
    Acquisitions,
    /// The pages of the portal.
    Pages,
    /// The titles of packages without a record.
    LooseTitles,
}

impl IndexName {
    /// Every index, in the order the page shows them.
    pub const ALL: [Self; 7] = [
        Self::Records,
        Self::LoneWorks,
        Self::Authorities,
        Self::Subscriptions,
        Self::Acquisitions,
        Self::Pages,
        Self::LooseTitles,
    ];

    /// Its name in the server's log and in the folders of the indexes.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Records => "records",
            Self::LoneWorks => "lone_works",
            Self::Authorities => "authorities",
            Self::Subscriptions => "subscriptions",
            Self::Acquisitions => "acquisitions",
            Self::Pages => "pages",
            Self::LooseTitles => "loose_titles",
        }
    }
}

/// Port: what an index says of itself. Each index implements it.
pub trait IndexedDocuments: Send + Sync {
    /// The last change it has.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn last_change(&self) -> Result<i64, SearchError>;

    /// The documents, counted and not read. In the index of the records, one per Instance.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn documents(&self) -> Result<u64, SearchError>;

    /// The Instances whose last change it could not read (item 8a). Only the index of the
    /// records has any.
    fn unread(&self) -> Vec<InstanceId> {
        Vec::new()
    }
}

/// Why an index was made again when the server started (item 9a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remade {
    /// Its files were damaged.
    Damaged,
    /// It had changes the database does not have: the computer stopped before the database
    /// was on the disk.
    Ahead,
}

/// What one index holds against the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexCount {
    /// Which index.
    pub index: IndexName,
    /// The documents it holds; `None` when it could not be read.
    pub documents: Option<u64>,
    /// What the database has for it; `None` when it could not be read.
    pub rows: Option<u64>,
    /// How many of those the index left behind because they cannot be read (item 8a).
    pub unread: u64,
}

/// The changes the search does not have yet (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingChanges {
    /// How many.
    pub waiting: u64,
    /// When the oldest was made.
    pub oldest: Option<Timestamp>,
}

/// The notices of one channel (item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelNotices {
    /// The channel.
    pub channel: Transport,
    /// How many went out in the last days.
    pub sent: u64,
    /// How many failed in the last days.
    pub failed: u64,
    /// How many wait, however old.
    pub waiting: u64,
    /// When the oldest that waits was queued.
    pub oldest: Option<Timestamp>,
    /// Whether the last ones tried, [`FAILURES_IN_A_ROW`] of them, all failed for a reason
    /// that is not the patron's address.
    pub keeps_failing: bool,
}

/// The days of notices the page counts.
pub const NOTICE_DAYS: i32 = 7;

/// How many failures in a row tell a channel that does not work from one wrong number.
pub const FAILURES_IN_A_ROW: usize = 3;

/// The changes that were not recorded because the write queue was full (item 14).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refusals {
    /// How many.
    pub refused: u64,
    /// When the last one was counted.
    pub last: Option<Timestamp>,
}

/// The queue every change goes through before it is recorded (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteQueue {
    /// How many changes may wait at once.
    pub capacity: u64,
    /// The most that waited at once since the server started.
    pub peak: u64,
    /// What it refused in the last [`REFUSAL_DAYS`] days.
    pub refusals: Refusals,
}

/// The days of refusals the page counts.
pub const REFUSAL_DAYS: i32 = 7;

/// How long a refusal keeps asking for attention (item 15).
const REFUSED_LATELY: SignedDuration = SignedDuration::from_hours(24);

impl WriteQueue {
    /// Whether the queue needs attention at `now`: it refused something in the last day.
    #[must_use]
    pub fn refused_lately(&self, now: Timestamp) -> bool {
        self.refusals.refused > 0
            && self
                .refusals
                .last
                .is_none_or(|last| now.duration_since(last) <= REFUSED_LATELY)
    }
}

/// What the database says of itself. Implemented by the store.
pub trait StoredHealth: Send + Sync {
    /// The changes after `cursor`, the last one the search has.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn waiting_changes(&self, cursor: i64) -> Result<WaitingChanges, HealthUnread>;

    /// How many documents `index` should hold.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn rows_of(&self, index: IndexName) -> Result<u64, HealthUnread>;

    /// The notices by channel, those that ended counted from `since`.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn channel_notices(&self, since: Date) -> Result<Vec<ChannelNotices>, HealthUnread>;

    /// How many lines the History lost: numbers below its last one that no line has.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn lines_lost(&self) -> Result<u64, HealthUnread>;

    /// When the last change was recorded.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn last_change(&self) -> Result<Option<Timestamp>, HealthUnread>;

    /// The write queue, with what it refused from `since`.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn write_queue(&self, since: Date) -> Result<WriteQueue, HealthUnread>;

    /// The size of the database, in bytes.
    ///
    /// # Errors
    ///
    /// When storage cannot be read.
    fn database_size(&self) -> Result<u64, HealthUnread>;
}

/// A part of the system could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a part of the system could not be read")]
pub struct HealthUnread;

/// The search as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchHealth {
    /// The changes on their way.
    pub changes: WaitingChanges,
    /// Whether the last try to put them there failed.
    pub failed: bool,
}

/// The place where the data is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    /// The free bytes.
    pub free: u64,
    /// The bytes of the database.
    pub database: u64,
    /// Whether what was deleted by an older version is still in its file
    /// (docs/specs/operations/deleted-data.md).
    pub uncleaned: bool,
}

/// What a name written in `elzevir.toml` is the name of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiledNameOf {
    /// `[opac] self_registration_category`: the patron category new patrons wait in.
    RegistrationCategory,
    /// `[opac] self_registration_branches`: a branch who enrols on the OPAC may choose.
    RegistrationBranch,
    /// `[suggestions] excluded_categories`: a patron category that suggests no purchase.
    SuggestionsCategory,
    /// `[opac] address`: no name but the OPAC's address, here when no link can use it.
    OpacAddress,
}

impl FiledNameOf {
    /// The key of the file, with its section.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::RegistrationCategory => "[opac] self_registration_category",
            Self::RegistrationBranch => "[opac] self_registration_branches",
            Self::SuggestionsCategory => "[suggestions] excluded_categories",
            Self::OpacAddress => "[opac] address",
        }
    }
}

/// A name the file writes for a row the library may rename on a screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledName {
    /// What it is the name of.
    pub of: FiledNameOf,
    /// The name, as written.
    pub name: String,
}

/// The time zone of the library (docs/specs/operations/clock.md, item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerZone {
    /// Its name, when it has one.
    pub name: Option<String>,
    /// Whether the library chose it; otherwise it is the computer's.
    pub chosen: bool,
    /// Whether it is that of a computer nobody gave a place to.
    pub no_place: bool,
}

impl ServerZone {
    /// Whether nobody chose the zone and the computer has none to lend (item 12 there).
    #[must_use]
    pub const fn is_missing(&self) -> bool {
        !self.chosen && self.no_place
    }
}

/// How the server is, as it says at one moment. A part that could not be read is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerHealth {
    /// The names written in `elzevir.toml` that the registers no longer have (item 12a);
    /// `None` when they could not be read.
    pub names_gone: Option<Vec<FiledName>>,
    /// Whether the data directory had `elzevir.toml` when the server started.
    pub has_file: bool,
    /// Whether the computer has certificates to check secure sites with (item 12c).
    pub has_certificates: bool,
    /// The search.
    pub search: Option<SearchHealth>,
    /// Each index against the database.
    pub indexes: Vec<IndexCount>,
    /// The indexes made again when this server started (item 9a).
    pub remade: Vec<(IndexName, Remade)>,
    /// The Instances the search could not read (item 8a).
    pub unread: Vec<InstanceId>,
    /// The Instances a harvest had to leave out and still would (item 8b).
    pub unharvested: Vec<InstanceId>,
    /// The notices by channel, and whether the channel can send.
    pub notices: Option<Vec<(ChannelNotices, ChannelSetUp)>>,
    /// The write queue.
    pub queue: Option<WriteQueue>,
    /// The disk.
    pub disk: Option<DiskSpace>,
    /// How many lines the History lost (item 12d).
    pub lines_lost: Option<u64>,
    /// When the last change was recorded.
    pub last_change: Option<Timestamp>,
    /// The time zone the library's days follow.
    pub zone: ServerZone,
    /// The version that runs.
    pub version: String,
    /// When this server started.
    pub up_since: Timestamp,
}

/// The server's side of the page. Implemented by the binary.
pub trait HealthReader: Send + Sync {
    /// How the server is. It blocks.
    fn read(&self) -> ServerHealth;
}

/// How long a change may take to get to the search (item 8).
const CHANGES_LATE: SignedDuration = SignedDuration::from_mins(10);
/// How long an electronic notice may wait: several rounds of the sender (item 10).
const NOTICES_LATE: SignedDuration = SignedDuration::from_hours(2);
/// How far the records may be ahead of the clock (item 12).
const CLOCK_SLACK: SignedDuration = SignedDuration::from_mins(5);
/// The free space below which the disk needs attention, whatever the database (item 11).
pub const LEAST_FREE: u64 = 1_000_000_000;

/// Why the search needs attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTrouble {
    /// The last try to bring it up to date failed.
    Failed,
    /// A change has been waiting for too long.
    Late,
}

impl SearchHealth {
    /// Whether the search needs attention at `now`, on a server that started at `up_since`:
    /// what was already waiting then only counts from there, because an index made again
    /// reads every change since the first.
    #[must_use]
    pub fn trouble(&self, up_since: Timestamp, now: Timestamp) -> Option<SearchTrouble> {
        if self.failed {
            return Some(SearchTrouble::Failed);
        }
        let since = self.changes.oldest?.max(up_since);
        (now.duration_since(since) > CHANGES_LATE).then_some(SearchTrouble::Late)
    }
}

/// How an index is against the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexMatch {
    /// It holds what the database has.
    Complete,
    /// It differs while changes are on their way.
    Updating,
    /// It lacks only what could not be read, which the row of the changes says (item 8a).
    LeftBehind,
    /// It differs with nothing on its way.
    Differs,
    /// One of the two could not be read.
    Unread,
}

impl IndexCount {
    /// How the index is, with `waiting` changes on their way.
    #[must_use]
    pub fn matches(&self, waiting: u64) -> IndexMatch {
        match (self.documents, self.rows) {
            (Some(documents), Some(rows)) if documents == rows => IndexMatch::Complete,
            (Some(_), Some(_)) if waiting > 0 => IndexMatch::Updating,
            (Some(documents), Some(rows))
                if documents < rows && rows <= documents.saturating_add(self.unread) =>
            {
                IndexMatch::LeftBehind
            }
            (Some(_), Some(_)) => IndexMatch::Differs,
            _ => IndexMatch::Unread,
        }
    }
}

/// Whether a channel of the notices can send (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelSetUp {
    /// The library did not set it up, which is no failure.
    Off,
    /// It is set up.
    On,
    /// It is set up and stopped: the secret is not on this computer (item 10a). Each is the
    /// key of `elzevir.toml` that names the variable, since what is written there may be the
    /// secret itself, by mistake.
    NoSecret(Vec<&'static str>),
    /// It is set up, and the last time it was used its password or key was refused (item 10b).
    KeyRefused,
}

/// Why a channel needs attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelTrouble {
    /// Its password or token is not on this computer.
    NoSecret,
    /// Its password or key is not accepted any more.
    KeyRefused,
    /// A notice has been waiting for too long.
    Stuck,
    /// The last ones tried failed, and not for the patrons' addresses.
    Failing,
}

impl ChannelNotices {
    /// Whether a channel that is `set_up` needs attention at `now`. Paper waits for a
    /// person, and a channel nobody set up is not a failure.
    #[must_use]
    pub fn trouble(&self, set_up: &ChannelSetUp, now: Timestamp) -> Option<ChannelTrouble> {
        match set_up {
            _ if self.channel == Transport::Print => return None,
            ChannelSetUp::Off => return None,
            // At once, before any notice waits: nobody else will say it.
            ChannelSetUp::NoSecret(_) => return Some(ChannelTrouble::NoSecret),
            ChannelSetUp::KeyRefused => return Some(ChannelTrouble::KeyRefused),
            ChannelSetUp::On => {}
        }
        if self.keeps_failing {
            return Some(ChannelTrouble::Failing);
        }
        self.oldest
            .is_some_and(|oldest| now.duration_since(oldest) > NOTICES_LATE)
            .then_some(ChannelTrouble::Stuck)
    }
}

impl DiskSpace {
    /// The free space under which the disk needs attention: what a backup may take while it
    /// is made, and never less than [`LEAST_FREE`].
    #[must_use]
    pub fn least(&self) -> u64 {
        self.database.saturating_mul(2).max(LEAST_FREE)
    }

    /// Whether the disk needs attention.
    #[must_use]
    pub fn is_low(&self) -> bool {
        self.free < self.least()
    }
}

impl ServerHealth {
    /// Whether the computer's clock is behind the last change recorded.
    #[must_use]
    pub fn clock_is_behind(&self, now: Timestamp) -> bool {
        self.last_change
            .is_some_and(|last| last.duration_since(now) > CLOCK_SLACK)
    }

    /// The changes on their way to the search; none when they could not be read.
    #[must_use]
    pub fn waiting(&self) -> u64 {
        self.search.map_or(0, |search| search.changes.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn only_a_computer_with_no_place_and_no_choice_misses_a_zone() {
        for (chosen, no_place, expected) in [
            (false, true, true),
            (true, true, false),
            (false, false, false),
        ] {
            let zone = ServerZone {
                name: None,
                chosen,
                no_place,
            };
            assert_eq!(zone.is_missing(), expected, "{zone:?}");
        }
    }

    #[test]
    fn a_change_is_late_after_ten_minutes_of_a_server_that_was_on() {
        let search = |failed, oldest: Option<&str>| SearchHealth {
            changes: WaitingChanges {
                waiting: u64::from(oldest.is_some()),
                oldest: oldest.map(at),
            },
            failed,
        };
        let up = at("2026-12-24T08:00:00Z");
        let now = at("2026-12-24T12:00:00Z");
        assert_eq!(search(false, None).trouble(up, now), None);
        let recent = search(false, Some("2026-12-24T11:50:00Z"));
        assert_eq!(recent.trouble(up, now), None);
        let old = search(false, Some("2026-12-24T11:49:59Z"));
        assert_eq!(old.trouble(up, now), Some(SearchTrouble::Late));
        // An index made again reads the changes of years; it has ten minutes from the start.
        let years = search(false, Some("2020-01-01T00:00:00Z"));
        assert_eq!(years.trouble(at("2026-12-24T11:55:00Z"), now), None);
        assert_eq!(years.trouble(up, now), Some(SearchTrouble::Late));
        assert_eq!(
            search(true, None).trouble(up, now),
            Some(SearchTrouble::Failed)
        );
        // A clock that went back does not make a change late.
        let ahead = search(false, Some("2026-12-25T00:00:00Z"));
        assert_eq!(ahead.trouble(up, now), None);
    }

    #[test]
    fn an_index_that_differs_is_a_failure_only_with_nothing_on_its_way() {
        let count = |documents, rows| IndexCount {
            index: IndexName::Records,
            documents,
            rows,
            unread: 0,
        };
        assert_eq!(count(Some(3), Some(3)).matches(0), IndexMatch::Complete);
        assert_eq!(count(Some(2), Some(3)).matches(1), IndexMatch::Updating);
        assert_eq!(count(Some(2), Some(3)).matches(0), IndexMatch::Differs);
        assert_eq!(count(Some(4), Some(3)).matches(0), IndexMatch::Differs);
        assert_eq!(count(None, Some(3)).matches(9), IndexMatch::Unread);
        assert_eq!(count(Some(3), None).matches(0), IndexMatch::Unread);
    }

    #[test]
    fn a_channel_needs_attention_when_it_is_set_up_and_does_not_send() {
        let now = at("2026-12-24T12:00:00Z");
        let notices = |channel, oldest: Option<&str>, keeps_failing| ChannelNotices {
            channel,
            sent: 0,
            failed: u64::from(keeps_failing),
            waiting: u64::from(oldest.is_some()),
            oldest: oldest.map(at),
            keeps_failing,
        };
        let stuck = notices(Transport::Email, Some("2026-12-24T09:59:59Z"), false);
        assert_eq!(
            stuck.trouble(&ChannelSetUp::On, now),
            Some(ChannelTrouble::Stuck)
        );
        assert_eq!(
            stuck.trouble(&ChannelSetUp::Off, now),
            None,
            "nobody set it up"
        );
        let fresh = notices(Transport::Mobile, Some("2026-12-24T10:00:00Z"), false);
        assert_eq!(fresh.trouble(&ChannelSetUp::On, now), None);
        let failing = notices(Transport::Mobile, None, true);
        assert_eq!(
            failing.trouble(&ChannelSetUp::On, now),
            Some(ChannelTrouble::Failing)
        );
        let lacks = ChannelSetUp::NoSecret(vec!["notices.email.password_env"]);
        let idle = notices(Transport::Email, None, false);
        assert_eq!(idle.trouble(&lacks, now), Some(ChannelTrouble::NoSecret));
        assert_eq!(
            idle.trouble(&ChannelSetUp::KeyRefused, now),
            Some(ChannelTrouble::KeyRefused)
        );
        let paper = notices(Transport::Print, Some("2026-01-01T00:00:00Z"), true);
        assert_eq!(paper.trouble(&ChannelSetUp::On, now), None);
    }

    #[test]
    fn a_refusal_asks_for_attention_for_a_day() {
        let now = at("2026-12-24T12:00:00Z");
        let queue = |refused, last: Option<&str>| WriteQueue {
            capacity: 1024,
            peak: 1024,
            refusals: Refusals {
                refused,
                last: last.map(at),
            },
        };
        assert!(
            !queue(0, None).refused_lately(now),
            "a full queue is no loss"
        );
        assert!(queue(1, Some("2026-12-23T12:00:00Z")).refused_lately(now));
        assert!(!queue(1, Some("2026-12-23T11:59:59Z")).refused_lately(now));
        // One that is not written down yet has no moment: it is of now.
        assert!(queue(1, None).refused_lately(now));
    }

    #[test]
    fn the_disk_needs_room_for_a_backup() {
        let disk = |free, database| DiskSpace {
            free,
            database,
            uncleaned: false,
        };
        assert!(!disk(LEAST_FREE, 1).is_low());
        assert!(disk(LEAST_FREE - 1, 1).is_low());
        assert!(disk(0, 0).is_low());
        assert!(disk(1_999_999_999, 1_000_000_000).is_low());
        assert!(!disk(2_000_000_000, 1_000_000_000).is_low());
        assert!(disk(5, u64::MAX).is_low());
    }

    #[test]
    fn a_record_from_the_future_says_the_clock_is_behind() {
        let health = |last: Option<&str>| ServerHealth {
            names_gone: None,
            lines_lost: None,
            has_file: true,
            has_certificates: true,
            search: None,
            indexes: Vec::new(),
            remade: Vec::new(),
            unread: Vec::new(),
            unharvested: Vec::new(),
            notices: None,
            queue: None,
            disk: None,
            zone: ServerZone {
                name: None,
                chosen: false,
                no_place: true,
            },
            last_change: last.map(at),
            version: "1.0.0".to_owned(),
            up_since: at("2026-12-24T08:00:00Z"),
        };
        let now = at("2026-12-24T12:00:00Z");
        assert!(!health(None).clock_is_behind(now));
        assert!(!health(Some("2026-12-24T12:05:00Z")).clock_is_behind(now));
        assert!(health(Some("2026-12-24T12:05:01Z")).clock_is_behind(now));
        assert_eq!(health(None).waiting(), 0);
    }
}
