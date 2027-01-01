// SPDX-License-Identifier: GPL-3.0-or-later
//! Static assets compiled into the binary (see `assets/README.md`).

use axum::Router;
use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::AppState;

const STYLESHEET: &str = include_str!("../assets/elzevir.css");
const CATALOG_SCRIPT: &str = include_str!("../assets/elzevir-catalog.js");
const ADVANCED_SCRIPT: &str = include_str!("../assets/elzevir-advanced.js");
const PAGES_SCRIPT: &str = include_str!("../assets/elzevir-pages.js");
const MARKDOWN_SCRIPT: &str = include_str!("../assets/elzevir-markdown.js");
const IMPORT_SCRIPT: &str = include_str!("../assets/elzevir-import.js");
const ICONS: &str = include_str!("../assets/elzevir-icons.svg");
const MARK: &str = include_str!("../assets/elzevir-mark.svg");
const ICON: &str = include_str!("../assets/elzevir-icon.svg");
const SEARCHING_CRAB: &str = include_str!("../assets/elzevir-searching-crab.svg");
const THEME_SCRIPT: &str = include_str!("../assets/elzevir-theme.js");
const STAFF_SCRIPT: &str = include_str!("../assets/elzevir-staff.js");
const ASSISTANT_SCRIPT: &str = include_str!("../assets/elzevir-assistant.js");
const OPAC_SCRIPT: &str = include_str!("../assets/elzevir-opac.js");
const HTMX: &str = include_str!("../assets/htmx-2.0.10.min.js");
/// The drawings of the OPAC backgrounds, two masks each
/// (docs/specs/interface/appearance.md, item 15).
const BACKDROPS: [(&str, &str); 22] = [
    (
        "waves-a.svg",
        include_str!("../assets/backdrops/waves-a.svg"),
    ),
    (
        "waves-b.svg",
        include_str!("../assets/backdrops/waves-b.svg"),
    ),
    (
        "shelf-a.svg",
        include_str!("../assets/backdrops/shelf-a.svg"),
    ),
    (
        "shelf-b.svg",
        include_str!("../assets/backdrops/shelf-b.svg"),
    ),
    (
        "reading-a.svg",
        include_str!("../assets/backdrops/reading-a.svg"),
    ),
    (
        "reading-b.svg",
        include_str!("../assets/backdrops/reading-b.svg"),
    ),
    (
        "letters-a.svg",
        include_str!("../assets/backdrops/letters-a.svg"),
    ),
    (
        "letters-b.svg",
        include_str!("../assets/backdrops/letters-b.svg"),
    ),
    (
        "leaves-a.svg",
        include_str!("../assets/backdrops/leaves-a.svg"),
    ),
    (
        "leaves-b.svg",
        include_str!("../assets/backdrops/leaves-b.svg"),
    ),
    (
        "stars-a.svg",
        include_str!("../assets/backdrops/stars-a.svg"),
    ),
    (
        "stars-b.svg",
        include_str!("../assets/backdrops/stars-b.svg"),
    ),
    (
        "hills-a.svg",
        include_str!("../assets/backdrops/hills-a.svg"),
    ),
    (
        "hills-b.svg",
        include_str!("../assets/backdrops/hills-b.svg"),
    ),
    (
        "tiles-a.svg",
        include_str!("../assets/backdrops/tiles-a.svg"),
    ),
    (
        "tiles-b.svg",
        include_str!("../assets/backdrops/tiles-b.svg"),
    ),
    (
        "contours-a.svg",
        include_str!("../assets/backdrops/contours-a.svg"),
    ),
    (
        "contours-b.svg",
        include_str!("../assets/backdrops/contours-b.svg"),
    ),
    (
        "aurora-a.svg",
        include_str!("../assets/backdrops/aurora-a.svg"),
    ),
    (
        "aurora-b.svg",
        include_str!("../assets/backdrops/aurora-b.svg"),
    ),
    (
        "confetti-a.svg",
        include_str!("../assets/backdrops/confetti-a.svg"),
    ),
    (
        "confetti-b.svg",
        include_str!("../assets/backdrops/confetti-b.svg"),
    ),
];
/// The library of the block editor of reports, with its style sheet, its images and its
/// license (docs/specs/operations/reports.md, "Block editor", items 1 to 3).
const BLOCKLY: [(&str, &str, &[u8]); 7] = [
    (
        "blockly-13.5.1.min.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/blockly/blockly-13.5.1.min.js"),
    ),
    (
        "blockly.css",
        "text/css; charset=utf-8",
        include_bytes!("../assets/blockly/blockly.css"),
    ),
    (
        "dropdown-arrow.svg",
        "image/svg+xml; charset=utf-8",
        include_bytes!("../assets/blockly/dropdown-arrow.svg"),
    ),
    (
        "sprites.svg",
        "image/svg+xml; charset=utf-8",
        include_bytes!("../assets/blockly/sprites.svg"),
    ),
    (
        "handclosed.cur",
        "image/vnd.microsoft.icon",
        include_bytes!("../assets/blockly/handclosed.cur"),
    ),
    (
        "handdelete.cur",
        "image/vnd.microsoft.icon",
        include_bytes!("../assets/blockly/handdelete.cur"),
    ),
    (
        "LICENSE",
        "text/plain; charset=utf-8",
        include_bytes!("../assets/blockly/LICENSE"),
    ),
];
const CACHE: &str = "public, max-age=3600";

