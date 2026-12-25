// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens the rows a number of a summary is made of (docs/specs/operations/reports.md, "From a
//! number to its rows"). The page carries the report it ran and what tells its lines apart, so
//! the rows are those of the lines on the screen, whatever was saved meanwhile.

use axum::extract::rejection::FormRejection;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::behind::{self, Behind, Key, Number, Unlisted};
use elzevir_app::reports::compiler::{Bound, Given};
use elzevir_app::reports::definition::{Checked, Definition, Measurement, Show, Summary};
use elzevir_app::reports::run::{Keys, ReportPage};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{I18n, ReportRunLines};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use super::{Saved, Typed, answer, field_of, values};
use crate::AppState;
use crate::report_studio::access;
use crate::report_studio::editor::MAX_NAME;

/// Where the rows of a number are.
pub(in crate::report_studio) const LIST: &str = "/equipe/relatorios/estudio/lista";

/// The button of a number, and the fields the page carries for them.
const CELL: &str = "cell";
const HEADINGS: &str = "headings";
const HEADS: &str = "heads";
/// What the rows are of, in the words of the page they were opened from.
pub(super) const ABOUT: &str = "about";

/// The row of totals, in the place of the number of a line.
const TOTALS: &str = "t";

/// A line of the page: the stored value of each of its groups, and what the page shows of it.
#[derive(Serialize, Deserialize)]
struct Line {
    key: Vec<serde_json::Value>,
    shown: Vec<String>,
}

/// Which numbers of a page open their rows.
pub(super) struct Numbers {
    keys: Keys,
    lines: Vec<Vec<bool>>,
    totals: Vec<bool>,
    groups: usize,
    /// Whether the totals are only of some lines, which are not all here.
    apart: bool,
}

impl Numbers {
    /// Those of this report, when it is a summary whose rows can be asked for.
    pub(super) fn of(report: &Checked, page: &mut ReportPage) -> Option<Self> {
        let Show::Summary(summary) = &report.definition().show else {
            return None;
        };
        if !behind::opens(report) {
            return None;
        }
        let groups = summary.groups.len();
        let opens = |line: &Vec<Option<Cell>>| {
            (line.iter().enumerate())
                .map(|(at, cell)| {
                    place(summary, at)
                        .and_then(|(measure, _)| summary.measures.get(measure))
                        .is_some_and(|measure| has_rows(&measure.of, cell.as_ref()))
                })
                .collect::<Vec<_>>()
        };
        let some = summary.keep.is_some() || report.definition().limit.is_some();
        let here = u64::try_from(page.lines.len()).is_ok_and(|here| here == page.total);
        let apart = some && !here && page.totals.is_some();
        Some(Self {
            lines: page.lines.iter().map(opens).collect(),
            totals: (page.totals.iter())
                .filter(|_| !apart)
                .flat_map(opens)
                .collect(),
            keys: std::mem::take(&mut page.keys),
            groups,
            apart,
        })
    }

    /// Makes a button of each number, and has the page carry what they need.
    pub(super) fn place(self, t: &I18n, name: &str, definition: &str, shown: &mut ReportRunLines) {
        let headings: Vec<_> = shown.headings.iter().map(|one| one.text.as_str()).collect();
        let mut carried = vec![
            ("name".to_owned(), name.to_owned()),
            ("definition".to_owned(), definition.to_owned()),
            (HEADINGS.to_owned(), written(&headings)),
            (HEADS.to_owned(), written(&told(&self.keys.heads))),
        ];
        let mut any = false;
        let rows = (shown.lines.iter_mut().zip(&self.lines).enumerate())
            .map(|(number, (cells, opens))| (number.to_string(), cells, opens));
        let totals = std::iter::once((TOTALS.to_owned(), &mut shown.totals, &self.totals));
        for (number, cells, opens) in rows.chain(totals) {
            for (at, (cell, opens)) in cells.iter_mut().zip(opens).enumerate() {
                if *opens {
                    any = true;
                    cell.opens = Some(format!("{number}.{at}"));
                }
            }
        }
        for (number, cells) in shown.lines.iter().enumerate() {
            let line = Line {
                key: (self.keys.lines.get(number)).map_or_else(Vec::new, told),
                shown: (cells.iter().take(self.groups))
                    .map(|cell| cell.text.clone())
                    .collect(),
            };
            carried.push((format!("line.{number}"), written(&line)));
        }
        if any {
            // A list that opens lists already carries itself.
            carried.retain(|field| !shown.carried.contains(field));
            shown.carried.extend(carried);
            shown.opens = Some(t.get("studio-number-opens"));
        }
        if self.apart {
            shown.apart = Some(t.get("studio-number-total-apart"));
        }
    }
}

