// SPDX-License-Identifier: GPL-3.0-or-later
//! `search_catalog`: the search of the staff catalog screen (section 5.2).

use std::collections::BTreeMap;

use elzevir_domain::catalog::InstanceId;
use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField, Rows};
use crate::catalog::CodeLists;
use crate::opac::MAX_QUERY_CHARS;
use crate::opac_rules::OpacSight;
use crate::search::{
    AVAILABLE, Facet, Filter, SearchHit, SearchQuery, SearchScope, Sort, YEARS, YearRange,
};
use crate::suggestion_catalog::folded;

pub(super) const DESCRIPTION: &str = "Searches the library's catalog, the same one the staff see. \
Use it before you say what the library has. Give at least one condition or filter. Words match \
whatever their case and accents. The outcome has the total and one page of records, each with a \
reference such as r1, how many Items it has and how many can be lent now. The branch, the location, \
the collection and the availability may each be true of a different Item of a record: read the \
record when the person needs one Item with all of them.";

/// Records a page has.
const PAGE: usize = 10;
const MAX_PAGE: usize = 100;
const MAX_LANGUAGES: usize = 4;
/// Names offered when one does not exist.
const MAX_NAMES: usize = 30;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "conditions": {
                "type": "array",
                "maxItems": MAX_ROWS,
                "description": "Conditions, read in order. `join` says how one combines with everything before it.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["text"],
                    "properties": {
                        "field": {
                            "type": "string",
                            "enum": ["any", "title", "author", "subject", "series", "publisher",
                                     "place", "note", "identifier", "classification", "call_number"],
                            "description": "Where to look. `any` by default. `identifier` is an ISBN, an ISSN or another number of the publication."
                        },
                        "text": { "type": "string", "description": "The words. A name works in either order." },
                        "match": {
                            "type": "string",
                            "enum": ["all", "any", "phrase", "approximate"],
                            "description": "All the words (default), any of them, the exact phrase, or words spelled in a similar way."
                        },
                        "join": { "type": "string", "enum": ["and", "or", "not"] }
                    }
                }
            },
            "languages": {
                "type": "array", "maxItems": MAX_LANGUAGES, "items": { "type": "string" },
                "description": "ISO 639-2 codes of the text, such as por, eng, spa, fre, ger. Any of them."
            },
            "branch": { "type": "string", "description": "Name of a branch of the library." },
            "location": { "type": "string", "description": "Name of a shelving location." },
            "collection": { "type": "string", "description": "Name of a collection." },
            "available": { "type": "boolean", "description": "Only what can be lent now or read online." },
            "year_from": { "type": "integer" },
            "year_to": { "type": "integer" },
            "sort": {
                "type": "string",
                "enum": ["relevance", "title", "author", "newest", "oldest"],
                "description": "newest and oldest are by year of publication."
            },
            "page": { "type": "integer", "minimum": 1, "description": "10 records a page. 1 by default." }
        }
    })
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    #[default]
    Any,
    Title,
    Author,
    Subject,
    Series,
    Publisher,
    Place,
    Note,
    Identifier,
    Classification,
    CallNumber,
}

