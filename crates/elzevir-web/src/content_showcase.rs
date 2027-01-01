// SPDX-License-Identifier: GPL-3.0-or-later
//! The Showcase block on pages and areas (docs/specs/interface/page-builder.md, item 33):
//! the sources the editor offers, the titles read before a page is drawn, and the block
//! as drawn.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use elzevir_app::carousel::CarouselCount;
use elzevir_app::contents::ContentBody;
use elzevir_app::covers::ShownCover;
use elzevir_app::page_document::{BlockType, PageBlock};
use elzevir_app::page_showcase::{Showcase, ShowcaseSource};
use elzevir_app::popular::UseAsked;
use elzevir_app::repository::{DigitalCollectionId, PublicRepository};
use elzevir_app::search::SearchHit;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{DrawnBlock, I18n, ShowcaseTexts};

use crate::AppState;
use crate::content_blocks::ShowcaseOffer;
use crate::home_carousel::drawn_covers;
use crate::opac::SearchParams;

/// The sources the editor offers to a Showcase besides the new titles: none unless the
/// content is written in blocks where a Showcase may go.
pub(crate) async fn offered(
    state: &AppState,
    in_blocks: bool,
    taken: &[BlockType],
) -> Vec<ShowcaseOffer> {
    if !(in_blocks && taken.contains(&BlockType::Showcase)) {
        return Vec::new();
    }
    let lists = state.library_lists.clone();
    let repository = repository(state);
    let work_lists = Arc::clone(&state.inner.staff_ports.work_lists);
    tokio::task::spawn_blocking(move || {
        // A kind of source that cannot be read is not offered; the others still are.
        let mut public: Vec<ShowcaseOffer> = lists
            .and_then(|lists| lists.library_lists().ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|line| line.published)
            .map(|line| ShowcaseOffer {
                source: ShowcaseSource::List(line.id),
                name: line.name,
            })
            .collect();
        public.sort_by_cached_key(|offer| elzevir_domain::names::plain(&offer.name));
        let collections = repository
            .and_then(|port| port.collections().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(id, name)| ShowcaseOffer {
                source: ShowcaseSource::Collection(id),
                name,
            });
        let searches = work_lists
            .saved_searches()
            .unwrap_or_default()
            .into_iter()
            .map(|search| ShowcaseOffer {
                source: ShowcaseSource::Search(search.id),
                name: search.name,
            });
        public.extend(collections);
        public.extend(searches);
        public
    })
    .await
    // A failed task offers the new titles alone, as above.
    .unwrap_or_default()
}

/// The repository's port, when the institution has one.
fn repository(state: &AppState) -> Option<Arc<dyn PublicRepository>> {
    state
        .modules
        .repository()
        .map(|access| Arc::clone(&access.port))
}

/// What a Showcase's titles are read and kept by: its source and count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ShowcaseKey {
    source: ShowcaseSource,
    count: CarouselCount,
}

impl ShowcaseKey {
    /// The key of `showcase`.
    pub(crate) const fn of(showcase: &Showcase) -> Self {
        Self {
            source: showcase.source,
            count: showcase.count,
        }
    }
}

/// The titles of a Showcase, with their covers and the address of "See all".
#[derive(Debug, Clone, Default)]
pub(crate) struct ShownTitles {
    titles: Vec<SearchHit>,
    covers: BTreeMap<InstanceId, ShownCover>,
    /// `None` when what the source shows has no page of its own.
    see_all: Option<String>,
}

/// The titles of every Showcase of `bodies`, by its source and count, read through the
/// index with the OPAC's visibility (item 33). A Showcase whose titles cannot be read is
/// left with none: it is an extra, and the rest of the page still shows.
pub(crate) async fn titles<'a>(
    state: &AppState,
    bodies: impl IntoIterator<Item = &'a ContentBody>,
) -> HashMap<ShowcaseKey, ShownTitles> {
    let mut wanted: Vec<ShowcaseKey> = Vec::new();
    let showcases = bodies
        .into_iter()
        .filter_map(|body| match body {
            ContentBody::Blocks(document) => Some(document.blocks()),
            ContentBody::Markdown(_) => None,
        })
        .flatten()
        .filter_map(|block| match block {
            PageBlock::Showcase(showcase) => Some(ShowcaseKey::of(showcase)),
            _ => None,
        });
    // Two Showcases alike are read once.
    for key in showcases {
        if !wanted.contains(&key) {
            wanted.push(key);
        }
    }
    if wanted.is_empty() {
        return HashMap::new();
    }
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        wanted
            .into_iter()
            .filter_map(|key| {
                let (titles, see_all) = read(&worker, key)?;
                let instances: Vec<InstanceId> = titles.iter().map(|hit| hit.instance).collect();
                // Covers that cannot be read leave the drawings (covers.md, item 9).
                let covers = worker
                    .covers
                    .as_ref()
                    .and_then(|covers| covers.main_covers(&instances).ok())
                    .unwrap_or_default();
                Some((
                    key,
                    ShownTitles {
                        titles,
                        covers,
                        see_all,
                    },
                ))
            })
            .collect()
    })
    .await
    // A failed task is Showcases that cannot be read, as above.
    .unwrap_or_default()
}

