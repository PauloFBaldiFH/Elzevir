// SPDX-License-Identifier: GPL-3.0-or-later
//! The "OPAC background" and "Browser icon" groups of the appearance page
//! (docs/specs/interface/appearance.md, items 15 to 21).

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::backdrop::{
    Backdrop, Background, BackgroundChoice, BackgroundImage, IconImage,
    MAX_BACKGROUND_UPLOAD_BYTES, MAX_ICON_UPLOAD_BYTES, PictureError,
};
use elzevir_web_templates::{ContentChoice, I18n};
use serde::Deserialize;

use crate::AppState;
use crate::appearance::{Shown, TokenField, after, open, page, stored};
use crate::content_media::{Sent, sent};
use crate::security::tokens_match;

/// The form's value for the library's image, and the page's `data-backdrop` when it shows.
pub(crate) const OWN: &str = "own";

/// The form around a file.
const FORM_ROOM: usize = 64 * 1024;

/// Most bytes of a background upload.
pub(crate) const MAX_BACKGROUND_UPLOAD: usize = MAX_BACKGROUND_UPLOAD_BYTES + FORM_ROOM;

/// Most bytes of an icon upload.
pub(crate) const MAX_ICON_UPLOAD: usize = MAX_ICON_UPLOAD_BYTES + FORM_ROOM;

const fn drawing_key(drawing: Backdrop) -> &'static str {
    match drawing {
        Backdrop::Dots => "appearance-background-dots",
        Backdrop::Plain => "appearance-background-plain",
        Backdrop::Waves => "appearance-background-waves",
        Backdrop::Shelf => "appearance-background-shelf",
        Backdrop::Reading => "appearance-background-reading",
        Backdrop::Letters => "appearance-background-letters",
        Backdrop::Leaves => "appearance-background-leaves",
        Backdrop::Stars => "appearance-background-stars",
        Backdrop::Hills => "appearance-background-hills",
        Backdrop::Tiles => "appearance-background-tiles",
        Backdrop::Contours => "appearance-background-contours",
        Backdrop::Aurora => "appearance-background-aurora",
        Backdrop::Confetti => "appearance-background-confetti",
    }
}

/// The backgrounds the form offers: every drawing, and the library's image when it keeps
/// one. `typed` is what a refused form had chosen.
pub(crate) fn choices(
    t: &I18n,
    background: &Background,
    typed: Option<&str>,
) -> Vec<ContentChoice> {
    let chosen = typed.unwrap_or_else(|| {
        if background.shown_image().is_some() {
            OWN
        } else {
            background.drawing.as_str()
        }
    });
    let own = background.own.map(|_| (OWN, "appearance-background-image"));
    Backdrop::ALL
        .into_iter()
        .map(|drawing| (drawing.as_str(), drawing_key(drawing)))
        .chain(own)
        .map(|(value, key)| ContentChoice {
            value: value.to_owned(),
            label: t.get(key),
            selected: value == chosen,
        })
        .collect()
}

/// The fields of the background's form.
#[derive(Deserialize)]
pub(crate) struct BackgroundFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    background: String,
}

/// `POST /equipe/admin/aparencia/fundo`: chooses a drawing or the kept image (item 21).
pub(crate) async fn choose_background(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<BackgroundFields>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let choice = if fields.background == OWN {
        Some(BackgroundChoice::Own)
    } else {
        Backdrop::from_name(&fields.background).map(BackgroundChoice::Drawing)
    };
    let Some(choice) = choice else {
        let message = state.inner.i18n.get("appearance-error-background");
        let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, message));
        return page(&state, &session, &appearance, None, None, refused).await;
    };
    let typed = Shown {
        row_version: fields.row_version,
        background: Some(fields.background),
        ..Shown::of(&appearance)
    };
    let command = AppearanceCommand::Background {
        choice,
        row_version: fields.row_version,
    };
    after(&state, &session, &settings, command, Some(typed), "fundo").await
}

/// What an upload becomes.
#[derive(Clone, Copy)]
enum Picture {
    Background,
    Icon,
}

impl Picture {
    const fn most_bytes(self) -> usize {
        match self {
            Self::Background => MAX_BACKGROUND_UPLOAD_BYTES,
            Self::Icon => MAX_ICON_UPLOAD_BYTES,
        }
    }

    /// What the page says after it is kept.
    const fn done(self) -> &'static str {
        match self {
            Self::Background => "imagem-de-fundo",
            Self::Icon => "icone",
        }
    }

    /// The refusal as shown: the size found, the size accepted and what to do.
    fn refusal(self, t: &I18n, error: PictureError) -> (StatusCode, String) {
        let sized = |key: &str, width: u32, height: u32| {
            t.get_texts(
                key,
                &[
                    ("width", &width.to_string()),
                    ("height", &height.to_string()),
                ],
            )
        };
        let message = match (error, self) {
            (PictureError::TooBig, Self::Background) => t.get("appearance-error-background-big"),
            (PictureError::TooBig, Self::Icon) => t.get("appearance-error-icon-big"),
            (PictureError::NotAnImage, _) => t.get("appearance-error-picture-kind"),
            (PictureError::Damaged, _) => t.get("appearance-error-picture-damaged"),
            (PictureError::TooSmall { width, height }, Self::Background) => {
                sized("appearance-error-background-small", width, height)
            }
            (PictureError::TooSmall { width, height }, Self::Icon) => {
                sized("appearance-error-icon-small", width, height)
            }
            (PictureError::TooManyPixels { width, height }, _) => {
                sized("appearance-error-picture-pixels", width, height)
            }
        };
        let status = if error == PictureError::TooBig {
            StatusCode::PAYLOAD_TOO_LARGE
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        (status, message)
    }
}

