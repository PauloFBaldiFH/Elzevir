// SPDX-License-Identifier: GPL-3.0-or-later
//! The local covers of `migrate-koha` and `switch-from-koha`: Koha's `cover_images`
//! (docs/specs/catalog/covers.md, items 14 to 17).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::covers::{CoverCommand, CoverOutput, MAX_COVERS};
use elzevir_app::koha_migration::{CoverLeftover, CoversRead, KohaCoversMigrated, KohaPlan};
use elzevir_store::ElzevirStore;

/// The covers, prepared here and written in one command, after the catalog.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(KohaCoversMigrated, CoversRead), String> {
    let (batch, read) = plan.covers_batch();
    let answer = store
        .submit(WriteCommand::Cover(CoverCommand::MigrateKoha {
            batch: Box::new(batch),
            at: jiff::Timestamp::now(),
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Cover(CoverOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

const fn reason(why: CoverLeftover) -> &'static str {
    match why {
        CoverLeftover::Unlinked => "a cover of neither a record nor an Item",
        CoverLeftover::ItemOnly => "a cover of an Item without its record",
        CoverLeftover::TooBig => "an image larger than 5 MiB",
        CoverLeftover::NotAnImage => "not a PNG, JPEG, GIF or WebP image",
        CoverLeftover::Damaged => "an image that cannot be read",
        CoverLeftover::TooManyPixels => "an image with more than 40 million pixels",
    }
}

/// The report: counts only, never an image or a record (item 15).
pub(crate) fn report(done: &KohaCoversMigrated, read: &CoversRead) -> String {
    let mut text = format!(
        "covers: {} migrated to {} Instances, {} from an earlier switch replaced; {} of \
         them covers of an Item, kept on its record\n",
        done.added, done.instances, done.replaced, read.item_covers,
    );
    // Writing to a String cannot fail.
    if done.no_record > 0 {
        writeln!(
            text,
            "covers left out: {} whose record did not come",
            done.no_record
        )
        .unwrap_or_default();
    }
    if done.too_many > 0 {
        writeln!(
            text,
            "covers left out: {} past the {MAX_COVERS} an Instance keeps",
            done.too_many
        )
        .unwrap_or_default();
    }
    for (why, count) in &read.left {
        writeln!(text, "covers left out: {count}: {}", reason(*why)).unwrap_or_default();
    }
    // Item 17: Elzevir shows every cover it keeps.
    if done.added > 0 && !(read.shown.staff && read.shown.opac) {
        let off = match (read.shown.staff, read.shown.opac) {
            (false, false) => "in the staff interface and the OPAC",
            (true, false) => "in the OPAC",
            _ => "in the staff interface",
        };
        writeln!(
            text,
            "covers: Koha had local covers off {off}; Elzevir shows them everywhere"
        )
        .unwrap_or_default();
    }
    text
}
