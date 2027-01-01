// SPDX-License-Identifier: GPL-3.0-or-later
//! The visits in front of the stations, in the memory of the server alone
//! (docs/specs/circulation/self-service.md, item 13). Nothing here is written anywhere.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::self_service::{Handed, Station, StationId};
use elzevir_domain::patron::PatronId;

use crate::security::random_token;

/// How much longer than the screen the server waits. The screen clears itself first; without its
/// script it asks again only after this, when the visit is over.
pub(super) const GRACE: Duration = Duration::from_secs(30);

/// Somebody in front of a station.
#[derive(Debug, Clone)]
pub(super) struct Visit {
    station: StationId,
    pub(super) patron: PatronId,
    /// The name the screen greets them with.
    pub(super) greeting: String,
    /// The patron may read several books in one go.
    pub(super) several: bool,
    /// What was lent in it.
    pub(super) lent: Vec<Handed>,
    idle: Duration,
    seen: Instant,
}

impl Visit {
    /// Of `patron`, with the name they are greeted with and whether they may read several books
    /// in one go.
    pub(super) fn new(
        station: &Station,
        patron: PatronId,
        (greeting, several): (String, bool),
    ) -> Self {
        Self {
            station: station.id,
            patron,
            greeting,
            several,
            lent: Vec::new(),
            idle: Duration::from_secs(u64::from(station.entry.idle_seconds)),
            seen: Instant::now(),
        }
    }

    fn stands(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.seen) < self.idle + GRACE
    }
}

/// The visits going on, by an unguessable number.
#[derive(Default)]
pub(super) struct Visits(Mutex<HashMap<String, Visit>>);

impl Visits {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Visit>> {
        // A poisoned lock only means a request panicked mid-update of one visit.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a visit, which ends the one before at the same station.
    pub(super) fn start(&self, visit: Visit) -> Result<String, getrandom::Error> {
        let id = random_token()?;
        let now = Instant::now();
        let mut visits = self.lock();
        visits.retain(|_, other| other.stands(now) && other.station != visit.station);
        visits.insert(id.clone(), visit);
        Ok(id)
    }

    /// The visit `id` at `station`, which goes on; `None` once it ended.
    pub(super) fn touch(&self, id: &str, station: StationId) -> Option<Visit> {
        let now = Instant::now();
        let mut visits = self.lock();
        let visit = visits.get_mut(id)?;
        if !visit.stands(now) || visit.station != station {
            visits.remove(id);
            return None;
        }
        visit.seen = now;
        Some(visit.clone())
    }

    /// A book was lent in the visit.
    pub(super) fn lent(&self, id: &str, book: Handed) {
        if let Some(visit) = self.lock().get_mut(id) {
            visit.lent.push(book);
        }
    }

    /// A book lent in the visit was renewed in it.
    pub(super) fn renewed(&self, id: &str, book: &Handed) {
        if let Some(visit) = self.lock().get_mut(id) {
            for lent in &mut visit.lent {
                if lent.barcode == book.barcode {
                    lent.due.clone_from(&book.due);
                }
            }
        }
    }

    /// Ends the visit.
    pub(super) fn end(&self, id: &str) -> Option<Visit> {
        let ended = self.lock().remove(id)?;
        ended.stands(Instant::now()).then_some(ended)
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::self_service::StationEntry;
    use elzevir_domain::catalog::BranchId;

    use super::*;

    fn station(id: i64, idle_seconds: u16) -> Station {
        Station {
            id: StationId(id),
            row_version: 1,
            entry: StationEntry {
                idle_seconds,
                ..StationEntry::new(BranchId(1))
            },
            branch_name: "Central".to_owned(),
            authorized: None,
            code_until: None,
            last_used: None,
        }
    }

    #[test]
    fn a_visit_is_of_one_station_and_ends_with_the_next_one() -> Result<(), getrandom::Error> {
        let visits = Visits::default();
        let (door, hall) = (station(1, 60), station(2, 60));
        let first = visits.start(Visit::new(&door, PatronId(1), (String::new(), false)))?;
        let other = visits.start(Visit::new(&hall, PatronId(2), (String::new(), false)))?;
        assert!(visits.touch(&first, door.id).is_some());
        let second = visits.start(Visit::new(&door, PatronId(3), (String::new(), false)))?;
        assert!(visits.touch(&first, door.id).is_none());
        assert!(visits.touch(&other, hall.id).is_some());
        // Taken to another station, it is over.
        assert!(visits.touch(&second, hall.id).is_none());
        assert!(visits.touch(&second, door.id).is_none());
        Ok(())
    }

    #[test]
    fn a_visit_without_use_is_over() -> Result<(), getrandom::Error> {
        let visits = Visits::default();
        let mut visit = Visit::new(&station(1, 15), PatronId(1), (String::new(), false));
        let long_ago = Instant::now().checked_sub(Duration::from_secs(15) + GRACE);
        // A computer that just started has no such moment.
        let Some(long_ago) = long_ago else {
            return Ok(());
        };
        visit.seen = long_ago;
        let id = visits.start(visit)?;
        assert!(visits.touch(&id, StationId(1)).is_none());
        Ok(())
    }
}
