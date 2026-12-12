// SPDX-License-Identifier: GPL-3.0-or-later
//! The cover carousel on the OPAC home (docs/specs/opac/cover-carousel.md, items 6 to 13).

use crate::{backdrop, sketched_cover};

/// The carousel as the home draws it, in place of the strip of new titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeCarouselView {
    /// Its heading: "New on the shelves", or the list's name (item 10).
    pub heading: String,
    /// How it moves: `strip`, `coverflow` or `spotlight` (item 7).
    pub model: &'static str,
    /// Whether it turns by itself every 5 seconds, with a Pause button first (item 9).
    pub moves: bool,
    /// Its titles, in the source's order.
    pub covers: Vec<CarouselCover>,
}

/// One title of the carousel (items 6 and 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarouselCover {
    /// The Instance, for the link to its record.
    pub id: i64,
    /// Its title, also the text alternative of its cover.
    pub title: String,
    /// Its first contributor.
    pub contributor: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// The address of its cover's thumbnail, the size of Strip.
    pub thumbnail: Option<String>,
    /// The address of its cover's image, the larger size of Coverflow and Spotlight.
    pub image: Option<String>,
    /// The sketch of its cover, when the server made one.
    pub sketch: Option<String>,
    /// "Title 3 of 12", which the live region says when the reader moves to it.
    pub position: String,
}

impl CarouselCover {
    /// What lies under its cover: its sketch, else the drawing made from its title.
    #[must_use]
    pub fn drawn(&self) -> String {
        backdrop(self.sketch.as_deref(), &self.title)
    }

    /// Whether [`Self::drawn`] is the cover's own sketch.
    #[must_use]
    pub fn sketched(&self) -> bool {
        self.sketch.as_deref().and_then(sketched_cover).is_some()
    }
}
