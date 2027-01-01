// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo and accent: the staff page that sets them and the brand every
//! page shows (docs/specs/interface/appearance.md, items 1 to 7). The background and the
//! browser icon of the same page are in `appearance_images`.

use std::sync::Arc;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::appearance::{
    Accent, Appearance, AppearanceCommand, AppearanceError, AppearanceRefusal, AppearanceSettings,
    LibraryName, LogoImage, MAX_LOGO_BYTES, NameError,
};
use elzevir_app::carousel::HomeCarousel;
use elzevir_app::content_images::{ImageBytes, ImageError, ImageId};
use elzevir_app::staff::Permission;
use elzevir_domain::written_forms::WrittenForms;
use elzevir_web_templates::{
    Brand, ContentChoice, DiscoveryGroup, LanguagesOffered, StaffAppearance,
};
use serde::Deserialize;

use crate::content_media::{Sent, sent};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, appearance_images, render};

/// Most bytes of a logo upload: the image and the form around it.
pub(crate) const MAX_LOGO_UPLOAD: usize = MAX_LOGO_BYTES + 64 * 1024;

const PAGE: &str = "/equipe/admin/aparencia";

/// The appearance page, its logo, its background and the browser icon.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/aparencia", get(form).post(save))
        .route(
            "/equipe/admin/aparencia/logo",
            post(send_logo).layer(DefaultBodyLimit::max(MAX_LOGO_UPLOAD)),
        )
        .route("/equipe/admin/aparencia/logo/remover", post(remove_logo))
        .route(
            "/equipe/admin/aparencia/fundo",
            post(appearance_images::choose_background),
        )
        .route(
            "/equipe/admin/aparencia/fundo/imagem",
            post(appearance_images::send_background).layer(DefaultBodyLimit::max(
                appearance_images::MAX_BACKGROUND_UPLOAD,
            )),
        )
        .route(
            "/equipe/admin/aparencia/fundo/imagem/remover",
            post(appearance_images::remove_background),
        )
        .route(
            "/equipe/admin/aparencia/icone",
            post(appearance_images::send_icon)
                .layer(DefaultBodyLimit::max(appearance_images::MAX_ICON_UPLOAD)),
        )
        .route(
            "/equipe/admin/aparencia/icone/remover",
            post(appearance_images::remove_icon),
        )
}

/// What the pages show of `appearance` (item 2).
pub(crate) fn brand(appearance: &Appearance) -> Brand {
    let own = appearance.background.shown_image();
    Brand {
        name: appearance
            .name
            .as_ref()
            .map(|name| name.as_str().to_owned()),
        logo: appearance.logo.map(ImageId::url),
        accent: appearance.accent.as_str(),
        icon: appearance.icon.map(ImageId::url),
        backdrop: if own.is_some() {
            appearance_images::OWN
        } else {
            appearance.background.drawing.as_str()
        },
        sheet: own.is_some() || appearance.background.drawing.needs_sheet(),
        backdrop_image: own.map(ImageId::url),
    }
}

impl AppState {
    /// Connects the library's appearance (docs/specs/interface/appearance.md) and shows it
    /// on every page from now on. Without it the pages show Elzevir's brand and the
    /// appearance page answers 404.
    #[must_use]
    pub fn with_appearance(mut self, appearance: Arc<dyn AppearanceSettings>) -> Self {
        refresh(&self, &*appearance);
        self.appearance = Some(appearance);
        self
    }
}

/// Reads the stored appearance into the brand every page shows (item 7). When it cannot
/// be read, the pages keep the brand they had: Elzevir's, at start.
pub(crate) fn refresh(state: &AppState, settings: &dyn AppearanceSettings) {
    if let Ok(appearance) = settings.appearance() {
        shown(state, &appearance);
    }
}

/// Shows `appearance` on every page from now on: the brand, the home carousel
/// (cover-carousel.md, item 16) and the languages (language.md, item 15).
fn shown(state: &AppState, appearance: &Appearance) {
    state.inner.i18n.set_brand(brand(appearance));
    state.show_forms(appearance.forms);
    state.inner.i18n.set_discovery(appearance.discovery.clone());
    state.inner.carousel.set_home(appearance.carousel);
    state.open_full_text(&appearance.full_text);
    state.lead_elsewhere(&appearance.elsewhere);
    state.offer_languages(appearance.languages.clone(), appearance.language_selector);
}

