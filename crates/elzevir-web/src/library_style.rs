// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style for the public pages: the sheet they load, the addresses that
//! open them without it, and the page that writes it
//! (docs/specs/interface/library-style.md).

use std::sync::{Arc, PoisonError, RwLock};

use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::appearance::{
    Accent, AppearanceCommand, AppearanceError, AppearanceRefusal, AppearanceSettings,
};
use elzevir_app::library_style::{
    Colors, Faint, LibraryStyle, MAX_STYLE_BYTES, PARTS, Palette, Rgb, StyleBook, StyleCommand,
    StyleId, StyleSource, Takes, Theme, said_contrast,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, LibraryStyleSample, StaffLibraryStyle, StyleFormer, StyleLeftOut, StylePart,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{cookie, current_session, set_cookie};
use crate::{AppState, render};

const PAGE: &str = "/equipe/admin/estilo";
const SHEET: &str = "/library-style.css";

/// The cookie of who reads the public pages without the library's style (item 16). It says
/// that and nothing of the visitor.
const WITHOUT: &str = "elzevir_without_style";

/// How long that is remembered: a year.
const REMEMBERED_SECONDS: u32 = 365 * 24 * 60 * 60;

/// Most bytes of the form: every byte of the style may be sent as three.
const MAX_FORM: usize = MAX_STYLE_BYTES * 3 + 4 * 1024;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(SHEET, get(sheet))
        .route("/sem-estilo", get(without))
        .route("/com-estilo", get(with))
        .route(PAGE, get(form).post(change))
        .route("/equipe/admin/estilo/amostra", get(sample))
        .route("/equipe/admin/estilo/rascunho.css", get(draft_sheet))
        .layer(DefaultBodyLimit::max(MAX_FORM))
}

/// Where the style is kept, and the sheet the pages load.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    book: Option<Arc<dyn StyleBook>>,
    served: Arc<RwLock<Served>>,
}

/// The sheet as it is sent, with the tag that tells one from another.
#[derive(Clone, Default)]
struct Served {
    css: Arc<str>,
    tag: String,
}

impl AppState {
    /// Connects the library's own style, and gives it to the public pages from now on.
    /// Without it the page that writes it answers 404.
    #[must_use]
    pub fn with_library_style(mut self, book: Arc<dyn StyleBook>) -> Self {
        if let Ok(style) = book.style() {
            serve(&self, &style);
        }
        self.library_style.book = Some(book);
        self
    }
}

/// Whether the account writes the style.
pub(crate) fn writes_style(state: &AppState, session: &ActiveSession) -> bool {
    state.library_style.book.is_some()
        && state.appearance.is_some()
        && session.identity.can(Permission::OpacStyle)
}

/// Gives `style` to the public pages from the next request on. The text is read again here,
/// and never kept as the server made it.
fn serve(state: &AppState, style: &LibraryStyle) {
    let served = style.shown.as_ref().and_then(|(id, source)| {
        let css = source.read().css();
        (!css.is_empty()).then(|| Served {
            css: css.into(),
            tag: format!("{}-{}", id.0, env!("CARGO_PKG_VERSION")),
        })
    });
    let address = served
        .as_ref()
        .map(|served| format!("{SHEET}?v={}", served.tag));
    *state
        .library_style
        .served
        .write()
        .unwrap_or_else(PoisonError::into_inner) = served.unwrap_or_default();
    state.texts().set_library_style(address);
}

/// `GET /library-style.css`: the library's style, or an empty one for who reads without it.
///
/// The browser asks again each time, with the tag it has, since the answer changes with the
/// visitor's choice under the same address.
async fn sheet(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let served = if cookie(&headers, WITHOUT).is_some() {
        Served {
            css: "".into(),
            tag: "without".to_owned(),
        }
    } else {
        state
            .library_style
            .served
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    };
    let tag = format!("\"{}\"", served.tag);
    let known = headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == tag.as_bytes());
    let mut response = if known {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        css(&served.css)
    };
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Cookie"));
    if let Ok(tag) = HeaderValue::from_str(&tag) {
        headers.insert(header::ETAG, tag);
    }
    response
}

fn css(text: &str) -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        text.to_owned(),
    )
        .into_response()
}

/// `GET /sem-estilo`: the public pages without the library's style in this browser.
async fn without(State(state): State<AppState>, headers: HeaderMap) -> Response {
    chosen(&state, &headers, REMEMBERED_SECONDS)
}

/// `GET /com-estilo`: back to the library's style.
async fn with(State(state): State<AppState>, headers: HeaderMap) -> Response {
    chosen(&state, &headers, 0)
}

