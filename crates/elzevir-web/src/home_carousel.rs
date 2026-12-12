// SPDX-License-Identifier: GPL-3.0-or-later
//! The cover carousel the OPAC home draws in place of the strip of new titles
//! (docs/specs/opac/cover-carousel.md, items 5 to 10).

use std::collections::BTreeMap;

use elzevir_app::carousel::{CarouselRead, HomeCarousel, ReadSource};
use elzevir_app::covers::ShownCover;
use elzevir_app::search::SearchHit;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{CarouselCover, HomeCarouselView, I18n};

use crate::AppState;

/// The carousel as the library set it, with its titles and their covers, when it has
/// enough titles to show (item 5); `None` leaves the strip of new titles.
pub(crate) async fn view(state: &AppState) -> Option<HomeCarouselView> {
    // Every source but the new titles needs the lists; without them the strip stays.
    let lists = state.library_lists.clone()?;
    let worker = state.clone();
    let found = tokio::task::spawn_blocking(move || {
        let home = worker.inner.carousel.home();
        // The carousel is an extra: when it cannot be read, the home keeps the strip.
        let read = worker
            .inner
            .carousel
            .read(home.settings, &*worker.inner.opac.index, &*lists)
            .ok()
            .filter(CarouselRead::shows_carousel)?;
        let instances: Vec<InstanceId> = read.titles.iter().map(|hit| hit.instance).collect();
        // Covers that cannot be read leave the drawings (covers.md, item 9).
        let covers = worker
            .covers
            .as_ref()
            .and_then(|covers| covers.main_covers(&instances).ok())
            .unwrap_or_default();
        Some((home, read, covers))
    })
    .await
    // A failed task is a carousel that cannot be read, as above.
    .ok()
    .flatten()?;
    let (home, read, covers) = found;
    Some(drawn(&state.inner.i18n, home, &read, &covers))
}

/// The view of `read` in the model of `home`.
fn drawn(
    t: &I18n,
    home: HomeCarousel,
    read: &CarouselRead,
    covers: &BTreeMap<InstanceId, ShownCover>,
) -> HomeCarouselView {
    let heading = match &read.source {
        ReadSource::List(_, name) => name.clone(),
        ReadSource::NewTitles | ReadSource::ListGone(_) => t.get("opac-carousel-new-titles"),
    };
    let covers = drawn_covers(t, &read.titles, covers);
    HomeCarouselView {
        heading,
        model: home.model.as_str(),
        moves: home.moves,
        covers,
    }
}

/// `titles` as a carousel draws them, each with its cover from `covers`, if any, and
/// its place for screen readers (items 6 and 10); the Showcase block draws the same
/// (page-builder.md, item 33).
pub(crate) fn drawn_covers(
    t: &I18n,
    titles: &[SearchHit],
    covers: &BTreeMap<InstanceId, ShownCover>,
) -> Vec<CarouselCover> {
    let total = u64::try_from(titles.len()).unwrap_or(u64::MAX);
    titles
        .iter()
        .zip(1_u64..)
        .map(|(hit, place)| {
            let cover = covers.get(&hit.instance);
            CarouselCover {
                id: hit.instance.0,
                title: hit.title.clone(),
                contributor: hit.main_contributor.clone(),
                date: hit.date.clone(),
                thumbnail: cover.map(ShownCover::thumbnail_url),
                image: cover.map(ShownCover::url),
                sketch: cover
                    .and_then(ShownCover::sketch)
                    .map(|sketch| sketch.as_str().to_owned()),
                position: t.get_numbers(
                    "opac-carousel-position",
                    &[("place", place), ("total", total)],
                ),
            }
        })
        .collect()
}
