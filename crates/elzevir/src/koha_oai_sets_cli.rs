// SPDX-License-Identifier: GPL-3.0-or-later
//! The OAI-PMH sets of `switch-from-koha` (docs/specs/opac/oai-pmh.md, items 11j and 11k).

use std::fmt::Write as _;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::koha_migration::{KohaOaiSet, KohaPlan, OaiSetLeftover};
use elzevir_app::oai::{OaiSetCommand, OaiSetRefusal};
use elzevir_store::{CommandFailed, ElzevirStore};

/// What the step did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OaiSetsDone {
    /// The `setSpec` of each set brought.
    pub(crate) brought: Vec<String>,
    /// Sets left out because no search says the same as their rules.
    pub(crate) left: Vec<(KohaOaiSet, OaiSetLeftover)>,
    /// The `setSpec` of the sets that Elzevir refuses, and why.
    pub(crate) refused: Vec<(String, OaiSetRefusal)>,
}

/// The sets, after the catalog, whose codes name the places.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<OaiSetsDone, String> {
    let places = store.koha_places().map_err(|e| e.to_string())?;
    let planned = plan.oai_sets_plan(&places);
    let mut done = OaiSetsDone {
        left: planned.left,
        ..OaiSetsDone::default()
    };
    for set in planned.sets {
        let spec = set.spec.clone();
        let answer = store
            .submit(WriteCommand::OaiSets(OaiSetCommand::Add(set)))
            .map_err(|e| e.to_string())?
            .wait();
        match answer {
            Ok(_) => done.brought.push(spec),
            Err(CommandFailed::Rejected(WriteRefusal::OaiSets(refusal))) => {
                done.refused.push((spec, refusal));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(done)
}

const fn leftover(why: OaiSetLeftover) -> &'static str {
    match why {
        OaiSetLeftover::NoRule => "it has no rule",
        OaiSetLeftover::Field => "no search of the OPAC reads that field the same way",
        OaiSetLeftover::Absence => "no search asks for what a record does not have",
        OaiSetLeftover::Code => "the catalog has no place with that code",
        OaiSetLeftover::Combination => "one search cannot say that combination",
    }
}

/// The report: the sets are the library's settings, so each one left out is named with its
/// rules, to be made again from a search.
pub(crate) fn report(done: &OaiSetsDone) -> String {
    let mut text = format!(
        "sets for harvest (OAI-PMH): {} brought, {} left out\n",
        done.brought.len(),
        done.left.len() + done.refused.len()
    );
    // Writing to a String cannot fail.
    for (set, why) in &done.left {
        let rules = if set.rules.is_empty() {
            String::new()
        } else {
            format!(" ({})", set.said_rules())
        };
        writeln!(
            text,
            "set {} \"{}\" left out because {}{rules}",
            set.spec,
            set.name,
            leftover(*why)
        )
        .unwrap_or_default();
    }
    for (spec, refusal) in &done.refused {
        writeln!(text, "set {spec} left out: {refusal}").unwrap_or_default();
    }
    if !done.left.is_empty() || !done.refused.is_empty() {
        text.push_str(
            "make a set left out from a search, under Administration > Harvest by other catalogs\n",
        );
    }
    text
}
