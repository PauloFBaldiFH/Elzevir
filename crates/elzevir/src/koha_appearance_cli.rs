// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name of `switch-from-koha`, from Koha's `LibraryName`, and the style and
//! script preferences it names for review (docs/specs/interface/appearance.md, items 8
//! and 9); with them the other library setting kept in the database, the barcode format
//! from Koha's `autoBarcode` (docs/specs/catalog/automatic-barcodes.md, item 20), where new
//! Items start (docs/specs/catalog/items.md, item 47), and the policy choices from their Koha preferences (docs/specs/operations/policy-choices.md,
//! item 22).

use elzevir_app::appearance::{AppearanceCommand, AppearanceSettings as _};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
use elzevir_app::circulation_settings::{
    ChoiceKey, ChoiceValue, CirculationSettingsCommand, MoneyLimit,
};
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_languages::KohaLanguages;
use elzevir_app::koha_prefs::PrefsReport;
use elzevir_app::koha_public_pages::KohaPublicPages;
use elzevir_app::registries::RegistryChange;
use elzevir_domain::catalog::Money;
use elzevir_domain::language::{Language, LanguageSelector};
use elzevir_domain::written_forms::WrittenForms;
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
    let reports = prefs.record_reports.map(|who| {
        let choice = CatalogChoice::RecordReports(who);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    let problems = prefs.page_problems.map(|who| {
        let choice = CatalogChoice::PageProblems(who);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    let popular = prefs.popular_titles.map(|on| {
        let choice = CatalogChoice::PopularTitles(on);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    let shelf = prefs.next_shelf.map(|shelf| {
        let choice = CatalogChoice::NextShelf(shelf);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    let own_searches = prefs.own_searches.map(|on| {
        let choice = CatalogChoice::OwnSearches(on);
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(choice))
    });
    set_languages(store, &prefs.languages)?;
    set_public_pages(store, &prefs.public_pages)?;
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
        .chain(reports)
        .chain(problems)
        .chain(popular)
        .chain(shelf)
        .chain(own_searches)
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

fn save(store: &ElzevirStore, command: AppearanceCommand) -> Result<(), String> {
    store
        .submit(WriteCommand::Appearance(command))
        .map_err(|e| e.to_string())?
        .wait()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The version of the appearance now.
fn row_version(store: &ElzevirStore) -> Result<i64, String> {
    let kept = store.appearance().map_err(|e| e.to_string())?;
    Ok(kept.row_version)
}

/// What Koha told search engines, and its link resolver, as the Appearance page saves them
/// (docs/specs/opac/full-text.md, item 11).
fn set_public_pages(store: &ElzevirStore, koha: &KohaPublicPages) -> Result<(), String> {
    if let Some(discovery) = koha.discovery.clone() {
        let row_version = row_version(store)?;
        save(
            store,
            AppearanceCommand::Discovery {
                discovery,
                row_version,
            },
        )?;
    }
    if let Some(places) = koha.elsewhere.clone() {
        let row_version = row_version(store)?;
        save(
            store,
            AppearanceCommand::Elsewhere {
                places,
                row_version,
            },
        )?;
    }
    if let Some(full_text) = koha.full_text.clone() {
        let row_version = row_version(store)?;
        save(
            store,
            AppearanceCommand::FullText {
                full_text,
                row_version,
            },
        )?;
    }
    Ok(())
}

/// Koha's languages of the OPAC and forms of dates, times and amounts, as the Appearance
/// page saves them (docs/specs/opac/language.md, items 22 to 24).
fn set_languages(store: &ElzevirStore, koha: &KohaLanguages) -> Result<(), String> {
    let saved = |command| save(store, command);
    let row_version = || row_version(store);
    if let Some((languages, selector)) = &koha.offered {
        saved(AppearanceCommand::Languages {
            languages: languages.clone(),
            selector: *selector,
            row_version: row_version()?,
        })?;
    }
    if koha.forms != WrittenForms::default() {
        saved(AppearanceCommand::Forms {
            forms: koha.forms,
            row_version: row_version()?,
        })?;
    }
    Ok(())
}

/// What [`report`] says of the languages and the forms (language.md, item 28).
fn languages_report(koha: &KohaLanguages) -> String {
    let mut text = String::new();
    if let Some((languages, selector)) = &koha.offered {
        let tags: Vec<&str> = languages.iter().map(Language::tag).collect();
        text.push_str("appearance: the OPAC offers ");
        text.push_str(&tags.join(", "));
        text.push_str(match selector {
            LanguageSelector::Hidden => " from OPACLanguages, with the choice hidden as in Koha\n",
            LanguageSelector::Top => " from OPACLanguages, with the choice at the top\n",
            LanguageSelector::Footer => " from OPACLanguages, with the choice at the foot\n",
            LanguageSelector::Both => {
                " from OPACLanguages, with the choice at the top and at the foot\n"
            }
        });
    }
    if !koha.without_interface.is_empty() {
        text.push_str("appearance: languages of OPACLanguages without an interface here: ");
        text.push_str(&koha.without_interface.join(", "));
        text.push('\n');
    }
    let start = WrittenForms::default();
    for (set, what, form, name) in [
        (
            koha.forms.date != start.date,
            "dates",
            koha.forms.date.as_str(),
            "dateformat",
        ),
        (
            koha.forms.time != start.time,
            "times",
            koha.forms.time.as_str(),
            "TimeFormat",
        ),
        (
            koha.forms.amount != start.amount,
            "amounts",
            koha.forms.amount.as_str(),
            "CurrencyFormat",
        ),
    ] {
        if set {
            text.push_str("appearance: ");
            text.push_str(what);
            text.push_str(" written as \"");
            text.push_str(form);
            text.push_str("\" from ");
            text.push_str(name);
            text.push('\n');
        }
    }
    text
}

/// The line of a catalog choice that is only on or off, with the Koha preference it came from.
fn yes_or_no(text: &mut String, choice: CatalogChoice, on: bool) {
    let info = choice.key().info();
    text.push_str("policy choices: ");
    text.push_str(info.key);
    text.push_str(if on { " = yes from " } else { " = no from " });
    text.push_str(&info.koha_origin.join(", "));
    text.push('\n');
}

/// The report lines: whether the name came, and which preferences to review, by name
/// only, never their values.
pub(crate) fn report(prefs: &PrefsReport) -> String {
    let mut text = if prefs.library_name.is_some() {
        "appearance: the library's name came from LibraryName\n".to_owned()
    } else {
        "appearance: Koha had no LibraryName; the bars show Elzevir's name\n".to_owned()
    };
    text.push_str(&languages_report(&prefs.languages));
    text.push_str(&prefs.public_pages.report());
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
            ChoiceValue::Text(text) if text.is_empty() => "none".to_owned(),
            ChoiceValue::Text(text) => text.clone(),
        };
        text.push_str("policy choices: ");
        text.push_str(info.key);
        text.push_str(" = ");
        text.push_str(&said);
        text.push_str(" from ");
        if choice.0 == ChoiceKey::NumberedCredits {
            text.push_str("account_credit_types.credit_number_enabled");
        }
        if choice.0 == ChoiceKey::DebtsNotCounted {
            text.push_str("account_debit_types.restricts_checkouts");
        }
        text.push_str(&info.koha_origin.join(", "));
        text.push('\n');
    }
    if let Some(on) = prefs.opac_on_order {
        yes_or_no(&mut text, CatalogChoice::OpacOnOrder(on), on);
    }
    let reports = prefs.record_reports.map(CatalogChoice::RecordReports);
    let problems = prefs.page_problems.map(CatalogChoice::PageProblems);
    for choice in reports.into_iter().chain(problems) {
        let (CatalogChoice::RecordReports(who) | CatalogChoice::PageProblems(who)) = choice else {
            continue;
        };
        let info = choice.key().info();
        text.push_str("policy choices: ");
        text.push_str(info.key);
        text.push_str(" = ");
        text.push_str(who.as_str());
        text.push_str(" from ");
        text.push_str(&info.koha_origin.join(", "));
        text.push('\n');
    }
    if let Some(on) = prefs.popular_titles {
        yes_or_no(&mut text, CatalogChoice::PopularTitles(on), on);
    }
    if let Some(on) = prefs.own_searches {
        yes_or_no(&mut text, CatalogChoice::OwnSearches(on), on);
    }
    if let Some(shelf) = prefs.next_shelf {
        let info = CatalogChoice::NextShelf(shelf).key().info();
        text.push_str("policy choices: ");
        text.push_str(info.key);
        text.push_str(" = ");
        text.push_str(&shelf.as_text());
        text.push_str(" from ");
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
            record_reports: Some(elzevir_app::record_reports::WhoReports::Patrons),
            page_problems: Some(elzevir_app::record_reports::WhoReports::Nobody),
            popular_titles: Some(false),
            own_searches: Some(true),
            next_shelf: Some(elzevir_app::next_shelf::NextShelf::default()),
            languages: KohaLanguages::read(|name| match name {
                "OPACLanguages" => "pt-BR,en,fr-FR",
                "opaclanguagesdisplay" => "1",
                "dateformat" => "metric",
                "CurrencyFormat" => "US",
                _ => "",
            }),
            appearance_review: vec!["OPACUserCSS", "OPACUserJS"],
            policy_choices: vec![(
                elzevir_app::circulation_settings::Choice(ChoiceKey::ReturnBeforeExpiry),
                ChoiceValue::Boolean(true),
            )],
            ..PrefsReport::default()
        };
        assert_eq!(
            report(&prefs),
            "appearance: the library's name came from LibraryName\n\
             appearance: the OPAC offers pt-BR, en from OPACLanguages, with the choice at the top and at the foot\n\
             appearance: languages of OPACLanguages without an interface here: fr-FR\n\
             appearance: dates written as \"dmy\" from dateformat\n\
             catalog settings: automatic barcodes \"branch_year_month\" from autoBarcode\n\
             branches: new items start at the shelving location of NewItemsDefaultLocation\n\
             policy choices: circulation.due_date.return_before_expiry = yes from ReturnBeforeExpiry\n\
             policy choices: catalog.portal.opac_on_order = yes from OPACAcquisitionDetails\n\
             policy choices: catalog.portal.record_reports = patrons from OpacCatalogConcerns\n\
             policy choices: catalog.portal.page_problems = nobody from OPACReportProblem\n\
             policy choices: catalog.portal.popular_titles = no from OpacTopissue\n\
             policy choices: catalog.portal.own_searches = yes from EnableOpacSearchHistory\n\
             policy choices: catalog.portal.next_shelf = shown,branch,location,collection from OPACShelfBrowser, ShelfBrowserUsesHomeBranch, ShelfBrowserUsesLocation, ShelfBrowserUsesCcode\n\
             appearance: not carried over, pick the logo and color in Elzevir: OPACUserCSS, OPACUserJS\n"
        );
        let unset = report(&PrefsReport::default());
        assert!(unset.contains("no LibraryName"));
        assert!(unset.contains("autoBarcode is empty or unknown"));
    }
}