impl From<Field> for RowField {
    fn from(field: Field) -> Self {
        match field {
            Field::Any => Self::Any,
            Field::Title => Self::Title,
            Field::Author => Self::Author,
            Field::Subject => Self::Subject,
            Field::Series => Self::Series,
            Field::Publisher => Self::Publisher,
            Field::Place => Self::Place,
            Field::Note => Self::Note,
            Field::Identifier => Self::Identifier,
            Field::Classification => Self::Classification,
            Field::CallNumber => Self::CallNumber,
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Matching {
    #[default]
    All,
    Any,
    Phrase,
    Approximate,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Join {
    #[default]
    And,
    Or,
    Not,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Order {
    Relevance,
    Title,
    Author,
    Newest,
    Oldest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    #[serde(default)]
    field: Field,
    text: String,
    #[serde(default, rename = "match")]
    matching: Matching,
    #[serde(default)]
    join: Join,
}

/// What the model asked, as it wrote it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    #[serde(default)]
    conditions: Vec<Condition>,
    #[serde(default)]
    languages: Vec<String>,
    branch: Option<String>,
    location: Option<String>,
    collection: Option<String>,
    #[serde(default)]
    available: bool,
    year_from: Option<u16>,
    year_to: Option<u16>,
    sort: Option<Order>,
    page: Option<usize>,
}

/// One record in a list, as found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordLine {
    /// The record.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// Its first contributor.
    pub contributor: Option<String>,
    /// Its date of publication, as recorded.
    pub date: Option<String>,
    /// How many Items it has.
    pub items: usize,
    /// How many of them can be lent now.
    pub available: usize,
}

/// A checked search and a page of its records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchShown {
    /// The conditions, in the approximate mode when that is what found the records.
    pub rows: Rows,
    /// The filters.
    pub filters: Vec<Filter>,
    /// The years of publication.
    pub years: Option<YearRange>,
    /// The order, when one was asked.
    pub sort: Option<Sort>,
    /// How many records matched.
    pub total: usize,
    /// The page, from 1.
    pub page: usize,
    /// How many pages there are.
    pub pages: usize,
    /// Whether only the approximate mode found something.
    pub approximate: bool,
    /// The records of the page.
    pub records: Vec<RecordLine>,
}

struct Checked {
    rows: Rows,
    filters: Vec<Filter>,
    years: Option<YearRange>,
    sort: Option<Sort>,
    page: usize,
}

pub(super) fn run(tools: &Toolbox<'_>, references: &mut References, asked: &Asked) -> Outcome {
    let codes = tools.catalog.codes().map_err(|_| Stopped::Unavailable)?;
    let mut checked = check(asked, &codes)?;
    let mut found = find(tools, &checked)?;
    let mut approximate = false;
    if found.0 == 0
        && let Some(rows) = loosened(&checked.rows)
    {
        let exact = std::mem::replace(&mut checked.rows, rows);
        found = find(tools, &checked)?;
        approximate = found.0 > 0;
        if !approximate {
            checked.rows = exact;
        }
    }
    let (total, hits) = found;
    let records = lines(tools, &hits)?;
    let shown = SearchShown {
        rows: checked.rows,
        filters: checked.filters,
        years: checked.years,
        sort: checked.sort,
        total,
        page: checked.page,
        pages: total.div_ceil(PAGE),
        approximate,
        records,
    };
    let listed: Vec<Value> = shown
        .records
        .iter()
        .map(|one| {
            json!({
                "record": references.of(one.instance),
                "title": cut(&one.title, 200),
                "contributor": one.contributor.as_deref().map(|name| cut(name, 120)),
                "date": one.date.as_deref().map(|date| cut(date, 40)),
                "items": one.items,
                "available": one.available,
            })
        })
        .collect();
    let content = json!({
        "total": shown.total,
        "page": shown.page,
        "pages": shown.pages,
        "approximate": shown.approximate,
        "records": listed,
    });
    Ok((content, Some(Shown::Search(shown))))
}

fn check(asked: &Asked, codes: &CodeLists) -> Result<Checked, Refused> {
    if asked.conditions.len() > MAX_ROWS || asked.languages.len() > MAX_LANGUAGES {
        return Err(Refused::because("too many conditions or languages"));
    }
    let mut rows = asked
        .conditions
        .iter()
        .map(row)
        .collect::<Result<Vec<_>, _>>()?;
    let first = if rows.is_empty() {
        Row::default()
    } else {
        let mut first = rows.remove(0);
        // Nothing comes before it, so only a negation has a meaning, as a later row.
        if first.operator == Operator::Not {
            rows.insert(0, first);
            Row::default()
        } else {
            first.operator = Operator::And;
            first
        }
    };
    if rows.len() >= MAX_ROWS {
        return Err(Refused::because("too many conditions"));
    }
    let mut filters = Vec::new();
    for code in &asked.languages {
        let code = code.trim().to_ascii_lowercase();
        if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err(Refused::because(
                "languages are ISO 639-2 codes of three letters",
            ));
        }
        filters.push(filter(Facet::Language, code));
    }
    if let Some(name) = given(asked.branch.as_deref()) {
        let all = codes
            .branches
            .iter()
            .map(|one| (one.id.0, one.name.as_str()));
        filters.extend(places(Facet::Branch, "branch", name, all)?);
    }
    if let Some(name) = given(asked.location.as_deref()) {
        let all = codes
            .locations
            .iter()
            .map(|one| (one.id.0, one.name.as_str()));
        filters.extend(places(Facet::Location, "location", name, all)?);
    }
    if let Some(name) = given(asked.collection.as_deref()) {
        let all = codes
            .collections
            .iter()
            .map(|one| (one.id.0, one.name.as_str()));
        filters.extend(places(Facet::Collection, "collection", name, all)?);
    }
    if asked.available {
        filters.push(filter(Facet::Availability, AVAILABLE.to_owned()));
    }
    let years = years(asked.year_from, asked.year_to)?;
    let page = asked.page.unwrap_or(1);
    if !(1..=MAX_PAGE).contains(&page) {
        return Err(Refused::because("page is from 1 to 100"));
    }
    if !first.has_text() && rows.is_empty() && filters.is_empty() && years.is_none() {
        return Err(Refused::because("give at least one condition or filter"));
    }
    Ok(Checked {
        rows: Rows { first, later: rows },
        filters,
        years,
        sort: asked.sort.map(|order| match order {
            Order::Relevance => Sort::Relevance,
            Order::Title => Sort::Title,
            Order::Author => Sort::Author,
            Order::Newest => Sort::Date,
            Order::Oldest => Sort::DateAsc,
        }),
        page,
    })
}

fn row(condition: &Condition) -> Result<Row, Refused> {
    let text = condition.text.trim();
    // Cutting words out of a condition would change what was asked.
    if text.chars().count() > MAX_QUERY_CHARS || text.chars().any(char::is_control) {
        return Err(Refused::because("the text of a condition is too long"));
    }
    let row = Row {
        operator: match condition.join {
            Join::And => Operator::And,
            Join::Or => Operator::Or,
            Join::Not => Operator::Not,
        },
        field: condition.field.into(),
        mode: match condition.matching {
            Matching::All => Mode::All,
            Matching::Any => Mode::Any,
            Matching::Phrase => Mode::Phrase,
            Matching::Approximate => Mode::Approximate,
        },
        text: text.to_owned(),
    };
    if row.has_text() {
        Ok(row)
    } else {
        Err(Refused::because("a condition needs words"))
    }
}

fn filter(facet: Facet, value: String) -> Filter {
    Filter { facet, value }
}

fn given(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

/// The rows of a registry that have this name: a location or a collection of the same name
/// may exist in several branches, and any of them will do.
fn places<'a>(
    facet: Facet,
    argument: &str,
    name: &str,
    all: impl Iterator<Item = (i64, &'a str)>,
) -> Result<Vec<Filter>, Refused> {
    let wanted = folded(name);
    let mut names = Vec::new();
    let mut filters = Vec::new();
    for (id, one) in all {
        if folded(one) == wanted {
            filters.push(filter(facet, id.to_string()));
        } else if names.len() < MAX_NAMES && !names.contains(&one) {
            names.push(one);
        }
    }
    if filters.is_empty() {
        return Err(Refused(json!({
            "error": format!("the library has no {argument} with this name"),
            "names": names,
        })));
    }
    Ok(filters)
}

fn years(from: Option<u16>, to: Option<u16>) -> Result<Option<YearRange>, Refused> {
    if [from, to]
        .into_iter()
        .flatten()
        .any(|year| !YEARS.contains(&year))
    {
        return Err(Refused::because(
            "a year has four digits, from 1000 to 2999",
        ));
    }
    Ok(match (from, to) {
        (None, None) => None,
        (Some(from), Some(to)) if from > to => Some(YearRange {
            from: Some(to),
            to: Some(from),
        }),
        (from, to) => Some(YearRange { from, to }),
    })
}

/// The same rows with every word approximate, or `None` when that changes nothing.
fn loosened(rows: &Rows) -> Option<Rows> {
    let mut rows = rows.clone();
    let mut changed = false;
    for row in std::iter::once(&mut rows.first).chain(&mut rows.later) {
        // A looser exclusion would leave out more than was asked.
        if row.has_text()
            && row.field.is_words()
            && row.operator != Operator::Not
            && row.mode != Mode::Approximate
        {
            row.mode = Mode::Approximate;
            changed = true;
        }
    }
    changed.then_some(rows)
}

fn find(tools: &Toolbox<'_>, checked: &Checked) -> Result<(usize, Vec<SearchHit>), Stopped> {
    let query = checked.rows.query();
    let results = tools
        .index
        .search(
            &SearchQuery {
                // The staff screen reads the lone box the same way.
                text: if checked.rows.is_box() {
                    &checked.rows.first.text
                } else {
                    ""
                },
                rows: if checked.rows.is_box() {
                    None
                } else {
                    query.as_ref()
                },
                filters: &checked.filters,
                years: checked.years,
                acquired: None,
                within: None,
                sort: checked.sort,
            },
            SearchScope::Staff,
            (checked.page - 1) * PAGE,
            PAGE,
        )
        .map_err(|_| Stopped::Unavailable)?;
    Ok((results.total, results.hits))
}

fn lines(tools: &Toolbox<'_>, hits: &[SearchHit]) -> Result<Vec<RecordLine>, Stopped> {
    let instances: Vec<InstanceId> = hits.iter().map(|hit| hit.instance).collect();
    let mut counts: BTreeMap<i64, (usize, usize)> = BTreeMap::new();
    let states = tools
        .catalog
        // The staff's assistant counts the Items hidden from the public too.
        .item_statuses(&instances, OpacSight::Exempt)
        .map_err(|_| Stopped::Unavailable)?;
    for (instance, state) in states {
        let (items, available) = counts.entry(instance.0).or_default();
        *items += 1;
        *available += usize::from(state.is_available());
    }
    Ok(hits
        .iter()
        .map(|hit| {
            let (items, available) = counts.get(&hit.instance.0).copied().unwrap_or_default();
            RecordLine {
                instance: hit.instance,
                title: hit.title.clone(),
                contributor: hit.main_contributor.clone(),
                date: hit.date.clone(),
                items,
                available,
            }
        })
        .collect())
}

/// `text` up to `limit` characters, with a mark when some were left out.
pub(super) fn cut(text: &str, limit: usize) -> String {
    let text = text.trim();
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}
