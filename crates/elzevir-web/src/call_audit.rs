// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers of a list of Items beside the ones the profiles give them
//! (docs/specs/catalog/call-number.md, section 41). Nothing is written.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::call_number::{
    Classed, ItemParts, Profile, SavedVolume, ShelfArea, ShelfMatch, Standing, Tables,
    automatic_profile, check,
};
use elzevir_app::catalog::{CodeLists, NewRecord};
use elzevir_app::export::RecordSource;
use elzevir_app::item_list::{FoundItem, ItemList, ListKind, ListLine};
use elzevir_app::items::{ItemFields, ItemGridSource};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_web_templates::{CallAuditCount, CallAuditRow, I18n, StaffCallAudit};
use serde::Deserialize;

#[path = "call_audit_whole.rs"]
pub(super) mod whole;

use super::{author_tables, refusal, shelf_probe, titled_record};
use crate::inventory::csv_file;
use crate::item_batches::{number, refusal_text, session_of};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The numbers other books have too, as a filter beside the standings.
const SHARED: &str = "shared";

/// The columns of the file.
const COLUMNS: [&str; 9] = [
    "item-batches-barcode",
    "item-batches-item-title",
    "item-batches-branch",
    "call-profile",
    "call-audit-saved",
    "call-audit-proposed",
    "call-audit-result",
    "call-audit-reason",
    "call-audit-shared",
];

/// The list and what is asked of it.
#[derive(Deserialize)]
pub(crate) struct Asked {
    csrf: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    list: String,
    /// The profile, or empty for the one each Item takes.
    #[serde(default)]
    profile: String,
    /// A [`Standing::code`], [`SHARED`], or empty for every Item.
    #[serde(default)]
    show: String,
    /// `csv` for the file.
    #[serde(default)]
    format: String,
}

/// One Item beside its profile, in words except for how it stands.
struct Line {
    barcode: String,
    title: String,
    branch: String,
    profile: String,
    saved: String,
    proposed: String,
    standing: Standing,
    /// Why the profile gives no number.
    reason: String,
    /// The other books with the saved number.
    shared: String,
}

/// What was read.
struct Audit {
    lines: Vec<Line>,
    missing: Vec<String>,
    /// The profiles of the library, for the choice.
    names: Vec<String>,
    /// The profiles used and the author tables they read, as one short mark.
    pin: String,
}

/// An Instance of the list, read once for its Items.
struct Book {
    record: Option<NewRecord>,
    fields: HashMap<ItemId, ItemFields>,
    volumes: HashMap<ItemId, SavedVolume>,
}

/// What the reading takes from.
struct Sources<'a> {
    t: &'a I18n,
    records: &'a dyn RecordSource,
    items: &'a dyn ItemGridSource,
    codes: &'a CodeLists,
    profiles: &'a BTreeMap<String, Profile>,
    tables: &'a Tables,
}

