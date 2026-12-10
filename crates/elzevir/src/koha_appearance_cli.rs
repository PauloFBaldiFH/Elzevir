// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name of `switch-from-koha`, from Koha's `LibraryName`, and the style and
//! script preferences it names for review (docs/specs/interface/appearance.md, items 8
//! and 9).

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_prefs::PrefsReport;
use elzevir_store::ElzevirStore;

/// Sets the name Koha had, if any; the logo and accent stay as they are.
pub(crate) fn migrate(store: &ElzevirStore, prefs: &PrefsReport) -> Result<(), String> {
    let Some(name) = prefs.library_name.clone() else {
        return Ok(());
    };
    store
        .submit(WriteCommand::Appearance(
            AppearanceCommand::MigrateKohaName(name),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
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
            appearance_review: vec!["OPACUserCSS", "OPACUserJS"],
            ..PrefsReport::default()
        };
        assert_eq!(
            report(&prefs),
            "appearance: the library's name came from LibraryName\n\
             appearance: not carried over, pick the logo and color in Elzevir: OPACUserCSS, OPACUserJS\n"
        );
        assert!(report(&PrefsReport::default()).contains("no LibraryName"));
    }
}