/// The signed-in administrator and the settings, or the answer that ends the request
/// (item 6).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn AppearanceSettings>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(settings) = state.appearance.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::OpacAppearance) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::OpacAppearance,
        ])));
    }
    Ok((session, settings))
}

const fn accent_key(accent: Accent) -> &'static str {
    match accent {
        Accent::Teal => "appearance-accent-teal",
        Accent::Blue => "appearance-accent-blue",
        Accent::Indigo => "appearance-accent-indigo",
        Accent::Violet => "appearance-accent-violet",
        Accent::Rose => "appearance-accent-rose",
        Accent::Orange => "appearance-accent-orange",
        Accent::Amber => "appearance-accent-amber",
        Accent::Green => "appearance-accent-green",
        Accent::Graphite => "appearance-accent-graphite",
    }
}

const fn refusal_key(refusal: AppearanceRefusal) -> &'static str {
    match refusal {
        AppearanceRefusal::Stale => "appearance-error-stale",
        AppearanceRefusal::ImagesFull => "appearance-error-images-full",
        AppearanceRefusal::NoBackgroundImage => "appearance-error-background-none",
        AppearanceRefusal::UnknownList(_) => "appearance-carousel-error-list",
    }
}

/// What the form shows: the stored appearance, or what was typed over it.
pub(crate) struct Shown {
    pub(crate) name: String,
    pub(crate) accent: String,
    pub(crate) row_version: i64,
    /// The carousel as chosen in its form; `None` shows the stored one.
    pub(crate) carousel: Option<HomeCarousel>,
    /// The background as chosen in its form; `None` shows the stored one.
    pub(crate) background: Option<String>,
    /// The languages as chosen in their form; `None` shows the ones in use.
    pub(crate) languages: Option<LanguagesOffered>,
    /// How dates, times and amounts are written, as chosen; `None` shows the ones in use.
    pub(crate) forms: Option<WrittenForms>,
    /// What search engines are told, as typed; `None` shows what they are told now.
    pub(crate) discovery: Option<DiscoveryGroup>,
    /// The ways to the full text, as typed; `None` shows the ones in use.
    pub(crate) full_text: Option<crate::full_text::Typed>,
    /// The other catalogs, as chosen; `None` shows the ones in use.
    pub(crate) elsewhere: Option<Vec<elzevir_domain::elsewhere::Place>>,
}

impl Shown {
    /// `appearance` as stored.
    pub(crate) fn of(appearance: &Appearance) -> Self {
        Self {
            name: appearance
                .name
                .as_ref()
                .map(|name| name.as_str().to_owned())
                .unwrap_or_default(),
            accent: appearance.accent.as_str().to_owned(),
            row_version: appearance.row_version,
            carousel: None,
            background: None,
            languages: None,
            forms: None,
            discovery: None,
            full_text: None,
            elsewhere: None,
        }
    }
}

