// SPDX-License-Identifier: GPL-3.0-or-later
//! The Showcase block on pages and areas (docs/specs/interface/page-builder.md, item 33):
//! the lists the editor offers, the titles read before a page is drawn, and the block as
//! drawn.

use std::collections::{BTreeMap, HashMap};

use elzevir_app::carousel::CarouselSettings;
use elzevir_app::contents::ContentBody;
use elzevir_app::covers::ShownCover;
use elzevir_app::page_document::{BlockType, PageBlock};
use elzevir_app::page_showcase::{Showcase, ShowcaseSource};
use elzevir_app::search::SearchHit;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{DrawnBlock, I18n, ShowcaseTexts};

use crate::AppState;
use crate::content_blocks::PublicList;
use crate::home_carousel::drawn_covers;

/// The public lists the editor offers to a Showcase: none unless the content is written
/// in blocks where a Showcase may go.
pub(crate) async fn offered_lists(
    state: &AppState,
    in_blocks: bool,
    taken: &[BlockType],
) -> Vec<PublicList> {
    if in_blocks && taken.contains(&BlockType::Showcase) {
        public_lists(state).await
    } else {
        Vec::new()
    }
}

/// The library's public lists, by name, which a Showcase may show (item 33); none when
/// the lists cannot be read, so the editor offers the new titles alone.
pub(crate) async fn public_lists(state: &AppState) -> Vec<PublicList> {
    let Some(lists) = state.library_lists.clone() else {
        return Vec::new();
    };
    let Ok(Ok(lines)) = tokio::task::spawn_blocking(move || lists.library_lists()).await else {
        return Vec::new();
    };
    let mut public: Vec<PublicList> = lines
        .into_iter()
        .filter(|line| line.published)
        .map(|line| PublicList {
            id: line.id,
            name: line.name,
        })
        .collect();
    public.sort_by_cached_key(|list| list.name.to_lowercase());
    public
}

/// The titles of a Showcase, with their covers.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShownTitles {
    titles: Vec<SearchHit>,
    covers: BTreeMap<InstanceId, ShownCover>,
}

/// The titles of every Showcase of `bodies`, by its settings, read through the index
/// with the OPAC's visibility (item 33). A Showcase whose titles cannot be read is left
/// with none: it is an extra, and the rest of the page still shows.
pub(crate) async fn titles<'a>(
    state: &AppState,
    bodies: impl IntoIterator<Item = &'a ContentBody>,
) -> HashMap<CarouselSettings, ShownTitles> {
    let mut wanted: Vec<CarouselSettings> = Vec::new();
    let showcases = bodies
        .into_iter()
        .filter_map(|body| match body {
            ContentBody::Blocks(document) => Some(document.blocks()),
            ContentBody::Markdown(_) => None,
        })
        .flatten()
        .filter_map(|block| match block {
            PageBlock::Showcase(showcase) => Some(showcase.settings()),
            _ => None,
        });
    // Two Showcases alike are read once.
    for settings in showcases {
        if !wanted.contains(&settings) {
            wanted.push(settings);
        }
    }
    let Some(lists) = state.library_lists.clone() else {
        return HashMap::new();
    };
    if wanted.is_empty() {
        return HashMap::new();
    }
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        wanted
            .into_iter()
            .filter_map(|settings| {
                let read = worker
                    .inner
                    .carousel
                    .showcase(settings, &*worker.inner.opac.index, &*lists)
                    .ok()?;
                let instances: Vec<InstanceId> =
                    read.titles.iter().map(|hit| hit.instance).collect();
                // Covers that cannot be read leave the drawings (covers.md, item 9).
                let covers = worker
                    .covers
                    .as_ref()
                    .and_then(|covers| covers.main_covers(&instances).ok())
                    .unwrap_or_default();
                Some((
                    settings,
                    ShownTitles {
                        titles: read.titles,
                        covers,
                    },
                ))
            })
            .collect()
    })
    .await
    // A failed task is Showcases that cannot be read, as above.
    .unwrap_or_default()
}

/// A Showcase as drawn with `shown`, its titles: `None` for readers when it has none,
/// and the note "No titles to show" in the `preview` (item 33; edge case 18).
pub(crate) fn drawn(
    t: &I18n,
    showcase: &Showcase,
    shown: Option<&ShownTitles>,
    preview: bool,
) -> Option<DrawnBlock> {
    let shown = shown.filter(|shown| !shown.titles.is_empty());
    if shown.is_none() && !preview {
        return None;
    }
    let see_all = match showcase.source {
        ShowcaseSource::NewTitles => "/search?sort=newest".to_owned(),
        ShowcaseSource::List(list) => format!("/listas/{}", list.0),
    };
    Some(DrawnBlock::Showcase {
        heading: showcase.heading.clone(),
        covers: shown.map_or_else(Vec::new, |shown| {
            drawn_covers(t, &shown.titles, &shown.covers)
        }),
        empty: shown.is_none().then(|| t.get("contents-showcase-empty")),
        see_all: shown.map(|_| (see_all, t.get("contents-showcase-see-all"))),
        texts: ShowcaseTexts {
            role: t.get("opac-carousel-role"),
            previous: t.get("opac-carousel-previous"),
            next: t.get("opac-carousel-next"),
        },
    })
}

#[cfg(test)]
mod tests {
    use elzevir_app::carousel::CarouselCount;

    use super::*;

    #[test]
    fn a_showcase_without_titles_is_left_out_but_named_in_the_preview() {
        // page-builder.md, item 33: "No titles to show" in the preview only.
        let t = I18n::english().unwrap();
        let showcase = Showcase {
            heading: "Novidades".to_owned(),
            source: ShowcaseSource::NewTitles,
            count: CarouselCount::default(),
        };
        assert!(drawn(&t, &showcase, None, false).is_none());
        assert!(drawn(&t, &showcase, Some(&ShownTitles::default()), false).is_none());
        let Some(DrawnBlock::Showcase {
            heading,
            covers,
            empty,
            see_all,
            ..
        }) = drawn(&t, &showcase, None, true)
        else {
            panic!("the preview draws the Showcase");
        };
        assert_eq!(heading, "Novidades");
        assert!(covers.is_empty());
        assert_eq!(empty.as_deref(), Some("No titles to show"));
        assert_eq!(see_all, None);
    }
}
