// SPDX-License-Identifier: GPL-3.0-or-later
//! `find_screen` and `explain`: what the system knows of itself (docs/specs/interface/
//! assistant.md, sections 5.4 and 5.5). Whoever has the registries hands over their texts
//! for one operator, and the search over them is here.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use elzevir_domain::catalog::InstanceId;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::authority_duplicates::folded;

/// Longest text a call may look for, in characters.
pub(super) const MAX_TEXT: usize = 100;
/// Shortest word that is looked for. Shorter ones join words and are in every name.
const SHORTEST: usize = 3;
/// Screens a call returns.
const SCREENS: usize = 8;
/// Explanations a call returns.
const TOPICS: usize = 6;

pub(super) const FIND_SCREEN: &str = "Finds screens of Elzevir, by name or by what is done there. Use it when the person asks where or how to do something, or for something you cannot do yourself. Give a few key words, without articles. Without text, or when nothing matches, it returns the names of every screen: choose by meaning and call again with that name. A screen without a reference is not open to this person: needs_permission says what would open it.";

pub(super) const EXPLAIN: &str = "Explains how Elzevir works: the choices the library makes (with the value in force, when this person may see it), the terms of the system, and short procedures. Use it for what a word or a rule means and for why the system behaves as it does. Give a few key words, without articles, or the name of a Koha preference. When nothing matches, it returns every name it knows: choose by meaning and call again with that name.";

pub(super) const DESK_COUNTS: &str = "Counts what waits for the desk now: holds to pull, overdue loans, holds waiting for pickup, notices to print and requests of patrons. Use it for how much there is to do. It gives numbers only, and the list where each one is worked.";

pub(super) fn desk_schema() -> Value {
    json!({ "type": "object", "additionalProperties": false, "properties": {} })
}

pub(super) fn find_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": { "text": { "type": "string", "maxLength": MAX_TEXT } },
    })
}

pub(super) fn explain_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["text"],
        "properties": { "text": { "type": "string", "maxLength": MAX_TEXT } },
    })
}

/// The arguments of a tool that takes none.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wanted {
    #[serde(default)]
    pub(super) text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    text: String,
}

/// A place in the staff area that the operator may open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    /// What it is called.
    pub name: String,
    /// The area it belongs to.
    pub area: String,
    /// Its address, which the model never sees.
    pub href: String,
}

/// Whether the operator may open something.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Opening {
    /// They may, here.
    Open(Place),
    /// Any one of these permissions, by name, would open it. Without any, it is not in
    /// use in this library, or one permission is not enough.
    Closed(Vec<String>),
}

/// A screen of the registry.
#[derive(Clone, Debug)]
pub struct ScreenEntry {
    /// Its name.
    pub name: String,
    /// The area it belongs to.
    pub area: String,
    /// Other words that find it.
    pub words: Vec<String>,
    /// Its keys, and what each one does.
    pub keys: Vec<(String, String)>,
    /// Whether it opens.
    pub opening: Opening,
}

/// What an explanation is about.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TopicKind {
    /// A choice of the library.
    Choice,
    /// A term of the glossary.
    Term,
    /// How to do something.
    Procedure,
}

impl TopicKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Choice => "choice of the library",
            Self::Term => "term",
            Self::Procedure => "procedure",
        }
    }
}

/// Something Elzevir can explain.
#[derive(Clone, Debug)]
pub struct Topic {
    /// What it is.
    pub kind: TopicKind,
    /// Its name.
    pub name: String,
    /// Other words that find it.
    pub words: Vec<String>,
    /// The explanation.
    pub text: String,
    /// For a choice that the operator may see, the value in force and its source.
    pub now: Option<String>,
    /// Where it is done or changed, when it has a place.
    pub opening: Option<Opening>,
}

/// One counter of the desk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeskCount {
    /// The counter in words, with its number.
    pub text: String,
    /// The number.
    pub count: u64,
    /// The list that was counted.
    pub list: Place,
}

/// What waits for the desk, as one operator may see it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeskCounts {
    /// The active branch, where the counts of circulation are read.
    pub branch: Option<String>,
    /// The counters, zeros too.
    pub counts: Vec<DeskCount>,
    /// Whether a counter could not be read.
    pub incomplete: bool,
    /// When no list opens to the operator, the permissions that would open one, by name.
    pub needs: Vec<String>,
}

