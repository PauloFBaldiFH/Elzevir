// SPDX-License-Identifier: GPL-3.0-or-later
//! `[suggestions]` of `elzevir.toml`: whether readers suggest purchases, the form's fields,
//! the limits and the categories left out (docs/specs/acquisitions/suggestions.md, item 4).

use elzevir_app::purchase_suggestions::SuggestionForm;
use elzevir_domain::suggestion::SuggestionLimits;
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

/// `[suggestions]` when on, before the categories are found in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SuggestionNames {
    /// What the reader's form shows and requires.
    pub(crate) form: SuggestionForm,
    /// The reader's limits.
    pub(crate) limits: SuggestionLimits,
    /// The categories left out, by name.
    pub(crate) excluded_categories: Vec<String>,
}

impl SuggestionsSection {
    /// `keep_days`, or what is wrong: at least one day (item 28).
    pub(crate) fn keep_days(&self) -> Result<Option<u32>, String> {
        match self.keep_days {
            Some(0) => Err("[suggestions]: keep_days is at least 1".to_owned()),
            days => Ok(days),
        }
    }

    /// The settings when readers suggest, `None` when they do not, or what is wrong: the
    /// server does not start with it (item 4).
    pub(crate) fn settings(&self) -> Result<Option<SuggestionNames>, String> {
        let form = SuggestionForm::new(&self.required, &self.hidden)?;
        let max_total = match (self.max_total, self.period_days) {
            (None, None) => None,
            (Some(count), Some(days)) if days > 0 => Some((count, days)),
            (Some(_), Some(_)) => return Err("[suggestions]: period_days is at least 1".to_owned()),
            _ => {
                return Err("[suggestions]: max_total and period_days go together".to_owned());
            }
        };
        if !self.enabled.unwrap_or(true) {
            return Ok(None);
        }
        let mut excluded_categories = Vec::with_capacity(self.excluded_categories.len());
        for name in &self.excluded_categories {
            let name = name.trim();
            if name.is_empty() {
                return Err("[suggestions]: an excluded category has no name".to_owned());
            }
            excluded_categories.push(name.to_owned());
        }
        Ok(Some(SuggestionNames {
            form,
            limits: SuggestionLimits {
                max_open: self.max_open,
                max_total,
            },
            excluded_categories,
        }))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::purchase_suggestions::SuggestionField;

    use super::*;

    fn read(toml: &str) -> Result<Option<SuggestionNames>, String> {
        toml::from_str::<SuggestionsSection>(toml)
            .unwrap()
            .settings()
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
    fn on_by_default_with_only_the_title_required() {
        let names = read("").unwrap().unwrap();
        assert_eq!(names.form, SuggestionForm::default());
        assert_eq!(names.limits, SuggestionLimits::default());
        assert!(read("enabled = false").unwrap().is_none());
    }

    #[test]
    fn limits_and_fields_are_read() {
        let names = read(
            "required = [\"author\"]\nhidden = [\"series\"]\nmax_open = 2\nmax_total = 5\n\
             period_days = 30\nexcluded_categories = [\" Visitante \"]",
        )
        .unwrap()
        .unwrap();
        assert!(names.form.requires(SuggestionField::Author));
        assert!(!names.form.shows(SuggestionField::Series));
        assert_eq!(
            names.limits,
            SuggestionLimits {
                max_open: Some(2),
                max_total: Some((5, 30))
            }
        );
        assert_eq!(names.excluded_categories, ["Visitante"]);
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
