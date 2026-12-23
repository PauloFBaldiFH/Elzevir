// SPDX-License-Identifier: GPL-3.0-or-later
//! The book number of the Library of Congress (call-number.md, section 33): its Cutter
//! table, and the point that divides the Cutter from the class.

use elzevir_domain::call_number::folded;
use elzevir_domain::lc_cutter::{class_cutters, figures_after, figures_between, lc_cutter};

use super::profile::Filed;
use super::reason::{EntryIssue, Reasons, filed_title};
use super::{Alternative, Issue, MainEntry, Method, NewRecord, Prepared, Profile, Request, Way};

/// A saved Item of another Work whose call number has the class of the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassEntry {
    /// Its call number.
    pub number: String,
    /// The main entry of its Work, or `None` when the title is the entry.
    pub heading: Option<String>,
    /// The title proper of its Instance.
    pub title: String,
    /// The first language of its Work, which says what an initial article is.
    pub language: Option<String>,
}

impl ClassEntry {
    /// The text the book files under, word by word.
    fn filing(&self) -> String {
        match &self.heading {
            Some(heading) => folded(heading),
            None => folded(filed_title(&self.title, self.language.as_deref()).0),
        }
    }
}

/// Whether the Cutter of the table keeps the authors of a class in alphabetical order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LcOrder {
    /// It does, or nothing on the shelf says otherwise.
    Kept,
    /// It does not, and this call number does.
    Fitted(Alternative),
    /// The authors right before and right after are not in order themselves, so only a
    /// person can tell where the book goes.
    Unclear,
}

impl Prepared<'_> {
    /// The class whose books the Cutter is compared with, when it comes from the table of
    /// the Library of Congress.
    #[must_use]
    pub fn lc_class(&self) -> Option<&str> {
        let ours = self
            .reasons
            .as_ref()
            .is_some_and(|why| why.cutter.is_some());
        (ours && !self.class.is_empty()).then_some(self.class.as_str())
    }

    /// The figures that put the book between the authors right before and right after it
    /// in the alphabet, or `Err` when those two are out of order.
    fn fitted(&self, books: &[ClassEntry]) -> Result<Option<String>, ()> {
        let Some(letter) = self.lc_class().and_then(|_| self.notation.chars().next()) else {
            return Ok(None);
        };
        let own = folded(&self.filing);
        let mut before: Option<(String, &str)> = None;
        let mut after: Option<(String, &str)> = None;
        for book in books {
            let Some(figures) = figures_after(&book.number, &self.class, letter) else {
                continue;
            };
            let filing = book.filing();
            // The nearest name, and of its Cutters the one nearest this book.
            if filing < own {
                if before
                    .as_ref()
                    .is_none_or(|kept| (&*filing, figures) > (&*kept.0, kept.1))
                {
                    before = Some((filing, figures));
                }
            } else if filing > own
                && after
                    .as_ref()
                    .is_none_or(|kept| (&*filing, figures) < (&*kept.0, kept.1))
            {
                after = Some((filing, figures));
            }
        }
        let low = before.as_ref().map(|(_, figures)| *figures);
        let high = after.as_ref().map(|(_, figures)| *figures);
        let shown = self.shown.as_str();
        if low.is_none_or(|low| low < shown) && high.is_none_or(|high| shown < high) {
            return Ok(None);
        }
        figures_between(low, high).map(Some).ok_or(())
    }
}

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

