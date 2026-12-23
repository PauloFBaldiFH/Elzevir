// SPDX-License-Identifier: GPL-3.0-or-later
//! The book number of the Library of Congress (call-number.md, section 33): its Cutter
//! table, and the point that divides the Cutter from the class.

use elzevir_domain::call_number::folded;
use elzevir_domain::lc_cutter::{
    BookNumber, book_number, class_cutters, figures_after, figures_between, lc_cutter,
};

use super::profile::Filed;
use super::reason::{EntryIssue, Reasons, filed_title};
use super::{
    Adjustment, Alternative, Issue, MainEntry, Method, NewRecord, Prepared, Profile, Request, Way,
};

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

/// The book number that came with the classification of the record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// Its Cutter is the one of the call number.
    Used(String),
    /// Its Cutter has another initial than the entry, so a person chooses.
    Other(String),
    /// It is not one Cutter with or without a date.
    Unread(String),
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

impl<'a> Prepared<'a> {
    /// The same parts with the book number of the record, when its initial is another one.
    pub(super) fn recorded(mut self) -> Option<Prepared<'a>> {
        let Some(Recorded::Other(text)) = self.reasons.as_ref()?.recorded.clone() else {
            return None;
        };
        let book = book_number(&text)?;
        let own = self.notation.chars().next()?;
        let marks = self
            .notation
            .strip_prefix(own)?
            .strip_prefix(&*self.shown)?
            .to_owned();
        self.notation = written(book, &marks);
        book.figures.clone_into(&mut self.shown);
        Some(self)
    }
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

/// A recorded Cutter with the marks of the profile, unless it has one of its own.
fn written(book: BookNumber<'_>, marks: &str) -> String {
    let marks = if book.mark.is_empty() {
        marks
    } else {
        book.mark
    };
    format!("{}{}{marks}", book.letter, book.figures)
}

