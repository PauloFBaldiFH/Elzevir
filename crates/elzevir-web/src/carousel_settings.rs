// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Home carousel" group of the appearance page: its form, how many titles it shows
//! now, and saving it (docs/specs/opac/cover-carousel.md, items 14 and 15).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::appearance::{Appearance, AppearanceCommand};
use elzevir_app::carousel::{
    CarouselCount, CarouselModel, CarouselRead, CarouselSettings, CarouselSource, HomeCarousel,
    ReadSource,
};
use elzevir_app::covers::CoverTally;
use elzevir_app::record_lists::{LibraryListLine, ListId};
use elzevir_web_templates::{CarouselGroup, ContentChoice};
use serde::Deserialize;

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::security::tokens_match;

/// The value of the source that means the new titles.
const NEW_TITLES: &str = "novidades";

const fn model_key(model: CarouselModel) -> &'static str {
    match model {
        CarouselModel::Strip => "appearance-carousel-model-strip",
        CarouselModel::Coverflow => "appearance-carousel-model-coverflow",
        CarouselModel::Spotlight => "appearance-carousel-model-spotlight",
    }
}

/// The published library lists, the carousel's titles as `carousel` would show them now,
/// and the covers of each source; each is `None` when it cannot be read.
async fn read_now(
    state: &AppState,
    carousel: &HomeCarousel,
) -> (
    Option<Vec<LibraryListLine>>,
    Option<CarouselRead>,
    Option<CoverTally>,
) {
    let Some(lists) = state.library_lists.clone() else {
        return (None, None, None);
    };
    let worker = state.clone();
    let settings = carousel.settings;
    tokio::task::spawn_blocking(move || {
        let published = lists.library_lists().ok().map(|lines| {
            lines
                .into_iter()
                .filter(|line| line.published)
                .collect::<Vec<_>>()
        });
        let read = worker
            .inner
            .carousel
            .read(settings, &*worker.inner.opac.index, &*lists)
            .ok();
        let covers = worker
            .covers
            .as_ref()
            .and_then(|covers| covers.tally().ok());
        (published, read, covers)
    })
    .await
    .unwrap_or((None, None, None))
}

/// The group as the page shows it for `carousel` (item 14).
pub(crate) async fn group(state: &AppState, carousel: &HomeCarousel) -> CarouselGroup {
    let t = &state.inner.i18n;
    let (published, read, covers) = read_now(state, carousel).await;
    let chosen = match carousel.settings.source {
        CarouselSource::NewTitles => None,
        CarouselSource::List(list) => Some(list),
    };
    let lists = published.unwrap_or_default();
    let listed = chosen.is_some_and(|list| lists.iter().any(|line| line.id == list));
    let sources = std::iter::once(ContentChoice {
        value: NEW_TITLES.to_owned(),
        label: t.get("appearance-carousel-new-titles"),
        selected: !listed,
    })
    .chain(lists.into_iter().map(|line| ContentChoice {
        value: line.id.0.to_string(),
        selected: Some(line.id) == chosen,
        label: line.name,
    }))
    .collect();
    let warning = read.as_ref().and_then(|read| match read.source {
        ReadSource::ListGone(_) => Some(t.get("appearance-carousel-list-gone")),
        ReadSource::NewTitles | ReadSource::List(..) => {
            (!read.shows_carousel()).then(|| t.get("appearance-carousel-too-few"))
        }
    });
    CarouselGroup {
        models: CarouselModel::ALL
            .into_iter()
            .map(|model| ContentChoice {
                value: model.as_str().to_owned(),
                label: t.get(model_key(model)),
                selected: model == carousel.model,
            })
            .collect(),
        sources,
        count: carousel.settings.count.get(),
        moves: carousel.moves,
        titles: read.as_ref().map(|read| {
            let count = u64::try_from(read.titles.len()).unwrap_or(u64::MAX);
            t.get_numbers("appearance-carousel-titles", &[("count", count)])
        }),
        covers: covers.map(|covers| {
            t.get_numbers(
                "appearance-carousel-covers",
                &[
                    ("open_library", covers.open_library),
                    ("google", covers.google),
                    ("amazon", covers.amazon),
                    ("internet_archive", covers.internet_archive),
                    ("local", covers.local),
                    ("without", covers.without),
                ],
            )
        }),
        warning,
    }
}