impl Profile {
    /// Whether the Cutter of the table fits among `books`, the ones of the same class on
    /// the shelf, and the call number that does when it does not.
    ///
    /// # Errors
    /// As [`Self::resolved`].
    pub fn lc_order(&self, request: &Request<'_>, books: &[ClassEntry]) -> Result<LcOrder, Issue> {
        let base = self.resolved(
            request.record,
            request.tables,
            request.choice,
            request.adjustment,
        )?;
        let figures = match base.fitted(books) {
            Ok(None) => return Ok(LcOrder::Kept),
            Ok(Some(figures)) => figures,
            Err(()) => return Ok(LcOrder::Unclear),
        };
        Ok(LcOrder::Fitted(Alternative {
            way: Way::Ordered,
            number: base.numbered(&figures).compose_item(&request.row)?,
            after_edition: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::lc_cutter::LcSource;

    use super::super::tests::{agent, record};
    use super::super::{Adjustment, AgentKind, ItemParts, Mark, ShelfKind, Tables, in_order};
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
    fn the_cutter_keeps_the_authors_of_the_class_in_order() {
        let entry = |heading: &str, number: &str| ClassEntry {
            number: number.to_owned(),
            heading: Some(heading.to_owned()),
            title: "Zero".to_owned(),
            language: None,
        };
        let order = |author: &str, books: &[ClassEntry]| {
            let book = book("lcc", "QA76.73", author);
            let request = Request {
                record: &book,
                tables: &Tables::file(None),
                choice: "",
                adjustment: &Adjustment::default(),
                row: ItemParts::default(),
            };
            profile().lc_order(&request, books).unwrap()
        };
        let fitted = |number: &str| {
            LcOrder::Fitted(Alternative {
                way: Way::Ordered,
                number: number.to_owned(),
                after_edition: None,
            })
        };
        let clark = entry("Clark, Rui", "QA76.73 .C6 1999");
        let costa = entry("Costa, Eva", "QA76.73 .C66 2001");
        // `Cobblestone` is C63, between the two.
        assert_eq!(
            order("Cobblestone, Ana", &[clark.clone(), costa.clone()]),
            LcOrder::Kept
        );
        assert_eq!(order("Cobblestone, Ana", &[]), LcOrder::Kept);
        // Someone gave Costa an earlier Cutter, so there is less room.
        let early = entry("Costa, Eva", "QA76.73 .C62 2001");
        assert_eq!(
            order("Cobblestone, Ana", &[clark.clone(), early.clone()]),
            fitted("QA76.73 .C609 2020")
        );
        // Another author has the same Cutter.
        let same = entry("Cobb, Rui", "QA76.73 .C63 2001");
        assert_eq!(
            order("Cobblestone, Ana", &[same.clone(), costa.clone()]),
            fitted("QA76.73 .C64 2020")
        );
        // Only the nearest names count, and not the same name, another class or initial.
        let far = entry("Cabral, Ana", "QA76.73 .C95 2001");
        let others = [
            far,
            clark.clone(),
            costa.clone(),
            entry("Cobblestone, Ana", "QA76.73 .C9"),
            entry("Coa, Ana", "QA76.76 .C9"),
            entry("Coa, Ana", "QA76.73 .D9"),
        ];
        assert_eq!(order("Cobblestone, Ana", &others), LcOrder::Kept);
        // The two nearest are out of order themselves.
        let late = entry("Clark, Rui", "QA76.73 .C7 1999");
        assert_eq!(order("Cobblestone, Ana", &[late, costa]), LcOrder::Unclear);
        // A book without a main entry files by its title, without the article.
        let titled = ClassEntry {
            number: "QA76.73 .C64 2001".to_owned(),
            heading: None,
            title: "A coisa".to_owned(),
            language: Some("por".to_owned()),
        };
        assert_eq!(order("Costa, Eva", &[titled, early]), LcOrder::Kept);
    }

    #[test]
    fn the_order_takes_the_place_of_one_more_digit_and_gives_way_to_the_author() {
        use Way::{Established, ExtraDigit, LongerMark, Ordered, Year};
        let one = |way| Alternative {
            way,
            number: format!("{way:?}"),
            after_edition: None,
        };
        let ways = |found: &[Way], closest| {
            let found = found.iter().map(|&way| one(way)).collect();
            in_order(found, LcOrder::Fitted(one(Ordered)), closest)
                .into_iter()
                .map(|other| other.way)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ways(&[ExtraDigit, LongerMark], Some(ShelfKind::Work)),
            [Ordered, LongerMark]
        );
        assert_eq!(ways(&[], None), [Ordered]);
        assert_eq!(ways(&[Established], None), [Established]);
        assert_eq!(ways(&[Year], Some(ShelfKind::Instance)), [Year]);
        let kept = in_order(vec![one(ExtraDigit)], LcOrder::Unclear, None);
        assert_eq!(kept, [one(ExtraDigit)]);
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