pub(crate) async fn stylesheet() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        STYLESHEET,
    )
}

pub(crate) async fn htmx() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        HTMX,
    )
}

pub(crate) async fn catalog_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        CATALOG_SCRIPT,
    )
}

pub(crate) async fn capture_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-capture.js"),
    )
}

/// Makes photographs small enough to be sent (ai-proposals.md, "Photographs from a phone").
pub(crate) async fn photos_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-photos.js"),
    )
}

pub(crate) async fn advanced_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        ADVANCED_SCRIPT,
    )
}

/// The page editor's script (page-builder.md, item 26).
pub(crate) async fn pages_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        PAGES_SCRIPT,
    )
}

/// The Markdown bar's script (page-builder.md, item 23).
pub(crate) async fn markdown_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        MARKDOWN_SCRIPT,
    )
}

pub(crate) async fn report_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-reports.js"),
    )
}

/// The set-up of the block editor of reports (docs/specs/operations/reports.md, "Block
/// editor", item 2).
pub(crate) async fn report_blocks_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-report-blocks.js"),
    )
}

/// The blocks of a report and their way to a definition and back
/// (docs/specs/operations/reports.md, "Blocks of a report").
pub(crate) async fn report_editor_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-report-editor.js"),
    )
}

/// The page of the block editor (docs/specs/operations/reports.md, "Page of the block editor").
pub(crate) async fn report_page_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-report-page.js"),
    )
}

/// What animates the crossing between a patron and the catalog, for the staff pages alone.
pub(crate) async fn crossing_style() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-crossing.css"),
    )
}

/// The style of the page and of the lists the editor opens.
pub(crate) async fn report_editor_style() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-report-editor.css"),
    )
}

/// The sequence of a pile of books (pile-cataloging.md).
pub(crate) async fn pile_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-pile.js"),
    )
}

/// The previous and the next result of the staff catalog (docs/specs/catalog/listing.md,
/// items 51 to 55).
pub(crate) async fn walk_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-walk.js"),
    )
}

/// The suggestions of the top bar (docs/specs/interface/bar-suggestions.md).
pub(crate) async fn suggest_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-suggest.js"),
    )
}

/// What is picked in the list of Items (items-as-a-list.md, item 10).
pub(crate) async fn items_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-items.js"),
    )
}

/// The sounds of the desk (docs/specs/interface/account-preferences.md, items 25 and 26).
pub(crate) async fn sound_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-sound.js"),
    )
}

/// The readings of a live inventory (inventory.md, section 6).
pub(crate) async fn shelf_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-shelf.js"),
    )
}

/// The camera of the phone on the staff pages (docs/specs/interface/camera.md).
pub(crate) async fn camera_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-camera.js"),
    )
}

/// The canvas cords, shared by the staff listing and the OPAC record
/// (docs/specs/opac/search-and-record.md, item 21).
pub(crate) async fn cords_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-cords.js"),
    )
}

/// Receiving serial issues by their covers (docs/specs/serials/receiving.md, items 38 to 42).
pub(crate) async fn covers_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-covers.js"),
    )
}

/// The keyboard of a relation map (docs/specs/interface/relation-map.md, item 7).
pub(crate) async fn relations_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-relations.js"),
    )
}

/// Finding a field in a long record form (docs/specs/catalog/editing.md, items 64 to 68).
pub(crate) async fn form_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-form.js"),
    )
}

/// Finding a field in a long record form (docs/specs/catalog/editing.md, items 64 to 68).
pub(crate) async fn lens_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-lens.js"),
    )
}

/// The catalog card dialog (docs/specs/catalog/catalog-card.md, items 1 to 3).
pub(crate) async fn card_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-card.js"),
    )
}

/// The notice that offers to undo a save (docs/specs/catalog/undo.md, items 24 to 26).
pub(crate) async fn undo_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-undo.js"),
    )
}

/// Changing one property in many records (docs/specs/catalog/record-batches.md, items 28 to
/// 33).
pub(crate) async fn record_batch_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-record-batch.js"),
    )
}

/// Adding to the library's lists from the catalog (docs/specs/opac/lists.md, item 10).
pub(crate) async fn library_lists_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-library-lists.js"),
    )
}

/// The sheet form's live preview (docs/specs/catalog/labels.md, item 23).
pub(crate) async fn print_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-print.js"),
    )
}

/// A self-service station (docs/specs/circulation/self-service.md, items 13 and 14).
pub(crate) async fn station_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-station.js"),
    )
}

/// The label design editor's live preview and element moves (docs/specs/catalog/labels.md,
/// item 49).
pub(crate) async fn label_design_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-label-design.js"),
    )
}