impl Sources<'_> {
    fn book(&self, instance: InstanceId) -> Result<Book, ()> {
        Ok(Book {
            record: titled_record(self.records, self.items, instance)?,
            fields: self
                .items
                .grid_items(instance)
                .map_err(drop)?
                .into_iter()
                .map(|item| (item.id, item.fields))
                .collect(),
            volumes: self.items.volumes(instance).map_err(drop)?,
        })
    }

    /// The Item beside the profile named `asked`, or the one it takes when that is empty.
    fn line(&self, book: &Book, found: FoundItem, asked: &str) -> Result<Line, ()> {
        let t = self.t;
        // An Item deleted between the two readings has no fields left.
        let fields = book.fields.get(&found.item);
        let home = found.home_branch.0.to_string();
        let collection = fields
            .and_then(|fields| fields.collection)
            .map_or_else(String::new, |id| id.0.to_string());
        let chosen = if asked.is_empty() {
            automatic_profile(self.profiles, &home, &collection)
        } else {
            self.profiles.get_key_value(asked)
        };
        let saved = found.call_number.as_deref().unwrap_or_default().trim();
        let volume = book.volumes.get(&found.item);
        let parts = ItemParts {
            copy: text(fields.and_then(|fields| fields.copy_number.as_deref())),
            inventory: text(fields.and_then(|fields| fields.inventory_number.as_deref())),
            volume: volume.map_or("", |saved| &saved.volume),
            chronology: volume.map_or("", |saved| &saved.chronology),
        };
        let (standing, proposed, reason) =
            if let (Some((_, profile)), Some(record)) = (chosen, &book.record) {
                let checked = check(profile, record, self.tables, Some(saved), &parts);
                match checked.proposed {
                    Ok(number) => (checked.standing, number, String::new()),
                    Err(issue) => (checked.standing, String::new(), refusal(t, &issue)),
                }
            } else {
                let standing = if saved.is_empty() {
                    Standing::Missing
                } else {
                    Standing::Unchecked
                };
                (standing, String::new(), t.get("call-audit-no-profile"))
            };
        // A library that shares numbers on purpose says so in the profile.
        let area = chosen.map_or(ShelfArea::Library, |(_, profile)| profile.shelf);
        let shared = match shelf_probe(area, saved, &home, &collection) {
            Ok(probe) if !saved.is_empty() => {
                let found = self.items.shelf_matches(found.instance, &[probe]);
                self.shared(&found.map_err(drop)?.concat())
            }
            _ => String::new(),
        };
        Ok(Line {
            barcode: found
                .barcode
                .unwrap_or_else(|| format!("#{}", found.item.0)),
            title: found.title,
            branch: self.codes.branch(found.home_branch).to_owned(),
            profile: chosen.map_or_else(String::new, |(name, _)| name.clone()),
            saved: saved.to_owned(),
            proposed,
            standing,
            reason,
            shared,
        })
    }

    /// The other books with the same number, by the first of them.
    fn shared(&self, matches: &[ShelfMatch]) -> String {
        let Some(first) = matches.first() else {
            return String::new();
        };
        let count = matches.iter().map(|found| found.count).sum::<i64>();
        self.t.get_texts(
            "call-audit-shared-with",
            &[("count", &count.to_string()), ("title", &first.title)],
        )
    }
}

fn text(value: Option<&str>) -> &str {
    value.unwrap_or_default()
}

/// Reads the list, if there is any, against the profiles, on a blocking thread: all of it, or
/// the Items whose record is `classed` so.
fn read(
    state: &AppState,
    list: Option<&ItemList>,
    asked: &str,
    classed: Option<Classed>,
) -> Result<Audit, ()> {
    let store = state.catalog_settings.as_ref().ok_or(())?;
    let profiles = store.profiles().map_err(drop)?;
    let tables = author_tables(Some(&**store), state.inner.config.author_table.clone())?;
    let ports = &state.inner.staff_ports;
    let codes = state.inner.opac.catalog.codes().map_err(drop)?;
    let from = Sources {
        t: &state.inner.i18n,
        records: &*ports.records,
        items: &*ports.items,
        codes: &codes,
        profiles: &profiles,
        tables: &tables,
    };
    let mut books = HashMap::new();
    let (mut lines, mut missing) = (Vec::new(), Vec::new());
    let listed = list.map(|list| ports.items.listed_items(list));
    for line in listed.transpose().map_err(drop)?.unwrap_or_default() {
        match line {
            ListLine::NotFound(entry) => missing.push(entry),
            ListLine::Found { item, .. } => {
                let book = match books.entry(item.instance) {
                    std::collections::hash_map::Entry::Occupied(book) => book.into_mut(),
                    std::collections::hash_map::Entry::Vacant(empty) => {
                        empty.insert(from.book(item.instance)?)
                    }
                };
                let record = book.record.as_ref();
                if classed.is_none_or(|choice| record.is_some_and(|record| choice.holds(record))) {
                    lines.push(from.line(book, item, asked)?);
                }
            }
        }
    }
    // The rules in force, whatever Items this list has: the parts of a collection share it.
    let used: BTreeSet<&str> = if asked.is_empty() {
        profiles.keys().map(String::as_str).collect()
    } else {
        BTreeSet::from([asked])
    };
    let pin = tables.pin(&profiles, &used).unwrap_or_default();
    Ok(Audit {
        lines,
        missing,
        pin: pin.chars().take(12).collect(),
        names: profiles.into_keys().collect(),
    })
}

