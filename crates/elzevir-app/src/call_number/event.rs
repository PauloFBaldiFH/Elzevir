// SPDX-License-Identifier: GPL-3.0-or-later
//! The year of an event in the call number of its papers (call-number.md, section 30). The
//! year comes from the name of the event in the record, never from the year of publication.

use elzevir_domain::catalog::{AgentKind, NamePartKind};
use serde::{Deserialize, Serialize};

use super::{Adjustment, EntrySource, NewRecord, Profile};
use crate::catalog::NewContribution;

/// What tells apart the papers of the several editions of one event.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventRule {
    /// Nothing of its own: the title mark and the layout, as in any other book.
    #[default]
    Usual,
    /// The year of the event, in place of the title mark.
    Year,
}

impl EventRule {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// How the rule of events applied to one preview.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EventUsed {
    /// The year the name of the event has.
    Year(String),
    /// The name has no year, or more than one, so the usual rules stay.
    NoYear,
}

/// The year `text` starts with, when no other year follows it: `2013`, `2013 Jul. 3-5`, but
/// neither `2013-2014` nor `25.`, the number of an event.
fn year(text: &str) -> Option<&str> {
    let text = text.trim();
    let (year, rest) = text.split_at_checked(4)?;
    let real = year.starts_with(['1', '2']) && year.bytes().all(|b| b.is_ascii_digit());
    let alone = !rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '/' | '–'))
        && !rest
            .split(|c: char| !c.is_ascii_digit())
            .any(|digits| digits.len() > 2);
    (real && alone).then_some(year)
}

/// The one year in the name of `event`: its recorded dates, or, in a name typed whole, what
/// stands between colons in the parentheses at the end.
fn year_of(event: &NewContribution) -> Option<String> {
    let starts: Vec<usize> = event.name_parts.iter().map(|part| part.start).collect();
    let mut dates = Vec::new();
    for (at, part) in event.name_parts.iter().enumerate() {
        if part.kind == NamePartKind::Date {
            let end = starts.get(at + 1).copied().unwrap_or(usize::MAX);
            let length = end.saturating_sub(part.start);
            let text = event.heading.chars().skip(part.start).take(length);
            dates.push(text.collect::<String>());
        }
    }
    let found: Vec<&str> = if dates.is_empty() {
        let heading = event.heading.trim().trim_end_matches('.');
        let (_, inside) = heading.strip_suffix(')')?.rsplit_once('(')?;
        inside.split(':').filter_map(year).collect()
    } else {
        dates.iter().filter_map(|date| year(date)).collect()
    };
    match found[..] {
        [one] => Some(one.to_owned()),
        _ => None,
    }
}