/// The measure of a column, and the place of the value across it is under. Nothing for a group.
fn place<F>(summary: &Summary<F>, column: usize) -> Option<(usize, Option<usize>)> {
    let measures = summary.measures.len();
    let at = column.checked_sub(summary.groups.len())?;
    Some(match at.checked_sub(measures) {
        None => (at, None),
        Some(after) => (after.checked_rem(measures)?, after.checked_div(measures)),
    })
}

/// Whether a number is of some row. A sum of nothing but zeros is.
fn has_rows<F>(of: &Measurement<F>, cell: Option<&Cell>) -> bool {
    let counts = matches!(of, Measurement::Count(_) | Measurement::Distinct(_));
    match cell {
        None => false,
        Some(Cell::Integer(number)) => !counts || *number != 0,
        Some(Cell::Real(part)) => !counts || *part > 0.0,
        Some(Cell::Text(_) | Cell::Amount(_)) => true,
    }
}

fn told(key: &Key) -> Vec<serde_json::Value> {
    (key.iter())
        .map(|value| match value {
            None => serde_json::Value::Null,
            Some(Bound::Integer(number)) => (*number).into(),
            Some(Bound::Text(text)) => text.as_str().into(),
        })
        .collect()
}

fn read(key: Vec<serde_json::Value>) -> Option<Key> {
    (key.into_iter())
        .map(|value| match value {
            serde_json::Value::Null => Some(None),
            serde_json::Value::Number(number) => {
                number.as_i64().map(|one| Some(Bound::Integer(one)))
            }
            serde_json::Value::String(text) => Some(Some(Bound::Text(text))),
            _ => None,
        })
        .collect()
}

fn written(value: &impl Serialize) -> String {
    // Lists of texts and numbers, which always have a text of their own.
    serde_json::to_string(value).unwrap_or_default()
}

