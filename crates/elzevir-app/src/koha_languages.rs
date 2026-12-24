// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's languages of the OPAC and its forms of dates, times and amounts, for the switch
//! (docs/specs/opac/language.md, items 22 to 28).

use elzevir_domain::language::{Language, LanguageSelector, OpacLanguages};
use elzevir_domain::written_forms::{AmountForm, DateForm, TimeForm, WrittenForms};

/// The preferences read here, each with the column of the appearance that keeps it.
pub(crate) const FIELDS: [(&str, &str); 6] = [
    ("OPACLanguages", "opac_languages"),
    ("opaclanguagesdisplay", "language_selector"),
    ("OpacLangSelectorMode", "language_selector"),
    ("dateformat", "date_form"),
    ("TimeFormat", "time_form"),
    ("CurrencyFormat", "amount_form"),
];

/// The interface language of a code of Koha's (`en`, `en-GB`, `pt-BR`). The Portuguese of
/// Portugal is another language there and has no interface here.
#[must_use]
pub fn language_of(code: &str) -> Option<Language> {
    let code = code.trim();
    let primary = code.split('-').next().unwrap_or_default();
    if primary.eq_ignore_ascii_case("en") {
        return Some(Language::English);
    }
    Language::ALL
        .into_iter()
        .find(|language| language.tag().eq_ignore_ascii_case(code))
}

/// What the switch brings of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaLanguages {
    /// The languages Koha's OPAC offered and where it showed the choice, when at least two
    /// of them are Elzevir's (item 23).
    pub offered: Option<(OpacLanguages, LanguageSelector)>,
    /// The codes of `OPACLanguages` without an interface here.
    pub without_interface: Vec<String>,
    /// The forms the library set in Koha; one at Koha's default is the language's (item 24).
    pub forms: WrittenForms,
}

impl KohaLanguages {
    /// Reads the preferences; `value` gives the text of one, empty when the dump lacks it.
    ///
    /// Koha: `C4::Languages::getlanguage`, `Koha::DateUtils::output_pref` and
    /// `Koha::Number::Price`.
    #[must_use]
    pub fn read<'a>(value: impl Fn(&str) -> &'a str) -> Self {
        let codes = || {
            value("OPACLanguages")
                .split(',')
                .map(str::trim)
                .filter(|code| !code.is_empty())
        };
        let known: Vec<Language> = codes().filter_map(language_of).collect();
        let selector = selector(value("opaclanguagesdisplay"), value("OpacLangSelectorMode"));
        Self {
            offered: OpacLanguages::of(&known)
                .filter(OpacLanguages::several)
                .map(|languages| (languages, selector)),
            without_interface: codes()
                .filter(|code| language_of(code).is_none())
                .map(str::to_owned)
                .collect(),
            forms: WrittenForms {
                date: date_form(value("dateformat")).unwrap_or_default(),
                time: time_form(value("TimeFormat")).unwrap_or_default(),
                amount: amount_form(value("CurrencyFormat")).unwrap_or_default(),
            },
        }
    }

    /// Whether the switch brings anything.
    #[must_use]
    pub fn any(&self) -> bool {
        self.offered.is_some() || self.forms != WrittenForms::default()
    }
}

/// The column that does not take `value` of the preference `name`: a value Koha does not
/// offer, or no language with an interface here.
pub(crate) fn refused_by(name: &str, value: &str) -> Option<&'static str> {
    let taken = match name {
        "OPACLanguages" => value.split(',').any(|code| language_of(code).is_some()),
        "opaclanguagesdisplay" => matches!(value.trim(), "" | "0" | "1"),
        "OpacLangSelectorMode" => LanguageSelector::from_name(value.trim())
            .is_some_and(|place| place != LanguageSelector::Hidden),
        "dateformat" => date_form(value).is_some(),
        "TimeFormat" => time_form(value).is_some(),
        "CurrencyFormat" => amount_form(value).is_some(),
        _ => true,
    };
    if taken {
        return None;
    }
    FIELDS
        .into_iter()
        .find(|(known, _)| *known == name)
        .map(|(_, field)| field)
}

