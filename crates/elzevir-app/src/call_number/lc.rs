// SPDX-License-Identifier: GPL-3.0-or-later
//! The book number of the Library of Congress (call-number.md, section 33): its Cutter
//! table, and the point that divides the Cutter from the class.

use elzevir_domain::lc_cutter::{class_cutters, lc_cutter};

use super::profile::Filed;
use super::reason::{EntryIssue, Reasons};
use super::{Issue, MainEntry, Method, NewRecord, Profile};

/// The Cutter of `name`, the text the profile files the book under.
///
/// # Errors
/// [`EntryIssue::NoLetter`] when the text starts with a symbol or another alphabet.
pub(super) fn notation(
    entry: MainEntry<'_>,
    name: &str,
    mark: &str,
    mut reasons: Option<Reasons>,
) -> Result<Filed, Issue> {
    let name = name.trim();
    let filing = match entry {
        MainEntry::Corporate(_) => name.split([' ', '\t', ',']).next().unwrap_or_default(),
        _ => name,
    };
    let cutter = lc_cutter(filing).ok_or_else(|| EntryIssue::NoLetter(name.to_owned()))?;
    if let Some(reasons) = &mut reasons {
        reasons.cutter = Some(cutter.source);
    }
    Ok(Filed {
        notation: format!("{}{}{mark}", cutter.letter, cutter.figures),
        shown: cutter.figures.clone(),
        printed: cutter.figures,
        filing: filing.to_owned(),
        reasons,
        ..Filed::default()
    })
}

impl Profile {
    /// Whether a point goes before the Cutter. Only the first Cutter of a Library of
    /// Congress call number has one: `QA76.73 .C66`, but `TX749.5.B43 C66`, whose class
    /// ends in a Cutter.
    ///
    /// # Errors
    /// [`Issue::WholeNumber`] when the class has the Cutters of a whole call number, so a
    /// book number someone recorded never gets another after it.
    pub(super) fn point(&self, record: &NewRecord, class: &str) -> Result<bool, Issue> {
        let scheme = crate::classification_rows::scheme_code(record, self.scheme.trim());
        if self.method != Method::Lc || scheme != Some("lcc") {
            return Ok(false);
        }
        match class_cutters(class) {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(Issue::WholeNumber(class.to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::lc_cutter::LcSource;

    use super::super::tests::{agent, record};
    use super::super::{Adjustment, AgentKind, ItemParts, Mark, Request, ShelfKind, Tables, Way};
    use super::*;

    fn profile() -> Profile {
        Profile {
            method: Method::Lc,
            mark: Mark::None,
            layout: "{class};{notation};{year}".into(),
            ..Profile::default()
        }
    }

    fn book(scheme: &str, class: &str, author: &str) -> NewRecord {
        let mut book = record(vec![agent(AgentKind::Person, author, true)], None);
        book.classification = Some(class.to_owned());
        book.classification_scheme = Some(scheme.to_owned());
        book.instance.date = Some("2020".to_owned());
        book
    }

    fn number(profile: &Profile, book: &NewRecord) -> Result<String, Issue> {
        profile.prepare(book, None, "")?.compose("1", "", "")
    }

    #[test]
    fn the_first_cutter_takes_the_point_and_the_second_does_not() {
        for (scheme, class, expected) in [
            ("lcc", "QA76.73", "QA76.73 .C63 2020"),
            ("lcc", "TX749.5.B43", "TX749.5.B43 C63 2020"),
            // Another classification has its own form.
            ("ddc", "005.1", "005.1 C63 2020"),
        ] {
            let book = book(scheme, class, "Cobblestone, Ana");
            assert_eq!(number(&profile(), &book).unwrap(), expected);
        }
        let whole = "QA76.73.J38 C66 2020";
        assert_eq!(
            number(&profile(), &book("lcc", whole, "Cobblestone, Ana")),
            Err(Issue::WholeNumber(whole.to_owned()))
        );
        // Without the class in the layout there is nothing to divide twice.
        let alone = Profile {
            layout: "{notation}".into(),
            ..profile()
        };
        let book = book("lcc", "QA76.73", "Cobblestone, Ana");
        assert_eq!(number(&alone, &book).unwrap(), ".C63");
    }

    #[test]
    fn the_preview_says_how_sure_the_table_is() {
        let source = |book: &NewRecord| {
            let profile = profile();
            let prepared = profile.prepare(book, None, "").unwrap();
            prepared.reasons.unwrap().cutter
        };
        for (author, expected) in [
            ("Cobblestone, Ana", LcSource::Table),
            ("Clark, Ana", LcSource::Between),
        ] {
            assert_eq!(source(&book("lcc", "QA76", author)), Some(expected));
        }
        let mut titled = book("lcc", "QA76", "");
        titled.contributions.clear();
        titled.instance.title = "100 receitas".to_owned();
        assert_eq!(source(&titled), Some(LcSource::Numeral));
        assert_eq!(number(&profile(), &titled).unwrap(), "QA76 .A15 2020");

        let refused = number(&profile(), &book("lcc", "QA76", "Толстой, Лев"));
        assert_eq!(
            refused,
            Err(EntryIssue::NoLetter("Толстой, Лев".to_owned()).into())
        );
    }

    #[test]
    fn an_organization_files_by_its_first_word_when_the_profile_says_so() {
        let mut book = book("lcc", "QA76", "");
        book.contributions = vec![agent(AgentKind::Organization, "Um Teto", true)];
        assert_eq!(number(&profile(), &book).unwrap(), "QA76 .U4 2020");
        let full = Profile {
            corporate: super::super::Corporate::Full,
            ..profile()
        };
        assert_eq!(number(&full, &book).unwrap(), "QA76 .U48 2020");
    }

    #[test]
    fn another_author_with_the_same_cutter_takes_one_more_figure() {
        let book = book("lcc", "QA76.73", "Cobblestone, Ana");
        let adjustment = Adjustment::default();
        let request = Request {
            record: &book,
            tables: &Tables::file(None),
            choice: "",
            adjustment: &adjustment,
            row: ItemParts::default(),
        };
        let profile = profile();
        let ways = |closest, author: &[String]| {
            profile
                .alternatives(&request, closest, author)
                .unwrap()
                .into_iter()
                .map(|other| (other.way, other.number))
                .collect::<Vec<_>>()
        };
        let extra = (Way::ExtraDigit, "QA76.73 .C635 2020".to_owned());
        assert_eq!(ways(Some(ShelfKind::Work), &[])[0], extra);
        // The author keeps a Cutter already told apart on the shelf.
        let known = (Way::Established, extra.1.clone());
        assert_eq!(ways(None, &["QA76.73 .C635 2011".to_owned()])[0], known);
    }

    #[test]
    fn the_examples_and_the_settings_need_no_table() {
        let mut profile = profile();
        profile.scheme = "lcc".into();
        assert!(profile.valid());
        assert!(!profile.uses_section(""));
        assert_eq!(
            profile.examples().unwrap(),
            ["QA76.73 .S26 2026", "QA76.73 .S26 2026"]
        );
        let saved = serde_json::to_value(&profile).unwrap();
        assert_eq!(saved["method"], "lc");
    }
}
