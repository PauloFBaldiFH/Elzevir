// SPDX-License-Identifier: GPL-3.0-or-later
//! Prints, for each Instance of a data directory that the cover run would look up, the
//! ISBN it would send to the cover sources: one `instance<TAB>isbn` line each, for the
//! copy check of covers (docs/specs/catalog/covers.md, section 4). Run it on a copy of the
//! data directory, with no server using it:
//!
//!     cargo run --release -p elzevir --example cover_isbns -- DATA_DIR > elzevir-isbns.tsv
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "check tool: fails loudly"
)]

use std::io::Write as _;
use std::path::PathBuf;

use elzevir_app::cover_lookup::{CoverCandidates, LOOKUP_BATCH};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

fn main() {
    let data_dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: cover_isbns DATA_DIR"),
    );
    let store = ElzevirStore::open(
        &data_dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let now = Timestamp::now();
    let mut out = std::io::stdout().lock();
    let mut after = None;
    loop {
        let page = store.candidates(after, LOOKUP_BATCH).unwrap();
        let Some(last) = page.last() else { break };
        after = Some(last.instance);
        for candidate in &page {
            let isbn = candidate.due(now).unwrap_or_default();
            writeln!(out, "{}\t{isbn}", candidate.instance.0).unwrap();
        }
    }
}