/// The fields the carousel's form posts, as typed.
#[derive(Deserialize)]
pub(crate) struct CarouselFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    model: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    count: String,
    #[serde(default)]
    moves: Option<String>,
}

/// The carousel the fields choose, or the message key of what is wrong.
fn chosen(fields: &CarouselFields) -> Result<HomeCarousel, &'static str> {
    let model = CarouselModel::from_name(&fields.model).ok_or("appearance-carousel-error-model")?;
    let source = if fields.source == NEW_TITLES {
        CarouselSource::NewTitles
    } else {
        let list = fields
            .source
            .parse::<i64>()
            .ok()
            .filter(|list| *list > 0)
            .ok_or("appearance-carousel-error-list")?;
        CarouselSource::List(ListId(list))
    };
    let count = fields
        .count
        .trim()
        .parse::<u8>()
        .ok()
        .and_then(CarouselCount::new)
        .ok_or("appearance-carousel-error-count")?;
    Ok(HomeCarousel {
        model,
        settings: CarouselSettings { source, count },
        moves: fields.moves.is_some(),
    })
}

/// What the page shows over `stored`: its name and accent, and the carousel as typed.
fn typed(stored: &Appearance, row_version: i64, carousel: Option<HomeCarousel>) -> Shown {
    Shown {
        name: stored
            .name
            .as_ref()
            .map(|name| name.as_str().to_owned())
            .unwrap_or_default(),
        accent: stored.accent.as_str().to_owned(),
        row_version,
        carousel,
    }
}

/// `POST /equipe/admin/aparencia/carrossel`: saves the home carousel (item 15).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<CarouselFields>,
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
    let carousel = match chosen(&fields) {
        Ok(carousel) => carousel,
        Err(key) => {
            let message = state.inner.i18n.get(key);
            let shown = typed(&appearance, fields.row_version, None);
            return page(
                &state,
                &session,
                &appearance,
                Some(shown),
                None,
                Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
            )
            .await;
        }
    };
    let command = AppearanceCommand::Carousel {
        carousel,
        row_version: fields.row_version,
    };
    let shown = typed(&appearance, fields.row_version, Some(carousel));
    after(
        &state,
        &session,
        &Arc::clone(&settings),
        command,
        Some(shown),
        "carrossel",
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(model: &str, source: &str, count: &str, moves: bool) -> CarouselFields {
        CarouselFields {
            csrf: String::new(),
            row_version: 1,
            model: model.to_owned(),
            source: source.to_owned(),
            count: count.to_owned(),
            moves: moves.then(|| "1".to_owned()),
        }
    }

    #[test]
    fn the_form_reads_a_model_a_source_a_count_and_the_moves() {
        let carousel = chosen(&fields("coverflow", "7", " 24 ", true)).unwrap();
        assert_eq!(carousel.model, CarouselModel::Coverflow);
        assert_eq!(carousel.settings.source, CarouselSource::List(ListId(7)));
        assert_eq!(carousel.settings.count.get(), 24);
        assert!(carousel.moves);
        let plain = chosen(&fields("strip", NEW_TITLES, "4", false)).unwrap();
        assert_eq!(plain.settings.source, CarouselSource::NewTitles);
        assert!(!plain.moves);
    }

    #[test]
    fn a_hand_made_form_is_refused_with_its_reason() {
        let refused = |model, source, count| chosen(&fields(model, source, count, false));
        assert_eq!(
            refused("carousel3d", NEW_TITLES, "12"),
            Err("appearance-carousel-error-model")
        );
        for source in ["", "0", "-3", "lista"] {
            assert_eq!(
                refused("strip", source, "12"),
                Err("appearance-carousel-error-list")
            );
        }
        for count in ["3", "25", "", "doze", "300"] {
            assert_eq!(
                refused("strip", NEW_TITLES, count),
                Err("appearance-carousel-error-count")
            );
        }
    }
}