/// Remembers the choice for `seconds`, on the page the visitor was on.
fn chosen(state: &AppState, headers: &HeaderMap, seconds: u32) -> Response {
    let mut response = Redirect::to(&crate::opac_language::page_left(headers)).into_response();
    let secure = if state.inner.config.secure_cookies {
        "; Secure"
    } else {
        ""
    };
    set_cookie(
        &mut response,
        &format!("{WITHOUT}=1; Path=/; HttpOnly; SameSite=Lax; Max-Age={seconds}{secure}"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The ports of the page, for who may write the style.
struct Desk {
    session: ActiveSession,
    book: Arc<dyn StyleBook>,
    settings: Arc<dyn AppearanceSettings>,
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Desk, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(book), Some(settings)) = (state.library_style.book.clone(), state.appearance.clone())
    else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::OpacStyle) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::OpacStyle])));
    }
    Ok(Desk {
        session,
        book,
        settings,
    })
}

/// Reads from the styles kept, off the async runtime.
async fn read<T: Send + 'static>(
    book: &Arc<dyn StyleBook>,
    what: impl FnOnce(&dyn StyleBook) -> Result<T, String> + Send + 'static,
) -> Result<T, Box<Response>> {
    let book = Arc::clone(book);
    match tokio::task::spawn_blocking(move || what(&*book)).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Query string of the page: what the last change did, or the earlier style to open.
#[derive(Deserialize)]
struct PageParams {
    #[serde(default)]
    feito: Option<String>,
    #[serde(default)]
    versao: Option<i64>,
}

/// `GET /equipe/admin/estilo`: the style as it is being written.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let mut typed = None;
    if let Some(id) = params.versao {
        typed = match read(&desk.book, move |book| book.former_style(StyleId(id))).await {
            Ok(Some(source)) => Some(source.as_str().to_owned()),
            Ok(None) => return StatusCode::NOT_FOUND.into_response(),
            Err(response) => return *response,
        };
    }
    let notice = match params.feito.as_deref() {
        Some("previa") => Some("style-previewed"),
        Some("publicado") => Some("style-published"),
        Some("retirado") => Some("style-taken-off"),
        _ if typed.is_some() => Some("style-former-opened"),
        _ => None,
    };
    page(&state, &desk, typed, notice, None).await
}

