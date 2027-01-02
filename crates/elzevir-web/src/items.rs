// SPDX-License-Identifier: GPL-3.0-or-later
//! The grid of an Instance's Items: reading it and saving its batch
//! (docs/specs/catalog/items.md, items 10 to 15).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::call_number::{LcOrder, Request, ShelfArea, ShelfProbe, Tables, suggest};
use elzevir_app::catalog::{CodeLists, HubLink, Named, Place};
use elzevir_app::editing::Edit;
use elzevir_app::export::stored_record;
use elzevir_app::items::{
    AutomaticBarcodes, GridItem, ItemFields, ItemsUpdate, MAX_ROWS, TypedRow, item_rows,
};
use elzevir_app::staff::Permission;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use elzevir_domain::lc_cutter::LcSource;
use elzevir_web_templates::{
    GridCell, GridColumn, GridList, GridOption, GridRow, ItemGrid, SuggestedCallNumber,
};
use serde::Deserialize;

#[path = "call_audit.rs"]
mod audit;
#[path = "number_label.rs"]
mod label;
#[path = "call_trial.rs"]
mod trial;

pub(crate) use audit::{audit, review::review, whole::whole};
pub(crate) use label::label_with;
pub(crate) use trial::{Tried, tried};

use crate::catalog::signal;
use crate::editing::{apply, authorize, invalid_cells};
use crate::form_templates::copies::{Copies, refused_rows};
use crate::icons::signal_icon;
use crate::shelf_place::Shelf;
use crate::staff::current_session;
use crate::{AppState, render};

const fn column(
    name: &'static str,
    label_key: &'static str,
    list: Option<&'static str>,
    inherited: bool,
) -> GridColumn {
    GridColumn {
        name,
        label_key,
        list,
        inherited,
        out: false,
        named: None,
        help: None,
        demand: None,
    }
}

/// The grid's columns (item 1). A new row copies the branches, location, collection,
/// item type and call number of the row above (item 19).
const COLUMNS: [GridColumn; 11] = [
    column("barcode", "items-column-barcode", None, false),
    column("inventory_number", "items-column-inventory", None, false),
    column("call_number", "items-column-call-number", None, true),
    column(
        "home_branch",
        "items-column-home-branch",
        Some("branches"),
        true,
    ),
    column(
        "holding_branch",
        "items-column-holding-branch",
        Some("branches"),
        true,
    ),
    column("location", "items-column-location", Some("locations"), true),
    column(
        "collection",
        "items-column-collection",
        Some("collections"),
        true,
    ),
    column("policy", "items-column-policy", Some("policies"), true),
    column("copy_number", "items-column-copy", None, false),
    column("price", "items-column-price", None, false),
    column(
        "replacement_price",
        "items-column-replacement-price",
        None,
        false,
    ),
];

/// The cells of one Item, in [`COLUMNS`] order: a cell that chooses from a list shows the
/// name and keeps the key, an id or an item type code (item 29).
fn cells(fields: ItemFields, replacement_price: Option<Money>, codes: &CodeLists) -> Vec<GridCell> {
    let typed = |Money(cents)| format!("{},{:02}", cents / 100, cents % 100);
    [
        fields.barcode,
        fields.inventory_number,
        fields.call_number,
        Some(fields.home_branch.0.to_string()),
        Some(fields.holding_branch.0.to_string()),
        fields.location.map(|id| id.0.to_string()),
        fields.collection.map(|id| id.0.to_string()),
        Some(fields.policy.0.to_string()),
        fields.copy_number,
        fields.price.map(typed),
        replacement_price.map(typed),
    ]
    .into_iter()
    .zip(COLUMNS)
    .map(|(value, column)| {
        let value = value.unwrap_or_default();
        let name = column
            .list
            .map(|list| name_in(codes, list, &value).to_owned());
        GridCell { value, name }
    })
    .collect()
}

/// The name of `key` in the list a column chooses from.
fn name_in<'a>(codes: &'a CodeLists, list: &str, key: &'a str) -> &'a str {
    let id = key.parse::<i64>().unwrap_or_default();
    match list {
        "branches" => codes.branch(BranchId(id)),
        "policies" => codes.policy(PolicyId(id)),
        "locations" => codes.location(SublocationId(id)),
        "collections" => codes.collection(CollectionId(id)),
        _ => key,
    }
}

fn grid_row(item: GridItem, codes: &CodeLists) -> GridRow {
    let (signal_class, signal_key) = signal(item.status.signal());
    GridRow {
        id: item.id.0,
        signal_class,
        signal_key,
        signal_icon: signal_icon(item.status.signal()),
        cells: cells(item.fields, item.replacement_price, codes),
    }
}

/// `not_lent` says which types Koha lent no Item of (item 48).
fn grid_list<Id: Copy>(
    name: &'static str,
    rows: &[Named<Id>],
    key: fn(Id) -> i64,
    not_lent: impl Fn(Id) -> bool,
) -> GridList {
    GridList {
        name,
        options: rows
            .iter()
            .map(|row| GridOption {
                key: key(row.id).to_string(),
                name: row.name.clone(),
                branch: None,
                first: false,
                not_lent: not_lent(row.id),
            })
            .collect(),
    }
}

/// The places of every branch; the grid offers a row only those of its home branch.
/// `first` says where a branch's new Items start (item 45).
fn place_list<Id: Copy>(
    name: &'static str,
    places: &[Place<Id>],
    key: fn(Id) -> i64,
    first: impl Fn(&Place<Id>) -> bool,
) -> GridList {
    GridList {
        name,
        options: places
            .iter()
            .map(|place| GridOption {
                key: key(place.id).to_string(),
                name: place.name.clone(),
                branch: Some(place.branch.0.to_string()),
                first: first(place),
                not_lent: false,
            })
            .collect(),
    }
}

