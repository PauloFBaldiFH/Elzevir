// SPDX-License-Identifier: GPL-3.0-or-later
//! The call number the item grid suggests for an Instance: its classification and the
//! author notation from the library's table (docs/specs/catalog/call-number.md).

use elzevir_domain::call_number::{AuthorTable, MainEntry, NotationError};
use elzevir_domain::catalog::AgentKind;

use crate::catalog::NewRecord;
mod alternatives;
mod audit;
mod biography;
mod compiled;
mod criticism;
mod event;
mod filing;
mod lc;
#[cfg(test)]
mod matrix;
pub mod preview;
pub mod versions;
pub use alternatives::{Alternative, Request, Way, first_free, in_order};
pub use audit::{Checked, Classed, Standing, check};
pub use biography::{BiographyRule, BiographyUsed, subject_people};
pub use compiled::CompiledRule;
pub use criticism::{CriticismRule, CriticismUsed};
pub use event::{EventRule, EventUsed};
pub use filing::{Adjustment, Corporate, Personal, TitleRule};
pub use lc::{ClassEntry, LcOrder, Recorded};
mod profile;
mod reason;
mod scope;
mod shelf;
mod starters;
mod system;
mod tables;
mod translation;
mod volume;
pub use profile::{Frequency, Issue, LeftOut, Mark, Method, Prepared, Profile, TableDigits};
pub use reason::{Article, EntryIssue, EntrySource, Form, Reasons, TitleUsed};
pub use scope::{Scope, automatic_profile};
pub use shelf::{
    Neighbors, ShelfArea, ShelfItem, ShelfKind, ShelfMatch, ShelfPlace, ShelfProbe, ShelfQuery,
};
pub use starters::Starter;
pub use system::System;
pub use tables::{Managed, Origin, Tables, Unverified};
pub use translation::{
    LanguageChoice, LanguageMark, LanguageUsed, TranslationIssue, TranslatorMark, TranslatorUsed,
};
pub use volume::{ItemParts, SavedVolume, count_volumes};

/// A suggested call number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallNumberSuggestion {
    /// The whole call number, such as `869.3 A848d 2. ed.`.
    pub call_number: String,
    /// The entry of the table the notation comes from, as printed, to check in the book.
    pub entry: String,
}

/// The call number of `record`: its classification, the author notation of its main
/// entry from `table`, and the edition from the second on (`2. ed.`).
///
/// Koha: `cataloguing/value_builder/callnumber.pl` builds the call number from the
/// classification; Koha has no author table, the notation follows the PHA explanation.
///
/// # Errors
///
/// [`NotationError`] when the table gives no notation for the main entry.
pub fn suggest(
    record: &NewRecord,
    table: &AuthorTable,
) -> Result<CallNumberSuggestion, NotationError> {
    let main = record
        .contributions
        .iter()
        .find(|contribution| contribution.primary);
    let entry = match main {
        Some(main) if matches!(main.kind, AgentKind::Person | AgentKind::Family) => {
            MainEntry::Person(&main.heading)
        }
        Some(main) => MainEntry::Corporate(&main.heading),
        None => MainEntry::Title,
    };
    // The title proper: the subtitle follows ` : ` and the statement ` / `.
    let title = record
        .instance
        .title
        .split([':', '/'])
        .next()
        .unwrap_or_default();
    let notation = table.notation(entry, title)?;
    let edition = record.instance.edition.as_deref().and_then(edition_number);
    let parts = [
        record.classification.as_deref().map(str::trim),
        Some(notation.notation.as_str()),
        edition.as_deref(),
    ];
    Ok(CallNumberSuggestion {
        call_number: parts
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        entry: notation.entry,
    })
}