/// The page with `typed` in its form, or with the style being written, or else the one shown.
async fn page(
    state: &AppState,
    desk: &Desk,
    typed: Option<String>,
    notice: Option<&str>,
    refused: Option<(StatusCode, &str)>,
) -> Response {
    let kept = read(&desk.book, |book| {
        Ok((book.style()?, book.former_styles()?))
    })
    .await;
    let (style, former) = match kept {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let source = typed.unwrap_or_else(|| {
        let written = style.written();
        written.map_or_else(String::new, |source| source.as_str().to_owned())
    });
    let reading = StyleSource::new(&source).unwrap_or_default().read();
    let (left_out, more) = reading.left_out();
    let accent = Accent::from_name(t.brand().accent).unwrap_or_default();
    let zone = &state.inner.config.time_zone;
    let view = StaffLibraryStyle {
        t,
        csrf: &desk.session.csrf,
        row_version: style.row_version,
        shown: style.shown.is_some(),
        left_out: left_out
            .iter()
            .map(|one| StyleLeftOut {
                line: one.line,
                piece: one.piece.clone(),
                why: t.get(&format!("style-why-{}", one.why.key())),
            })
            .collect(),
        more_left_out: (more > 0)
            .then(|| t.get_with("style-left-out-more", "count", &more.to_string())),
        faint: reading
            .faint(&palette(accent))
            .iter()
            .map(|one| faint_text(t, one))
            .collect(),
        sample: format!("{PAGE}/amostra?v={}", style.row_version),
        source,
        parts: parts(t),
        properties: properties(t),
        former: former
            .into_iter()
            .map(|one| {
                let at = one.at.to_zoned(zone.clone());
                let at = crate::patrons::moment_text(t, at.datetime());
                let said = match one.author {
                    Some(author) => {
                        t.get_texts("style-former-by", &[("at", &at), ("who", &author)])
                    }
                    None => at,
                };
                StyleFormer {
                    said,
                    address: format!("{PAGE}?versao={}", one.id.0),
                }
            })
            .collect(),
        notice: notice.map(|key| t.get(key)),
        refused: refused.map(|(_, key)| t.get(key)),
    };
    let status = refused.map_or(StatusCode::OK, |(status, _)| status);
    (status, render(&view)).into_response()
}

/// Why a part would be hard to read, in a sentence.
fn faint_text(t: &I18n, faint: &Faint) -> String {
    let mut place = t.get(&format!("style-in-{}", faint.theme.as_str()));
    if faint.hover {
        place = t.get_with("style-under-pointer", "place", &place);
    }
    match faint.contrast {
        Some(contrast) => {
            let contrast = said_contrast(contrast).replace('.', &t.decimal_separator().to_string());
            t.get_texts(
                "style-faint-line",
                &[
                    ("part", faint.part),
                    ("place", &place),
                    ("contrast", &contrast),
                ],
            )
        }
        None => t.get_texts(
            "style-faint-image",
            &[("part", faint.part), ("place", &place)],
        ),
    }
}

const KINDS: [(Takes, &str, &str); 4] = [
    (
        Takes::Text,
        "style-takes-text",
        "color, font-family, font-size, font-style, font-weight, letter-spacing, line-height, \
         text-align, text-decoration, text-transform",
    ),
    (
        Takes::Ground,
        "style-takes-ground",
        "background-color, background-image, background-position, background-repeat, \
         background-size",
    ),
    (
        Takes::Edge,
        "style-takes-edge",
        "border, border-top, border-right, border-bottom, border-left, border-radius, box-shadow",
    ),
    (
        Takes::Space,
        "style-takes-space",
        "margin, margin-top, margin-bottom, padding, padding-top, padding-right, \
         padding-bottom, padding-left",
    ),
];

fn properties(t: &I18n) -> Vec<(String, &'static str)> {
    KINDS
        .iter()
        .map(|(_, key, names)| (t.get(key), *names))
        .collect()
}

fn parts(t: &I18n) -> Vec<StylePart> {
    PARTS
        .iter()
        .map(|part| StylePart {
            name: part.name,
            is: t.get(&format!("style-part-{}", part.name)),
            takes: KINDS
                .iter()
                .filter(|(kind, _, _)| part.takes.contains(kind))
                .map(|(_, key, _)| t.get(key))
                .collect::<Vec<_>>()
                .join(", "),
        })
        .collect()
}

/// The form as sent.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    csrf: String,
    row_version: i64,
    #[serde(default)]
    source: String,
    action: String,
}

