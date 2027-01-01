// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers of a list of Items beside the ones the profiles give them
//! (docs/specs/catalog/call-number.md, section 41), and the marks of the numbers the library
//! keeps (section 44). No number is changed.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::call_batches::CallBatchRefusal;
use elzevir_app::call_number::{
    Classed, ItemParts, Profile, SavedVolume, ShelfArea, ShelfMatch, ShelfProbe, Standing, Tables,
    automatic_profile, check,
};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal, CodeLists, NewRecord};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::export::RecordSource;
use elzevir_app::item_list::{FoundItem, ItemList, ListKind, ListLine};
use elzevir_app::items::{ItemFields, ItemGridSource};
use elzevir_app::kept_numbers::KeepNumbers;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_web_templates::{CallAuditCount, CallAuditRow, I18n, StaffCallAudit};
use jiff::Timestamp;

#[path = "call_review.rs"]
pub(super) mod review;
#[path = "call_audit_whole.rs"]
pub(super) mod whole;

use super::{author_tables, refusal, shelf_probe, titled_record};
use crate::csv_file::csv_file;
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
#[derive(Default)]
struct Asked {
    csrf: String,
    kind: String,
    list: String,
    /// The profile, or empty for the one each Item takes.
    profile: String,
    /// A [`Standing::code`], [`SHARED`], or empty for every Item.
    show: String,
    /// `csv` for the file.
    format: String,
    /// `keep` or `release`, for the numbers of the Items picked.
    mark: String,
    /// The Items picked, each with the number the person saw.
    picked: Vec<(ItemId, String)>,
    /// The mark of the review the person confirms, or empty to see one (section 45).
    seen: String,
}

impl Asked {
    /// Reads the form. Items picked without a list, in the reading of a whole collection, are
    /// the list.
    fn of(pairs: Vec<(String, String)>) -> Self {
        let mut asked = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => asked.csrf = value,
                "kind" => asked.kind = value,
                "list" => asked.list = value,
                "profile" => asked.profile = value,
                "show" => asked.show = value,
                "format" => asked.format = value,
                "mark" => asked.mark = value,
                "seen" => asked.seen = value,
                "item" => {
                    let (item, number) = value.split_once(' ').unwrap_or((&value, ""));
                    if let Ok(item) = item.parse() {
                        asked.picked.push((ItemId(item), number.to_owned()));
                    }
                }
                _ => {}
            }
        }
        if asked.list.is_empty() && !asked.picked.is_empty() {
            let numbers = asked.picked.iter().map(|(item, _)| item.0.to_string());
            asked.list = numbers.collect::<Vec<_>>().join("\n");
            "numbers".clone_into(&mut asked.kind);
        }
        asked
    }
}

/// One Item beside its profile, in words except for how it stands.
struct Line {
    item: ItemId,
    instance: InstanceId,
    /// The number as it is stored, by which a mark is made.
    stored: String,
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
    /// Where another book may not have the number, as the profile says.
    area: ShelfArea,
    /// Where the number of the profile is compared, when it is.
    probe: Option<ShelfProbe>,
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
    /// The Items whose number the library keeps.
    kept: HashSet<ItemId>,
}

/// From how many books on a number is common, such as the `F` of all the fiction of a library.
const COMMON: i64 = 20;

/// The books with one number, asked once for all the Items that have it when they are many:
/// asked again for each, a check of 1,000 of 10,000 such books took minutes.
#[derive(Default)]
pub(super) struct SharedNumbers(BTreeMap<ShelfProbe, ShelfMatch>);

