// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha asks whoever makes a request to accept (`ILLModuleDisclaimerByType`), as the
//! terms of a book and of a copy (docs/specs/circulation/interlibrary-loan.md, item 94).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_data::policy_choice::{ChoiceKey, TextFormat};
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::interlibrary_labels::{Label, labels};
use serde_json::Value;

use super::super::contents_html::html_to_lines;
use super::super::dump::{Row, Table};
use super::super::text;
use super::super::transfer_limits::preference;
use super::kind_of;
use crate::circulation_settings::{Choice, ChoiceValue, text_value};

/// The types of Koha's own form whose terms are those of each kind, the first one with the
/// most say.
const LOANS: &[&str] = &["book", "journal", "thesis", "dvd", "other"];
const COPIES: &[&str] = &["article", "chapter", "conference"];

/// The terms of a Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaTerms {
    /// The choices they become; none when Koha asks nothing.
    pub choices: Vec<(Choice, ChoiceValue)>,
    /// The types Koha has other terms for, which take those of their kind.
    pub other_types: Vec<String>,
    /// The choices whose text could not be read or is too long, by their key.
    pub left: Vec<&'static str>,
}

impl KohaTerms {
    /// Takes `text` as the choice `key`, or says that it does not fit there.
    fn take(&mut self, key: ChoiceKey, format: TextFormat, text: &str) {
        match text_value(format, text) {
            Some(text) if text.is_empty() => {}
            Some(text) => self.choices.push((Choice(key), ChoiceValue::Text(text))),
            None => self.left.push(key.key()),
        }
    }
}

/// The names of `ILL_STATUS_ALIAS`, by their code, in the order of the names. One without a
/// name for the staff is its code, as Koha shows it.
pub(super) fn own_names(tables: &BTreeMap<Table, Vec<Row>>) -> Vec<(String, Label)> {
    let rows = tables
        .get(&Table::AuthorisedValues)
        .map_or(&[][..], Vec::as_slice);
    let mut names: Vec<(String, Label)> = (rows.iter())
        .filter(|row| text(row, "category").as_deref() == Some("ILL_STATUS_ALIAS"))
        .filter_map(|row| {
            let code = text(row, "authorised_value")?;
            let said = |column| text(row, column).unwrap_or_default().trim().to_owned();
            let label = Label {
                name: Some(said("lib"))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| code.clone()),
                public: said("lib_opac"),
            };
            // As a request keeps it, it is the one on the list.
            Some((code, Label::read(&label.line())?))
        })
        .collect();
    names.sort_by(|one, other| one.1.name.cmp(&other.1.name));
    names
}

/// The terms and the list of answers of a type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Said {
    text: String,
    list: String,
}

/// The terms of `kind` of request.
///
/// Koha: `Koha::ILL::Request::Workflow::TypeDisclaimer::show_type_disclaimer` and
/// `_get_type_disclaimer_info`.
fn said_of(preference: &Value, kind: &str) -> Said {
    let of = |entry: &Value| {
        let field = |name: &str| match entry.get(name) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            _ => String::new(),
        };
        Said {
            text: field("text"),
            list: field("av_category_code"),
        }
    };
    // With nothing for every type, Koha asks nothing of any.
    let Some(all) = preference.get("all").filter(|all| is_true(all)) else {
        return Said::default();
    };
    match preference.get(kind) {
        Some(own) if own.get("bypass").is_some_and(is_true) => Said::default(),
        Some(own) => of(own),
        None => of(all),
    }
}

/// What Perl takes as true.
fn is_true(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(yes) => *yes,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty() && text != "0",
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Reads the preference and the lists it names.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>) -> KohaTerms {
    let mut read = KohaTerms::default();
    let names: Vec<String> = own_names(tables)
        .into_iter()
        .map(|(_, label)| label.line())
        .collect();
    let names = labels(&names.join("\n"));
    let names: Vec<String> = names.iter().map(Label::line).collect();
    read.take(ChoiceKey::StatusNames, TextFormat::Lines, &names.join("\n"));
    let written = preference(tables, "ILLModuleDisclaimerByType").unwrap_or_default();
    // Koha takes what is no YAML as nothing.
    let Ok(preference) = serde_norway::from_str::<Value>(&written) else {
        return read;
    };
    let mut asked = false;
    for (types, keys) in [
        (LOANS, [ChoiceKey::LoanTerms, ChoiceKey::LoanTermsAnswers]),
        (COPIES, [ChoiceKey::CopyTerms, ChoiceKey::CopyTermsAnswers]),
    ] {
        let Some((first, others)) = types.split_first() else {
            continue;
        };
        let said = said_of(&preference, first);
        let differ = |kind: &&&str| said_of(&preference, kind) != said;
        read.other_types
            .extend(others.iter().filter(differ).map(|kind| (*kind).to_owned()));
        if said.text.is_empty() {
            continue;
        }
        asked = true;
        let answers = answers(tables, &said.list);
        for (key, format, text) in [
            (keys[0], TextFormat::Paragraph, html_to_lines(&said.text)),
            (keys[1], TextFormat::Lines, answers),
        ] {
            read.take(key, format, &text);
        }
    }
    let known = |kind: &str| kind == "all" || LOANS.contains(&kind) || COPIES.contains(&kind);
    if let Some(entries) = preference.as_object().filter(|_| asked) {
        for kind in entries.keys().filter(|kind| !known(kind)) {
            let taken = match kind_of(Some(kind)) {
                RequestKind::Loan => "book",
                RequestKind::Copy => "article",
            };
            if said_of(&preference, kind) != said_of(&preference, taken) {
                read.other_types.push(kind.clone());
            }
        }
    }
    read
}