/// The Cutter of `name`, the text the profile files the book under, or the one of `book`,
/// the book number of the record, when it has the same initial or the table has none.
///
/// # Errors
/// [`EntryIssue::NoLetter`] when the text starts with a symbol or another alphabet.
pub(super) fn notation(
    entry: MainEntry<'_>,
    name: &str,
    mark: &str,
    mut reasons: Option<Reasons>,
    book: Option<&str>,
) -> Result<Filed, Issue> {
    let name = name.trim();
    let filing = match entry {
        MainEntry::Corporate(_) => name.split([' ', '\t', ',']).next().unwrap_or_default(),
        _ => name,
    };
    let table = lc_cutter(filing);
    let initial = table.as_ref().map(|cutter| cutter.letter);
    let read = book.and_then(book_number);
    let used = read.filter(|book| initial.is_none_or(|letter| letter == book.letter));
    if let Some(reasons) = &mut reasons {
        reasons.cutter = table.as_ref().map(|cutter| cutter.source);
        reasons.recorded = book.map(str::to_owned).map(match (used, read) {
            (Some(_), _) => Recorded::Used,
            (None, Some(_)) => Recorded::Other,
            (None, None) => Recorded::Unread,
        });
    }
    if let Some(book) = used {
        return Ok(Filed {
            notation: written(book, mark),
            shown: book.figures.to_owned(),
            printed: book.figures.to_owned(),
            filing: filing.to_owned(),
            reasons,
            ..Filed::default()
        });
    }
    let cutter = table.ok_or_else(|| EntryIssue::NoLetter(name.to_owned()))?;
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
    /// The book number recorded with `class`. An entry chosen for this preview asks for the
    /// Cutter of that entry, so the recorded one does not count.
    pub(super) fn recorded_book<'a>(
        &self,
        record: &'a NewRecord,
        class: &str,
        adjustment: &Adjustment,
    ) -> Option<&'a str> {
        let scheme = crate::classification_rows::scheme_code(record, self.scheme.trim());
        let chosen = !adjustment.source.is_empty()
            || adjustment.title.is_some()
            || adjustment.typed_title.is_some();
        if self.method != Method::Lc || scheme != Some("lcc") || chosen {
            return None;
        }
        crate::classification_rows::book_number(record, "lcc", class)
    }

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

    /// `book` with the book number of its classification, as an imported record has it.
    fn imported(class: &str, author: &str, recorded: &str) -> NewRecord {
        use elzevir_domain::statement::{Resource, Statement, Value};
        let text = |property: &str, text: &str| Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text: text.to_owned(),
                language: None,
            },
        };
        let mut book = book("lcc", class, author);
        // Another classification of the same book does not lend its number.
        let other = vec![
            text("classificationPortion", "QA9"),
            text("itemPortion", ".C22"),
        ];
        for statements in [other, vec![text("itemPortion", recorded)]] {
            book.work_description.statements.push(Statement {
                property: "classification".to_owned(),
                value: Value::Resource(Resource {
                    class: "ClassificationLcc".to_owned(),
                    label: None,
                    statements,
                }),
            });
        }
        book
    }

    #[test]
    fn a_book_number_that_came_with_the_record_is_used_when_its_letter_fits() {
        let used: fn(String) -> Recorded = Recorded::Used;
        for (author, recorded, expected, said) in [
            ("Cobblestone, Ana", ".C66 1998", "QA76 .C66 2020", used),
            ("Cobblestone, Ana", "C66x 1998", "QA76 .C66x 2020", used),
            (
                "Cobblestone, Ana",
                ".X99",
                "QA76 .C63 2020",
                Recorded::Other,
            ),
            (
                "Cobblestone, Ana",
                "1998",
                "QA76 .C63 2020",
                Recorded::Unread,
            ),
            // The table has nothing for another alphabet.
            ("Толстой, Лев", ".T65 1998", "QA76 .T65 2020", used),
        ] {
            let book = imported("QA76", author, recorded);
            let profile = profile();
            let prepared = profile.prepare(&book, None, "").unwrap();
            assert_eq!(prepared.compose("1", "", "").unwrap(), expected);
            let reasons = prepared.reasons.unwrap();
            assert_eq!(reasons.recorded, Some(said(recorded.to_owned())));
        }
        // The mark of the profile follows a Cutter without one of its own.
        let marked = Profile {
            mark: Mark::One,
            ..profile()
        };
        let mark = |recorded| number(&marked, &imported("QA76", "Cobb, Ana", recorded)).unwrap();
        assert!(mark(".C66").starts_with("QA76 .C66"));
        assert_ne!(mark(".C66"), "QA76 .C66 2020");
        assert_eq!(mark(".C66x"), "QA76 .C66x 2020");
    }

    #[test]
    fn an_entry_chosen_in_the_preview_or_another_scheme_leaves_the_book_number_out() {
        let book = imported("QA76", "Cobblestone, Ana", ".C66 1998");
        let local = Adjustment {
            source: "local".into(),
            local: "Cobblestone".into(),
            ..Adjustment::default()
        };
        let profile = profile();
        let prepared = profile.adjusted(&book, None, "", &local).unwrap();
        assert_eq!(prepared.compose("1", "", "").unwrap(), "QA76 .C63 2020");
        assert_eq!(prepared.reasons.unwrap().recorded, None);

        let mut decimal = imported("005.1", "Cobblestone, Ana", ".C66 1998");
        decimal.classification_scheme = Some("ddc".to_owned());
        assert_eq!(number(&profile, &decimal).unwrap(), "005.1 C63 2020");
    }

    #[test]
    fn a_book_number_with_another_letter_and_the_number_of_the_author_are_offered() {
        let ways = |book: &NewRecord, author: &[&str]| {
            let request = Request {
                record: book,
                tables: &Tables::file(None),
                choice: "",
                adjustment: &Adjustment::default(),
                row: ItemParts::default(),
            };
            let author: Vec<String> = author.iter().map(|&number| number.to_owned()).collect();
            profile()
                .alternatives(&request, None, &author)
                .unwrap()
                .into_iter()
                .filter(|other| other.after_edition.is_none())
                .map(|other| (other.way, other.number))
                .collect::<Vec<_>>()
        };
        let other = imported("QA76", "Cobblestone, Ana", ".X99 1998");
        assert_eq!(
            ways(&other, &[]),
            [(Way::Recorded, "QA76 .X99 2020".to_owned())]
        );
        // The shelf of this library already has the author under another Cutter.
        let same = imported("QA76", "Cobblestone, Ana", ".C66 1998");
        assert_eq!(ways(&same, &[]), []);
        assert_eq!(
            ways(&same, &["QA76 .C64 2011", "QA76.9 .C7 2012"]),
            [(Way::Established, "QA76 .C64 2020".to_owned())]
        );
        assert_eq!(ways(&same, &["QA76 .C64 2011", "QA76 .C66 2012"]), []);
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