/// `2. ed.` for an edition statement that starts with 2 or more; the first is not marked.
fn edition_number(statement: &str) -> Option<String> {
    let digits: String = statement
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let number: u32 = digits.get(..digits.len().min(3))?.parse().ok()?;
    (number > 1).then(|| format!("{number}. ed."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{NewContribution, NewInstance};
    use elzevir_domain::statement::Description;

    pub(super) fn record(contributions: Vec<NewContribution>, edition: Option<&str>) -> NewRecord {
        NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            classification: Some("869.3".to_owned()),
            contributions,
            instance: NewInstance {
                title: "Dom Casmurro : romance / Machado de Assis".to_owned(),
                edition: edition.map(str::to_owned),
                ..NewInstance::default()
            },
            work_description: Description::default(),
            hub: None,
            relations: Vec::new(),
            classification_scheme: Some("ddc".to_owned()),
            summary: None,
            audience: None,
            languages: Vec::new(),
            subjects: Vec::new(),
            items: crate::catalog::RecordItems::default(),
            source: None,
        }
    }

    pub(super) fn agent(kind: AgentKind, heading: &str, primary: bool) -> NewContribution {
        NewContribution {
            kind,
            heading: heading.to_owned(),
            role: None,
            role_term: None,
            primary,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }
    }

    #[test]
    fn a_part_that_does_not_show_says_whether_the_data_or_a_rule_left_it_out() {
        use LeftOut::{NoData, Rule};
        let every = "{class};{notation};{edition}. ed.;{year};v. {volume};ex. {copy}";
        let mut profile = Profile {
            method: Method::None,
            layout: every.into(),
            ..Profile::default()
        };
        let left = |profile: &Profile, edition, item: &ItemParts<'_>| {
            let base = profile.adjusted(&record(vec![], edition), None, "", &Adjustment::default());
            let base = base.unwrap();
            base.left_out(item)
                .into_iter()
                .map(|(part, why)| (part.to_owned(), why))
                .collect::<Vec<_>>()
        };
        let named = |list: &[(&str, LeftOut)]| -> Vec<(String, LeftOut)> {
            list.iter().map(|(p, w)| ((*p).to_owned(), *w)).collect()
        };
        let first = ItemParts {
            copy: "1",
            ..ItemParts::default()
        };
        assert_eq!(
            left(&profile, Some("1. ed."), &first),
            named(&[
                ("notation", Rule),
                ("edition", Rule),
                ("year", NoData),
                ("volume", NoData),
                ("copy", Rule),
            ])
        );
        let whole = ItemParts {
            copy: "2",
            volume: "3",
            ..ItemParts::default()
        };
        // An edition without a number is data the record does not have.
        assert_eq!(
            left(&profile, Some("Edição revista"), &whole),
            named(&[("notation", Rule), ("edition", NoData), ("year", NoData)])
        );
        profile.edition = Frequency::Never;
        profile.layout = "{class};{edition}. ed.;ex. {copy}".into();
        assert_eq!(
            left(&profile, Some("2. ed."), &ItemParts::default()),
            named(&[("edition", Rule), ("copy", NoData)])
        );
    }

    #[test]
    fn profile_selects_an_independent_author_table() {
        let (tables, _) = AuthorTable::parse("Assis 101\n@table kids\nAssis 202").unwrap();
        let book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
        let mut profile = Profile::default();
        for (name, expected) in [("", "869.3 A101d"), ("kids", "869.3 A202d")] {
            profile.table_name = name.into();
            let base = profile.prepare(&book, Some(&tables), "").unwrap();
            assert_eq!(base.compose("", "", "").unwrap(), expected);
        }
        profile.table_name = "removed".into();
        assert!(matches!(
            profile.prepare(&book, Some(&tables), ""),
            Err(Issue::Table)
        ));
    }

    #[test]
    fn a_preview_says_where_the_entry_came_from_and_how_much_was_filed() {
        let p = Profile::default();
        let why = |p: &Profile, book: &NewRecord, source: &str| {
            let adjustment = Adjustment {
                source: source.into(),
                local: "Assis".into(),
                ..Adjustment::default()
            };
            p.adjusted(book, Some(&table()), "", &adjustment)
                .unwrap()
                .reasons
                .unwrap()
        };
        let person = agent(AgentKind::Person, "Assis, Machado de", true);
        let editor = agent(AgentKind::Person, "Assunção, Rui", false);
        let mut book = record(vec![person, editor], None);
        for (source, entry, form) in [
            ("", EntrySource::Main, Some(Form::Whole)),
            ("title", EntrySource::ChosenTitle, None),
            ("local", EntrySource::Local, None),
            (
                "agent:Assunção, Rui",
                EntrySource::ChosenAgent,
                Some(Form::Whole),
            ),
        ] {
            let reasons = why(&p, &book, source);
            assert_eq!((reasons.source, reasons.form), (entry, form), "{source}");
        }
        // The heading has no structured elements, so there is no first one to stop at.
        let base = Profile {
            personal: Personal::Base,
            ..Profile::default()
        };
        assert_eq!(why(&base, &book, "").form, Some(Form::Unstructured));
        // The article is said only when the title supplied something.
        book.instance.title = "O dote".into();
        let unsure = Some(Article::Unsure("O".into()));
        assert_eq!(why(&p, &book, "").article, unsure);
        let unmarked = Profile {
            mark: Mark::None,
            ..Profile::default()
        };
        assert_eq!(why(&unmarked, &book, "").article, None);
        book.languages = vec!["por".into()];
        let skipped = Some(Article::Skipped("O".into()));
        assert_eq!(why(&unmarked, &book, "title").article, skipped);
        let titled = Profile {
            method: Method::Title,
            ..Profile::default()
        };
        assert_eq!(why(&titled, &book, "").source, EntrySource::ProfileTitle);
        // Without a main entry the title files, and an institution files by its first word.
        book.contributions.clear();
        assert_eq!(why(&p, &book, "").source, EntrySource::NoMain);
        book.contributions = vec![agent(AgentKind::Organization, "Editora Garnier", true)];
        assert_eq!(why(&p, &book, "").form, Some(Form::FirstWord));
        // A layout without an author portion has nothing to explain.
        let plain = Profile {
            layout: "{class}".into(),
            ..Profile::default()
        };
        assert!(plain.prepare(&book, None, "").unwrap().reasons.is_none());
    }

    #[test]
    fn a_heading_or_title_without_a_usable_letter_says_which_text_and_why() {
        let refusal = |method, title: &str, local: &str| {
            let p = Profile {
                method,
                ..Profile::default()
            };
            let mut book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
            book.instance.title = title.into();
            let adjustment = Adjustment {
                source: if local.is_empty() { "" } else { "local" }.into(),
                local: local.into(),
                ..Adjustment::default()
            };
            match p.adjusted(&book, Some(&table()), "", &adjustment) {
                Err(Issue::Entry(issue)) => Some(issue),
                Err(other) => panic!("{other}"),
                Ok(_) => None,
            }
        };
        let no_letter = |text: &str| Some(EntryIssue::NoLetter(text.into()));
        let no_row = |text: &str| Some(EntryIssue::NoRow(text.into()));
        let no_mark = |text: &str| Some(EntryIssue::NoMark(text.into()));
        for (method, title, local, expected) in [
            // A title in digits enters under them, or marks an author with them.
            (Method::Title, "1984", "", no_letter("1984")),
            (Method::Table, "1984", "", no_mark("1984")),
            (Method::Table, "Война и мир", "", no_mark("Война и мир")),
            // The first word is what files, not the letters after it.
            (Method::Table, "Война e paz", "", no_mark("Война e paz")),
            (Method::Table, "Dom", "Толстой", no_letter("Толстой")),
            (Method::Letters, "Dom", "Толстой", no_letter("Толстой")),
            // The sample table has no entry in Q.
            (Method::Table, "Dom", "Quintana", no_row("Quintana")),
            (Method::Table, "Dom", "Assis", None),
            (Method::Letters, "Dom", "Quintana", None),
        ] {
            assert_eq!(refusal(method, title, local), expected, "{title} {local}");
        }
    }

    #[test]
    fn pha_shortens_only_the_matched_number() {
        let book = record(
            vec![agent(AgentKind::Person, "Assis, Machado de", true)],
            Some("2. ed."),
        );
        let run = |digits, method, rows| {
            let p = Profile {
                digits,
                method,
                ..Profile::default()
            };
            let t = AuthorTable::parse(rows).unwrap().0;
            p.prepare(&book, Some(&t), "")?.compose("02", "", "")
        };
        for (digits, row, expected) in [
            (TableDigits::PhaThree, "Assi 848", "A848d"),
            (TableDigits::PhaTwo, "Assi 848", "A84d"),
            (TableDigits::PhaTwo, "Assi 007", "A00d"),
            (TableDigits::PhaTwo, "Assi 72", "A72d"),
            (TableDigits::PhaTwo, "Assi 7", "A7d"),
            (TableDigits::Original, "Assi 1234", "A1234d"),
        ] {
            assert_eq!(
                run(digits, Method::Table, row).unwrap(),
                format!("869.3 {expected} 2. ed. ex. 02")
            );
        }
        assert_eq!(
            run(TableDigits::PhaTwo, Method::Title, "Do 729").unwrap(),
            "869.3 D72 2. ed. ex. 02"
        );
        for digits in [TableDigits::PhaThree, TableDigits::PhaTwo] {
            assert_eq!(run(digits, Method::Table, "Assi 1234"), Err(Issue::Digits));
        }
    }

    #[test]
    fn profile_uses_the_copy_and_skips_missing_parts() {
        let profile = Profile {
            layout: "{class};{notation};{edition}. ed.;v. {volume};ex. {copy}".into(),
            ..Profile::default()
        };
        let mut book = record(
            vec![agent(AgentKind::Person, "Assis, Machado de", true)],
            Some("2. ed."),
        );
        book.languages = vec!["por".into()];
        let base = profile.prepare(&book, Some(&table()), "").unwrap();
        assert_eq!(
            base.compose("02", "", "").unwrap(),
            "869.3 A848d 2. ed. ex. 02"
        );
        assert_eq!(
            base.compose("1", "", "3").unwrap(),
            "869.3 A848d 2. ed. v. 3"
        );
    }

    #[test]
    fn profile_uses_title_language_and_never_truncates_a_year_into_an_edition() {
        let mut book = record(
            vec![agent(AgentKind::Person, "Assis, Ana", true)],
            Some("2024 printing"),
        );
        book.instance.title = "Die Hard".into();
        book.languages = vec!["eng".into()];
        let mut p = Profile::default();
        let run = |p: &Profile, book: &NewRecord| {
            p.prepare(book, Some(&table()), "")
                .unwrap()
                .compose("", "", "")
                .unwrap()
        };
        assert_eq!(run(&p, &book), "869.3 A848d");
        book.instance.title = "L’amour".into();
        book.languages = vec!["fra".into()];
        assert_eq!(run(&p, &book), "869.3 A848a");
        p.mark = Mark::None;
        assert_eq!(run(&p, &book), "869.3 A848");
        book.languages = vec!["por".into()];
        book.instance.title = "O livro".into();
        p.mark = Mark::Two;
        assert_eq!(run(&p, &book), "869.3 A848Li");
        p.method = Method::Letters;
        assert_eq!(run(&p, &book), "869.3 ASSli");
    }

    #[test]
    fn local_layouts_reject_malformed_or_ambiguous_components() {
        for layout in [
            "{unknown}",
            "{class};{class}",
            "{class} {copy}",
            "{copy}",
            "{{class}",
            "{class};",
            "{class}\n",
        ] {
            assert!(
                !Profile {
                    layout: layout.into(),
                    ..Profile::default()
                }
                .valid()
            );
        }
        let book = record(vec![], None);
        let mut p = Profile::default();
        assert!(matches!(p.prepare(&book, None, ""), Err(Issue::Table)));
        p.scheme = "udc".into();
        assert!(matches!(
            p.prepare(&book, Some(&table()), ""),
            Err(Issue::MissingClass)
        ));
        p.layout = "R {inventory};ex. {copy}".into();
        p.separator = " / ".into();
        let base = p.prepare(&book, None, "").unwrap();
        assert_eq!(base.compose("A", "0007", "").unwrap(), "R 0007 / ex. A");
        assert_eq!(base.compose("", "", ""), Err(Issue::Value));
    }

    fn table() -> AuthorTable {
        AuthorTable::parse("Assi 848\nAst 849\nDo 72\nEditora 33\n")
            .unwrap()
            .0
    }

    #[test]
    fn class_notation_and_edition() {
        let assis = agent(AgentKind::Person, "Assis, Machado de, 1839-1908", true);
        let suggestion = suggest(&record(vec![assis.clone()], Some("2. ed. rev.")), &table());
        assert_eq!(
            suggestion,
            Ok(CallNumberSuggestion {
                call_number: "869.3 A848d 2. ed.".to_owned(),
                entry: "Assi".to_owned(),
            })
        );
        let first = suggest(&record(vec![assis], Some("1. ed.")), &table()).unwrap();
        assert_eq!(first.call_number, "869.3 A848d");
    }

    #[test]
    fn without_a_main_entry_the_title_and_an_institution_by_its_first_word() {
        let added = agent(AgentKind::Person, "Assis, Machado de", false);
        assert_eq!(
            suggest(&record(vec![added], None), &table())
                .unwrap()
                .call_number,
            "869.3 D72"
        );
        let body = agent(AgentKind::Organization, "Editora Garnier", true);
        assert_eq!(
            suggest(&record(vec![body], None), &table())
                .unwrap()
                .call_number,
            "869.3 E33d"
        );
    }

    #[test]
    fn personal_filing_keeps_particles_and_compound_surnames() {
        let mut author = agent(AgentKind::Person, "De la Cruz Peña, José, 1901-1980", true);
        author.name_parts = crate::typed_names::typed_name_parts(author.kind, &author.heading);
        let book = record(vec![author], None);
        let mut profile = Profile {
            method: Method::Letters,
            personal: Personal::Base,
            ..Profile::default()
        };
        let base = profile.prepare(&book, None, "").unwrap();
        assert_eq!(base.filing, "De la Cruz Peña, José");
        assert_eq!(base.compose("", "", "").unwrap(), "869.3 DELd");
        profile.personal = Personal::Surname;
        assert_eq!(
            profile.prepare(&book, None, "").unwrap().filing,
            "De la Cruz Peña"
        );
    }

    #[test]
    fn institutional_filing_and_temporary_selection_are_independent() {
        use crate::catalog::NamePart;
        use elzevir_domain::catalog::NamePartKind;
        let mut body = agent(AgentKind::Organization, "Banco Central. Arquivo", true);
        body.name_parts.push(NamePart {
            kind: NamePartKind::Subordinate,
            start: 15,
        });
        let book = record(
            vec![body, agent(AgentKind::Person, "Assis, Ana", false)],
            None,
        );
        let table = AuthorTable::parse(
            "Banco 11\nBanco Central 22\nBanco Central Arquivo 33\nAssis 44\nDom 55",
        )
        .unwrap()
        .0;
        let run = |corporate, adjustment: Adjustment| {
            Profile {
                corporate,
                ..Profile::default()
            }
            .adjusted(&book, Some(&table), "", &adjustment)
            .unwrap()
            .compose("", "", "")
            .unwrap()
        };
        assert_eq!(run(Corporate::First, Adjustment::default()), "869.3 B11d");
        assert_eq!(run(Corporate::Base, Adjustment::default()), "869.3 B22d");
        assert_eq!(run(Corporate::Full, Adjustment::default()), "869.3 B33d");
        let mut adjustment = Adjustment {
            source: "agent:Assis, Ana".into(),
            mark: Some(Mark::Three),
            ..Adjustment::default()
        };
        assert_eq!(run(Corporate::First, adjustment), "869.3 A44dom");
        adjustment = Adjustment {
            source: "title".into(),
            mark: Some(Mark::Two),
            ..Adjustment::default()
        };
        assert_eq!(run(Corporate::First, adjustment), "869.3 D55");
        assert_eq!(
            book.contributions.first().unwrap().heading,
            "Banco Central. Arquivo"
        );
    }

    #[test]
    fn the_preferred_title_files_only_when_asked_for() {
        use crate::catalog::HubLink;
        use elzevir_domain::catalog::HubId;
        let mut book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
        book.languages = vec!["por".into()];
        book.instance.title = "O primo".into();
        book.work_title = "O barco".into();
        let table = table();
        let run = |book: &NewRecord, title, adjustment: &Adjustment| {
            let profile = Profile {
                title,
                ..Profile::default()
            };
            let made = profile.adjusted(book, Some(&table), "", adjustment)?;
            let reasons = made.reasons.clone().unwrap();
            Ok::<_, Issue>((made.compose("", "", "")?, reasons.title, reasons.article))
        };
        let (plain, once) = (
            Adjustment::default(),
            Adjustment {
                title: Some(TitleRule::Preferred),
                ..Adjustment::default()
            },
        );
        let skipped = Some(Article::Skipped("O".into()));
        // The Instance's title stays the default, whatever the Work and its Hub say.
        assert_eq!(
            run(&book, TitleRule::Instance, &plain).unwrap(),
            ("869.3 A848p".into(), None, skipped.clone())
        );
        // Without a Hub, the Work's own title, in the Work's language.
        let work = (
            "869.3 A848b".to_owned(),
            Some(TitleUsed::Work("O barco".into())),
            skipped,
        );
        assert_eq!(run(&book, TitleRule::Preferred, &plain).unwrap(), work);
        assert_eq!(run(&book, TitleRule::Instance, &once).unwrap(), work);
        // A uniform title is not in the translation's language: “A” stays, with a doubt.
        book.hub = Some(HubLink::Titled("A cat".into()));
        assert_eq!(
            run(&book, TitleRule::Preferred, &plain).unwrap(),
            (
                "869.3 A848a".into(),
                Some(TitleUsed::Uniform("A cat".into())),
                Some(Article::Unsure("A".into()))
            )
        );
        // The preview may also go back to the Instance's title.
        let back = Adjustment {
            title: Some(TitleRule::Instance),
            ..Adjustment::default()
        };
        assert_eq!(
            run(&book, TitleRule::Preferred, &back).unwrap().0,
            "869.3 A848p"
        );
        // A title that took no part is not mentioned.
        let unmarked = Adjustment {
            mark: Some(Mark::None),
            ..Adjustment::default()
        };
        assert_eq!(
            run(&book, TitleRule::Preferred, &unmarked).unwrap(),
            ("869.3 A848".into(), None, None)
        );
        // A Hub whose title was not read is refused, never replaced by another title.
        book.hub = Some(HubLink::Stored(HubId(1)));
        assert_eq!(
            run(&book, TitleRule::Preferred, &plain),
            Err(Issue::Entry(EntryIssue::Uniform))
        );
        assert!(run(&book, TitleRule::Instance, &plain).is_ok());
    }

    #[test]
    fn a_typed_title_files_a_number_as_it_is_read() {
        let mut book = record(vec![agent(AgentKind::Person, "Assis, Ana", true)], None);
        book.instance.title = "1984".into();
        book.languages = vec!["por".into()];
        let table = table();
        let run = |book: &NewRecord, text: Option<&str>| {
            let adjustment = Adjustment {
                typed_title: text.map(str::to_owned),
                ..Adjustment::default()
            };
            let profile = Profile::default();
            let made = profile.adjusted(book, Some(&table), "", &adjustment)?;
            let reasons = made.reasons.clone().unwrap();
            Ok::<_, Issue>((made.compose("", "", "")?, reasons.title, reasons.article))
        };
        // The number stays a person's decision until someone types how it is read.
        assert_eq!(
            run(&book, None),
            Err(Issue::Entry(EntryIssue::NoMark("1984".into())))
        );
        let typed = |text: &str| Some(TitleUsed::Typed(text.into()));
        assert_eq!(
            run(&book, Some(" Mil novecentos ")).unwrap(),
            ("869.3 A848m".into(), typed("Mil novecentos"), None)
        );
        // “Um” is the number here, never the article.
        assert_eq!(
            run(&book, Some("Um dois três")).unwrap(),
            ("869.3 A848u".into(), typed("Um dois três"), None)
        );
        for text in ["", "  ", "a\nb", &"a".repeat(257)] {
            assert_eq!(
                run(&book, Some(text)),
                Err(Issue::Entry(EntryIssue::TypedTitle)),
                "{text:?}"
            );
        }
        // Without an author the typed title is the entry, with no second mark.
        book.contributions.clear();
        let (value, title, _) = run(&book, Some("Dom")).unwrap();
        assert_eq!((value.as_str(), title), ("869.3 D72", typed("Dom")));
    }

    #[test]
    fn a_profile_with_the_default_title_is_saved_as_before() {
        let saved = serde_json::to_string(&Profile::default()).unwrap();
        assert!(!saved.contains("\"title\""), "{saved}");
        let preferred = Profile {
            title: TitleRule::Preferred,
            ..Profile::default()
        };
        let saved = serde_json::to_string(&preferred).unwrap();
        assert!(saved.contains("\"title\":\"preferred\""), "{saved}");
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), preferred);
    }

    #[test]
    fn ambiguous_and_stale_headings_require_review() {
        let author = agent(AgentKind::Person, "Assis, Ana", true);
        let book = record(vec![author.clone(), author], None);
        let p = Profile::default();
        for (source, reason) in [
            ("", EntryIssue::Several),
            ("agent:Assis, Ana", EntryIssue::Several),
            ("agent:Absent", EntryIssue::Gone),
            ("local", EntryIssue::Local),
        ] {
            let adjustment = Adjustment {
                source: source.into(),
                ..Adjustment::default()
            };
            let refused = p.adjusted(&book, Some(&table()), "", &adjustment);
            assert_eq!(refused.err(), Some(Issue::Entry(reason)), "{source}");
        }
        let local = Adjustment {
            source: "local".into(),
            local: "Assis, Ana".into(),
            ..Adjustment::default()
        };
        assert_eq!(
            p.adjusted(&book, Some(&table()), "", &local)
                .unwrap()
                .compose("", "", "")
                .unwrap(),
            "869.3 A848d"
        );
    }
}