impl Profile {
    /// What the rule of events says when the entry, taken from `source`, is an event.
    pub(super) fn event_used(
        &self,
        record: &NewRecord,
        adjustment: &Adjustment,
        source: EntrySource,
    ) -> Option<EventUsed> {
        if self.event == EventRule::Usual {
            return None;
        }
        let chosen = adjustment.source.strip_prefix("agent:");
        let event = record.contributions.iter().find(|c| match source {
            EntrySource::Main => c.primary,
            EntrySource::ChosenAgent => chosen == Some(c.heading.as_str()),
            _ => false,
        })?;
        (event.kind == AgentKind::Meeting)
            .then(|| year_of(event).map_or(EventUsed::NoYear, EventUsed::Year))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{agent, record};
    use super::super::{Corporate, Mark, Method};
    use super::*;
    use crate::catalog::NamePart;

    const NAME: &str = "Congresso Brasileiro (25. : 2013 : Recife)";

    fn papers(heading: &str) -> NewRecord {
        let mut book = record(vec![agent(AgentKind::Meeting, heading, true)], None);
        book.instance.title = "Anais".into();
        book.instance.date = Some("2015".into());
        book
    }

    fn profile() -> Profile {
        Profile {
            method: Method::Letters,
            corporate: Corporate::Full,
            event: EventRule::Year,
            layout: "{class};{notation};v. {volume};ex. {copy}".into(),
            ..Profile::default()
        }
    }

    fn run(p: &Profile, book: &NewRecord, adjustment: &Adjustment) -> (String, Option<EventUsed>) {
        let base = p.adjusted(book, None, "", adjustment).unwrap();
        let used = base.reasons.as_ref().unwrap().event.clone();
        (base.compose("2", "", "3").unwrap(), used)
    }

    #[test]
    fn the_papers_of_an_event_take_its_year_and_not_a_title_mark() {
        let none = Adjustment::default();
        let used = Some(EventUsed::Year("2013".into()));
        let expected = ("869.3 CON 2013 v. 3 ex. 2".to_owned(), used.clone());
        assert_eq!(run(&profile(), &papers(NAME), &none), expected);
        // A layout with a year shows the event's, once and where the layout wants it.
        let dated = Profile {
            layout: "{year};{notation}".into(),
            ..profile()
        };
        let expected = ("2013 CON".to_owned(), used);
        assert_eq!(run(&dated, &papers(NAME), &none), expected);
        // A profile saved before the rule keeps the mark and the year of publication.
        let before = Profile {
            event: EventRule::Usual,
            ..dated
        };
        let expected = ("2015 CONa".to_owned(), None);
        assert_eq!(run(&before, &papers(NAME), &none), expected);
        let saved = serde_json::to_string(&before).unwrap();
        assert!(!saved.contains("event"), "{saved}");
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), before);
        // A mark the person asks for in the preview is added to the year.
        let marked = Adjustment {
            mark: Some(Mark::Two),
            ..Adjustment::default()
        };
        assert_eq!(
            run(&profile(), &papers(NAME), &marked).0,
            "869.3 CONan 2013 v. 3 ex. 2"
        );
    }

    #[test]
    fn only_the_name_of_the_event_gives_its_year() {
        let none = Adjustment::default();
        let year = |heading: &str| run(&profile(), &papers(heading), &none).1.unwrap();
        for heading in [
            "Congresso (25. : 2013 : Recife)",
            "Congresso (2013 : Recife).",
            "Congresso (Recife) (2013)",
            "Congresso (3. : 2013 jul. 3-5 : Recife)",
        ] {
            assert_eq!(year(heading), EventUsed::Year("2013".into()), "{heading}");
        }
        for heading in [
            "Congresso",
            "Congresso 2013",
            "Congresso de 1922 (Recife)",
            "Congresso (2013-2014 : Recife)",
            "Congresso (2013/14 : Recife)",
            "Congresso (2013 : Recife : 2014)",
            "Congresso (2013 dez.-2014 jan. : Recife)",
            "Congresso (1000th : Recife)",
            "Congresso (6000 : Recife)",
            "Congresso (São Paulo)",
            "Congresso (ação)",
        ] {
            assert_eq!(year(heading), EventUsed::NoYear, "{heading}");
        }
        // Without a year, the title mark stays and nothing is added.
        let (number, _) = run(&profile(), &papers("Congresso (Recife)"), &none);
        assert_eq!(number, "869.3 CONa v. 3 ex. 2");
    }

    #[test]
    fn a_recorded_date_wins_over_the_text_of_the_name() {
        let mut book = papers("Congresso de Ação (1922) (3. : 2013 : Recife)");
        let main = &mut book.contributions[0];
        let at = |text: &str, heading: &str| {
            let (before, _) = heading.split_once(text).unwrap();
            before.chars().count()
        };
        main.name_parts = [
            (NamePartKind::Number, "(3."),
            (NamePartKind::Date, "2013"),
            (NamePartKind::Place, "Recife"),
        ]
        .map(|(kind, text)| NamePart {
            kind,
            start: at(text, &main.heading),
        })
        .to_vec();
        let used = |book: &NewRecord| run(&profile(), book, &Adjustment::default()).1;
        assert_eq!(used(&book), Some(EventUsed::Year("2013".into())));
        book.contributions[0].name_parts[1].kind = NamePartKind::Subordinate;
        assert_eq!(used(&book), Some(EventUsed::Year("2013".into())));
        // A date the record has and nobody can read as one year is not replaced by a guess.
        book.contributions[0].name_parts[0].kind = NamePartKind::Date;
        assert_eq!(used(&book), Some(EventUsed::NoYear));
    }

    #[test]
    fn the_year_belongs_to_an_event_that_gives_the_entry() {
        let year = Some(EventUsed::Year("2013".into()));
        let from = |source: &str| Adjustment {
            source: source.into(),
            local: "Outro".into(),
            ..Adjustment::default()
        };
        // The title or a typed name in its place has no event.
        for source in ["title", "local"] {
            assert_eq!(run(&profile(), &papers(NAME), &from(source)).1, None);
        }
        // An organization has none either, unless the person chooses the event.
        let mut book = papers(NAME);
        book.contributions[0].primary = false;
        let press = agent(AgentKind::Organization, "Editora (2010)", true);
        book.contributions.push(press);
        assert_eq!(run(&profile(), &book, &from("")).1, None);
        let chosen = from(&format!("agent:{NAME}"));
        assert_eq!(run(&profile(), &book, &chosen).1, year);
    }
}