/// Where Koha showed the choice: nowhere unless `opaclanguagesdisplay` is on, and in both
/// places for a mode it does not offer, as its own default.
fn selector(display: &str, mode: &str) -> LanguageSelector {
    if matches!(display.trim(), "" | "0") {
        return LanguageSelector::Hidden;
    }
    LanguageSelector::from_name(mode.trim())
        .filter(|place| *place != LanguageSelector::Hidden)
        .unwrap_or_default()
}

/// `us` is Koha's default: a library that never chose keeps the language's form.
fn date_form(value: &str) -> Option<DateForm> {
    match value.trim() {
        "us" => Some(DateForm::Language),
        "metric" => Some(DateForm::DayMonthYear),
        "dmydot" => Some(DateForm::DayMonthYearDots),
        "iso" => Some(DateForm::YearMonthDay),
        _ => None,
    }
}

fn time_form(value: &str) -> Option<TimeForm> {
    match value.trim() {
        "24hr" => Some(TimeForm::Hours24),
        "12hr" => Some(TimeForm::Hours12),
        _ => None,
    }
}

/// `US` is Koha's default, as `us` of the dates.
fn amount_form(value: &str) -> Option<AmountForm> {
    match value.trim() {
        "US" => Some(AmountForm::Language),
        "FR" => Some(AmountForm::SpaceComma),
        "CH" => Some(AmountForm::ApostrophePoint),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(preferences: &[(&str, &'static str)]) -> KohaLanguages {
        KohaLanguages::read(|name| {
            preferences
                .iter()
                .find(|(known, _)| *known == name)
                .map_or("", |(_, value)| *value)
        })
    }

    #[test]
    fn two_languages_come_in_koha_s_order_with_the_place_of_the_choice() {
        let koha = [
            ("OPACLanguages", "pt-BR,fr-FR, en"),
            ("opaclanguagesdisplay", "1"),
            ("OpacLangSelectorMode", "footer"),
        ];
        let read = read(&koha);
        let languages = OpacLanguages::of(&[Language::Portuguese, Language::English]).unwrap();
        assert_eq!(read.offered, Some((languages, LanguageSelector::Footer)));
        assert_eq!(read.without_interface, ["fr-FR"]);
        assert_eq!(read.forms, WrittenForms::default());
    }

    #[test]
    fn a_choice_koha_did_not_show_stays_hidden() {
        let off = read(&[
            ("OPACLanguages", "en,pt-BR"),
            ("OpacLangSelectorMode", "top"),
        ]);
        assert_eq!(off.offered.unwrap().1, LanguageSelector::Hidden);
    }

    #[test]
    fn one_language_alone_brings_no_choice() {
        assert_eq!(read(&[("OPACLanguages", "pt-BR")]).offered, None);
        assert_eq!(read(&[("OPACLanguages", "en,en-GB")]).offered, None);
        assert_eq!(read(&[]), KohaLanguages::default());
        assert!(!read(&[("OPACLanguages", "pt-BR,pt-PT")]).any());
    }

    #[test]
    fn the_forms_set_in_koha_come_and_its_defaults_are_the_language_s() {
        let set = read(&[
            ("dateformat", "metric"),
            ("TimeFormat", "12hr"),
            ("CurrencyFormat", "FR"),
        ]);
        assert_eq!(
            set.forms,
            WrittenForms {
                date: DateForm::DayMonthYear,
                time: TimeForm::Hours12,
                amount: AmountForm::SpaceComma,
            }
        );
        assert!(set.any());
        let start = [
            ("dateformat", "us"),
            ("TimeFormat", "24hr"),
            ("CurrencyFormat", "US"),
        ];
        assert_eq!(read(&start).forms, WrittenForms::default());
    }

    #[test]
    fn a_value_koha_does_not_offer_names_the_column_that_refuses_it() {
        assert_eq!(refused_by("dateformat", "ymd"), Some("date_form"));
        assert_eq!(refused_by("OPACLanguages", "fr-FR"), Some("opac_languages"));
        assert_eq!(
            refused_by("OpacLangSelectorMode", "hidden"),
            Some("language_selector")
        );
        for (name, value) in [
            ("dateformat", "iso"),
            ("CurrencyFormat", "CH"),
            ("other", "x"),
        ] {
            assert_eq!(refused_by(name, value), None);
        }
    }
}