/// The lists the cells choose from.
fn lists(codes: &CodeLists) -> Vec<GridList> {
    vec![
        grid_list("branches", &codes.branches, |id| id.0, |_| false),
        grid_list(
            "policies",
            &codes.policies,
            |id| id.0,
            |id| codes.not_lent_in_koha.contains(&id),
        ),
        place_list(
            "locations",
            &codes.locations,
            |id| id.0,
            |place| codes.new_item_places.get(&place.branch) == Some(&place.id),
        ),
        place_list("collections", &codes.collections, |id| id.0, |_| false),
    ]
}

/// `GET /equipe/acervo/instancia/{id}/exemplares` (item 12).
pub(crate) async fn item_grid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let items = Arc::clone(&state.inner.staff_ports.items);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let records = Arc::clone(&state.inner.staff_ports.records);
    let table = state.inner.config.author_table.clone();
    let settings = state.catalog_settings.clone();
    let instance = InstanceId(id);
    let drawing = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let view = catalog.instance(instance).map_err(drop)?;
        let copies = match &view {
            Some(view) => Copies::of(&drawing, instance, view.work).map_err(drop)?,
            None => None,
        };
        let rows = items.grid_items(instance).map_err(drop)?;
        let codes = catalog.codes_for_new_items().map_err(drop)?;
        let profiles = settings
            .as_ref()
            .map(|s| s.profiles())
            .transpose()
            .map_err(drop)?
            .unwrap_or_default();
        let tables = author_tables(settings.as_deref(), table)?;
        // A corrupt managed default section offers no suggestion rather than the file's.
        let table = tables.section("").ok().flatten();
        let stored = if profiles.is_empty() && table.is_none() {
            None
        } else {
            stored_record(&*records, instance).map_err(drop)?
        };
        let suggestion = match (&stored, table) {
            (Some(stored), Some(table)) if profiles.is_empty() => {
                suggest(&stored.record, table).ok()
            }
            _ => None,
        };
        let people = stored
            .map(|stored| elzevir_app::call_number::subject_people(&stored.record))
            .unwrap_or_default();
        let mut columns = COLUMNS.to_vec();
        let show_all = copies.and_then(|copies| copies.columns(&drawing.inner.i18n, &mut columns));
        let drawn = (columns, show_all);
        Ok::<_, ()>((view, rows, codes, suggestion, profiles, people, drawn))
    })
    .await;
    let (view, rows, codes, suggestion, profiles, people, drawn) = match read {
        Ok(Ok((Some(view), rows, codes, suggestion, profiles, people, drawn))) => {
            (view, rows, codes, suggestion, profiles, people, drawn)
        }
        Ok(Ok((None, ..))) => return (StatusCode::NOT_FOUND, "no such record").into_response(),
        Ok(Err(())) | Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
        }
    };
    // A new row's empty barcode says the save gives one (automatic-barcodes.md, item 8).
    let automatic = match crate::catalog_settings::auto_barcode(&state).await {
        Ok(AutoBarcode::Off) => None,
        Ok(_) => Some(state.inner.i18n.get("items-barcode-automatic")),
        Err(response) => return *response,
    };
    render(&ItemGrid {
        automatic,
        t: &state.inner.i18n,
        endpoint: format!("/equipe/acervo/instancia/{id}/exemplares"),
        version: view.version,
        headings: view
            .contributors
            .into_iter()
            .map(|contributor| contributor.name)
            .collect(),
        people,
        can_delete: session.identity.can(Permission::DeleteItems),
        can_label: crate::label_batches::keeps_batches(&state, &session),
        columns: drawn.0,
        show_all: drawn.1,
        courses: rows
            .iter()
            .flat_map(|row| crate::courses::of_item(&state.inner.i18n, row, &codes))
            .collect(),
        take: (!rows.is_empty())
            .then(|| format!("/equipe/acervo/exemplares/levar?instancia={}", view.id.0)),
        taken: crate::taken_items::of_items(&state, &rows, &codes),
        rows: rows.into_iter().map(|row| grid_row(row, &codes)).collect(),
        lists: lists(&codes),
        not_lent: !codes.not_lent_in_koha.is_empty(),
        has_scopes: profiles.values().any(|p| !p.scope.is_empty()),
        profiles: profiles.into_keys().collect(),
        suggestion: suggestion.map(|suggestion| SuggestedCallNumber {
            call_number: suggestion.call_number,
            entry: suggestion.entry,
        }),
    })
}

/// A batch as the grid sends it: the version read and the rows as typed.
#[derive(Deserialize)]
pub(crate) struct ItemsBody {
    version: i64,
    rows: Vec<TypedRow>,
}

/// `POST /equipe/acervo/instancia/{id}/exemplares` (item 13).
pub(crate) async fn save_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<ItemsBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    if body.rows.len() > MAX_ROWS {
        return (StatusCode::PAYLOAD_TOO_LARGE, "too many rows").into_response();
    }
    let rows = match item_rows(body.rows) {
        Ok(rows) => rows,
        Err(refusals) => return invalid_cells(&state, &refusals),
    };
    // The format in force now and the library's date; the writer gives the barcodes
    // (automatic-barcodes.md, item 8).
    let format = match crate::catalog_settings::auto_barcode(&state).await {
        Ok(format) => format,
        Err(response) => return *response,
    };
    // What the record template asks of a copy (record-templates.md, item 30).
    let gives = format != AutoBarcode::Off;
    if let Some(refusal) = refused_rows(&state, InstanceId(id), &rows, gives).await {
        return refusal;
    }
    let update = ItemsUpdate {
        instance: InstanceId(id),
        row_version: body.version,
        rows,
        automatic: Some(AutomaticBarcodes {
            format,
            today: crate::circulation::now(&state).date(),
        }),
    };
    apply(&state, &session, Edit::Items(Box::new(update))).await
}

