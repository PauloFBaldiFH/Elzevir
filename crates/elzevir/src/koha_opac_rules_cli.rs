// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha hid from the public, as the rules of the OPAC, in `switch-from-koha`
//! (docs/specs/catalog/opac-visibility.md, items 22 to 25).

use std::fmt::Write as _;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_opac_rules::KohaHiding;
use elzevir_app::opac_rules::{MAX_RULES, OpacRulesCommand, OpacRulesStore};
use elzevir_store::ElzevirStore;

/// Saves the rules, after the Items and the names of their places, and reports them.
pub(crate) fn run(store: &ElzevirStore, hiding: &KohaHiding) -> Result<String, String> {
    if hiding.is_empty() {
        return Ok("what the public does not see: Koha hid no item by rule\n".to_owned());
    }
    let places = store.koha_places().map_err(|e| e.to_string())?;
    let found = hiding.rules(&places);
    // Koha's default is Elzevir's too, so only the other answer is a choice to keep.
    let hide_emptied_records = hiding.keeps_emptied_records.then_some(false);
    let brought = store.koha_patron_categories().map_err(|e| e.to_string())?;
    let exempt_categories: Vec<_> = hiding
        .exempt
        .iter()
        .filter_map(|code| brought.get(code).copied())
        .collect();
    let exempt = exempt_categories.len();
    let row_version = store.opac_rules().map_err(|e| e.to_string())?.row_version;
    store
        .submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules: found.rules.clone(),
            hide_emptied_records,
            exempt_categories,
            row_version,
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let hidden = store
        .hidden_by(&found.rules, hide_emptied_records)
        .map_err(|e| e.to_string())?;
    let mut text = format!(
        "what the public does not see: {} rules from Koha, hiding {} items and {} records left \
         without a visible one\n",
        found.rules.len(),
        hidden.copies,
        hidden.records
    );
    // Writing to a String cannot fail.
    for (column, values) in &found.unmatched {
        writeln!(
            text,
            "  {column}: {values} of its values name nothing the switch brought"
        )
        .unwrap_or_default();
    }
    if found.over > 0 {
        writeln!(
            text,
            "  {} rules past the {MAX_RULES} a library keeps were left out: review what the \
             public sees",
            found.over
        )
        .unwrap_or_default();
    }
    if hiding.keeps_emptied_records {
        text.push_str("  records whose items are all hidden stay in the OPAC, as in Koha\n");
    }
    if exempt > 0 {
        writeln!(
            text,
            "  {exempt} patron categories see them all the same in the OPAC, signed in, as in Koha"
        )
        .unwrap_or_default();
    }
    if exempt < hiding.exempt.len() {
        writeln!(
            text,
            "  OpacHiddenItemsExceptions: {} of its codes name no patron category the switch \
             brought",
            hiding.exempt.len() - exempt
        )
        .unwrap_or_default();
    }
    Ok(text)
}
