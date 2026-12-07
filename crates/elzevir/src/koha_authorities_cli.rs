// SPDX-License-Identifier: GPL-3.0-or-later
//! The switch's step for Koha's standalone authorities, before the catalog
//! (docs/specs/catalog/authority-merge.md, items 36 to 44).

use elzevir_app::commands::WriteCommand;
use elzevir_app::import::authority::koha::{
    BATCH, KohaAuthorityBatch, KohaAuthorityRow, LeftOut, koha_authorities,
};
use elzevir_store::ElzevirStore;

/// What the step wrote and left out, without headings (item 44).
#[derive(Debug, Default)]
pub(crate) struct AuthoritiesDone {
    /// Records written.
    pub(crate) records: usize,
    /// See-also links written.
    pub(crate) see_also: usize,
    /// `5XX` fields that name no record that moved, or need a review.
    pub(crate) see_also_left: usize,
    /// Identifiers an earlier record claimed.
    pub(crate) identifiers_left: usize,
    /// Rows left out, by `authid`.
    pub(crate) left: Vec<(u64, LeftOut)>,
}

/// Writes the records, then their see-also links, in batches of [`BATCH`] (item 43).
pub(crate) fn migrate(
    store: &ElzevirStore,
    origin: &str,
    rows: &[KohaAuthorityRow],
    org_code: Option<&str>,
) -> Result<AuthoritiesDone, String> {
    let plan = koha_authorities(rows, org_code);
    let mut done = AuthoritiesDone {
        see_also_left: plan.see_also_left,
        identifiers_left: plan.identifiers_left,
        left: plan.left,
        ..AuthoritiesDone::default()
    };
    let mut units = plan.units;
    while !units.is_empty() {
        let rest = units.split_off(units.len().min(BATCH));
        done.records += submit(
            store,
            KohaAuthorityBatch::Records {
                origin: origin.to_owned(),
                units: std::mem::replace(&mut units, rest),
            },
        )?;
    }
    for links in plan.see_also.chunks(BATCH) {
        done.see_also += submit(
            store,
            KohaAuthorityBatch::SeeAlso {
                origin: origin.to_owned(),
                links: links.to_vec(),
            },
        )?;
    }
    Ok(done)
}

fn submit(store: &ElzevirStore, batch: KohaAuthorityBatch) -> Result<usize, String> {
    let written = batch.len();
    store
        .submit(WriteCommand::MigrateKohaAuthorities(Box::new(batch)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    Ok(written)
}

/// The step's lines: counts, then each row left out by `authid` and reason.
pub(crate) fn report(done: &AuthoritiesDone) -> String {
    let mut lines = vec![format!(
        "authority records: {} brought, {} left out, {} see-also links, {} see-also fields \
         without a record, {} identifiers already claimed",
        done.records,
        done.left.len(),
        done.see_also,
        done.see_also_left,
        done.identifiers_left
    )];
    for (authid, why) in &done.left {
        lines.push(format!("  authid {authid}: {}", reason(*why)));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn reason(why: LeftOut) -> &'static str {
    match why {
        LeftOut::Empty => "no MARCXML",
        LeftOut::TooLarge => "MARCXML over 64 KiB",
        LeftOut::Unreadable => "MARCXML Elzevir cannot read",
        LeftOut::Repeated => "an earlier row has the same authid",
        LeftOut::NotAuthority(why) => why,
    }
}