#[derive(Deserialize)]
pub(crate) struct Preview {
    #[serde(default)]
    adjustment: elzevir_app::call_number::Adjustment,
    name: String,
    volume: String,
    /// Whether `volume` is the first of one volume for each row.
    #[serde(default)]
    volume_each: bool,
    choice: String,
    rows: Vec<PreviewRow>,
}

#[derive(Deserialize)]
struct PreviewRow {
    #[serde(default)]
    home: String,
    #[serde(default)]
    collection: String,
    copy: String,
    inventory: String,
    /// The saved Item of the row, or nothing for a new one.
    #[serde(default)]
    item: Option<i64>,
    /// The volume of this row, set by [`Preview::number_volumes`].
    #[serde(skip)]
    volume: String,
    /// Whether that volume is the one saved with the Item.
    #[serde(skip)]
    recorded: bool,
    /// The chronology saved with the Item, set with the volume.
    #[serde(skip)]
    chronology: String,
}

impl PreviewRow {
    fn parts(&self) -> elzevir_app::call_number::ItemParts<'_> {
        elzevir_app::call_number::ItemParts {
            copy: &self.copy,
            inventory: &self.inventory,
            volume: &self.volume,
            chronology: &self.chronology,
        }
    }

    /// What the person reads about where the parts of this row's number come from.
    fn why(
        &self,
        t: &elzevir_web_templates::I18n,
        base: &elzevir_app::call_number::Prepared<'_>,
    ) -> Option<String> {
        let mut said: Vec<String> = base.reasons.iter().map(|used| why(t, used)).collect();
        match (base.shows_volume(), self.recorded) {
            (true, true) => said.push(t.get("call-why-volume")),
            (false, false) if !self.volume.is_empty() => {
                said.push(t.get("call-why-volume-left-out"));
            }
            _ => {}
        }
        if base.shows_chronology() && !self.chronology.is_empty() {
            said.push(t.get("call-why-chronology"));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn shelf_probe(&self, area: ShelfArea, value: &str) -> Result<ShelfProbe, &'static str> {
        shelf_probe(area, value, &self.home, &self.collection)
    }
}

/// The area `value` is compared in, or why it is not compared.
fn shelf_probe(
    area: ShelfArea,
    value: &str,
    home: &str,
    collection: &str,
) -> Result<ShelfProbe, &'static str> {
    let id = |s: &str| s.parse::<i64>().ok().filter(|id| *id > 0).ok_or("location");
    let within_collection = area == ShelfArea::Collection;
    Ok(ShelfProbe {
        number: value.trim_matches(' ').to_ascii_uppercase(),
        branch: match area {
            ShelfArea::Off => return Err("off"),
            ShelfArea::Library => None,
            _ => Some(id(home)?),
        },
        within_collection,
        collection: if within_collection && !collection.is_empty() {
            Some(id(collection)?)
        } else {
            None
        },
    })
}

/// What the person reads about how the entry was chosen (CN-08).
fn why(t: &elzevir_web_templates::I18n, reasons: &elzevir_app::call_number::Reasons) -> String {
    use elzevir_app::call_number::{Article, EntrySource, Form, TitleUsed, TranslatorUsed};
    let mut said = vec![t.get(match reasons.source {
        EntrySource::Main => "call-why-main",
        EntrySource::Subject => "call-why-subject",
        EntrySource::NoMain => "call-why-no-main",
        EntrySource::Compiled => "call-why-compiled",
        EntrySource::ProfileTitle => "call-why-profile-title",
        EntrySource::ChosenTitle => "call-why-chosen-title",
        EntrySource::ChosenAgent => "call-why-chosen-agent",
        EntrySource::Local => "call-why-local",
    })];
    if let Some(form) = reasons.form {
        said.push(t.get(match form {
            Form::Whole => "call-why-whole",
            Form::Element => "call-why-element",
            Form::Unstructured => "call-why-unstructured",
            Form::Surname => "call-why-surname",
            Form::FirstWord => "call-why-first-word",
        }));
    }
    if let Some(article) = &reasons.article {
        let (key, word) = match article {
            Article::Skipped(word) => ("call-why-article", word),
            // The Work's language says nothing about a uniform title's.
            Article::Unsure(word) if matches!(reasons.title, Some(TitleUsed::Uniform(_))) => {
                ("call-why-article-uniform", word)
            }
            Article::Unsure(word) => ("call-why-article-unsure", word),
        };
        said.push(t.get_with(key, "word", word));
    }
    if let Some(used) = &reasons.title {
        let (key, title) = match used {
            TitleUsed::Uniform(title) => ("call-why-uniform", title),
            TitleUsed::Work(title) => ("call-why-work-title", title),
            TitleUsed::Typed(title) => ("call-why-typed-title", title),
        };
        said.push(t.get_with(key, "title", &shortened(title)));
    }
    if let Some(used) = &reasons.language {
        said.push(about_language(t, used));
    }
    if let Some(used) = &reasons.biography {
        said.extend(about_biography(t, used));
    }
    if let Some(used) = &reasons.criticism {
        said.push(about_criticism(t, used));
    }
    if let Some(used) = &reasons.event {
        said.push(about_event(t, used));
    }
    said.extend(about_cutter(t, reasons));
    match &reasons.translator {
        Some(TranslatorUsed::Marked { heading, letters }) => said.push(t.get_texts(
            "call-why-translator",
            &[("letters", letters), ("name", &shortened(heading))],
        )),
        Some(TranslatorUsed::Missing) => said.push(t.get("call-why-translator-missing")),
        None => {}
    }
    said.join(" ")
}