pub(crate) async fn stored(
    settings: &Arc<dyn AppearanceSettings>,
) -> Result<Appearance, Box<Response>> {
    let settings = Arc::clone(settings);
    match tokio::task::spawn_blocking(move || settings.appearance()).await {
        Ok(Ok(appearance)) => Ok(appearance),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

pub(crate) async fn page(
    state: &AppState,
    session: &ActiveSession,
    appearance: &Appearance,
    shown: Option<Shown>,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let shown = shown.unwrap_or_else(|| Shown::of(appearance));
    let carousel =
        crate::carousel_settings::group(state, &shown.carousel.unwrap_or(appearance.carousel))
            .await;
    let status = refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&StaffAppearance {
        t,
        csrf: &session.csrf,
        accents: Accent::ALL
            .into_iter()
            .map(|accent| ContentChoice {
                value: accent.as_str().to_owned(),
                label: t.get(accent_key(accent)),
                selected: accent.as_str() == shown.accent,
            })
            .collect(),
        name: shown.name,
        accent: shown.accent,
        logo: appearance.logo.map(ImageId::url),
        backgrounds: appearance_images::choices(
            t,
            &appearance.background,
            shown.background.as_deref(),
        ),
        background_image: appearance.background.own.map(|own| own.image.url()),
        icon: appearance.icon.map(ImageId::url),
        languages: crate::language_settings::group(
            t,
            &shown.languages.unwrap_or_else(|| t.languages_offered()),
        ),
        forms: crate::form_settings::group(t, shown.forms.unwrap_or_else(|| t.forms())),
        discovery: shown
            .discovery
            .unwrap_or_else(|| crate::discovery::group(t.discovery())),
        full_text: crate::full_text::group(t, shown.full_text, &appearance.full_text),
        elsewhere: crate::title_elsewhere::group(shown.elsewhere.as_deref(), &appearance.elsewhere),
        row_version: shown.row_version,
        notice,
        refused: refused.map(|(_, message)| message),
        carousel,
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/aparencia`: the form (item 6).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_deref() {
        Some("salvo") => Some(t.get("appearance-saved")),
        Some("logo") => Some(t.get("appearance-logo-saved")),
        Some("sem-logo") => Some(t.get("appearance-logo-removed")),
        Some("fundo") => Some(t.get("appearance-background-saved")),
        Some("imagem-de-fundo") => Some(t.get("appearance-background-image-saved")),
        Some("sem-imagem-de-fundo") => Some(t.get("appearance-background-image-removed")),
        Some("icone") => Some(t.get("appearance-icon-saved")),
        Some("sem-icone") => Some(t.get("appearance-icon-removed")),
        Some("idiomas") => Some(t.get("appearance-languages-saved")),
        Some("buscadores") => Some(t.get("appearance-discovery-saved")),
        Some("texto-completo") => Some(t.get("appearance-full-text-saved")),
        Some("outros-catalogos") => Some(t.get("appearance-elsewhere-saved")),
        Some("formas") => Some(t.get("appearance-forms-saved")),
        Some("carrossel") => Some(t.get("appearance-carousel-saved")),
        _ => None,
    };
    page(&state, &session, &appearance, None, notice, None).await
}

/// The fields the form posts, as typed.
#[derive(Deserialize)]
pub(crate) struct AppearanceFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    accent: String,
}

/// `POST /equipe/admin/aparencia`: saves the name and accent (item 5).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<AppearanceFields>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let typed = Shown {
        name: fields.name.clone(),
        accent: fields.accent.clone(),
        row_version: fields.row_version,
        carousel: None,
        background: None,
        languages: None,
        forms: None,
        discovery: None,
        full_text: None,
        elsewhere: None,
    };
    let checked = match (
        LibraryName::new(&fields.name),
        Accent::from_name(&fields.accent),
    ) {
        (Ok(name), Some(accent)) => Ok((name, accent)),
        (Err(NameError::TooLong), _) => Err("appearance-error-name-long"),
        (Err(NameError::Control), _) => Err("appearance-error-name-control"),
        (Ok(_), None) => Err("appearance-error-accent"),
    };
    let (name, accent) = match checked {
        Ok(checked) => checked,
        Err(key) => {
            return match stored(&settings).await {
                Ok(appearance) => {
                    page(
                        &state,
                        &session,
                        &appearance,
                        Some(typed),
                        None,
                        Some((StatusCode::UNPROCESSABLE_ENTITY, t.get(key))),
                    )
                    .await
                }
                Err(response) => *response,
            };
        }
    };
    let command = AppearanceCommand::Save {
        name,
        accent,
        row_version: fields.row_version,
    };
    after(&state, &session, &settings, command, Some(typed), "salvo").await
}

/// `POST /equipe/admin/aparencia/logo`: keeps an image and makes it the logo (item 4).
pub(crate) async fn send_logo(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // One byte past the limit lets `LogoImage` refuse a file too big.
    let image = match sent(&mut form, MAX_LOGO_BYTES + 1).await {
        Sent::Read { csrf, image } => {
            if !tokens_match(&session.csrf, &csrf) {
                return StatusCode::FORBIDDEN.into_response();
            }
            ImageBytes::new(image)
                .map_err(|error| match error {
                    ImageError::TooBig => logo_too_big(),
                    ImageError::TooManyPixels => {
                        (StatusCode::UNPROCESSABLE_ENTITY, "contents-image-pixels")
                    }
                    ImageError::NotAnImage => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "appearance-error-logo-kind",
                    ),
                })
                .and_then(|image| LogoImage::new(image).map_err(|_| logo_too_big()))
        }
        Sent::TooBig => Err(logo_too_big()),
        Sent::Malformed => return StatusCode::BAD_REQUEST.into_response(),
    };
    let image = match image {
        Ok(image) => image,
        Err((status, key)) => {
            return match stored(&settings).await {
                Ok(appearance) => {
                    page(
                        &state,
                        &session,
                        &appearance,
                        None,
                        None,
                        Some((status, state.inner.i18n.get(key))),
                    )
                    .await
                }
                Err(response) => *response,
            };
        }
    };
    let command = AppearanceCommand::SetLogo {
        image,
        author: session.identity.id,
        at: jiff::Timestamp::now(),
    };
    after(&state, &session, &settings, command, None, "logo").await
}

const fn logo_too_big() -> (StatusCode, &'static str) {
    (StatusCode::PAYLOAD_TOO_LARGE, "appearance-error-logo-big")
}

/// The form token of a button.
#[derive(Deserialize)]
pub(crate) struct TokenField {
    #[serde(default)]
    pub(crate) csrf: String,
}

/// `POST /equipe/admin/aparencia/logo/remover`: takes the logo away (item 5).
pub(crate) async fn remove_logo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TokenField>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    after(
        &state,
        &session,
        &settings,
        AppearanceCommand::RemoveLogo,
        None,
        "sem-logo",
    )
    .await
}

/// Applies `command`; on success the pages take the new brand and the form shows `done`,
/// and a refusal shows the form again with what was typed.
pub(crate) async fn after(
    state: &AppState,
    session: &ActiveSession,
    settings: &Arc<dyn AppearanceSettings>,
    command: AppearanceCommand,
    typed: Option<Shown>,
    done: &str,
) -> Response {
    let writer = Arc::clone(settings);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(AppearanceError::Unavailable(error.to_string())));
    match result {
        Ok(_) => {
            let reader = Arc::clone(settings);
            let reread = tokio::task::spawn_blocking(move || reader.appearance()).await;
            if let Ok(Ok(appearance)) = reread {
                shown(state, &appearance);
            }
            Redirect::to(&format!("{PAGE}?feito={done}")).into_response()
        }
        Err(AppearanceError::Refused(refusal)) => match stored(settings).await {
            Ok(appearance) => {
                // A stale form now carries the stored version, so saving again replaces it.
                let typed = typed.map(|typed| Shown {
                    row_version: appearance.row_version,
                    ..typed
                });
                let message = state.inner.i18n.get(refusal_key(refusal));
                page(
                    state,
                    session,
                    &appearance,
                    typed,
                    None,
                    Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
                )
                .await
            }
            Err(response) => *response,
        },
        Err(AppearanceError::Busy | AppearanceError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::float_arithmetic,
    clippy::string_slice,
    reason = "test: the WCAG contrast ratio is defined on real numbers, and a slice that \
              misses the stylesheet fails the test"
)]
mod tests {
    use std::collections::HashMap;

    use elzevir_app::backdrop::{Backdrop, Background, OwnBackground};

    use elzevir_domain::language::LanguageSelector;

    use super::*;

    const CSS: &str = include_str!("../assets/elzevir.css");

    /// WCAG 2.2, level AA, for normal text.
    const MINIMUM: f64 = 4.5;

    /// The declarations of the rule that starts with `selector`.
    fn rule(selector: &str) -> HashMap<String, String> {
        let opening = format!("{selector} {{");
        let start = CSS
            .find(&opening)
            .unwrap_or_else(|| panic!("no rule {selector}"));
        let body = &CSS[start + opening.len()..];
        let body = &body[..body.find('}').unwrap()];
        body.split(';')
            .filter_map(|declaration| declaration.split_once(':'))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect()
    }

    /// `#rrggbb` or `rgba(r, g, b, a)` as red, green, blue and alpha.
    fn color(value: &str) -> [f64; 4] {
        if let Some(hex) = value.strip_prefix('#') {
            let channel = |at: usize| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap());
            return [channel(0), channel(2), channel(4), 1.0];
        }
        let inner = value
            .strip_prefix("rgba(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_else(|| panic!("not a color: {value}"));
        let parts: Vec<f64> = inner
            .split(',')
            .map(|part| part.trim().parse().unwrap())
            .collect();
        [parts[0], parts[1], parts[2], parts[3]]
    }

    /// `over` with `top` drawn on it.
    fn composite(top: [f64; 4], over: [f64; 4]) -> [f64; 4] {
        let alpha = top[3];
        [0, 1, 2]
            .map(|i| top[i] * alpha + over[i] * (1.0 - alpha))
            .into_iter()
            .chain([1.0])
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }

    fn luminance(rgb: [f64; 4]) -> f64 {
        let linear = |channel: f64| {
            let c = channel / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
    }

    fn contrast(a: [f64; 4], b: [f64; 4]) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    const TOKENS: [&str; 5] = [
        "--elzevir-color-primary",
        "--elzevir-color-primary-text",
        "--elzevir-tone-catalog",
        "--elzevir-tone-catalog-soft",
        "--elzevir-tone-catalog-border",
    ];

    /// Checks one theme: `base` is the theme's tokens, `accent` what the accent sets.
    fn check(name: &str, base: &HashMap<String, String>, accent: &HashMap<String, String>) {
        for token in TOKENS {
            assert!(accent.contains_key(token), "{name}: {token} missing");
        }
        let value = |token: &str| color(accent.get(token).or_else(|| base.get(token)).unwrap());
        let surface = value("--elzevir-color-surface");
        let primary = value("--elzevir-color-primary");
        let tone = value("--elzevir-tone-catalog");
        let grounds = [
            "--elzevir-color-bg",
            "--elzevir-color-surface",
            "--elzevir-color-page",
            "--elzevir-color-soft",
        ];
        for ground in grounds {
            let ratio = contrast(primary, value(ground));
            assert!(
                ratio >= MINIMUM,
                "{name}: primary on {ground} is {ratio:.2}"
            );
        }
        let ratio = contrast(value("--elzevir-color-primary-text"), primary);
        assert!(ratio >= MINIMUM, "{name}: text on primary is {ratio:.2}");
        let soft = composite(value("--elzevir-tone-catalog-soft"), surface);
        for (ground, color) in [
            ("surface", surface),
            ("page", value("--elzevir-color-page")),
            ("soft", soft),
        ] {
            let ratio = contrast(tone, color);
            assert!(ratio >= MINIMUM, "{name}: tone on {ground} is {ratio:.2}");
        }
    }

    #[test]
    fn every_accent_reads_well_in_both_themes() {
        let light = rule(":root");
        let dark = rule(":root[data-theme=\"dark\"]");
        let system_dark = rule(":root:not([data-theme=\"light\"])");
        assert_eq!(dark, system_dark, "the two dark themes differ");
        for accent in Accent::ALL {
            let name = accent.as_str();
            let on_light = rule(&format!("\n[data-accent=\"{name}\"]"));
            let on_dark = rule(&format!(
                ":root[data-theme=\"dark\"] [data-accent=\"{name}\"], :root[data-theme=\"dark\"][data-accent=\"{name}\"]"
            ));
            let on_system_dark = rule(&format!(
                ":root:not([data-theme=\"light\"]) [data-accent=\"{name}\"], :root[data-accent=\"{name}\"]:not([data-theme=\"light\"])"
            ));
            assert_eq!(
                on_dark, on_system_dark,
                "{name}: the two dark themes differ"
            );
            check(&format!("{name}, light"), &light, &on_light);
            check(&format!("{name}, dark"), &dark, &on_dark);
        }
    }

    #[test]
    // page-builder.md, edge case 11: a Hero's text over an image keeps 4.5:1 in both themes.
    fn every_hero_tone_reads_well_over_an_image() {
        let hero = rule(".pb-hero");
        let dark = color(&hero["--pb-hero-dark"]);
        let ratio = contrast(color(&hero["--pb-hero-dark-text"]), dark);
        assert!(ratio >= MINIMUM, "dark tone is {ratio:.2}");
        assert!(
            (dark[3] - 1.0).abs() < f64::EPSILON,
            "the dark layer is opaque"
        );
        // Over an image the text sits on a panel of the tone's own opaque color.
        assert_eq!(rule(".pb-has-image .pb-hero-body")["background"], "inherit");
        assert_eq!(
            rule(".pb-has-image.pb-tone-light .pb-hero-body")["background"],
            "var(--elzevir-color-surface)"
        );
        for theme in [rule(":root"), rule(":root[data-theme=\"dark\"]")] {
            let surface = color(&theme["--elzevir-color-surface"]);
            assert!(
                (surface[3] - 1.0).abs() < f64::EPSILON,
                "the surface is opaque"
            );
            let ratio = contrast(color(&theme["--elzevir-color-text"]), surface);
            assert!(ratio >= MINIMUM, "light tone is {ratio:.2}");
        }
        // The accent tone's pair is checked for every accent above; it must be opaque too.
        for accent in Accent::ALL {
            let name = accent.as_str();
            let primary =
                rule(&format!("\n[data-accent=\"{name}\"]"))["--elzevir-color-primary"].clone();
            assert!(color(&primary)[3] >= 1.0, "{name}");
        }
    }

    #[test]
    fn teal_repeats_the_default_tokens() {
        let teal = rule("\n[data-accent=\"teal\"]");
        let light = rule(":root");
        for token in TOKENS {
            assert_eq!(teal.get(token), light.get(token), "{token}");
        }
        let teal = rule(
            ":root[data-theme=\"dark\"] [data-accent=\"teal\"], :root[data-theme=\"dark\"][data-accent=\"teal\"]",
        );
        let dark = rule(":root[data-theme=\"dark\"]");
        for token in TOKENS {
            assert_eq!(teal.get(token), dark.get(token), "{token}");
        }
    }

    #[test]
    fn every_accent_has_its_name_in_both_languages() {
        let en = include_str!("../../elzevir-web-templates/locales/en/main.ftl");
        let pt = include_str!("../../elzevir-web-templates/locales/pt-BR/main.ftl");
        for accent in Accent::ALL {
            let key = format!("\n{} = ", accent_key(accent));
            assert!(en.contains(&key) && pt.contains(&key), "{key}");
        }
    }

    #[test]
    fn the_brand_shows_the_name_the_logo_and_the_accent() {
        let appearance = Appearance {
            name: LibraryName::new("Biblioteca Exemplo").unwrap(),
            logo: Some(ImageId(7)),
            accent: Accent::Green,
            carousel: HomeCarousel::default(),
            background: Background::default(),
            icon: Some(ImageId(8)),
            languages: None,
            language_selector: LanguageSelector::default(),
            forms: WrittenForms::default(),
            discovery: elzevir_domain::discovery::Discovery::default(),
            full_text: elzevir_app::full_text::FullText::default(),
            elsewhere: Vec::new(),
            row_version: 3,
        };
        assert_eq!(
            brand(&appearance),
            Brand {
                name: Some("Biblioteca Exemplo".to_owned()),
                logo: Some("/media/7".to_owned()),
                accent: "green",
                icon: Some("/media/8".to_owned()),
                ..Brand::default()
            }
        );
        let own = |shown| Appearance {
            background: Background {
                drawing: Backdrop::Tiles,
                own: Some(OwnBackground {
                    image: ImageId(9),
                    shown,
                }),
            },
            ..Appearance::default()
        };
        let image = brand(&own(true));
        assert_eq!((image.backdrop, image.sheet), ("own", true));
        assert_eq!(image.backdrop_image.as_deref(), Some("/media/9"));
        let drawing = brand(&own(false));
        assert_eq!((drawing.backdrop, drawing.sheet), ("tiles", true));
        assert_eq!(drawing.backdrop_image, None);
        assert_eq!(brand(&Appearance::default()), Brand::default());
    }
}