/// The words of how a number stands.
fn result(t: &I18n, standing: Standing) -> String {
    t.get(&format!("call-audit-{}", standing.code()))
}

/// The Items `show` asks for.
fn shown<'a>(lines: &'a [Line], show: &'a str) -> impl Iterator<Item = &'a Line> {
    lines.iter().filter(move |line| match show {
        "" => true,
        SHARED => !line.shared.is_empty(),
        code => line.standing.code() == code,
    })
}

/// `POST /equipe/acervo/exemplares/lote/conferencia`: the list beside its profiles.
pub(crate) async fn audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(asked): Form<Asked>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::Cataloguing) || !tokens_match(&session.csrf, &asked.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let numbers = asked.kind == "numbers";
    let kind = if numbers {
        ListKind::ItemNumbers
    } else {
        ListKind::Barcodes
    };
    let mut page = StaffCallAudit {
        t,
        csrf: &session.csrf,
        numbers,
        list: asked.list.clone(),
        profile: asked.profile.clone(),
        show: asked.show.clone(),
        refused: None,
        names: Vec::new(),
        counts: Vec::new(),
        rows: Vec::new(),
        missing: Vec::new(),
        pin: String::new(),
    };
    let list = match ItemList::read(kind, &asked.list) {
        Ok(list) => list,
        Err(why) => {
            page.refused = Some(refusal_text(t, why));
            let mut response = render(&page);
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            return response;
        }
    };
    let (reading, name) = (state.clone(), asked.profile.clone());
    let read = tokio::task::spawn_blocking(move || read(&reading, Some(&list), &name, None)).await;
    let Ok(Ok(audit)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    if asked.format == "csv" {
        return file(t, &audit.lines, &asked.show);
    }
    page.counts = counts(t, &audit.lines, &asked.show);
    page.counts
        .retain(|count| count.count > 0 || count.code.is_empty() || count.chosen);
    page.rows = rows(t, &audit.lines, &asked.show);
    page.names = audit.names;
    page.missing = audit.missing;
    page.pin = audit.pin;
    render(&page)
}

/// The Items `show` asks for, as the page draws them.
fn rows(t: &I18n, lines: &[Line], show: &str) -> Vec<CallAuditRow> {
    shown(lines, show)
        .map(|line| CallAuditRow {
            barcode: line.barcode.clone(),
            title: line.title.clone(),
            branch: line.branch.clone(),
            profile: line.profile.clone(),
            saved: line.saved.clone(),
            proposed: line.proposed.clone(),
            code: line.standing.code(),
            result: result(t, line.standing),
            reason: line.reason.clone(),
            shared: line.shared.clone(),
        })
        .collect()
}

/// Every Item, then each result, with how many.
fn counts(t: &I18n, lines: &[Line], show: &str) -> Vec<CallAuditCount> {
    let count = |code: &'static str, label: String| CallAuditCount {
        code,
        label,
        count: number(shown(lines, code).count()),
        chosen: show == code,
    };
    let mut counts = vec![count("", t.get("call-audit-all"))];
    counts.extend(
        Standing::ALL
            .into_iter()
            .map(|standing| count(standing.code(), result(t, standing))),
    );
    counts.push(count(SHARED, t.get("call-audit-shared")));
    counts
}

/// The Items shown, as a file.
fn file(t: &I18n, lines: &[Line], show: &str) -> Response {
    let rows: Vec<Vec<String>> = shown(lines, show).map(|line| cells(t, line)).collect();
    csv_file(&t.get("call-audit-file"), &heading(t), &rows)
}

/// The first line of the file.
fn heading(t: &I18n) -> [String; 9] {
    COLUMNS.map(|key| t.get(key))
}

/// The line of an Item in the file.
fn cells(t: &I18n, line: &Line) -> Vec<String> {
    vec![
        line.barcode.clone(),
        line.title.clone(),
        line.branch.clone(),
        line.profile.clone(),
        line.saved.clone(),
        line.proposed.clone(),
        result(t, line.standing),
        line.reason.clone(),
        line.shared.clone(),
    ]
}