/// The card design editor's live preview and element moves
/// (docs/specs/circulation/patron-cards.md, item 26).
pub(crate) async fn card_design_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/elzevir-card-design.js"),
    )
}

pub(crate) async fn import_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        IMPORT_SCRIPT,
    )
}

pub(crate) async fn icons() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        ICONS,
    )
}

pub(crate) async fn mark() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        MARK,
    )
}

/// The icon of the program, on the browser tab while the library has none of its own
/// (docs/specs/interface/appearance.md, item 19).
pub(crate) async fn icon() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        ICON,
    )
}

/// The crab with a magnifying glass on the pages that say nothing was found
/// (docs/specs/opac/search-and-record.md, item 8).
pub(crate) async fn searching_crab() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        SEARCHING_CRAB,
    )
}

pub(crate) async fn prefetch_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        include_str!("../assets/prefetch.js"),
    )
}

pub(crate) async fn theme_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        THEME_SCRIPT,
    )
}

pub(crate) async fn staff_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        STAFF_SCRIPT,
    )
}

pub(crate) async fn assistant_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        ASSISTANT_SCRIPT,
    )
}

pub(crate) async fn opac_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        OPAC_SCRIPT,
    )
}

/// `GET /static/backdrops/{file}`: a drawing of an OPAC background
/// (docs/specs/interface/appearance.md, item 15).
pub(crate) async fn backdrop(Path(file): Path<String>) -> Response {
    match BACKDROPS.iter().find(|(name, _)| *name == file) {
        Some((_, drawing)) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
                (header::CACHE_CONTROL, CACHE),
            ],
            *drawing,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /static/blockly/{file}`: a file of the block editor's library
/// (docs/specs/operations/reports.md, "Block editor", item 1).
pub(crate) async fn blockly(Path(file): Path<String>) -> Response {
    match BLOCKLY.iter().find(|(name, ..)| *name == file) {
        Some((_, kind, content)) => (
            [
                (header::CONTENT_TYPE, *kind),
                (header::CACHE_CONTROL, CACHE),
            ],
            *content,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The stylesheet, scripts and images, all served from the binary.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/static/elzevir.css", get(stylesheet))
        .route("/static/elzevir-crossing.css", get(crossing_style))
        .route("/static/htmx.min.js", get(htmx))
        .route("/static/elzevir-catalog.js", get(catalog_script))
        .route("/static/elzevir-cords.js", get(cords_script))
        .route("/static/elzevir-pile.js", get(pile_script))
        .route("/static/elzevir-walk.js", get(walk_script))
        .route("/static/elzevir-shelf.js", get(shelf_script))
        .route("/static/elzevir-camera.js", get(camera_script))
        .route("/static/elzevir-sound.js", get(sound_script))
        .route("/static/elzevir-items.js", get(items_script))
        .route("/static/elzevir-covers.js", get(covers_script))
        .route("/static/elzevir-relations.js", get(relations_script))
        .route("/static/elzevir-form.js", get(form_script))
        .route("/static/elzevir-lens.js", get(lens_script))
        .route("/static/elzevir-advanced.js", get(advanced_script))
        .route("/static/elzevir-pages.js", get(pages_script))
        .route("/static/elzevir-markdown.js", get(markdown_script))
        .route("/static/elzevir-reports.js", get(report_script))
        .route(
            "/static/elzevir-report-blocks.js",
            get(report_blocks_script),
        )
        .route(
            "/static/elzevir-report-editor.js",
            get(report_editor_script),
        )
        .route("/static/elzevir-report-page.js", get(report_page_script))
        .route(
            "/static/elzevir-report-editor.css",
            get(report_editor_style),
        )
        .route("/static/blockly/{file}", get(blockly))
        .route("/static/elzevir-import.js", get(import_script))
        .route("/static/elzevir-card.js", get(card_script))
        .route("/static/elzevir-undo.js", get(undo_script))
        .route("/static/elzevir-record-batch.js", get(record_batch_script))
        .route(
            "/static/elzevir-library-lists.js",
            get(library_lists_script),
        )
        .route("/static/elzevir-print.js", get(print_script))
        .route("/static/elzevir-station.js", get(station_script))
        .route("/static/elzevir-label-design.js", get(label_design_script))
        .route("/static/elzevir-card-design.js", get(card_design_script))
        .route("/static/elzevir-icons.svg", get(icons))
        .route("/static/elzevir-mark.svg", get(mark))
        .route("/static/elzevir-icon.svg", get(icon))
        .route("/static/backdrops/{file}", get(backdrop))
        .route("/static/elzevir-searching-crab.svg", get(searching_crab))
        .route("/static/prefetch.js", get(prefetch_script))
        .route("/static/elzevir-theme.js", get(theme_script))
        .route("/static/elzevir-staff.js", get(staff_script))
        .route("/static/elzevir-suggest.js", get(suggest_script))
        .route("/static/elzevir-assistant.js", get(assistant_script))
        .route("/static/elzevir-opac.js", get(opac_script))
}
