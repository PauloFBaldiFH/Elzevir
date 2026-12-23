// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name of `switch-from-koha`, from Koha's `LibraryName`, and the style and
//! script preferences it names for review (docs/specs/interface/appearance.md, items 8
//! and 9); with them the other library setting kept in the database, the barcode format
//! from Koha's `autoBarcode` (docs/specs/catalog/automatic-barcodes.md, item 20), where new
//! Items start (docs/specs/catalog/items.md, item 47), and the policy choices from their Koha preferences (docs/specs/operations/policy-choices.md,
//! item 22).

use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
use elzevir_app::circulation_settings::{ChoiceValue, CirculationSettingsCommand, MoneyLimit};
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_prefs::PrefsReport;
use elzevir_app::registries::RegistryChange;
use elzevir_domain::catalog::Money;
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
    let on_order = prefs.opac_on_order.map(|on| {
        let choice = CatalogChoice::OpacOnOrder(on);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    // Whatever the row's version: the switch runs before anyone saves a choice here.
    let choices = (!prefs.policy_choices.is_empty()).then(|| {
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: prefs.policy_choices.clone(),
        })
    });
    // The branches are here by now; the catalog, which this never changes, comes after.
    let new_items = prefs.new_item_place.clone().map(|code| {
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
            RegistryChange::KohaNewItemPlace { code },
        ))
    });
    for command in name
        .into_iter()
        .chain(format)
        .chain(on_order)
        .chain(choices)
        .chain(new_items)
    {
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
    if prefs.new_item_place.is_some() {
        text.push_str(
            "branches: new items start at the shelving location of NewItemsDefaultLocation\n",
        );
    }
    for (choice, value) in &prefs.policy_choices {
        let info = choice.0.info();
        let said = match value {
            ChoiceValue::Boolean(true) => "yes".to_owned(),
            ChoiceValue::Boolean(false) => "no".to_owned(),
            ChoiceValue::MoneyLimit(MoneyLimit::NoLimit) => "no limit".to_owned(),
            ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents))) => {
                format!("{}.{:02}", cents / 100, cents % 100)
            }
            ChoiceValue::Option(name) => name.0.to_owned(),
            ChoiceValue::WholeNumber(number) => number.to_string(),
            ChoiceValue::OptionSet(set) if set.names().is_empty() => "none".to_owned(),
            ChoiceValue::OptionSet(set) => set.names().join(", "),
        };
        text.push_str("policy choices: ");
        text.push_str(info.key);
        text.push_str(" = ");
        text.push_str(&said);
        text.push_str(" from ");
        text.push_str(&info.koha_origin.join(", "));
        text.push('\n');
    }
    if let Some(on) = prefs.opac_on_order {
        let info = CatalogChoice::OpacOnOrder(on).key().info();
        text.push_str("policy choices: ");
        text.push_str(info.key);
        text.push_str(if on { " = yes from " } else { " = no from " });
        text.push_str(&info.koha_origin.join(", "));
        text.push('\n');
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
            new_item_place: Some("PROC".to_owned()),
            opac_on_order: Some(true),
            appearance_review: vec!["OPACUserCSS", "OPACUserJS"],
            policy_choices: vec![(
                elzevir_app::circulation_settings::Choice(
                    elzevir_app::circulation_settings::ChoiceKey::ReturnBeforeExpiry,
                ),
                ChoiceValue::Boolean(true),
            )],
            ..PrefsReport::default()
        };
        assert_eq!(
            report(&prefs),
            "appearance: the library's name came from LibraryName\n\
             catalog settings: automatic barcodes \"branch_year_month\" from autoBarcode\n\
             branches: new items start at the shelving location of NewItemsDefaultLocation\n\
             policy choices: circulation.due_date.return_before_expiry = yes from ReturnBeforeExpiry\n\
             policy choices: catalog.portal.opac_on_order = yes from OPACAcquisitionDetails\n\
             appearance: not carried over, pick the logo and color in Elzevir: OPACUserCSS, OPACUserJS\n"
        );
        let unset = report(&PrefsReport::default());
        assert!(unset.contains("no LibraryName"));
        assert!(unset.contains("autoBarcode is empty or unknown"));
    }
}
