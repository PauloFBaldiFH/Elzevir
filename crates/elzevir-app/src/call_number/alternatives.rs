// SPDX-License-Identifier: GPL-3.0-or-later
//! Ways to tell apart a call number another book already has, and the author number this
//! author already has on the shelf (call-number.md, sections 23 and 24).
//! Each one is a suggestion with its reason; a person chooses, and may keep the shared one.

use std::collections::BTreeMap;

use elzevir_domain::lc_cutter::figures_after;

use super::biography::Life;
use super::{
    Adjustment, EntrySource, EventUsed, Issue, ItemParts, LcOrder, Mark, NewRecord, Prepared,
    Profile, ShelfKind, ShelfMatch, Tables,
};

/// The digits that may extend an author number, in the order they are tried. 0 and 1 are
/// left out, as the course texts ask, because they leave no room before them; 5 comes first
/// because it leaves room on both sides.
const DIGITS: [char; 8] = ['5', '3', '7', '2', '4', '6', '8', '9'];

/// What an alternative changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The author number this author already has on the shelf.
    Established,
    /// A Library of Congress Cutter between the authors before and after this one.
    Ordered,
    /// The book number that came with the record, whose initial is not the entry's.
    Recorded,
    /// The whole number of the table, which the profile abbreviates.
    WholeNumber,
    /// One more digit in the author number.
    ExtraDigit,
    /// The translator's initial, or more letters of the name, after the language.
    Translator,
    /// More letters of the title.
    LongerMark,
    /// More letters of the name of the writer of a biography or of criticism.
    LongerWriter,
    /// The year of publication.
    Year,
}

/// A call number that could replace the shared one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// What it changes.
    pub way: Way,
    /// The whole call number.
    pub number: String,
    /// Set when the first number of the same way must be taken: by another edition of the
    /// Work (`true`), which the year tells apart, or by another Work (`false`), which more
    /// letters of the title do.
    pub after_edition: Option<bool>,
}

/// What the preview of the shared number was made from.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The record.
    pub record: &'a NewRecord,
    /// The view of the author tables.
    pub tables: &'a Tables,
    /// The classification chosen when there are several.
    pub choice: &'a str,
    /// The choices made for this preview only.
    pub adjustment: &'a Adjustment,
    /// The parts of the row.
    pub row: ItemParts<'a>,
}

impl Request<'_> {
    fn compose(&self, base: &Prepared<'_>) -> Result<String, Issue> {
        base.compose_item(&self.row)
    }
}

