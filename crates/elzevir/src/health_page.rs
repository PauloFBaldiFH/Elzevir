// SPDX-License-Identifier: GPL-3.0-or-later
//! How the server is, as the staff page of the system's health asks
//! (docs/specs/operations/system-health.md). It reads what is already recorded: the
//! database, the indexes, the probe of the local health, and the disk.

use std::path::PathBuf;
use std::sync::Arc;

use elzevir_app::system_health::{
    DiskSpace, FiledName, HealthReader, IndexCount, IndexName, IndexedDocuments, NOTICE_DAYS,
    REFUSAL_DAYS, SearchHealth, ServerHealth, StoredHealth,
};
use elzevir_domain::notice::Transport;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};

use crate::health::Probe;

/// The channels the library set up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SetUp {
    /// The mail server.
    pub email: bool,
    /// A channel to the phone.
    pub mobile: bool,
}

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
        };
        let first = once();
        if first.documents == first.rows {
            first
        } else {
            once()
        }
    }

    fn disk(&self) -> Option<DiskSpace> {
        Some(DiskSpace {
            free: fs4::available_space(&self.directory).ok()?,
            database: self.store.database_size().ok()?,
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
                    let set_up = match notices.channel {
                        Transport::Email => self.set_up.email,
                        Transport::Mobile => self.set_up.mobile,
                        Transport::Print => true,
                    };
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
            indexes,
            search: self.search(),
            notices,
            queue: self
                .store
                .write_queue(today.saturating_sub((REFUSAL_DAYS - 1).days()))
                .ok(),
            disk: self.disk(),
            last_change: self.store.last_change().ok().flatten(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            up_since: self.server.0,
        }
    }
}
