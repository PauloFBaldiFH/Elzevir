// SPDX-License-Identifier: GPL-3.0-or-later
//! Static assets compiled into the binary (see `assets/README.md`).

use axum::http::header;
use axum::response::IntoResponse;

const STYLESHEET: &str = include_str!("../assets/elzevir.css");
const CATALOG_SCRIPT: &str = include_str!("../assets/elzevir-catalog.js");
const ADVANCED_SCRIPT: &str = include_str!("../assets/elzevir-advanced.js");
const PAGES_SCRIPT: &str = include_str!("../assets/elzevir-pages.js");
const MARKDOWN_SCRIPT: &str = include_str!("../assets/elzevir-markdown.js");
const IMPORT_SCRIPT: &str = include_str!("../assets/elzevir-import.js");
const ICONS: &str = include_str!("../assets/elzevir-icons.svg");
const MARK: &str = include_str!("../assets/elzevir-mark.svg");
const WELCOME_CRAB: &str = include_str!("../assets/elzevir-welcome-crab.svg");
const THEME_SCRIPT: &str = include_str!("../assets/elzevir-theme.js");
const STAFF_SCRIPT: &str = include_str!("../assets/elzevir-staff.js");
const OPAC_SCRIPT: &str = include_str!("../assets/elzevir-opac.js");
const HTMX: &str = include_str!("../assets/htmx-2.0.10.min.js");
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

/// The librarian crab that greets the staff on the sign-in page
/// (docs/specs/interface/appearance.md, item 14).
pub(crate) async fn welcome_crab() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        WELCOME_CRAB,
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

pub(crate) async fn opac_script() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE),
        ],
        OPAC_SCRIPT,
    )
}