impl Profile {
    /// Call numbers that could take the place of the generated one, best first, several for
    /// each way. `author` holds the call numbers this author already has on the shelf: a
    /// number told apart there is offered first, even when no other book shares the
    /// generated one, so that the author stays together.
    ///
    /// The closest relation among the books that share the number decides the rest: another
    /// edition of the Work takes the year, another Work of the same author takes the
    /// translator's initial, when both are translations into one language, or more letters of
    /// the title, and another author takes the number first and then the title.
    ///
    /// # Errors
    /// As [`Self::resolved`].
    pub fn alternatives(
        &self,
        request: &Request<'_>,
        closest: Option<ShelfKind>,
        author: &[String],
    ) -> Result<Vec<Alternative>, Issue> {
        let prepare = |adjustment: &Adjustment| {
            self.resolved(request.record, request.tables, request.choice, adjustment)
        };
        let base = prepare(request.adjustment)?;
        let shared = request.compose(&base)?;
        let event = base.reasons.as_ref().and_then(|why| why.event.clone());
        let life = self.life(request.record, request.adjustment);
        let of_a_person = matches!(life, Life::Of(..) | Life::Critic(..));
        let longer = if life.marked().is_some() {
            Way::LongerWriter
        } else {
            Way::LongerMark
        };
        // A number taken from the title has no title mark to lengthen, so a book with the same
        // main entry is told apart as any other title is.
        let titled = base.reasons.as_ref().is_some_and(|why| {
            use EntrySource::{ChosenTitle, Compiled, NoMain, ProfileTitle};
            matches!(why.source, ChosenTitle | Compiled | NoMain | ProfileTitle)
        });
        let closest = match closest {
            Some(ShelfKind::Agent) if titled => Some(ShelfKind::Work),
            other => other,
        };
        let mut found: Vec<Alternative> = Vec::new();
        let mut add = |way, after_edition, base: &Prepared<'_>| {
            if let Ok(number) = request.compose(base)
                && number != shared
                && found.iter().all(|other| other.number != number)
            {
                found.push(Alternative {
                    way,
                    number,
                    after_edition,
                });
            }
        };
        // Another author's book does not make this author's number wrong.
        let established = base.established(author, closest == Some(ShelfKind::Work));
        if let Some(number) = &established {
            let mut known = prepare(request.adjustment)?.numbered(number);
            add(Way::Established, None, &known);
            if known.show_year() {
                add(Way::Established, Some(true), &known);
            }
            for base in self.longer_marks(request, event.as_ref()) {
                add(Way::Established, Some(false), &base.numbered(number));
            }
        }
        if let Some(recorded) = prepare(request.adjustment)?.recorded() {
            add(Way::Recorded, None, &recorded);
        }
        match closest {
            None => {}
            Some(ShelfKind::Instance) => {
                let mut dated = base;
                if dated.show_year() {
                    add(Way::Year, None, &dated);
                }
            }
            Some(ShelfKind::Agent) => {
                for base in self.translators(request) {
                    add(Way::Translator, None, &base);
                }
                for base in self.longer_marks(request, event.as_ref()) {
                    add(longer, None, &base);
                }
            }
            Some(ShelfKind::Work) => {
                // Most often another book about the same person, whose books one more
                // digit would part.
                if of_a_person {
                    for base in self.longer_marks(request, event.as_ref()) {
                        add(longer, None, &base);
                    }
                }
                // One more number for the same author would part the author's books.
                if !base.shown.is_empty() && established.is_none() {
                    let mut show = |way, number: &str| -> Result<(), Issue> {
                        add(way, None, &prepare(request.adjustment)?.numbered(number));
                        Ok(())
                    };
                    if base.shown != base.printed {
                        show(Way::WholeNumber, &base.printed)?;
                    }
                    for digit in DIGITS {
                        show(Way::ExtraDigit, &format!("{}{digit}", base.printed))?;
                    }
                }
                for base in self.longer_marks(request, event.as_ref()) {
                    add(longer, None, &base);
                }
            }
        }
        Ok(found)
    }

    /// The same call number with more letters of the translator's name, one more at a time.
    /// A number without a language, or a record without a translator, stays the same.
    fn translators(&self, request: &Request<'_>) -> Vec<Prepared<'_>> {
        let shown = usize::from(self.translator == super::TranslatorMark::Always);
        (shown + 1..=3)
            .filter_map(|letters| {
                let adjustment = Adjustment {
                    translator: Some(letters),
                    ..request.adjustment.clone()
                };
                self.resolved(request.record, request.tables, request.choice, &adjustment)
                    .ok()
            })
            .collect()
    }

    /// The same call number with more letters of the title, one more at a time.
    fn longer_marks(&self, request: &Request<'_>, event: Option<&EventUsed>) -> Vec<Prepared<'_>> {
        let life = self.life(request.record, request.adjustment);
        let usual = self.usual_mark(&life, event);
        let longer: &[Mark] = match request.adjustment.mark.unwrap_or(usual) {
            Mark::None => &[Mark::One, Mark::Two, Mark::Three],
            Mark::One => &[Mark::Two, Mark::Three],
            Mark::Two => &[Mark::Three],
            Mark::Three => &[],
        };
        longer
            .iter()
            .filter_map(|mark| {
                let adjustment = Adjustment {
                    mark: Some(*mark),
                    ..request.adjustment.clone()
                };
                // A title without letters gives no mark: that way is not offered.
                self.resolved(request.record, request.tables, request.choice, &adjustment)
                    .ok()
            })
            .collect()
    }
}

/// The ways of [`Profile::alternatives`] with the Cutter that keeps the alphabetical order
/// first. It takes the place of one more digit, which says nothing about the order, and
/// gives way to a number the author already has.
#[must_use]
pub fn in_order(
    mut found: Vec<Alternative>,
    order: LcOrder,
    closest: Option<ShelfKind>,
) -> Vec<Alternative> {
    let same_author = matches!(closest, Some(ShelfKind::Instance | ShelfKind::Agent))
        || found.iter().any(|other| other.way == Way::Established);
    if let LcOrder::Fitted(fitted) = order
        && !same_author
    {
        found.retain(|other| other.way != Way::ExtraDigit);
        found.insert(0, fitted);
    }
    found
}

impl Prepared<'_> {
    /// The same parts with another author number.
    pub(super) fn numbered(mut self, number: &str) -> Self {
        self.notation = self.notation.replacen(&self.shown, number, 1);
        number.clone_into(&mut self.shown);
        self
    }

    /// The author number told apart from the table's in `author`, the call numbers the main
    /// author has in this class: the table's own number, whole or with more digits, or any
    /// Cutter when the Library of Congress table gave the number. The most
    /// used one wins, then the shortest. An author who also has the generated number keeps
    /// it, unless another book `shared` it.
    fn established(&self, author: &[String], shared: bool) -> Option<String> {
        let main = self.reasons.as_ref()?.source == EntrySource::Main;
        let letter = self.notation.chars().next()?;
        if !main || self.shown.is_empty() {
            return None;
        }
        let mut used: BTreeMap<&str, usize> = BTreeMap::new();
        for number in author {
            // The Library of Congress adjusts a Cutter to the shelf, so any figures count.
            if self.lc_class().is_some() {
                if let Some(figures) = figures_after(number, &self.class, letter) {
                    *used.entry(figures).or_default() += 1;
                }
                continue;
            }
            let Some((_, rest)) = number.split_once(self.class.as_str()) else {
                continue;
            };
            // `869.35` is another class than `869.3`.
            if !self.class.is_empty() && rest.starts_with(|c: char| c == '.' || c.is_ascii_digit())
            {
                continue;
            }
            let digits = rest
                .split(|c: char| !c.is_alphanumeric())
                .filter_map(|word| word.strip_prefix(letter))
                .map(|word| word.trim_end_matches(|c: char| !c.is_ascii_digit()))
                .find(|word| !word.is_empty() && word.bytes().all(|c| c.is_ascii_digit()));
            if let Some(digits) = digits
                && (digits == self.shown || digits.starts_with(&self.printed))
            {
                *used.entry(digits).or_default() += 1;
            }
        }
        if used.remove(self.shown.as_str()).is_some() && !shared {
            return None;
        }
        used.into_iter()
            .max_by_key(|(digits, times)| (*times, std::cmp::Reverse(digits.len())))
            .map(|(digits, _)| digits.to_owned())
    }
}

