// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name of `switch-from-koha`, from Koha's `LibraryName`, and the style and
//! script preferences it names for review (docs/specs/interface/appearance.md, items 8
//! and 9); with them the other library setting kept in the database, the barcode format
//! from Koha's `autoBarcode` (docs/specs/catalog/automatic-barcodes.md, item 20).

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::catalog_settings::CatalogSettingsCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_prefs::PrefsReport;
use elzevir_store::ElzevirStore;

/// Sets the name Koha had, if any, the logo and accent staying as they are, and Koha's
/// barcode format, if it is one.
pub(crate) fn migrate(store: &ElzevirStore, prefs: &PrefsReport) -> Result<(), String> {
    let name = prefs
        .library_name
        .clone()
        .map(|name| WriteCommand::Appearance(AppearanceCommand::MigrateKohaName(name)));
    let format = prefs.auto_barcode.map(|auto_barcode| {
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKoha { auto_barcode })
    });
    for command in name.into_iter().chain(format) {
        store
            .submit(command)
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The report lines: whether the name came, and which preferences to review, by name
/// only, never their values.
pub(crate) fn report(prefs: &PrefsReport) -> String {
    let mut text = if prefs.library_name.is_some() {
        "appearance: the library's name came from LibraryName\n".to_owned()
    } else {
        "appearance: Koha had no LibraryName; the bars show Elzevir's name\n".to_owned()
    };
    if let Some(format) = prefs.auto_barcode {
        text.push_str("catalog settings: automatic barcodes \"");
        text.push_str(format.as_str());
        text.push_str("\" from autoBarcode\n");
    } else {
        text.push_str(
            "catalog settings: Koha's autoBarcode is empty or unknown; the barcode format \
             stays as it was\n",
        );
    }
    if !prefs.appearance_review.is_empty() {
        text.push_str("appearance: not carried over, pick the logo and color in Elzevir: ");
        text.push_str(&prefs.appearance_review.join(", "));
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::appearance::LibraryName;

    #[test]
    fn the_report_names_preferences_without_their_values() {
        let prefs = PrefsReport {
            library_name: LibraryName::new("Biblioteca Exemplo").unwrap(),
            auto_barcode: Some(elzevir_domain::barcode::AutoBarcode::BranchYearMonth),
            appearance_review: vec!["OPACUserCSS", "OPACUserJS"],
            ..PrefsReport::default()
        };
        assert_eq!(
            report(&prefs),
            "appearance: the library's name came from LibraryName\n\
             catalog settings: automatic barcodes \"branch_year_month\" from autoBarcode\n\
             appearance: not carried over, pick the logo and color in Elzevir: OPACUserCSS, OPACUserJS\n"
        );
        let unset = report(&PrefsReport::default());
        assert!(unset.contains("no LibraryName"));
        assert!(unset.contains("autoBarcode is empty or unknown"));
    }
}