/// Keeps the picture of an upload as the background or the icon.
async fn send(
    state: AppState,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
    picture: Picture,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let bytes = match sent(&mut form, picture.most_bytes()).await {
        Sent::Read { csrf, image } => {
            if !tokens_match(&session.csrf, &csrf) {
                return StatusCode::FORBIDDEN.into_response();
            }
            Ok(image)
        }
        Sent::TooBig => Err(PictureError::TooBig),
        Sent::Malformed => return StatusCode::BAD_REQUEST.into_response(),
    };
    let author = session.identity.id;
    let command = match bytes {
        Ok(bytes) => {
            // Redrawing a photo takes a moment, so it stays off the server's own threads.
            let drawn = tokio::task::spawn_blocking(move || {
                let at = jiff::Timestamp::now();
                Ok(match picture {
                    Picture::Background => AppearanceCommand::SetBackgroundImage {
                        image: BackgroundImage::from_upload(&bytes)?,
                        author,
                        at,
                    },
                    Picture::Icon => AppearanceCommand::SetIcon {
                        image: IconImage::from_upload(&bytes)?,
                        author,
                        at,
                    },
                })
            });
            drawn.await.unwrap_or(Err(PictureError::Damaged))
        }
        Err(error) => Err(error),
    };
    match command {
        Ok(command) => after(&state, &session, &settings, command, None, picture.done()).await,
        Err(error) => match stored(&settings).await {
            Ok(appearance) => {
                let refused = Some(picture.refusal(&state.inner.i18n, error));
                page(&state, &session, &appearance, None, None, refused).await
            }
            Err(response) => *response,
        },
    }
}

/// `POST /equipe/admin/aparencia/fundo/imagem`: keeps the library's image and shows it
/// (items 16 and 17).
pub(crate) async fn send_background(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    send(state, headers, form, Picture::Background).await
}

/// `POST /equipe/admin/aparencia/icone`: keeps the browser icon (item 20).
pub(crate) async fn send_icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    send(state, headers, form, Picture::Icon).await
}

/// Takes an image away with `command`.
async fn remove(
    state: AppState,
    headers: HeaderMap,
    fields: TokenField,
    command: AppearanceCommand,
    done: &str,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    after(&state, &session, &settings, command, None, done).await
}

/// `POST /equipe/admin/aparencia/fundo/imagem/remover`: takes the library's image away,
/// and the drawing chosen last comes back (item 16).
pub(crate) async fn remove_background(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TokenField>,
) -> Response {
    let command = AppearanceCommand::RemoveBackgroundImage;
    remove(state, headers, fields, command, "sem-imagem-de-fundo").await
}

/// `POST /equipe/admin/aparencia/icone/remover`: takes the browser icon away (item 20).
pub(crate) async fn remove_icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TokenField>,
) -> Response {
    let command = AppearanceCommand::RemoveIcon;
    remove(state, headers, fields, command, "sem-icone").await
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSS: &str = include_str!("../assets/elzevir.css");

    #[test]
    fn every_drawing_has_a_name_in_both_languages() {
        let en = include_str!("../../elzevir-web-templates/locales/en/main.ftl");
        let pt = include_str!("../../elzevir-web-templates/locales/pt-BR/main.ftl");
        for drawing in Backdrop::ALL {
            let key = format!("\n{} = ", drawing_key(drawing));
            assert!(en.contains(&key) && pt.contains(&key), "{key}");
        }
    }

    #[tokio::test]
    async fn every_drawing_with_a_sheet_has_its_two_files_and_the_page_uses_them() {
        for drawing in Backdrop::ALL {
            let name = drawing.as_str();
            for layer in ["a", "b"] {
                let file = format!("{name}-{layer}.svg");
                let address = format!("url(\"/static/backdrops/{file}\")");
                let answer = crate::assets::backdrop(axum::extract::Path(file)).await;
                let served = answer.status() == StatusCode::OK;
                assert_eq!(served, drawing.needs_sheet(), "{name}");
                assert_eq!(CSS.contains(&address), drawing.needs_sheet(), "{name}");
            }
        }
    }

    #[test]
    // Item 18: the sheet is of the theme's page color, which the accents are checked on.
    fn the_sheet_is_the_page_color() {
        for rule in [
            "[data-sheet] main {",
            "[data-sheet] .opac-home > :not(.visually-hidden, .panel) {",
            "[data-sheet] .site-footer {",
        ] {
            let body = CSS.split_once(rule).unwrap().1.split_once('}').unwrap().0;
            assert!(
                body.contains(" background: var(--elzevir-color-page);"),
                "{rule}"
            );
        }
    }
}