/// The answers of a list of authorised values, as the OPAC shows them, one in each line.
///
/// Koha: `Koha::Template::Plugin::AuthorisedValues::GetAuthValueDropbox`.
fn answers(tables: &BTreeMap<Table, Vec<Row>>, list: &str) -> String {
    let rows = tables
        .get(&Table::AuthorisedValues)
        .map_or(&[][..], Vec::as_slice);
    let mut answers: Vec<(String, String)> = (rows.iter())
        .filter(|row| !list.is_empty() && text(row, "category").as_deref() == Some(list))
        .filter_map(|row| {
            let name = text(row, "lib").unwrap_or_default();
            let shown = text(row, "lib_opac").filter(|shown| !shown.is_empty());
            let shown = shown.unwrap_or_else(|| name.clone());
            (!shown.trim().is_empty()).then(|| (name, shown.trim().to_owned()))
        })
        .collect();
    answers.sort();
    let mut once = BTreeSet::new();
    answers.retain(|(_, shown)| once.insert(shown.clone()));
    let lines: Vec<String> = answers.into_iter().map(|(_, shown)| shown).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::super::super::plan;
    use super::*;

    const RECORDED: &str =
        include_str!("../../../../elzevir-domain/tests/data/koha-interlibrary-terms-oracle.tsv");

    fn terms(preference: &str) -> KohaTerms {
        let dump = format!(
            "CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `systempreferences` VALUES ('ILLModuleDisclaimerByType','{}');
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'YES_NO','1','Yes','Yes, I accept'),
  (2,'YES_NO','0','No',''),(3,'OTHER','x','Another',NULL);
",
            preference.replace('\'', "''").replace('\n', "\\n")
        );
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let plan = plan(dump.as_bytes(), date(2026, 12, 1), &zone).unwrap();
        plan.interlibrary.terms
    }

    fn said(terms: &KohaTerms, key: ChoiceKey) -> &str {
        (terms.choices.iter())
            .find(|(choice, _)| choice.0 == key)
            .map_or("", |(_, value)| match value {
                ChoiceValue::Text(text) => text,
                _ => panic!("{value:?}"),
            })
    }

    /// The preference of each case of `tools/koha-parity/interlibrary_terms.pl`.
    fn written(case: &str) -> String {
        let all = "all:\n text: for all\n av_category_code: YES_NO\n";
        match case {
            "nothing" => String::new(),
            "broken" => "all: [\n".to_owned(),
            "all" => all.to_owned(),
            "all, article" => {
                format!("{all}article:\n text: for articles\n av_category_code: YES_NO\n")
            }
            "all, article without a list" => format!("{all}article:\n text: for articles\n"),
            "all, article without text" => format!("{all}article:\n av_category_code: YES_NO\n"),
            "all, article left out" => {
                format!("{all}article:\n text: for articles\n bypass: 1\n")
            }
            "all, book left out" => format!("{all}book:\n bypass: 1\n"),
            "article alone" => {
                "article:\n text: for articles\n av_category_code: YES_NO\n".to_owned()
            }
            "all left out" => "all:\n text: for all\n bypass: 1\n".to_owned(),
            other => panic!("{other} was not recorded"),
        }
    }

    #[test]
    fn the_terms_brought_are_the_ones_koha_showed() {
        let mut seen = 0;
        for line in RECORDED.lines().filter(|line| line.starts_with("terms\t")) {
            let fields: Vec<_> = line.split('\t').collect();
            let [_, case, kind, accepted, _, text, list] = fields[..] else {
                panic!("{line}");
            };
            if accepted == "yes" {
                continue;
            }
            seen += 1;
            let terms = terms(&written(case));
            let (words, answers) = if kind == "article" {
                (ChoiceKey::CopyTerms, ChoiceKey::CopyTermsAnswers)
            } else {
                (ChoiceKey::LoanTerms, ChoiceKey::LoanTermsAnswers)
            };
            let or_nothing = |text: &'static str| if text == "-" { "" } else { text };
            assert_eq!(said(&terms, words), or_nothing(text), "{line}");
            // Answers without a text ask nothing here (item 79).
            let expected = if list == "YES_NO" && text != "-" {
                "No\nYes, I accept"
            } else {
                ""
            };
            assert_eq!(said(&terms, answers), expected, "{line}");
        }
        assert_eq!(seen, 20);
    }

    #[test]
    fn the_html_of_the_terms_is_text_with_its_links() {
        let terms = terms(
            "all:\n text: '<p>Leia a <a href=\"https://example.org/lei\">lei</a>.</p><p>E a <b>norma</b></p>'\n",
        );
        assert_eq!(
            said(&terms, ChoiceKey::LoanTerms),
            "Leia a lei (https://example.org/lei).\nE a norma"
        );
    }

    #[test]
    fn a_type_with_terms_of_its_own_is_named_and_a_text_too_long_is_left() {
        let long = "x".repeat(2_001);
        let terms = terms(&format!(
            "all:\n text: {long}\narticle:\n text: a\nchapter:\n text: c\nmap:\n bypass: 1\n"
        ));
        assert_eq!(terms.other_types, ["chapter", "conference", "map"]);
        assert_eq!(terms.left, ["opac.interlibrary.loan_terms"]);
        assert_eq!(said(&terms, ChoiceKey::CopyTerms), "a");
    }
}
