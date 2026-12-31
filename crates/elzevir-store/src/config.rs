// SPDX-License-Identifier: GPL-3.0-or-later
//! Store limits, and the circulation values of the file that the store resolves policy
//! with. Defaults follow docs/architecture/05-implementation-decisions.md, §§1-2.

use std::num::NonZeroUsize;
use std::sync::Arc;

use elzevir_app::failures::FailureWatch;
use elzevir_app::modules::ModuleSwitches;
use elzevir_domain::opac_policy::OpacFile;
use elzevir_domain::policy::CirculationFile;
use elzevir_domain::technical_policy::TechnicalFile;
use jiff::tz::TimeZone;

/// Limits for one institution's store, and the file values its policy starts from.
#[derive(Debug, Clone)]
pub struct StoreConfig {
    /// Commands that may wait in the writer queue before [`crate::SubmitError::Busy`].
    pub queue_capacity: NonZeroUsize,
    /// Commands of bulk work that may wait in that queue at once, all of it together
    /// (docs/performance/t-med-01-writer-queue.md). A desk waits behind at most these.
    pub bulk_window: NonZeroUsize,
    /// Most commands the writer commits in one transaction.
    pub max_batch: NonZeroUsize,
    /// Read-only connections in the pool.
    pub readers: NonZeroUsize,
    /// The `[circulation]` values of `elzevir.toml`, handed over once when the store opens
    /// (ADR 0021, item 1); none when absent.
    pub circulation: CirculationFile,
    /// The `[opac]` values of `elzevir.toml` that the library may save instead; none when
    /// absent.
    pub opac: OpacFile,
    /// What the file says of the technical services, where the library saved nothing
    /// (docs/specs/operations/policy-choices.md, item 129).
    pub technical: TechnicalFile,
    /// The library's time zone, in which the writer dates what a command does without
    /// naming a moment of its own.
    pub time_zone: TimeZone,
    /// Which modules are on, shared with whoever else asks (docs/specs/operations/modules.md,
    /// item 7).
    pub modules: ModuleSwitches,
    /// Told of each read and each change that failed, shared with the pages
    /// (docs/specs/operations/operational-logs.md, items 7 to 10).
    pub failures: Arc<FailureWatch>,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            queue_capacity: NonZeroUsize::new(1024).unwrap_or(NonZeroUsize::MIN),
            bulk_window: NonZeroUsize::new(8).unwrap_or(NonZeroUsize::MIN),
            max_batch: NonZeroUsize::new(256).unwrap_or(NonZeroUsize::MIN),
            readers: NonZeroUsize::new(4).unwrap_or(NonZeroUsize::MIN),
            circulation: CirculationFile::default(),
            opac: OpacFile::default(),
            technical: TechnicalFile::default(),
            time_zone: TimeZone::UTC,
            modules: ModuleSwitches::default(),
            failures: Arc::default(),
        }
    }
}
