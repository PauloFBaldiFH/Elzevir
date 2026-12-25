// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Home carousel" group of the appearance page: its form, how many titles it shows
//! now, and saving it (docs/specs/opac/cover-carousel.md, items 14 and 15).

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::appearance::{Appearance, AppearanceCommand};
use elzevir_app::carousel::{
    CarouselCount, CarouselModel, CarouselRead, CarouselSettings, CarouselSource, HomeCarousel,
    ReadSource,
};
use elzevir_app::cover_lookup::OutsideSource;
use elzevir_app::covers::CoverTally;
use elzevir_app::record_lists::{LibraryListLine, ListId};
use elzevir_web_templates::{CarouselGroup, ContentChoice, I18n};
use serde::Deserialize;

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::security::tokens_match;

/// The value of the source that means the new titles.
const NEW_TITLES: &str = "novidades";

/// The addresses of the carousel's group.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/aparencia/carrossel", post(save))
}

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

/// What the page says of the covers: how many each source gave, which sources are off,
/// how many of the covers counted do not show for that reason, and whether the server
/// looks for more (docs/specs/catalog/covers.md, item 36).
fn cover_lines(t: &I18n, tally: &CoverTally, on: &[OutsideSource]) -> Vec<String> {
    let mut lines = vec![t.get_numbers(
        "appearance-carousel-covers",
        &[
            ("open_library", tally.open_library),
            ("google", tally.google),
            ("amazon", tally.amazon),
            ("internet_archive", tally.internet_archive),
            ("local", tally.local),
            ("without", tally.without),
        ],
    )];
    let off: Vec<OutsideSource> = OutsideSource::ALL
        .into_iter()
        .filter(|source| !on.contains(source))
        .collect();
    if !off.is_empty() {
        let names: Vec<String> = off.iter().map(|source| source_name(t, *source)).collect();
        lines.push(t.get_with(
            "appearance-carousel-covers-off",
            "sources",
            &names.join(", "),
        ));
    }
    // The browser loads these from the source's own address, which the page lets in only
    // while the source is on; the covers the server keeps go on showing.
    let hidden: u64 = off
        .iter()
        .map(|source| match source {
            OutsideSource::Google => tally.google,
            OutsideSource::Amazon => tally.amazon,
            OutsideSource::OpenLibrary | OutsideSource::InternetArchive => 0,
        })
        .sum();
    if hidden > 0 {
        lines.push(t.get_numbers("appearance-carousel-covers-hidden", &[("count", hidden)]));
    }
    if !on.is_empty() {
        lines.push(t.get("appearance-carousel-covers-search"));
    }
    lines
}

/// The name of an outside cover source.
fn source_name(t: &I18n, source: OutsideSource) -> String {
    t.get(match source {
        OutsideSource::OpenLibrary => "covers-name-open-library",
        OutsideSource::Google => "covers-name-google",
        OutsideSource::Amazon => "covers-name-amazon",
        OutsideSource::InternetArchive => "covers-name-internet-archive",
    })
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
        covers: covers.map_or_else(Vec::new, |covers| {
            cover_lines(t, &covers, &state.inner.config.cover_sources)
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
        row_version,
        carousel,
        ..Shown::of(stored)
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

    const TALLY: CoverTally = CoverTally {
        local: 5,
        open_library: 4,
        internet_archive: 3,
        google: 2,
        amazon: 1,
        without: 6,
    };

    /// covers.md, item 36: with every source on, the count and the hourly search.
    #[test]
    fn the_covers_are_counted_by_source() {
        let t = I18n::english().unwrap();
        let lines = cover_lines(&t, &TALLY, &OutsideSource::ALL);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("Amazon 1"), "{lines:?}");
        assert!(lines[1].contains("every hour"), "{lines:?}");
    }

    /// Item 36: a source that is off is named, and its covers that no longer show are
    /// counted; those the server keeps go on showing.
    #[test]
    fn a_source_that_is_off_is_named_with_the_covers_it_hides() {
        let t = I18n::english().unwrap();
        let kept = [OutsideSource::OpenLibrary, OutsideSource::InternetArchive];
        let lines = cover_lines(&t, &TALLY, &kept);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[1].contains("Google Books, Amazon"), "{lines:?}");
        assert!(lines[2].contains('3'), "{lines:?}");

        let only_links = [OutsideSource::Google, OutsideSource::Amazon];
        let lines = cover_lines(&t, &TALLY, &only_links);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(
            lines[1].contains("Open Library, Internet Archive"),
            "{lines:?}"
        );
    }

    /// Item 36: with no source on, the page promises no search.
    #[test]
    fn with_every_source_off_no_search_is_promised() {
        let t = I18n::english().unwrap();
        let lines = cover_lines(&t, &CoverTally::default(), &[]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            !lines.iter().any(|line| line.contains("every hour")),
            "{lines:?}"
        );
    }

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