/// Runs the rows of the number that was pressed, or another page of them.
pub(in crate::report_studio) async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let Ok(Form(mut typed)) = form else {
        return answer(State(state), headers, Saved::List, form).await;
    };
    // Only this function says it.
    typed.retain(|(name, _)| name != REFUSED);
    if values(&typed, CELL).next().is_none() {
        return answer(State(state), headers, Saved::List, Ok(Form(typed))).await;
    }
    let account = match access(&state, &headers).await {
        Ok((_, account)) => account,
        Err(response) => return *response,
    };
    match pressed(&state.inner.i18n, &typed, &account.permissions) {
        Some(Ok(rows)) => answer(State(state), headers, Saved::List, Ok(Form(rows))).await,
        Some(Err(why)) => {
            typed.push((
                REFUSED.to_owned(),
                state.inner.i18n.get(match why {
                    Unlisted::NoSuchNumber | Unlisted::TooFine => "studio-number-none",
                    Unlisted::NoDay => "studio-number-no-day",
                    Unlisted::TooMuch => "studio-number-too-much",
                }),
            ));
            answer(State(state), headers, Saved::List, Ok(Form(typed))).await
        }
        None => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// Set by the server when a number cannot open its rows: why.
pub(super) const REFUSED: &str = "refused";

/// The form of the rows of a number. Nothing when the page did not carry what it needs.
fn pressed(t: &I18n, typed: &Typed, may: &BTreeSet<Permission>) -> Option<Result<Typed, Unlisted>> {
    let field = |name| values(typed, name).next();
    let text = field("definition")?;
    let (line, column) = field(CELL)?.split_once('.')?;
    let column: usize = column.parse().ok()?;
    let report = Definition::read(text).ok()?;
    let Show::Summary(summary) = &report.definition().show else {
        return None;
    };
    let (measure, under) = place(summary, column)?;
    let heads = read(serde_json::from_str(field(HEADS)?).ok()?)?;
    let across = match under {
        Some(under) => Some(heads.get(under)?),
        None => None,
    };
    let carried = |number: &str| {
        let name = format!("line.{number}");
        let line = values(typed, &name).next()?;
        serde_json::from_str::<Line>(line).ok()
    };
    let headings: Vec<String> = serde_json::from_str(field(HEADINGS)?).ok()?;
    let mut about = Vec::new();
    let mut lines = Vec::new();
    if line == TOTALS {
        about.push(t.get("studio-run-totals"));
        // Without them, the total is of every row the filter lets in.
        if summary.keep.is_some() || report.definition().limit.is_some() {
            for number in 0.. {
                let Some(line) = carried(&number.to_string()) else {
                    break;
                };
                lines.push(read(line.key)?);
            }
        }
    } else {
        let Line { key, shown } = carried(line)?;
        lines.push(read(key)?);
        for (heading, value) in headings.iter().zip(shown) {
            let value = if value.is_empty() {
                t.get("studio-run-no-value")
            } else {
                value
            };
            about.push(format!("{heading}: {value}"));
        }
    }
    about.push(headings.get(column)?.clone());
    let number = Number {
        lines: &lines,
        across,
        measure,
    };
    let Behind {
        definition,
        answers,
    } = match behind::behind(text, number, may).ok()? {
        Ok(behind) => behind,
        Err(why) => return Some(Err(why)),
    };
    // What was asked only of the lines of the summary is not asked of its rows.
    let fields: Vec<_> = definition.questions.iter().map(field_of).collect();
    let asked: Vec<_> = fields.iter().map(String::as_str).collect();
    let mut rows: Typed = (typed.iter())
        .filter(|(name, _)| name == "csrf" || asked.contains(&name.as_str()))
        .cloned()
        .collect();
    rows.push(("name".into(), named(t, field("name").unwrap_or_default())));
    rows.push(("definition".into(), written(&definition)));
    rows.push((ABOUT.into(), about.join(" · ")));
    for (name, given) in answers {
        let given: Vec<_> = given.iter().map(typed_as).collect();
        rows.push((format!("q.{name}"), given.join("\n")));
    }
    Some(Ok(rows))
}

/// The name of the rows of a number of this report, within what the library takes.
fn named(t: &I18n, report: &str) -> String {
    let whole = t.get_with("studio-number-name", "name", report);
    let over = whole.chars().count().saturating_sub(MAX_NAME);
    if over == 0 {
        return whole;
    }
    let kept = report.chars().count().saturating_sub(over + 1);
    let short: String = report.chars().take(kept).chain(['…']).collect();
    t.get_with("studio-number-name", "name", &short)
}

/// An answer as the form of the questions takes it.
fn typed_as(given: &Given) -> String {
    match given {
        Given::Text(text) => text.clone(),
        Given::Number(number) => number.to_string(),
        Given::Day(day) => day.to_string(),
        // No amount is personal data of a patron, so none is asked for this way.
        Given::Amount(amount) => amount.0.to_string(),
    }
}

/// What a page of rows carries, besides its answers, to be asked for again.
pub(super) fn carried(typed: &Typed) -> Vec<(String, String)> {
    (typed.iter())
        .filter(|(name, _)| ["name", "definition", ABOUT].contains(&name.as_str()))
        .cloned()
        .collect()
}
