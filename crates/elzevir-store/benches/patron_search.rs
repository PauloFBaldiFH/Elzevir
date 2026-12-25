// SPDX-License-Identifier: GPL-3.0-or-later
//! Store latency of the staff patron search at three library sizes
//! (docs/specs/circulation/patrons.md, item 10; task W1-20). A card scan must cost the same
//! in every size, and so must a name only one patron has (item 52; task W2-08); a name nobody
//! has is then looked for inside the words, which reads every patron.

use std::time::{Duration, Instant};

use elzevir_app::patrons::{PatronDesk, PatronQuery};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{Connection, params};

/// A valid CPF, given to the patron in the middle of the library.
const CPF: &str = "52998224725";
const SAMPLES: usize = 51;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Cargo passes --bench for measurements. Discovery must not run the workload.
    if !std::env::args().any(|arg| arg == "--bench") {
        return Ok(());
    }
    println!("patrons,search,rows,p50_us,p95_us");
    for patrons in [1_000_u32, 20_000, 100_000] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("synthetic.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)?.shutdown()?;
        // A synthetic library; the fixture connection closes before the store opens again
        // so the product keeps exclusive ownership of its writer.
        seed(&Connection::open(&path)?, patrons)?;
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)?;
        let middle = patrons / 2;
        let searches = [
            ("card number", format!("V{middle:06}")),
            ("former card number", format!("F{middle:06}")),
            ("CPF", CPF.to_owned()),
            ("a name every patron has", "Leitor".to_owned()),
            ("a name one patron has", format!("Leitor {}", patrons - 1)),
            ("a name nobody has", "Ninguem".to_owned()),
        ];
        for (label, text) in searches {
            let query = PatronQuery::parse(&text).ok_or("empty query")?;
            let (rows, p50, p95) = measure(&store, &query)?;
            println!(
                "{patrons},{label},{rows},{},{}",
                p50.as_micros(),
                p95.as_micros()
            );
        }
        store.shutdown()?;
    }
    Ok(())
}

/// Median and 95th percentile of [`SAMPLES`] searches, after one warm-up.
fn measure(
    store: &ElzevirStore,
    query: &PatronQuery,
) -> Result<(usize, Duration, Duration), Box<dyn std::error::Error>> {
    let rows = store.search(elzevir_app::staff::StaffId(0), query)?.len();
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        store.search(elzevir_app::staff::StaffId(0), query)?;
        times.push(started.elapsed());
    }
    times.sort_unstable();
    let p50 = *times.get(SAMPLES / 2).ok_or("missing median")?;
    let p95 = *times.get(SAMPLES * 95 / 100).ok_or("missing p95")?;
    Ok((rows, p50, p95))
}

/// `patrons` fictional patrons spread over 97 surnames, each with a former card number.
/// The statistics are gathered while the library has one patron, as after a bulk import,
/// so the bench also proves that the plan does not depend on them.
fn seed(db: &Connection, patrons: u32) -> rusqlite::Result<()> {
    db.execute_batch(
        "INSERT INTO branches (name) VALUES ('Synthetic');
         INSERT INTO patron_categories (name, enrolment_months) VALUES ('Synthetic', 12);
         INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
         VALUES ('V000000', 'Volume0', 'Leitor 0', 1, 1, '2026-01-01', '2027-01-01');
         ANALYZE;",
    )?;
    db.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
         SELECT printf('V%06d', i), 'Volume' || (i % 97), 'Leitor ' || i, 1, 1,
                '2026-01-01', '2027-01-01'
         FROM n",
        [patrons],
    )?;
    db.execute_batch(
        "INSERT INTO patron_former_cards (cardnumber, patron_id, replaced_on)
         SELECT 'F' || substr(cardnumber, 2), id, '2026-06-01' FROM patrons;",
    )?;
    db.execute(
        "UPDATE patrons SET cpf = ?1 WHERE cardnumber = printf('V%06d', ?2)",
        params![CPF, patrons / 2],
    )?;
    Ok(())
}