/// `POST /equipe/admin/estilo`: keeps the style to be seen, publishes it, or takes the one
/// shown off the pages.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    if !tokens_match(&desk.session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(source) = StyleSource::new(&fields.source) else {
        let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, "style-error-long"));
        return page(&state, &desk, Some(fields.source), None, refused).await;
    };
    let row_version = fields.row_version;
    let actor = desk.session.identity.id;
    let (command, done) = match fields.action.as_str() {
        "preview" => (
            StyleCommand::Draft {
                source,
                row_version,
            },
            "previa",
        ),
        "publish" => (
            StyleCommand::Publish {
                source,
                row_version,
                author: actor,
                at: crate::patrons::now(&state).timestamp(),
            },
            "publicado",
        ),
        "take-off" => (StyleCommand::TakeOff { row_version }, "retirado"),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let writer = Arc::clone(&desk.settings);
    let book = Arc::clone(&desk.book);
    let result = tokio::task::spawn_blocking(move || {
        writer.change(actor, AppearanceCommand::Style(command))?;
        book.style().map_err(AppearanceError::Unavailable)
    })
    .await
    .unwrap_or_else(|error| Err(AppearanceError::Unavailable(error.to_string())));
    match result {
        Ok(style) => {
            serve(&state, &style);
            Redirect::to(&format!("{PAGE}?feito={done}")).into_response()
        }
        Err(AppearanceError::Refused(AppearanceRefusal::Stale)) => {
            // The form comes back over the version of now, so sending it again replaces it.
            let refused = Some((StatusCode::CONFLICT, "style-error-stale"));
            page(&state, &desk, Some(fields.source), None, refused).await
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Query string of the sample. Its `v` only makes a new address after each change.
#[derive(Deserialize)]
struct SampleParams {
    #[serde(default)]
    tema: String,
}

/// `GET /equipe/admin/estilo/amostra`: every part of the pages, with invented texts.
async fn sample(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SampleParams>,
) -> Response {
    if let Err(response) = open(&state, &headers) {
        return *response;
    }
    let theme = if params.tema == Theme::Dark.as_str() {
        Theme::Dark
    } else {
        Theme::Light
    };
    let mut response = render(&LibraryStyleSample {
        t: &state.inner.i18n,
        theme: theme.as_str(),
        sheet: format!("{PAGE}/rascunho.css"),
    });
    crate::contents::framed_by_own_pages(&mut response);
    response
}

/// `GET /equipe/admin/estilo/rascunho.css`: the style being written, or else the one shown.
async fn draft_sheet(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let desk = match open(&state, &headers) {
        Ok(desk) => desk,
        Err(response) => return *response,
    };
    let style = match read(&desk.book, |book| book.style()).await {
        Ok(style) => style,
        Err(response) => return *response,
    };
    let sheet = style.written().map(|source| source.read().css());
    let mut response = css(&sheet.unwrap_or_default());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The colors of the pages under `accent`, as `elzevir.css` has them; a test compares.
const fn palette(accent: Accent) -> Palette {
    let (light, dark) = match accent {
        Accent::Teal => (0x0011_5e59, 0x005e_ead4),
        Accent::Blue => (0x001d_4ed8, 0x0093_c5fd),
        Accent::Indigo => (0x0043_38ca, 0x00a5_b4fc),
        Accent::Violet => (0x006d_28d9, 0x00c4_b5fd),
        Accent::Rose => (0x00be_123c, 0x00fd_a4af),
        Accent::Orange => (0x00c2_410c, 0x00fd_ba74),
        Accent::Amber => (0x0092_400e, 0x00fc_d34d),
        Accent::Green => (0x0015_803d, 0x0086_efac),
        Accent::Graphite => (0x0033_4155, 0x00cb_d5e1),
    };
    Palette {
        light: Colors {
            text: rgb(0x000f_172a),
            muted: rgb(0x0064_748b),
            accent: rgb(light),
            surface: rgb(0x00ff_ffff),
            page: rgb(0x00f8_fafc),
        },
        dark: Colors {
            text: rgb(0x00e6_e9ef),
            muted: rgb(0x00a3_abba),
            accent: rgb(dark),
            surface: rgb(0x0012_1c2d),
            page: rgb(0x000b_1120),
        },
    }
}

const fn rgb(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();
    Rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use elzevir_app::library_style::{Style, Why};

    use super::*;

    const CSS: &str = include_str!("../assets/elzevir.css");

    /// The value of `token` in the first rule of the stylesheet that starts with `selector`.
    fn token(selector: &str, token: &str) -> String {
        let (_, rule) = CSS.split_once(&format!("\n{selector} {{")).unwrap();
        let (body, _) = rule.split_once('}').unwrap();
        let (_, value) = body.split_once(&format!("{token}: ")).unwrap();
        value.split(';').next().unwrap().to_owned()
    }

    #[test]
    fn the_colors_compared_are_those_of_the_pages() {
        let hex = |color: Rgb| format!("#{:02x}{:02x}{:02x}", color.0, color.1, color.2);
        for accent in Accent::ALL {
            let palette = palette(accent);
            let name = accent.as_str();
            let dark = format!(
                ":root[data-theme=\"dark\"] [data-accent=\"{name}\"], \
                 :root[data-theme=\"dark\"][data-accent=\"{name}\"]"
            );
            for (colors, root, own) in [
                (palette.light, ":root", format!("[data-accent=\"{name}\"]")),
                (palette.dark, ":root[data-theme=\"dark\"]", dark),
            ] {
                assert_eq!(hex(colors.accent), token(&own, "--elzevir-color-primary"));
                for (color, name) in [
                    (colors.text, "--elzevir-color-text"),
                    (colors.muted, "--elzevir-color-muted"),
                    (colors.surface, "--elzevir-color-surface"),
                    (colors.page, "--elzevir-color-page"),
                ] {
                    assert_eq!(hex(color), token(root, name), "{name}");
                }
            }
        }
    }

    #[test]
    fn every_part_is_and_reason_is_explained_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for part in parts(&t) {
                assert!(!part.is.starts_with("style-part-"), "{}", part.name);
                assert!(!part.takes.is_empty() && !part.takes.contains("style-takes"));
            }
            for why in Why::ALL {
                let key = format!("style-why-{}", why.key());
                assert_ne!(t.get(&key), key);
            }
        }
        // What the table of the page lists is what the style takes.
        for (takes, _, names) in KINDS {
            let part = PARTS
                .iter()
                .find(|part| part.takes.contains(&takes))
                .unwrap();
            for property in names.split(", ") {
                let style = Style::read(&format!("{} {{ {property}: 1 }}", part.name));
                let (left, _) = style.as_ref().unwrap().left_out();
                assert!(left.iter().all(|one| one.why == Why::Value), "{property}");
            }
        }
    }
}
