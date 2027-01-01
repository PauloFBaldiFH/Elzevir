// SPDX-License-Identifier: GPL-3.0-or-later
//! A harvest that ends while its page is read.
use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_app::harvest_sources::{DailyResults, HarvestRunId};
use elzevir_app::staff::StaffId;

use super::*;

const ID: HarvestSourceId = HarvestSourceId(3);

/// One repository whose harvest ends right after the first thing read of it.
#[derive(Default)]
struct Ending(AtomicBool);

impl Ending {
    /// Whether it had ended before this reading.
    fn ended(&self) -> bool {
        self.0.swap(true, Ordering::SeqCst)
    }
}

impl HarvestSources for Ending {
    fn harvest_sources(&self) -> Result<Vec<HarvestSource>, HarvestSourceError> {
        let ended = self.ended();
        Ok(vec![HarvestSource {
            id: ID,
            fields: HarvestSourceFields {
                name: "Rede".to_owned(),
                address: "https://repositorio.example/oai".to_owned(),
                holds: Holds::Records,
                format: "marcxml".to_owned(),
                set: None,
                own_network: false,
                paused: false,
                daily: false,
                report_to: None,
            },
            row_version: 1,
            last_done: ended.then_some(Timestamp::UNIX_EPOCH),
            daily_by: None,
        }])
    }

    fn harvest_runs(&self, source: HarvestSourceId) -> Result<Vec<HarvestRun>, HarvestSourceError> {
        let ended = self.ended();
        Ok(vec![HarvestRun {
            id: HarvestRunId(1),
            source,
            operator: StaffId(1),
            login: None,
            asked: Timestamp::UNIX_EPOCH,
            from: None,
            again: false,
            holds: Holds::Records,
            state: if ended {
                HarvestState::Done
            } else {
                HarvestState::Running
            },
            ended: ended.then_some(Timestamp::UNIX_EPOCH),
            counts: HarvestCounts::default(),
            batch: None,
            problem: None,
            refused: Vec::new(),
            automatic: false,
            mail: None,
        }])
    }

    fn deleted_there(
        &self,
        _: HarvestSourceId,
    ) -> Result<(Vec<DeletedThere>, usize), HarvestSourceError> {
        Ok((Vec::new(), usize::from(self.ended())))
    }

    fn authorities_there(
        &self,
        _: HarvestSourceId,
        _: &str,
    ) -> Result<(Vec<AuthorityThere>, usize), HarvestSourceError> {
        Ok((Vec::new(), usize::from(self.ended())))
    }

    fn open_harvest(&self) -> Result<Option<HarvestRun>, HarvestSourceError> {
        Ok(None)
    }

    fn harvest_to_tell(&self) -> Result<Option<HarvestRun>, HarvestSourceError> {
        Ok(None)
    }

    fn daily_results(&self, _: StaffId) -> Result<DailyResults, HarvestSourceError> {
        Ok(DailyResults::default())
    }

    fn record_numbered(&self, _: &str, _: &str) -> Result<Option<Vec<u8>>, HarvestSourceError> {
        Ok(None)
    }

    fn change_harvest(
        &self,
        _: Option<StaffId>,
        _: HarvestSourceCommand,
    ) -> Result<HarvestSourceId, HarvestSourceError> {
        Err(HarvestSourceError::Busy)
    }
}

#[test]
fn a_page_that_says_a_harvest_ended_shows_what_it_left() {
    let port = Ending::default();
    // It ends during the first page, which says it goes on, or shows all that it left.
    for _ in 0..2 {
        let read = Reading::of(&port, ID, "repositorio.example").unwrap();
        let ended = !read.runs[0].state.is_open();
        let left = read.proposed.is_some() && read.deleted.1 == 1 && read.authorities.1 == 1;
        assert!(!ended || left);
    }
    assert!(!Reading::of(&port, ID, "").unwrap().runs[0].state.is_open());
}