/// What the person reads about a Cutter of the Library of Congress (CN-07): the table, and
/// the book number that came with the record.
fn about_cutter(
    t: &elzevir_web_templates::I18n,
    reasons: &elzevir_app::call_number::Reasons,
) -> Vec<String> {
    use elzevir_app::call_number::Recorded;
    let recorded = reasons.recorded.as_ref().map(|recorded| {
        let (key, book) = match recorded {
            Recorded::Used(book) => ("call-why-lc-book", book),
            Recorded::Other(book) => ("call-why-lc-book-other", book),
            Recorded::Unread(book) => ("call-why-lc-book-unread", book),
        };
        t.get_with(key, "book", &shortened(book))
    });
    // The table says nothing about a Cutter that came with the record.
    let table = reasons
        .cutter
        .filter(|_| !matches!(reasons.recorded, Some(Recorded::Used(_))))
        .map(|source| {
            t.get(match source {
                LcSource::Table => "call-why-lc",
                LcSource::Between => "call-why-lc-between",
                LcSource::Numeral => "call-why-lc-numeral",
            })
        });
    table.into_iter().chain(recorded).collect()
}

/// What the person reads about how a biography was filed (CN-09), if the entry does not
/// say it all.
fn about_biography(
    t: &elzevir_web_templates::I18n,
    used: &elzevir_app::call_number::BiographyUsed,
) -> Option<String> {
    use elzevir_app::call_number::BiographyUsed;
    match used {
        BiographyUsed::Subject { writer, .. } => writer
            .as_ref()
            .map(|writer| t.get_with("call-why-writer", "name", &shortened(writer))),
        BiographyUsed::Own => Some(t.get("call-why-autobiography")),
        BiographyUsed::Several(names) => {
            let names = shortened(&names.join("; "));
            Some(t.get_with("call-why-several-people", "names", &names))
        }
        BiographyUsed::NoPerson => Some(t.get("call-why-no-person")),
    }
}

/// What the person reads about how criticism was filed (CN-09).
fn about_criticism(
    t: &elzevir_web_templates::I18n,
    used: &elzevir_app::call_number::CriticismUsed,
) -> String {
    use elzevir_app::call_number::CriticismUsed;
    match used {
        CriticismUsed::Author { critic: None, .. } => t.get("call-why-criticism"),
        CriticismUsed::Author {
            critic: Some(critic),
            ..
        } => t.get_with("call-why-critic", "name", &shortened(critic)),
        CriticismUsed::Several(names) => {
            let names = shortened(&names.join("; "));
            t.get_with("call-why-criticism-several", "names", &names)
        }
        CriticismUsed::NoPerson => t.get("call-why-criticism-no-person"),
    }
}

/// What the person reads about the year of an event (CN-10).
fn about_event(
    t: &elzevir_web_templates::I18n,
    used: &elzevir_app::call_number::EventUsed,
) -> String {
    use elzevir_app::call_number::EventUsed;
    match used {
        EventUsed::Year(year) => t.get_with("call-why-event", "year", year),
        EventUsed::NoYear => t.get("call-why-event-no-year"),
    }
}

/// What the person reads about the language letters of a translation (CN-09).
fn about_language(
    t: &elzevir_web_templates::I18n,
    used: &elzevir_app::call_number::LanguageUsed,
) -> String {
    use elzevir_app::call_number::LanguageUsed;
    match used {
        LanguageUsed::Marked { code, letters } => {
            let language = crate::concepts::language(t, code);
            t.get_texts(
                "call-why-language",
                &[("letters", letters), ("language", &language)],
            )
        }
        LanguageUsed::Typed(letters) => t.get_with("call-why-language-typed", "letters", letters),
        LanguageUsed::LeftOut => t.get("call-why-language-left-out"),
        LanguageUsed::Unsaid => t.get("call-why-language-unsaid"),
    }
}

/// The refusal of the language letters: the fact, the language, and what to do next.
fn no_language(
    t: &elzevir_web_templates::I18n,
    issue: &elzevir_app::call_number::TranslationIssue,
) -> String {
    use elzevir_app::call_number::TranslationIssue;
    match issue {
        TranslationIssue::NoLanguage => t.get("call-language-missing"),
        TranslationIssue::Several(codes) => {
            let names: Vec<String> = codes
                .iter()
                .map(|code| crate::concepts::language(t, code))
                .collect();
            t.get_with("call-language-several", "languages", &names.join(", "))
        }
        TranslationIssue::NoLetters(code) => t.get_with(
            "call-language-no-letters",
            "language",
            &crate::concepts::name_and_code(t, "languages", code),
        ),
        TranslationIssue::Typed => t.get("call-language-typed"),
    }
}

/// A catalogued text as a message quotes it: a long one would push the next step out of
/// sight.
fn shortened(text: &str) -> String {
    let mut shown: String = text.chars().take(80).collect();
    if shown.len() < text.len() {
        shown.push('…');
    }
    shown
}

/// The refusal of an entry: the fact, the text it is about, and what to do next.
fn no_entry(
    t: &elzevir_web_templates::I18n,
    issue: &elzevir_app::call_number::EntryIssue,
) -> String {
    use elzevir_app::call_number::EntryIssue;
    let (key, text) = match issue {
        EntryIssue::Gone => return t.get("call-entry-gone"),
        EntryIssue::Several => return t.get("call-entry-several"),
        EntryIssue::Local => return t.get("call-entry-local"),
        EntryIssue::TypedTitle => return t.get("call-entry-typed-title"),
        EntryIssue::Heading => return t.get("call-entry-heading"),
        EntryIssue::Uniform => return t.get("call-entry-uniform"),
        EntryIssue::NoLetter(text) => ("call-entry-no-letter", text),
        EntryIssue::NoRow(text) => ("call-entry-no-row", text),
        EntryIssue::NoMark(text) => ("call-entry-no-mark", text),
    };
    t.get_with(key, "text", &shortened(text))
}