/// The first alternative of each way that no other book has. `taken` holds the check of
/// each alternative, in the same order, the closest relation first.
#[must_use]
pub fn first_free(found: Vec<Alternative>, taken: &[Vec<ShelfMatch>]) -> Vec<Alternative> {
    let mut free: Vec<Alternative> = Vec::new();
    // Whether another edition has the first number of the way in turn.
    let mut edition = false;
    for (alternative, matches) in found.into_iter().zip(taken) {
        let way = alternative.way;
        if alternative.after_edition.is_none() {
            edition = matches
                .first()
                .is_some_and(|hit| hit.kind == ShelfKind::Instance);
        }
        let fits = alternative
            .after_edition
            .is_none_or(|after| after == edition);
        if fits && matches.is_empty() && free.iter().all(|other| other.way != way) {
            free.push(alternative);
        }
    }
    free
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ShelfKind::{Agent, Instance, Work};

    use elzevir_domain::call_number::AuthorTable;

    use super::super::tests::{agent, record};
    use super::super::{AgentKind, Method, TableDigits};
    use super::*;

    fn numbers(profile: &Profile, closest: ShelfKind, adjustment: &Adjustment) -> Vec<String> {
        among(profile, Some(closest), adjustment, &[])
    }

    fn among(
        profile: &Profile,
        closest: Option<ShelfKind>,
        adjustment: &Adjustment,
        author: &[&str],
    ) -> Vec<String> {
        let author: Vec<String> = author.iter().map(|&number| number.to_owned()).collect();
        let (table, _) = AuthorTable::parse("Assi 848\nDo 72\n").unwrap();
        let mut book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
        book.instance.date = Some("1999".to_owned());
        let request = Request {
            record: &book,
            tables: &Tables::file(Some(Arc::new(table))),
            choice: "",
            adjustment,
            row: ItemParts {
                copy: "2",
                volume: "3",
                ..ItemParts::default()
            },
        };
        let found = profile.alternatives(&request, closest, &author).unwrap();
        found
            .into_iter()
            .map(|other| format!("{:?} {}", other.way, other.number))
            .collect()
    }

    fn profile() -> Profile {
        Profile {
            layout: "{class};{notation};v. {volume};ex. {copy}".into(),
            ..Profile::default()
        }
    }

    #[test]
    fn another_author_takes_one_more_digit_before_more_of_the_title() {
        let found = numbers(&profile(), Work, &Adjustment::default());
        assert_eq!(found[0], "ExtraDigit 869.3 A8485d v. 3 ex. 2");
        assert_eq!(found[1], "ExtraDigit 869.3 A8483d v. 3 ex. 2");
        assert_eq!(found.len(), DIGITS.len() + 2);
        assert_eq!(
            found[DIGITS.len()..],
            [
                "LongerMark 869.3 A848do v. 3 ex. 2",
                "LongerMark 869.3 A848dom v. 3 ex. 2"
            ]
        );
    }

    #[test]
    fn an_abbreviated_number_is_written_whole_before_it_grows() {
        let two = Profile {
            digits: TableDigits::PhaTwo,
            ..profile()
        };
        let found = numbers(&two, Work, &Adjustment::default());
        assert_eq!(found[0], "WholeNumber 869.3 A848d v. 3 ex. 2");
        assert_eq!(found[1], "ExtraDigit 869.3 A8485d v. 3 ex. 2");
    }

    #[test]
    fn the_same_author_keeps_the_number_and_the_same_work_takes_the_year() {
        let none = Adjustment::default();
        assert_eq!(
            numbers(&profile(), Agent, &none),
            [
                "LongerMark 869.3 A848do v. 3 ex. 2",
                "LongerMark 869.3 A848dom v. 3 ex. 2"
            ]
        );
        assert_eq!(
            numbers(&profile(), Instance, &none),
            ["Year 869.3 A848d 1999 v. 3 ex. 2"]
        );
        let dated = Profile {
            layout: "{class};{notation};{year}".into(),
            ..profile()
        };
        assert!(numbers(&dated, Instance, &none).is_empty());
    }

    #[test]
    fn what_the_preview_chose_is_kept_and_what_does_not_change_is_left_out() {
        let title = Adjustment {
            source: "title".into(),
            ..Adjustment::default()
        };
        // A title entry has no title mark to extend.
        let found = numbers(&profile(), Work, &title);
        assert_eq!(found[0], "ExtraDigit 869.3 D725 v. 3 ex. 2");
        assert_eq!(found.len(), DIGITS.len());
        let letters = Profile {
            method: Method::Letters,
            ..profile()
        };
        let whole = Adjustment {
            mark: Some(Mark::Three),
            ..Adjustment::default()
        };
        assert!(numbers(&letters, Work, &whole).is_empty());
    }

    #[test]
    fn another_translation_by_the_same_author_takes_the_translator_first() {
        use super::super::{LanguageChoice, TranslatorMark};
        let translated = Adjustment {
            language: Some(LanguageChoice::Typed("P".into())),
            ..Adjustment::default()
        };
        let ways = |profile: &Profile, closest, adjustment: &Adjustment| {
            let (table, _) = AuthorTable::parse("Assi 848\n").unwrap();
            let mut translator = agent(AgentKind::Person, "Lemos, Rui", false);
            translator.role = Some("trl".into());
            let main = agent(AgentKind::Person, "Assis, Ana", true);
            let book = record(vec![main, translator], None);
            let request = Request {
                record: &book,
                tables: &Tables::file(Some(Arc::new(table))),
                choice: "",
                adjustment,
                row: ItemParts::default(),
            };
            let found = profile.alternatives(&request, Some(closest), &[]).unwrap();
            let shown = |other: Alternative| format!("{:?} {}", other.way, other.number);
            found.into_iter().map(shown).collect::<Vec<_>>()
        };
        assert_eq!(
            ways(&profile(), Agent, &translated),
            [
                "Translator 869.3 A848d.Pl",
                "Translator 869.3 A848d.Ple",
                "Translator 869.3 A848d.Plem",
                "LongerMark 869.3 A848do.P",
                "LongerMark 869.3 A848dom.P",
            ]
        );
        // A profile that already writes the initial goes on from it.
        let always = Profile {
            translator: TranslatorMark::Always,
            ..profile()
        };
        let found = ways(&always, Agent, &translated);
        assert_eq!(found[0], "Translator 869.3 A848d.Ple");
        assert_eq!(found[2], "LongerMark 869.3 A848do.Pl");
        // Another edition has the same translator, and an original has none.
        for (closest, adjustment) in [(Instance, &translated), (Agent, &Adjustment::default())] {
            let found = ways(&profile(), closest, adjustment);
            assert!(
                !found.iter().any(|way| way.starts_with("Translator")),
                "{found:?}"
            );
        }
    }

    #[test]
    fn biographies_of_one_person_stay_together() {
        use super::super::{BiographyRule, CriticismRule};
        use crate::catalog::NewSubject;
        use elzevir_domain::catalog::SubjectKind;
        let subject = |kind, heading: &str| NewSubject {
            kind,
            heading: heading.into(),
            thesaurus: None,
            uncontrolled: false,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        };
        let ways = |form: &str, closest| {
            let (table, _) = AuthorTable::parse("Assi 848\nBro 877\n").unwrap();
            let mut book = record(vec![agent(AgentKind::Person, "Brown, Eva", true)], None);
            book.subjects = vec![
                subject(SubjectKind::Person, "Assis, Ana"),
                subject(SubjectKind::GenreForm, form),
            ];
            let request = Request {
                record: &book,
                tables: &Tables::file(Some(Arc::new(table))),
                choice: "",
                adjustment: &Adjustment::default(),
                row: ItemParts::default(),
            };
            let profile = Profile {
                biography: BiographyRule::Subject,
                criticism: CriticismRule::Author,
                ..profile()
            };
            let found = profile.alternatives(&request, Some(closest), &[]).unwrap();
            let shown = |other: Alternative| format!("{:?} {}", other.way, other.number);
            found.into_iter().map(shown).collect::<Vec<_>>()
        };
        // More of the writer's name comes before a digit that would part the person's books.
        let found = ways("Biografia", Work);
        assert_eq!(
            found[..3],
            [
                "LongerWriter 869.3 A848br",
                "LongerWriter 869.3 A848bro",
                "ExtraDigit 869.3 A8485b",
            ]
        );
        assert_eq!(found.len(), DIGITS.len() + 2);
        // A second autobiography takes the letters of its title.
        assert_eq!(
            ways("Autobiografia", Agent),
            [
                "LongerMark 869.3 B877d",
                "LongerMark 869.3 B877do",
                "LongerMark 869.3 B877dom",
            ]
        );
        // Criticism takes the critic's letters after its `Z`.
        assert_eq!(
            ways("Crítica literária", Work)[..4],
            [
                "LongerWriter 869.3 A848Zb",
                "LongerWriter 869.3 A848Zbr",
                "LongerWriter 869.3 A848Zbro",
                "ExtraDigit 869.3 A8485Z",
            ]
        );
    }

    #[test]
    fn two_titles_with_one_number_take_a_digit_even_under_one_organizer() {
        use super::super::CompiledRule;
        let (table, _) = AuthorTable::parse("Direito 598\nMarques 357\n").unwrap();
        let mut marques = agent(AgentKind::Person, "Marques, Rafael", true);
        marques.role = Some("edt".into());
        let mut book = record(vec![marques], None);
        book.instance.title = "Direito ambiental".into();
        let request = Request {
            record: &book,
            tables: &Tables::file(Some(Arc::new(table))),
            choice: "",
            adjustment: &Adjustment::default(),
            row: ItemParts::default(),
        };
        let profile = Profile {
            compiled: CompiledRule::Title,
            ..profile()
        };
        let found = profile.alternatives(&request, Some(Agent), &[]).unwrap();
        assert_eq!(found.len(), DIGITS.len());
        assert!(found.iter().all(|other| other.way == Way::ExtraDigit));
        assert_eq!(found[0].number, "869.3 D5985");
    }

    #[test]
    fn two_works_of_one_event_take_a_letter_of_the_title_before_the_year() {
        use super::super::{Corporate, EventRule};
        let event = agent(AgentKind::Meeting, "Congresso (25. : 2013 : Recife)", true);
        let (table, _) = AuthorTable::parse("Congresso 749\n").unwrap();
        let mut book = record(vec![event], None);
        book.instance.title = "Programa".into();
        let request = Request {
            record: &book,
            tables: &Tables::file(Some(Arc::new(table))),
            choice: "",
            adjustment: &Adjustment::default(),
            row: ItemParts::default(),
        };
        let profile = Profile {
            corporate: Corporate::Full,
            event: EventRule::Year,
            ..profile()
        };
        let found = profile.alternatives(&request, Some(Agent), &[]).unwrap();
        let numbers: Vec<&str> = found.iter().map(|other| other.number.as_str()).collect();
        let expected = [
            "869.3 C749p 2013",
            "869.3 C749pr 2013",
            "869.3 C749pro 2013",
        ];
        assert_eq!(numbers, expected);
        // Another edition of the same papers has the year of the event already.
        let same = profile.alternatives(&request, Some(Instance), &[]).unwrap();
        assert_eq!(same, []);
    }

    #[test]
    fn an_author_told_apart_before_keeps_the_same_number() {
        let none = Adjustment::default();
        let known = [
            "Established 869.3 A8485d v. 3 ex. 2",
            "Established 869.3 A8485d 1999 v. 3 ex. 2",
            "Established 869.3 A8485do v. 3 ex. 2",
            "Established 869.3 A8485dom v. 3 ex. 2",
        ];
        let shelf = ["869.3 A8485m v. 1", "869.3 A8485q", "869.3 A8483b"];
        // Offered even when nobody shares the generated number, and without new digits.
        assert_eq!(among(&profile(), None, &none, &shelf), known);
        let shared = among(&profile(), Some(Work), &none, &shelf);
        assert_eq!(shared[..4], known);
        assert!(
            shared[4..]
                .iter()
                .all(|other| other.starts_with("LongerMark"))
        );
        // The author also has the generated number: it stays, unless another book shares it.
        let both = ["869.3 A8485m", "869.3 A848q"];
        assert!(among(&profile(), None, &none, &both).is_empty());
        assert_eq!(among(&profile(), Some(Work), &none, &both)[0], known[0]);
        assert!(among(&profile(), Some(Agent), &none, &both)[0].starts_with("LongerMark"));
        // Another class, another letter and another number say nothing.
        let others = [
            "869.35 A8485m",
            "100 A8485m",
            "869.3 B8485m",
            "869.3 A849m",
            "",
        ];
        assert!(among(&profile(), None, &none, &others).is_empty());
        // Neither does the author when the title is the entry.
        let title = Adjustment {
            source: "title".into(),
            ..Adjustment::default()
        };
        assert!(among(&profile(), None, &title, &["869.3 D725"]).is_empty());
        // The whole number of an abbreviated one was a way out too.
        let two = Profile {
            digits: TableDigits::PhaTwo,
            ..profile()
        };
        assert_eq!(
            among(&two, None, &none, &["869.3 A848m"])[0],
            "Established 869.3 A848d v. 3 ex. 2"
        );
        assert!(among(&two, Some(Instance), &none, &["869.3 A84m"])[0].starts_with("Year"));
    }

    #[test]
    fn only_the_first_free_one_of_each_way_is_offered() {
        let after = |way, number: &str, after_edition| Alternative {
            way,
            number: number.to_owned(),
            after_edition,
        };
        let other = |way, number| after(way, number, None);
        let found = vec![
            other(Way::ExtraDigit, "A5"),
            other(Way::ExtraDigit, "A3"),
            other(Way::ExtraDigit, "A7"),
            other(Way::LongerMark, "Ado"),
        ];
        let by = |kind| {
            vec![ShelfMatch {
                kind,
                count: 1,
                instance: 1,
                title: "Other".into(),
                edition: None,
            }]
        };
        let taken = by(Work);
        let free = first_free(
            found.clone(),
            &[taken.clone(), vec![], vec![], taken.clone()],
        );
        assert_eq!(free, [other(Way::ExtraDigit, "A3")]);
        // Without the check of an alternative, it is not offered.
        assert!(first_free(found, &[]).is_empty());
        // What tells an edition apart is not what tells another Work apart.
        let known = vec![
            other(Way::Established, "A5"),
            after(Way::Established, "A5 1999", Some(true)),
            after(Way::Established, "A5do", Some(false)),
        ];
        for (kind, number) in [(Instance, "A5 1999"), (Agent, "A5do")] {
            let free = first_free(known.clone(), &[by(kind), vec![], vec![]]);
            assert_eq!(free.len(), 1);
            assert_eq!(free[0].number, number);
        }
    }
}