impl SharedNumbers {
    /// How many other books have the number of `probe`, and one of them. `holds` says that the
    /// book of `instance` is one of those that have it.
    pub(super) fn others(
        &mut self,
        items: &dyn ItemGridSource,
        instance: InstanceId,
        probe: ShelfProbe,
        holds: bool,
    ) -> Result<Option<(i64, String)>, CatalogReadError> {
        // The example of a common number may be the book itself: then it asks for another.
        if let Some(common) = self.0.get(&probe)
            && common.instance != instance.0
        {
            return Ok(Some((
                common.count - i64::from(holds),
                common.title.clone(),
            )));
        }
        let found = items.shelf_matches(instance, std::slice::from_ref(&probe))?;
        let found = found.concat();
        let count = found.iter().map(|found| found.count).sum::<i64>();
        let Some(first) = found.into_iter().next() else {
            return Ok(None);
        };
        let title = first.title.clone();
        if count >= COMMON {
            let count = count + i64::from(holds);
            self.0.insert(probe, ShelfMatch { count, ..first });
        }
        Ok(Some((count, title)))
    }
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
            kept: self.items.kept_numbers(instance).map_err(drop)?,
        })
    }

    /// The Item beside the profile named `asked`, or the one it takes when that is empty.
    fn line(
        &self,
        book: &Book,
        found: FoundItem,
        asked: &str,
        numbers: &mut SharedNumbers,
    ) -> Result<Line, ()> {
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
        let standing = if book.kept.contains(&found.item) {
            Standing::Kept
        } else {
            standing
        };
        // A library that shares numbers on purpose says so in the profile.
        let area = chosen.map_or(ShelfArea::Library, |(_, profile)| profile.shelf);
        let shared = match shelf_probe(area, saved, &home, &collection) {
            Ok(probe) if !saved.is_empty() => {
                self.shared(found.instance, probe, found.status.withdrawn != 0, numbers)?
            }
            _ => String::new(),
        };
        Ok(Line {
            item: found.item,
            instance: found.instance,
            area,
            probe: shelf_probe(area, &proposed, &home, &collection).ok(),
            stored: found.call_number.clone().unwrap_or_default(),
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
    fn shared(
        &self,
        instance: InstanceId,
        probe: ShelfProbe,
        withdrawn: bool,
        numbers: &mut SharedNumbers,
    ) -> Result<String, ()> {
        // A withdrawn Item is not on the shelf, so it does not say whether its book is.
        let others = if withdrawn {
            SharedNumbers::default().others(self.items, instance, probe, false)
        } else {
            numbers.others(self.items, instance, probe, true)
        };
        Ok(others
            .map_err(drop)?
            .map_or_else(String::new, |(count, title)| {
                let count = count.to_string();
                let texts = [("count", count.as_str()), ("title", title.as_str())];
                self.t.get_texts("call-audit-shared-with", &texts)
            }))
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
    let mut numbers = SharedNumbers::default();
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
                    lines.push(from.line(book, item, asked, &mut numbers)?);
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
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let asked = Asked::of(pairs);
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
        said: None,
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
    if !asked.mark.is_empty() {
        page.said = Some(mark(&state, session.identity.id, &asked).await);
    }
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

/// Keeps the numbers of the Items picked, or no longer, and says what was done.
async fn mark(state: &AppState, actor: StaffId, asked: &Asked) -> String {
    let t = &state.inner.i18n;
    let with_number = asked.picked.iter().filter(|(_, number)| !number.is_empty());
    let command = KeepNumbers {
        items: with_number.cloned().collect(),
        keep: asked.mark == "keep",
        at: Timestamp::now(),
    };
    let (keep, empty) = (command.keep, asked.picked.len() - command.items.len());
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let run = move || editor.apply(actor, Edit::KeepNumbers(command));
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(CatalogOutput::NumbersKept(done))) => {
            let key = if keep {
                "call-kept-done"
            } else {
                "call-kept-undone"
            };
            let mut said = vec![t.get_with(key, "count", &done.changed.len().to_string())];
            for (key, count) in [
                ("call-kept-already", done.right),
                ("call-kept-other", done.other.len()),
                ("call-kept-empty", empty),
            ] {
                if count > 0 {
                    said.push(t.get_with(key, "count", &count.to_string()));
                }
            }
            said.join(" ")
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::CallNumbers(CallBatchRefusal::Size {
            ..
        })))) => t.get("call-kept-none"),
        _ => t.get("call-kept-failed"),
    }
}

/// The Items `show` asks for, as the page draws them.
fn rows(t: &I18n, lines: &[Line], show: &str) -> Vec<CallAuditRow> {
    shown(lines, show)
        .map(|line| CallAuditRow {
            pick: format!("{} {}", line.item.0, line.stored),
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
    csv_file(t, &t.get("call-audit-file"), &heading(t), &rows)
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
