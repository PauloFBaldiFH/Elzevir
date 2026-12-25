// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoes the newest import of a disposable data folder and times it
//! (docs/evidence/import-v4/scale/README.md).
//!
//! ```sh
//! cargo run --release -p elzevir --example undo_import -- DATA OPERATOR
//! ```
//!
//! It asks the writer slice by slice, as the staff screen does, and prints a
//! TSV line for each tenth of the records: how many went back, the seconds
//! since the start, and the longest slice of that tenth in milliseconds,
//! which is how long a desk could wait for it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogOutput;
use elzevir_app::editing::{CatalogEditor as _, Edit};
use elzevir_app::import::register::{ImportCommand, ImportStep};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BatchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn main() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let data = PathBuf::from(arguments.next().ok_or("give the data folder")?);
    let operator = arguments
        .next()
        .and_then(|text| text.parse().ok())
        .map(StaffId)
        .ok_or("give the number of the staff account that undoes it")?;
    let path = data.join("elzevir.db");
    let db = rusqlite::Connection::open(&path).map_err(|error| error.to_string())?;
    let (batch, records): (i64, i64) = db
        .query_row(
            "SELECT batch_id, count(*) FROM import_batch_rows WHERE entity_kind = 3 \
             GROUP BY batch_id ORDER BY batch_id DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|error| error.to_string())?;
    drop(db);
    let records = usize::try_from(records).map_err(|error| error.to_string())?;
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
        .map_err(|error| error.to_string())?;
    println!("records\tseconds\tlongest_slice_ms");
    let tenth = records.div_ceil(10).max(1);
    let (mut done, mut left, mut next) = (0_usize, 0_usize, tenth);
    let mut longest = Duration::ZERO;
    let begun = Instant::now();
    loop {
        let asked = Instant::now();
        let command = Edit::Import(ImportCommand::Undo {
            batch: BatchId(batch),
            at: jiff::Timestamp::now(),
        });
        let output = store
            .apply(operator, command)
            .map_err(|error| error.to_string())?;
        longest = longest.max(asked.elapsed());
        let CatalogOutput::Import(ImportStep::Undone(slice)) = output else {
            return Err("the writer answered with another result".to_owned());
        };
        done += slice.back.len();
        left += slice.left.len();
        if done + left >= next || slice.finished {
            println!(
                "{done}\t{:.1}\t{}",
                begun.elapsed().as_secs_f64(),
                longest.as_millis()
            );
            longest = Duration::ZERO;
            next += tenth;
        }
        if slice.finished {
            println!("# {done} went back, {left} stayed, of {records}");
            return Ok(());
        }
    }
}
