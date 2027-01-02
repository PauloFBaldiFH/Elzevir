// SPDX-License-Identifier: GPL-3.0-or-later
//! How the server is, as the staff page of the system's health asks
//! (docs/specs/operations/system-health.md). It reads what is already recorded: the
//! database, the indexes, the probe of the local health, and the disk.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use elzevir_app::oai::{self, OaiCatalog as _};
use elzevir_app::system_health::{
    ChannelSetUp, DiskSpace, FiledName, HealthReader, IndexCount, IndexName, IndexedDocuments,
    NOTICE_DAYS, REFUSAL_DAYS, SearchHealth, ServerHealth, ServerZone, StoredHealth,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::notice::Transport;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};

use crate::health::Probe;
use crate::notice_queue::RefusedKeys;

/// The channels the library set up.
#[derive(Debug, Clone)]
pub(crate) struct SetUp {
    /// The mail server.
    pub email: ChannelSetUp,
    /// The channels to the phone.
    pub mobile: ChannelSetUp,
    /// What the senders found of their keys.
    pub keys: Arc<RefusedKeys>,
    /// Whether the library chose its time zone.
    pub zone_chosen: bool,
}

impl SetUp {
    /// What `loaded` configures, what of it waits for its secret, and where the senders say
    /// what became of their `keys`.
    pub(crate) fn of(loaded: &crate::config::Loaded, keys: Arc<RefusedKeys>) -> Self {
        const EMAIL: &str = "notices.email.";
        let (email, mobile): (Vec<_>, Vec<_>) = (loaded.missing_secrets.iter())
            .copied()
            .partition(|key| key.starts_with(EMAIL));
        let state = |missing: Vec<&'static str>, on: bool| match (missing.is_empty(), on) {
            (false, _) => ChannelSetUp::NoSecret(missing),
            (true, true) => ChannelSetUp::On,
            (true, false) => ChannelSetUp::Off,
        };
        Self {
            email: state(email, loaded.mail.is_some()),
            mobile: state(mobile, !loaded.phone.is_empty()),
            keys,
            zone_chosen: loaded.zone_chosen,
        }
    }

    /// How `transport` is now.
    fn now(&self, transport: Transport) -> ChannelSetUp {
        let set_up = match transport {
            Transport::Email => &self.email,
            Transport::Mobile => &self.mobile,
            Transport::Print => &ChannelSetUp::On,
        };
        if *set_up == ChannelSetUp::On && self.keys.has(transport) {
            ChannelSetUp::KeyRefused
        } else {
            set_up.clone()
        }
    }
}

/// How often the lines of the log are counted.
const LOG_COUNTED_EVERY: Duration = Duration::from_hours(1);

/// The server, as it reads itself.
pub(crate) struct Reader {
    /// The database.
    pub store: Arc<ElzevirStore>,
    /// Every index, with its name.
    pub indexes: Vec<(IndexName, Arc<dyn IndexedDocuments>)>,
    /// When this server started, and what the indexer last said.
    pub server: (Timestamp, Arc<Probe>),
    /// Where the data is.
    pub directory: PathBuf,
    /// The channels of the notices.
    pub set_up: SetUp,
    /// The library's time zone.
    pub time_zone: TimeZone,
    /// The names `elzevir.toml` writes for rows the library may rename on a screen.
    pub filed: Vec<FiledName>,
    /// Whether the data directory had `elzevir.toml` when the server started.
    pub has_file: bool,
    /// When the lines the History lost were counted, and how many.
    pub lines_lost: Mutex<Option<(Instant, u64)>>,
}

impl Reader {
    /// The changes on their way: those after the last one that every index has.
    fn search(&self) -> Option<SearchHealth> {
        let mut last = i64::MAX;
        for (_, index) in &self.indexes {
            last = last.min(index.last_change().ok()?);
        }
        Some(SearchHealth {
            changes: self.store.waiting_changes(last).ok()?,
            failed: self.server.1.index_failed(),
        })
    }

    /// Counts `index` and what the database has for it. A change that arrives between the two
    /// makes them differ for a moment, so a difference is counted once more.
    fn count(&self, name: IndexName, index: &dyn IndexedDocuments) -> IndexCount {
        let once = || IndexCount {
            index: name,
            documents: index.documents().ok(),
            rows: self.store.rows_of(name).ok(),
            unread: u64::try_from(index.unread().len()).unwrap_or(u64::MAX),
        };
        let first = once();
        if first.documents == first.rows {
            first
        } else {
            once()
        }
    }

    /// Whether the harvest still has to leave `record` out. One the database cannot give
    /// now stays told.
    fn unwritable(&self, record: InstanceId) -> bool {
        let store = self.store.as_ref();
        match store.header(record) {
            Ok(Some(header)) if !header.deleted => oai::marc(store, record, false).is_err(),
            Ok(_) => false,
            Err(_) => true,
        }
    }

    /// The lines the History lost, counted once an hour: the page of Administration reads the
    /// health each time it opens, and the log of a busy library is long.
    fn lines_lost(&self) -> Option<u64> {
        let mut kept = self.lines_lost.lock().ok()?;
        if let Some((read, lost)) = *kept
            && read.elapsed() < LOG_COUNTED_EVERY
        {
            return Some(lost);
        }
        let lost = self.store.lines_lost().ok()?;
        *kept = Some((Instant::now(), lost));
        Some(lost)
    }

    fn disk(&self) -> Option<DiskSpace> {
        Some(DiskSpace {
            free: fs4::available_space(&self.directory).ok()?,
            database: self.store.database_size().ok()?,
            uncleaned: self.store.deleted_data_due().ok()?.is_some(),
        })
    }
}

impl HealthReader for Reader {
    fn read(&self) -> ServerHealth {
        let today = Timestamp::now().to_zoned(self.time_zone.clone()).date();
        // Seven days, today among them.
        let since = today.saturating_sub((NOTICE_DAYS - 1).days());
        let notices = self.store.channel_notices(since).ok().map(|channels| {
            channels
                .into_iter()
                .map(|notices| {
                    let set_up = self.set_up.now(notices.channel);
                    (notices, set_up)
                })
                .collect()
        });
        let indexes = self
            .indexes
            .iter()
            .map(|(name, index)| self.count(*name, index.as_ref()))
            .collect();
        ServerHealth {
            names_gone: self.store.names_gone(&self.filed).ok(),
            has_file: self.has_file,
            has_certificates: crate::http_client::has_certificates(),
            indexes,
            remade: self.server.1.indexes_remade(),
            unread: self
                .indexes
                .iter()
                .flat_map(|(_, index)| index.unread())
                .collect(),
            unharvested: self.server.1.unharvested(|record| self.unwritable(record)),
            search: self.search(),
            notices,
            queue: self
                .store
                .write_queue(today.saturating_sub((REFUSAL_DAYS - 1).days()))
                .ok(),
            disk: self.disk(),
            lines_lost: self.lines_lost(),
            last_change: self.store.last_change().ok().flatten(),
            zone: ServerZone {
                name: self.time_zone.iana_name().map(str::to_owned),
                chosen: self.set_up.zone_chosen,
                no_place: elzevir_domain::clock::follows_no_place(&self.time_zone),
            },
            version: env!("CARGO_PKG_VERSION").to_owned(),
            up_since: self.server.0,
        }
    }
}
