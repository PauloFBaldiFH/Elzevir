// SPDX-License-Identifier: GPL-3.0-or-later
//! `[suggestions]` of `elzevir.toml`: whether readers suggest purchases, the form's fields,
//! the limits and the categories left out (docs/specs/acquisitions/suggestions.md, item 4).

use elzevir_app::purchase_suggestions::SuggestionField;
use elzevir_domain::opac_policy::OpacFile;
use elzevir_domain::suggestion::FieldUse;
use serde::Deserialize;

/// `[suggestions]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuggestionsSection {
    /// Whether readers suggest on the OPAC (Koha: `suggestion`, on by default).
    enabled: Option<bool>,
    /// Fields the reader must fill besides the title (Koha:
    /// `OPACSuggestionMandatoryFields`).
    #[serde(default)]
    required: Vec<String>,
    /// Fields the reader's form leaves out (Koha: `OPACSuggestionUnwantedFields`).
    #[serde(default)]
    hidden: Vec<String>,
    /// Pending suggestions a reader may have (Koha: `MaxOpenSuggestions`).
    max_open: Option<u32>,
    /// Suggestions a reader may make in `period_days` (Koha: `MaxTotalSuggestions`).
    max_total: Option<u32>,
    /// The days of `max_total` (Koha: `NumberOfSuggestionDays`).
    period_days: Option<u32>,
    /// Patron categories, by name, whose patrons cannot suggest (Koha:
    /// `suggestionPatronCategoryExceptions`).
    #[serde(default)]
    excluded_categories: Vec<String>,
    /// Days after their last status change after which suggestions no longer pending are
    /// deleted, even with readers' suggestions off (item 28; Koha:
    /// `PurgeSuggestionsOlderThan`).
    keep_days: Option<u32>,
}

/// The categories `[suggestions]` leaves out, before they are found in the store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LeftOut {
    /// Whether the file has suggestions on, which makes a wrong name an error.
    pub(crate) on: bool,
    /// The categories, by name.
    pub(crate) categories: Vec<String>,
}

impl SuggestionsSection {
    /// `keep_days`, or what is wrong: at least one day (item 28).
    pub(crate) fn keep_days(&self) -> Result<Option<u32>, String> {
        match self.keep_days {
            Some(0) => Err("[suggestions]: keep_days is at least 1".to_owned()),
            days => Ok(days),
        }
    }

    /// `opac` with what the file says for the choices of the suggestions the library may save
    /// instead (item 4a), or what is wrong: the server does not start with it (item 4).
    pub(crate) fn choices(&self, opac: OpacFile) -> Result<OpacFile, String> {
        match (self.max_total, self.period_days) {
            (None, None) => {}
            (Some(_), Some(days)) if days > 0 => {}
            (Some(_), Some(_)) => return Err("[suggestions]: period_days is at least 1".to_owned()),
            _ => {
                return Err("[suggestions]: max_total and period_days go together".to_owned());
            }
        }
        Ok(OpacFile {
            purchase_suggestions: self.enabled,
            suggestion_fields: self.fields()?,
            max_open_suggestions: self.max_open,
            max_total_suggestions: self.max_total,
            suggestion_period_days: self.period_days,
            ..opac
        })
    }

    /// The fields `required` and `hidden` name, in the form's order without the title; the
    /// reason for an unknown name, a hidden title, or a field both required and hidden.
    fn fields(&self) -> Result<[Option<FieldUse>; 11], String> {
        let mut uses = [None; 11];
        for (names, chosen) in [
            (&self.required, FieldUse::Required),
            (&self.hidden, FieldUse::Hidden),
        ] {
            for name in names {
                let field = SuggestionField::from_name(name.trim())
                    .ok_or_else(|| format!("[suggestions]: unknown field `{name}`"))?;
                let place = SuggestionField::ALL
                    .iter()
                    .skip(1)
                    .position(|f| *f == field);
                let Some(slot) = place.and_then(|place| uses.get_mut(place)) else {
                    // The title is always required.
                    if chosen == FieldUse::Hidden {
                        return Err("[suggestions]: the title cannot be hidden".to_owned());
                    }
                    continue;
                };
                if slot.is_some_and(|other| other != chosen) {
                    return Err(format!(
                        "[suggestions]: `{}` is both required and hidden",
                        field.name()
                    ));
                }
                *slot = Some(chosen);
            }
        }
        Ok(uses)
    }

    /// The categories left out, or what is wrong.
    pub(crate) fn left_out(&self) -> Result<LeftOut, String> {
        let mut categories = Vec::with_capacity(self.excluded_categories.len());
        for name in &self.excluded_categories {
            let name = name.trim();
            if name.is_empty() {
                return Err("[suggestions]: an excluded category has no name".to_owned());
            }
            categories.push(name.to_owned());
        }
        Ok(LeftOut {
            on: self.enabled.unwrap_or(true),
            categories,
        })
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::purchase_suggestions::SuggestionSettings;
    use elzevir_domain::opac_policy::{OpacPolicy, OpacRow};
    use elzevir_domain::suggestion::SuggestionLimits;

    use super::*;

    fn read(toml: &str) -> Result<OpacFile, String> {
        let section = toml::from_str::<SuggestionsSection>(toml).unwrap();
        section.left_out()?;
        section.choices(OpacFile::default())
    }

    #[test]
    fn keep_days_is_read_even_with_suggestions_off() {
        let section = |toml: &str| toml::from_str::<SuggestionsSection>(toml).unwrap();
        assert_eq!(section("").keep_days(), Ok(None));
        assert_eq!(
            section("enabled = false\nkeep_days = 30").keep_days(),
            Ok(Some(30))
        );
        assert!(section("keep_days = 0").keep_days().is_err());
    }

    #[test]
    fn a_file_without_the_section_says_nothing() {
        assert_eq!(read(""), Ok(OpacFile::default()));
        let off = read("enabled = false").unwrap();
        assert_eq!(off.purchase_suggestions, Some(false));
    }

    #[test]
    fn limits_and_fields_are_read() {
        let file = read(
            "required = [\"author\", \"title\"]\nhidden = [\"series\"]\nmax_open = 2\n\
             max_total = 5\nperiod_days = 30\nexcluded_categories = [\" Visitante \"]",
        )
        .unwrap();
        let settings = SuggestionSettings::of(&OpacPolicy::resolve(&file, &OpacRow::EMPTY));
        assert!(settings.form.requires(SuggestionField::Title));
        assert!(settings.form.requires(SuggestionField::Author));
        assert!(!settings.form.requires(SuggestionField::Isbn));
        assert!(!settings.form.shows(SuggestionField::Series));
        assert!(settings.form.shows(SuggestionField::Branch));
        assert_eq!(
            settings.limits,
            SuggestionLimits {
                max_open: Some(2),
                max_total: Some((5, 30))
            }
        );
        let section: SuggestionsSection =
            toml::from_str("excluded_categories = [\" Visitante \"]").unwrap();
        assert_eq!(section.left_out().unwrap().categories, ["Visitante"]);
    }

    #[test]
    fn wrong_settings_stop_the_server() {
        for wrong in [
            "max_total = 5",
            "period_days = 5",
            "max_total = 5\nperiod_days = 0",
            "required = [\"colour\"]",
            "required = [\"isbn\"]\nhidden = [\"isbn\"]",
            "hidden = [\"title\"]",
            "excluded_categories = [\" \"]",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
        assert!(toml::from_str::<SuggestionsSection>("anonymous = true").is_err());
    }
}