impl Preview {
    /// Gives each row its volume: the one typed, for all rows or counted from the first, or
    /// else the one its Item has (call-number.md, section 31).
    fn number_volumes(
        &mut self,
        saved: &std::collections::HashMap<ItemId, elzevir_app::call_number::SavedVolume>,
    ) -> Result<(), elzevir_app::call_number::Issue> {
        let typed = self.volume.trim();
        for row in &mut self.rows {
            let Some(saved) = row.item.and_then(|item| saved.get(&ItemId(item))) else {
                continue;
            };
            saved.chronology.clone_into(&mut row.chronology);
            if typed.is_empty() {
                saved.volume.clone_into(&mut row.volume);
                row.recorded = !row.volume.is_empty();
            }
        }
        if self.volume_each {
            let volumes = elzevir_app::call_number::count_volumes(typed, self.rows.len())
                .ok_or(elzevir_app::call_number::Issue::Volume)?;
            for (row, volume) in self.rows.iter_mut().zip(volumes) {
                row.volume = volume;
            }
        } else if !typed.is_empty() {
            for row in &mut self.rows {
                typed.clone_into(&mut row.volume);
            }
        }
        Ok(())
    }

    fn compose(
        &self,
        t: &elzevir_web_templates::I18n,
        profiles: &std::collections::BTreeMap<String, elzevir_app::call_number::Profile>,
        record: &elzevir_app::catalog::NewRecord,
        tables: &Tables,
        items: &dyn elzevir_app::items::ItemGridSource,
        instance: InstanceId,
    ) -> Result<serde_json::Value, elzevir_app::call_number::Issue> {
        use elzevir_app::call_number::{Issue, automatic_profile};
        use serde_json::json;
        use std::collections::{BTreeMap, btree_map::Entry};
        let mut prepared = BTreeMap::new();
        let mut values = Vec::new();
        let mut sources = Vec::new();
        let mut positions = BTreeMap::new();
        let mut checks = Vec::new();
        let mut single = None;
        for (index, row) in self.rows.iter().enumerate() {
            let (name, profile) = if self.name.is_empty() {
                let Some(pair) = automatic_profile(profiles, &row.home, &row.collection) else {
                    return Ok(json!({"unmatched":index}));
                };
                pair
            } else {
                profiles.get_key_value(&self.name).ok_or(Issue::Layout)?
            };
            let base = match prepared.entry(name) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    let choice = if self.name.is_empty() {
                        ""
                    } else {
                        &self.choice
                    };
                    match profile.resolved(record, tables, choice, &self.adjustment) {
                        Err(Issue::Choose(_)) if self.name.is_empty() => {
                            return Ok(json!({"chooseProfile":name}));
                        }
                        result => e.insert(result?),
                    }
                }
            };
            let value = base.compose_item(&row.parts())?;
            let probe = row.shelf_probe(profile.shelf, &value);
            // Rows of a batch would be read against a shelf that lacks the others.
            if let ([_], Ok(area)) = (&*self.rows, &probe) {
                single = Some(Shelf {
                    t,
                    items,
                    instance,
                    profile,
                    scheme: profile.shelf_scheme(record),
                    area: area.clone(),
                    item: row.item.map(ItemId),
                    class: base.lc_class().map(str::to_owned),
                });
            }
            let check = probe.map(|probe| {
                *positions.entry(probe.clone()).or_insert_with(|| {
                    checks.push(probe);
                    checks.len() - 1
                })
            });
            values.push(value);
            sources.push(
                json!({"name":name,"filing":base.filing,"entry":base.entry,"shelf":profile.shelf,
                "why":row.why(t, base),
                "check":check.as_ref().ok(), "skipped":check.err()}),
            );
        }
        let matches = if checks.is_empty() {
            Some(Vec::new())
        } else {
            items.shelf_matches(instance, &checks).ok()
        };
        if let (Some(shelf), [source], [value], [row]) =
            (single, &mut *sources, &*values, &*self.rows)
        {
            let request = Request {
                record,
                tables,
                choice: if self.name.is_empty() {
                    ""
                } else {
                    &self.choice
                },
                adjustment: &self.adjustment,
                row: row.parts(),
            };
            let hits = matches.iter().flatten().flatten();
            let order = shelf.order(&request);
            let place = shelf.place(value);
            source["place"] = json!(if order == LcOrder::Unclear {
                place.unclear(t)
            } else {
                place
            });
            source["alternatives"] = json!(shelf.alternatives(&request, hits, order));
        }
        // Apply checks this against the state of the same profiles and sections.
        let names: std::collections::BTreeSet<&str> =
            prepared.keys().map(|name| name.as_str()).collect();
        Ok(json!({"values":values,"sources":sources,"matches":matches,
            "entry":sources.first().and_then(|s|s.get("entry")),
            "pin":tables.pin(profiles, &names),"names":names}))
    }
}