/// The registries of the system, as one operator may see them.
pub trait SystemGuide {
    /// Every screen that opens by itself.
    fn screens(&self) -> Vec<ScreenEntry>;
    /// Everything that can be explained.
    fn topics(&self) -> Vec<Topic>;
    /// The counters of the desk.
    fn desk(&self) -> DeskCounts;
    /// The screen of a record's deposit, which who catalogues may open.
    fn deposit(&self, instance: InstanceId) -> Place;
}

fn words(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in folded(text).split(|c: char| !c.is_alphanumeric()) {
        if word.chars().count() >= SHORTEST && !found.iter().any(|known| known == word) {
            found.push(word.to_owned());
        }
    }
    found
}

/// Whether two words start alike, so that "reservas" finds "reserva" and "permissões"
/// finds "permissão".
fn alike(asked: &str, known: &str) -> bool {
    let common = asked
        .chars()
        .zip(known.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let (asked, known) = (asked.chars().count(), known.chars().count());
    common == asked
        || (common == known && known > SHORTEST)
        || common >= asked.min(known).saturating_sub(2).max(5)
}

/// Whether it is that very name, how many words were found, and how many in the name.
type Rank = Reverse<(bool, usize, usize)>;

/// The best of `entries` for `text`, up to `most`: those with that very name, then those
/// with more of the words, in the name before elsewhere. One with less than half the words
/// of the best says little and stays out.
pub(super) fn best<T>(
    text: &str,
    entries: Vec<T>,
    most: usize,
    name: impl Fn(&T) -> &str,
    others: impl Fn(&T) -> &[String],
) -> Vec<T> {
    let asked = words(text);
    let exact = folded(text);
    let mut ranked: Vec<(Rank, T)> = entries
        .into_iter()
        .filter_map(|entry| {
            let named = words(name(&entry));
            let also: Vec<String> = others(&entry).iter().flat_map(|one| words(one)).collect();
            let in_name = |word: &&String| named.iter().any(|known| alike(word, known));
            let in_name_count = asked.iter().filter(in_name).count();
            let count = asked
                .iter()
                .filter(|word| in_name(word) || also.iter().any(|known| alike(word, known)))
                .count();
            let same = !exact.is_empty()
                && (folded(name(&entry)) == exact
                    || others(&entry).iter().any(|one| folded(one) == exact));
            (same || count > 0).then_some((Reverse((same, count, in_name_count)), entry))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    let top = ranked
        .first()
        .map_or(0, |(Reverse((_, count, _)), _)| *count);
    ranked
        .into_iter()
        .filter(|(Reverse((_, count, _)), _)| count * 2 >= top)
        .map(|(_, entry)| entry)
        .take(most)
        .collect()
}

/// The names, once each, under what they belong to.
fn index<'a>(entries: impl Iterator<Item = (&'a str, &'a str)>) -> Value {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (group, name) in entries {
        let names = groups.entry(group).or_default();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    json!(groups)
}

fn opening(entry: &mut Map<String, Value>, opening: Opening, references: &mut References) {
    match opening {
        Opening::Open(place) => {
            entry.insert("reference".to_owned(), json!(references.of_place(place)));
        }
        Opening::Closed(needs) if needs.is_empty() => {
            entry.insert("open".to_owned(), json!(false));
        }
        Opening::Closed(needs) => {
            entry.insert("needs_permission".to_owned(), json!(needs));
        }
    }
}

pub(super) fn checked(text: &str) -> Result<&str, Stopped> {
    if text.chars().count() > MAX_TEXT {
        return Err(Refused::because("the text is too long").into());
    }
    Ok(text.trim())
}

pub(super) fn find(tools: &Toolbox<'_>, references: &mut References, asked: &Wanted) -> Outcome {
    let text = checked(&asked.text)?;
    let screens = tools.guide.screens();
    let every = index(
        screens
            .iter()
            .map(|screen| (screen.area.as_str(), screen.name.as_str())),
    );
    let found = best(
        text,
        screens,
        SCREENS,
        |screen| &screen.name,
        |screen| &screen.words,
    );
    if found.is_empty() {
        return Ok((json!({ "screens": [], "every_name": every }), None));
    }
    let screens: Vec<Value> = found
        .into_iter()
        .map(|screen| {
            let mut entry = Map::new();
            entry.insert("name".to_owned(), json!(screen.name));
            entry.insert("area".to_owned(), json!(screen.area));
            if !screen.keys.is_empty() {
                let keys: BTreeMap<_, _> = screen.keys.into_iter().collect();
                entry.insert("keys".to_owned(), json!(keys));
            }
            opening(&mut entry, screen.opening, references);
            Value::Object(entry)
        })
        .collect();
    Ok((json!({ "screens": screens }), None))
}

/// The counters, each with the reference of its list (section 5.8).
pub(super) fn desk(work: DeskCounts, references: &mut References) -> (Value, Option<Shown>) {
    if work.counts.is_empty() && !work.incomplete {
        return (
            json!({ "counters": [], "needs_permission": work.needs }),
            None,
        );
    }
    let counters: Vec<Value> = work
        .counts
        .into_iter()
        .map(|one| {
            json!({
                "text": one.text,
                "count": one.count,
                "name": one.list.name.clone(),
                "reference": references.of_place(one.list),
            })
        })
        .collect();
    let told = json!({
        "branch": work.branch.map_or(json!("every branch"), Value::from),
        "counters": counters,
        "incomplete": work.incomplete,
    });
    (told, None)
}

pub(super) fn explain(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let text = checked(&asked.text)?;
    let mut topics = tools.guide.topics();
    topics.sort_by_key(|topic| topic.kind);
    let every = index(
        topics
            .iter()
            .map(|topic| (topic.kind.name(), topic.name.as_str())),
    );
    let found = best(
        text,
        topics,
        TOPICS,
        |topic| &topic.name,
        |topic| &topic.words,
    );
    if found.is_empty() {
        return Ok((json!({ "found": [], "every_name": every }), None));
    }
    let found: Vec<Value> = found
        .into_iter()
        .map(|topic| {
            let mut entry = Map::new();
            entry.insert("what".to_owned(), json!(topic.kind.name()));
            entry.insert("name".to_owned(), json!(topic.name));
            entry.insert("text".to_owned(), json!(topic.text));
            if let Some(now) = topic.now {
                entry.insert("in_force".to_owned(), json!(now));
            }
            if let Some(place) = topic.opening {
                opening(&mut entry, place, references);
            }
            Value::Object(entry)
        })
        .collect();
    Ok((json!({ "found": found }), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_start_alike_find_each_other() {
        for (asked, known) in [
            ("reservas", "reserva"),
            ("permissoes", "permissao"),
            ("mult", "multa"),
            ("suspensoes", "suspensao"),
        ] {
            assert!(alike(asked, known), "{asked} {known}");
        }
        for (asked, known) in [
            ("livro", "livre"),
            ("reports", "repository"),
            ("fines", "finish"),
            ("diary", "dia"),
        ] {
            assert!(!alike(asked, known), "{asked} {known}");
        }
    }

    #[test]
    fn the_same_name_comes_first_and_a_weak_match_stays_out() {
        let entries = || {
            [
                ("Patrons", vec!["reader"]),
                ("Merge patrons", vec!["join", "duplicate"]),
                ("Calendar", vec!["holiday"]),
                ("Merge records", vec!["join"]),
            ]
            .map(|(name, words)| {
                (
                    name.to_owned(),
                    words.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                )
            })
            .into()
        };
        let found = |text: &str, most| -> Vec<String> {
            best(text, entries(), most, |one| &one.0, |one| &one.1)
                .into_iter()
                .map(|one| one.0)
                .collect()
        };
        assert_eq!(found("Patrons", 8), ["Patrons", "Merge patrons"]);
        assert_eq!(found("patrons", 1), ["Patrons"]);
        assert_eq!(
            found("join duplicate patrons", 8),
            ["Merge patrons"],
            "one word of three is a weak match"
        );
        assert_eq!(found("holidays", 8), ["Calendar"]);
        assert_eq!(found("join", 1), ["Merge patrons"]);
        assert!(found("of", 8).is_empty());
        assert!(found("", 8).is_empty());
        assert!(found("acquisitions", 8).is_empty());
    }
}
