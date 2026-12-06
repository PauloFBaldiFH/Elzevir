// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial frequencies and numbering patterns of `migrate-koha` and `switch-from-koha`
//! (docs/specs/serials/frequencies-and-patterns.md, items 21 to 25).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaSerialsMigrated, NamedRow, SerialsRead};
use elzevir_app::serials::{SerialCommand, SerialOutput};
use elzevir_domain::serial::frequency::RuleRefusal;
use elzevir_domain::serial::numbering::{PatternRepair, Slot};
use elzevir_store::ElzevirStore;

/// The frequencies and patterns, written in one command.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(KohaSerialsMigrated, SerialsRead), String> {
    let (batch, read) = plan.serials_batch();
    let answer = store
        .submit(WriteCommand::Serials(SerialCommand::MigrateKoha {
            batch: Box::new(batch),
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Serials(SerialOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

const fn refusal(why: RuleRefusal) -> &'static str {
    match why {
        RuleRefusal::BadCount => "a count outside 1 to 99",
        RuleRefusal::BothAboveOne => "both counts above 1",
        RuleRefusal::UnknownUnit => "an unknown unit",
    }
}

const fn letter(slot: Slot) -> &'static str {
    match slot {
        Slot::X => "X",
        Slot::Y => "Y",
        Slot::Z => "Z",
    }
}

fn repair(repair: &PatternRepair) -> String {
    match repair {
        PatternRepair::KeptAsText(word) => format!("{{{word}}} kept as text"),
        PatternRepair::StepSetToOne(slot) => format!("counter {} every set to 1", letter(*slot)),
        PatternRepair::FilledWithZero(slot) => {
            format!("counter {}'s empty numbers read as 0", letter(*slot))
        }
        PatternRepair::Clamped(slot) => {
            format!("counter {}'s numbers brought within ±999999", letter(*slot))
        }
    }
}

fn row(named: &NamedRow) -> String {
    format!("{} \"{}\"", named.koha_id, named.name)
}

/// The report: names and numbering rules only, which are the library's settings, never
/// patron data (items 22 to 24).
pub(crate) fn report(done: &KohaSerialsMigrated, read: &SerialsRead) -> String {
    let mut text = format!(
        "serial frequencies: {} as factory rows, {} of the library; numbering patterns: {} \
         as factory rows, {} of the library; {} found again from an earlier switch\n",
        done.factory_frequencies,
        done.library_frequencies,
        done.factory_patterns,
        done.library_patterns,
        done.again,
    );
    // Writing to a String cannot fail.
    for (named, why) in &read.refused {
        writeln!(
            text,
            "serial frequency left out: {}: {}",
            row(named),
            refusal(*why)
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.frequency_names {
        writeln!(
            text,
            "serial frequency {} became the factory row {}",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.pattern_names {
        writeln!(
            text,
            "numbering pattern {} became the factory row {}",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, factory) in &read.resembling {
        writeln!(
            text,
            "numbering pattern {} has the counters of the factory row {} with another \
             formula; both are kept, retire one of them",
            row(named),
            factory.key()
        )
        .unwrap_or_default();
    }
    for (named, repairs) in &read.repaired {
        let repairs: Vec<String> = repairs.iter().map(repair).collect();
        writeln!(
            text,
            "numbering pattern {} repaired: {}; check it",
            row(named),
            repairs.join(", ")
        )
        .unwrap_or_default();
    }
    for named in &read.empty_formulas {
        writeln!(
            text,
            "numbering pattern {} had an empty formula, kept as one space",
            row(named)
        )
        .unwrap_or_default();
    }
    for (named, name) in &read.renamed {
        writeln!(text, "{} comes as \"{name}\"", row(named)).unwrap_or_default();
    }
    if read.shortened > 0 {
        writeln!(
            text,
            "numbering patterns: {} with a description or counter label cut to fit",
            read.shortened
        )
        .unwrap_or_default();
    }
    text
}