/// Resolve the bibliographic portion once per selected profile. This endpoint never writes.
pub(crate) async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(mut body): Json<Preview>,
) -> Response {
    use elzevir_app::call_number::Issue;
    use serde_json::json;
    if let Err(status) = authorize(&state, &headers) {
        return status.into_response();
    }
    if body.rows.is_empty()
        || body.rows.len() > MAX_ROWS
        || body.volume.len() > 128
        || body.choice.len() > 1024
        || body.rows.iter().any(|r| {
            r.copy.len() > 256
                || r.inventory.len() > 256
                || r.home.len() > 20
                || r.collection.len() > 20
        })
    {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let Some(store) = state.catalog_settings.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let table = state.inner.config.author_table.clone();
    let records = Arc::clone(&state.inner.staff_ports.records);
    let items = Arc::clone(&state.inner.staff_ports.items);
    let texts = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        let profiles = store.profiles().map_err(drop)?;
        let tables = author_tables(Some(&*store), table)?;
        let Some(record) = titled_record(&*records, &*items, InstanceId(id))? else {
            return Ok::<_, ()>(Err(Issue::Layout));
        };
        let volumes = items.volumes(InstanceId(id)).map_err(drop)?;
        if let Err(issue) = body.number_volumes(&volumes) {
            return Ok(Err(issue));
        }
        let mut answer = body.compose(
            &texts.inner.i18n,
            &profiles,
            &record,
            &tables,
            &*items,
            InstanceId(id),
        );
        if let Ok(answer) = &mut answer {
            label::add_labels(&texts, InstanceId(id), &body.rows, answer);
        }
        Ok(answer)
    })
    .await;
    match result {
        Ok(Ok(Ok(answer))) => Json(answer).into_response(),
        Ok(Ok(Err(Issue::Choose(numbers)))) => Json(json!({"choices":numbers})).into_response(),
        Ok(Ok(Err(issue))) => {
            Json(json!({"message":refusal(&state.inner.i18n, &issue)})).into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What the person reads when a profile gives no number for a record.
fn refusal(t: &elzevir_web_templates::I18n, issue: &elzevir_app::call_number::Issue) -> String {
    use elzevir_app::call_number::Issue;
    t.get(match issue {
        Issue::Entry(issue) => return no_entry(t, issue),
        Issue::Translation(issue) => return no_language(t, issue),
        Issue::MissingClass => "call-no-class",
        Issue::Digits => "call-pha-invalid",
        Issue::Table => "call-table-missing",
        Issue::Volume => "call-volume-count",
        Issue::WholeNumber(_) => "call-lc-whole",
        Issue::Value => "call-no-value",
        Issue::Unverified => "call-table-unverified",
        // The callers answer several classification numbers with the numbers.
        Issue::Layout | Issue::Choose(_) => "call-profile-stale",
    })
}

/// The record of an Instance as a profile reads it. A profile may file by the uniform
/// title, which the record only points to.
fn titled_record(
    records: &dyn elzevir_app::export::RecordSource,
    items: &dyn elzevir_app::items::ItemGridSource,
    instance: InstanceId,
) -> Result<Option<elzevir_app::catalog::NewRecord>, ()> {
    let Some(mut stored) = stored_record(records, instance).map_err(drop)? else {
        return Ok(None);
    };
    if let Some(HubLink::Stored(hub)) = stored.record.hub
        && let Some(title) = items.hub_title(hub).map_err(drop)?
    {
        stored.record.hub = Some(HubLink::Titled(title));
    }
    Ok(Some(stored.record))
}

/// One view of the installed sections for this request (ADR 0025).
fn author_tables(
    settings: Option<&dyn elzevir_app::catalog_settings::CatalogSettingsStore>,
    file: Option<Arc<elzevir_domain::call_number::AuthorTable>>,
) -> Result<Tables, ()> {
    match settings {
        Some(settings) => settings.author_tables(file).map_err(drop),
        None => Ok(Tables::file(file)),
    }
}

/// What a preview used, sent back before its values enter the draft.
#[derive(Deserialize)]
pub(crate) struct Pinned {
    pin: String,
    names: Vec<String>,
    #[serde(default)]
    numbers: Vec<Compared>,
}

/// A call number about to enter the draft, and what its preview showed.
#[derive(Deserialize)]
struct Compared {
    number: String,
    /// The profile it came from.
    name: String,
    home: String,
    collection: String,
    /// How many other Instances the preview said have it, or nothing when it did not compare.
    seen: Option<i64>,
}

impl Compared {
    /// The first of `numbers` that more books have now than when its preview was made.
    fn taken_since<'a>(
        numbers: &'a [Self],
        profiles: &std::collections::BTreeMap<String, elzevir_app::call_number::Profile>,
        items: &dyn elzevir_app::items::ItemGridSource,
        instance: InstanceId,
    ) -> Result<Option<&'a str>, elzevir_app::catalog::CatalogReadError> {
        let (compared, probes): (Vec<_>, Vec<_>) = numbers
            .iter()
            .filter_map(|row| {
                let area = profiles.get(&row.name)?.shelf;
                let probe = shelf_probe(area, &row.number, &row.home, &row.collection).ok()?;
                Some(((row, row.seen?), probe))
            })
            .unzip();
        let found = items.shelf_matches(instance, &probes)?;
        Ok(compared
            .into_iter()
            .zip(found)
            .find(|((_, seen), hits)| hits.iter().map(|hit| hit.count).sum::<i64>() > *seen)
            .map(|((row, _), _)| row.number.as_str()))
    }
}