/// The titles of the Showcase of `key` and the address of its "See all"; `None` when
/// its source cannot be read or no longer exists, and no address when the most used
/// titles have no page (docs/specs/opac/showcases-of-use.md, item 5).
fn read(state: &AppState, key: ShowcaseKey) -> Option<(Vec<SearchHit>, Option<String>)> {
    let index = &*state.inner.opac.index;
    let carousel = &state.inner.carousel;
    let address = match key.source {
        ShowcaseSource::NewTitles | ShowcaseSource::List(_) => {
            let showcase = Showcase {
                heading: String::new(),
                source: key.source,
                count: key.count,
            };
            let settings = showcase.settings()?;
            let lists = state.library_lists.as_deref()?;
            let read = carousel.showcase(settings, index, lists).ok()?;
            let see_all = match key.source {
                ShowcaseSource::List(list) => format!("/listas/{}", list.0),
                _ => "/search?sort=newest".to_owned(),
            };
            return Some((read.titles, Some(see_all)));
        }
        ShowcaseSource::Popular(what, period) => {
            let asked = UseAsked {
                what,
                period,
                branch: None,
            };
            let titles = crate::popular::most_used(state, asked)?;
            let name = format!("{}/{}", key.source.value(), crate::patrons::today(state));
            let shown = carousel
                .showcase_among(&name, &titles, key.count, index)
                .ok()?;
            return Some((shown, crate::popular::address(state, what, period)));
        }
        // Without a repository there are no digital collections to show.
        ShowcaseSource::Collection(collection) => {
            repository(state)?;
            collection_address(collection)
        }
        ShowcaseSource::Search(search) => {
            state
                .inner
                .staff_ports
                .work_lists
                .saved_searches()
                .ok()?
                .into_iter()
                .find(|saved| saved.id == search)?
                .address
        }
    };
    let codes = state.inner.opac.catalog.codes().ok()?;
    let looks_at = state.inner.i18n.portal().place_looks_at;
    let params = SearchParams::of_address(&address, state.modules.repository().is_some())
        .placed(&codes, looks_at, None);
    let query = params.showcase_query()?;
    let titles = carousel
        .showcase_matching(&address, &query, key.count, index)
        .ok()?;
    Some((titles, Some(format!("/search?{address}"))))
}

/// The OPAC search of a digital collection's published deposits, newest first
/// (page-builder.md, item 33; deposit.md, stage 5, item 6).
pub(crate) fn collection_address(collection: DigitalCollectionId) -> String {
    format!(
        "escopo=repositorios&f=digital_collection:{:032x}&sort=newest",
        collection.0
    )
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
    Some(DrawnBlock::Showcase {
        heading: showcase.heading.clone(),
        covers: shown.map_or_else(Vec::new, |shown| {
            drawn_covers(t, &shown.titles, &shown.covers)
        }),
        empty: shown.is_none().then(|| t.get("contents-showcase-empty")),
        see_all: shown
            .and_then(|shown| shown.see_all.clone())
            .map(|address| (address, t.get("contents-showcase-see-all"))),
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

    #[test]
    fn a_digital_collection_is_the_opac_search_of_its_deposits_newest_first() {
        // page-builder.md, item 33; deposit.md, stage 5, items 6 and 22.
        use elzevir_app::search::{Facet, Sort};
        let address = collection_address(DigitalCollectionId(0x2a));
        assert_eq!(
            address,
            "escopo=repositorios&f=digital_collection:0000000000000000000000000000002a\
             &sort=newest"
        );
        let params = SearchParams::of_address(&address, true);
        let query = params.showcase_query().unwrap();
        assert_eq!(query.sort, Some(Sort::Newest));
        let filters: Vec<(Facet, &str)> = query
            .filters
            .iter()
            .map(|filter| (filter.facet, filter.value.as_str()))
            .collect();
        assert!(
            filters.contains(&(Facet::Deposit, "published")),
            "{filters:?}"
        );
        assert!(
            filters.contains(&(Facet::DigitalCollection, "0000000000000000000000000000002a")),
            "{filters:?}"
        );
        // Without a repository the address is the catalog's, which reads no collection.
        let catalog = SearchParams::of_address(&address, false);
        assert!(
            catalog
                .showcase_query()
                .unwrap()
                .filters
                .iter()
                .all(|filter| filter.facet != Facet::DigitalCollection)
        );
        // An address that asks nothing the OPAC reads lists nothing.
        assert!(
            SearchParams::of_address("sort=call-number", false)
                .showcase_query()
                .is_none()
        );
        assert!(
            SearchParams::of_address("%%%", false)
                .showcase_query()
                .is_none()
        );
    }
}
