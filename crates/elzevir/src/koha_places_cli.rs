// SPDX-License-Identifier: GPL-3.0-or-later
//! The names of Koha's shelving locations and collections in the switch
//! (docs/specs/migration/koha-cutover.md, item 8a).

use std::fmt::Write as _;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::codes::{CodeTable, NamingCount};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::KohaPlan;
use elzevir_store::ElzevirStore;

/// Names the locations and collections that still have only their code, and reports it.
pub(crate) fn run(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let answer = store
        .submit(WriteCommand::Catalog(CatalogCommand::NameKohaPlaces(
            plan.place_names.clone(),
        )))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Catalog(CatalogOutput::CodesNamed(counts)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    let mut report = String::new();
    for (table, count) in CodeTable::ALL.iter().zip(counts) {
        if matches!(table, CodeTable::Location | CodeTable::Collection) {
            report.push_str(&line(*table, count));
        }
    }
    if plan.place_names_left > 0 {
        // Writing to a String cannot fail.
        writeln!(
            report,
            "  {} without a name in Koha, or with a code or name too long: they keep the code",
            plan.place_names_left
        )
        .unwrap_or_default();
    }
    Ok(report)
}

fn line(table: CodeTable, count: NamingCount) -> String {
    format!(
        "{}: {} named as in Koha, {} already named, {} in Koha's list that nothing uses, \
         which do not come\n",
        table.name(),
        count.renamed,
        count.unchanged,
        count.unused
    )
}