/// Whether a preview still matches the saved profiles, the selected table sections and what
/// it said about other books with the same number. A change after the preview refuses the
/// apply; it never changes saved Items.
pub(crate) async fn current(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Pinned>,
) -> Response {
    use serde_json::json;
    if let Err(status) = authorize(&state, &headers) {
        return status.into_response();
    }
    if body.pin.len() > 64
        || body.names.len() > 32
        || body.names.iter().any(|n| n.len() > 256)
        || body.numbers.len() > MAX_ROWS
        || body.numbers.iter().any(|row| {
            row.number.len() > 1024
                || row.name.len() > 256
                || row.home.len() > 20
                || row.collection.len() > 20
        })
    {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let Some(store) = state.catalog_settings.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let table = state.inner.config.author_table.clone();
    let items = Arc::clone(&state.inner.staff_ports.items);
    let texts = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let profiles = store.profiles().map_err(drop)?;
        let tables = author_tables(Some(&*store), table)?;
        let names = body.names.iter().map(String::as_str).collect();
        if tables
            .pin(&profiles, &names)
            .is_none_or(|pin| pin != body.pin)
        {
            return Ok::<_, ()>(Some(texts.inner.i18n.get("call-preview-stale")));
        }
        let taken = Compared::taken_since(&body.numbers, &profiles, &*items, InstanceId(id))
            .map_err(drop)?;
        let say = |number| {
            texts
                .inner
                .i18n
                .get_with("call-preview-taken", "number", number)
        };
        Ok(taken.map(say))
    })
    .await;
    match read {
        Ok(Ok(None)) => Json(json!({"current":true})).into_response(),
        Ok(Ok(Some(message))) => Json(json!({"current":false,"message":message})).into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::items::RowProblem;
    use elzevir_web_templates::I18n;

    #[test]
    fn the_grid_columns_are_the_batch_names() {
        // The script sends each cell under its column's name; TypedRow must read it.
        let cells: serde_json::Map<String, serde_json::Value> = super::COLUMNS
            .iter()
            .map(|column| (column.name.to_owned(), "x".into()))
            .collect();
        let row: elzevir_app::items::TypedRow = serde_json::from_value(cells.into()).unwrap();
        assert_eq!(row.barcode, "x");
        assert_eq!(row.price, "x");
        assert_eq!(row.replacement_price.as_deref(), Some("x"));
        assert_eq!(row.holding_branch, "x");
        assert_eq!(row.copy_number, "x");
        let t = I18n::english().unwrap();
        for column in super::COLUMNS {
            assert!(t.has(column.label_key), "{}", column.name);
        }
    }

    #[test]
    fn what_is_said_of_a_cutter_reads_in_both_languages() {
        use elzevir_app::call_number::{EntrySource, Reasons, Recorded};
        use elzevir_domain::lc_cutter::LcSource;
        let mut seen = std::collections::BTreeSet::new();
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let mut reasons = Reasons {
                source: EntrySource::Main,
                form: None,
                article: None,
                title: None,
                language: None,
                translator: None,
                biography: None,
                criticism: None,
                event: None,
                cutter: None,
                recorded: None,
            };
            for source in [LcSource::Table, LcSource::Between, LcSource::Numeral] {
                reasons.cutter = Some(source);
                assert!(seen.insert(super::why(&t, &reasons)), "{source:?}");
            }
            let book = || ".C66 2020".to_owned();
            for recorded in [
                Recorded::Used(book()),
                Recorded::Other(book()),
                Recorded::Unread(book()),
            ] {
                reasons.recorded = Some(recorded);
                let text = super::why(&t, &reasons);
                assert!(text.contains(".C66 2020"), "{text}");
                assert!(seen.insert(text));
            }
        }
    }

    #[test]
    fn every_reason_of_a_preview_reads_in_both_languages() {
        use elzevir_app::call_number::{Article, EntrySource, Form, Reasons, TitleUsed};
        let portuguese = I18n::portuguese().unwrap();
        for t in [I18n::english().unwrap(), portuguese] {
            let said = |source, form, article| {
                let reasons = Reasons {
                    source,
                    form,
                    article,
                    title: None,
                    language: None,
                    translator: None,
                    biography: None,
                    criticism: None,
                    event: None,
                    cutter: None,
                    recorded: None,
                };
                super::why(&t, &reasons)
            };
            let mut seen = std::collections::BTreeSet::new();
            for source in [
                EntrySource::Main,
                EntrySource::Subject,
                EntrySource::NoMain,
                EntrySource::Compiled,
                EntrySource::ProfileTitle,
                EntrySource::ChosenTitle,
                EntrySource::ChosenAgent,
                EntrySource::Local,
            ] {
                assert!(seen.insert(said(source, None, None)), "{source:?}");
            }
            for form in [
                Form::Whole,
                Form::Element,
                Form::Unstructured,
                Form::Surname,
                Form::FirstWord,
            ] {
                let text = said(EntrySource::Main, Some(form), None);
                assert!(seen.insert(text), "{form:?}");
            }
            for article in [Article::Skipped("Os".into()), Article::Unsure("Os".into())] {
                let text = said(EntrySource::Main, None, Some(article));
                assert!(text.contains("Os"), "{text}");
                assert!(seen.insert(text));
            }
            for (article, title) in [
                (None, TitleUsed::Uniform("Título um".into())),
                (None, TitleUsed::Work("Título um".into())),
                (None, TitleUsed::Typed("Título um".into())),
                (
                    Some(Article::Unsure("The".into())),
                    TitleUsed::Uniform("Título um".into()),
                ),
            ] {
                let text = super::why(
                    &t,
                    &Reasons {
                        source: EntrySource::NoMain,
                        form: None,
                        article,
                        title: Some(title),
                        language: None,
                        translator: None,
                        biography: None,
                        criticism: None,
                        event: None,
                        cutter: None,
                        recorded: None,
                    },
                );
                assert!(text.contains("“Título um”"), "{text}");
                assert!(seen.insert(text));
            }
            assert!(!seen.iter().any(|text| text.contains("call-why")));
        }
    }

    #[test]
    fn what_is_said_about_a_translation_reads_in_both_languages() {
        use elzevir_app::call_number::{LanguageUsed, TranslationIssue};
        for (t, french) in [
            (I18n::english().unwrap(), "French"),
            (I18n::portuguese().unwrap(), "francês"),
        ] {
            let marked = LanguageUsed::Marked {
                code: "fre".into(),
                letters: "Fr".into(),
            };
            let several = TranslationIssue::Several(vec!["fre".into(), "eng".into()]);
            let said = [
                super::about_language(&t, &marked),
                super::no_language(&t, &several),
                super::no_language(&t, &TranslationIssue::NoLetters("fre".into())),
                super::about_language(&t, &LanguageUsed::Typed("Fr".into())),
                super::about_language(&t, &LanguageUsed::LeftOut),
                super::about_language(&t, &LanguageUsed::Unsaid),
                super::no_language(&t, &TranslationIssue::NoLanguage),
                super::no_language(&t, &TranslationIssue::Typed),
            ];
            for text in &said[..3] {
                assert!(
                    text.to_lowercase().contains(&french.to_lowercase()),
                    "{text}"
                );
            }
            assert!(said[0].contains("Fr ") && said[3].contains("Fr"));
            let distinct: std::collections::BTreeSet<&String> = said.iter().collect();
            assert_eq!(distinct.len(), said.len());
            assert!(!said.iter().any(|text| text.contains("call-")), "{said:?}");
        }
    }

    #[test]
    fn what_is_said_about_a_biography_reads_in_both_languages() {
        use elzevir_app::call_number::BiographyUsed;
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let subject = |writer: Option<&str>| BiographyUsed::Subject {
                person: "Souza, Ana".into(),
                writer: writer.map(str::to_owned),
            };
            let people = vec!["Souza, Ana".to_owned(), "Lima, Rui".to_owned()];
            let said = [
                subject(Some("Braga, Eva")),
                BiographyUsed::Several(people),
                BiographyUsed::Own,
                BiographyUsed::NoPerson,
            ]
            .map(|used| super::about_biography(&t, &used).unwrap());
            assert!(said[0].contains("Braga, Eva"), "{said:?}");
            assert!(said[1].contains("Souza, Ana; Lima, Rui"), "{said:?}");
            let distinct: std::collections::BTreeSet<&String> = said.iter().collect();
            assert_eq!(distinct.len(), said.len());
            assert!(!said.iter().any(|text| text.contains("call-")), "{said:?}");
            assert_eq!(super::about_biography(&t, &subject(None)), None);
        }
    }

    #[test]
    fn what_is_said_about_criticism_reads_in_both_languages() {
        use elzevir_app::call_number::CriticismUsed;
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let author = |critic: Option<&str>| CriticismUsed::Author {
                person: "Souza, Ana".into(),
                critic: critic.map(str::to_owned),
            };
            let people = vec!["Souza, Ana".to_owned(), "Lima, Rui".to_owned()];
            let said = [
                author(Some("Braga, Eva")),
                CriticismUsed::Several(people),
                author(None),
                CriticismUsed::NoPerson,
            ]
            .map(|used| super::about_criticism(&t, &used));
            assert!(said[0].contains("Braga, Eva"), "{said:?}");
            assert!(said[1].contains("Souza, Ana; Lima, Rui"), "{said:?}");
            let distinct: std::collections::BTreeSet<&String> = said.iter().collect();
            assert_eq!(distinct.len(), said.len());
            assert!(!said.iter().any(|text| text.contains("call-")), "{said:?}");
        }
    }

    #[test]
    fn what_is_said_about_an_event_reads_in_both_languages() {
        use elzevir_app::call_number::EventUsed;
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let year = super::about_event(&t, &EventUsed::Year("2013".into()));
            assert!(year.contains("2013"), "{year}");
            let none = super::about_event(&t, &EventUsed::NoYear);
            assert!(!year.contains("call-") && !none.contains("call-"), "{none}");
            assert_ne!(year, none);
        }
    }

    #[test]
    fn the_translator_is_named_in_both_languages() {
        use elzevir_app::call_number::{EntrySource, Reasons, TranslatorUsed};
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let said = |translator| {
                let reasons = Reasons {
                    source: EntrySource::Main,
                    form: None,
                    article: None,
                    title: None,
                    language: None,
                    translator,
                    biography: None,
                    criticism: None,
                    event: None,
                    cutter: None,
                    recorded: None,
                };
                super::why(&t, &reasons)
            };
            let marked = said(Some(TranslatorUsed::Marked {
                heading: "Lemos, Rui".into(),
                letters: "le".into(),
            }));
            assert!(
                marked.contains(" le ") && marked.contains("Lemos, Rui"),
                "{marked}"
            );
            let missing = said(Some(TranslatorUsed::Missing));
            assert!(missing.len() > said(None).len() && missing != marked);
            assert!(!missing.contains("call-") && !marked.contains("call-"));
        }
    }

    #[test]
    fn every_refused_entry_says_its_reason_in_both_languages() {
        use elzevir_app::call_number::EntryIssue;
        let portuguese = I18n::portuguese().unwrap();
        for t in [I18n::english().unwrap(), portuguese] {
            let mut seen = std::collections::BTreeSet::new();
            for issue in [
                EntryIssue::Gone,
                EntryIssue::Several,
                EntryIssue::Local,
                EntryIssue::TypedTitle,
                EntryIssue::Heading,
                EntryIssue::Uniform,
            ] {
                assert!(seen.insert(super::no_entry(&t, &issue)), "{issue:?}");
            }
            let long = "é".repeat(200);
            for issue in [
                EntryIssue::NoLetter(long.clone()),
                EntryIssue::NoRow(long.clone()),
                EntryIssue::NoMark(long.clone()),
            ] {
                let text = super::no_entry(&t, &issue);
                assert!(text.contains(&format!("{}…", "é".repeat(80))), "{text}");
                assert!(!text.contains(&"é".repeat(81)), "{text}");
                assert!(seen.insert(text));
            }
            assert!(!seen.iter().any(|text| text.contains("call-entry")));
        }
    }

    #[test]
    fn every_refused_cell_has_a_message() {
        let t = I18n::english().unwrap();
        for problem in [
            RowProblem::Required,
            RowProblem::Price,
            RowProblem::UnknownBranch,
            RowProblem::UnknownPolicy,
            RowProblem::NotInBranch,
            RowProblem::BarcodeTaken,
            RowProblem::InventoryNumberTaken,
            RowProblem::InventoryNumberShared,
            RowProblem::UnknownItem,
            RowProblem::InCourse,
            RowProblem::TakenSomewhere,
        ] {
            assert!(t.has(problem.message_key()), "{problem:?}");
        }
        assert!(t.has("edit-error-class"));
    }
}
