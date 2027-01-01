// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether what a style draws can still be read: the contrast of each part it changes, in
//! the light and dark themes (docs/specs/interface/library-style.md, items 13 and 14).

use super::parts::{PARTS, Part, Tone};
use super::values::{Means, Rgb};
use super::{Rule, Style};

/// The least contrast of a text with what is behind it (WCAG 2.2, level AA).
pub(super) const LEAST_CONTRAST: f64 = 4.5;

/// One of the two themes of the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    /// The light theme.
    Light,
    /// The dark theme.
    Dark,
}

impl Theme {
    pub(super) fn named(name: &str) -> Option<Self> {
        [Self::Light, Self::Dark]
            .into_iter()
            .find(|theme| name.eq_ignore_ascii_case(theme.as_str()))
    }

    /// Its name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Its name and the other's.
    pub(super) const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Light => ("light", "dark"),
            Self::Dark => ("dark", "light"),
        }
    }
}

/// The colors a page has in one theme before any style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// The text.
    pub text: Rgb,
    /// The text of less weight.
    pub muted: Rgb,
    /// The accent of the library, which the links have.
    pub accent: Rgb,
    /// Behind a card.
    pub surface: Rgb,
    /// Behind the page.
    pub page: Rgb,
}

/// The colors of the two themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The light theme.
    pub light: Colors,
    /// The dark theme.
    pub dark: Colors,
}

/// A part whose text is hard to read with the style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Faint {
    /// The part.
    pub part: &'static str,
    /// Whether it is so only under the pointer.
    pub hover: bool,
    /// The theme.
    pub theme: Theme,
    /// The contrast found; `None` over an image, where it cannot be told.
    pub contrast: Option<f64>,
}

/// What is behind a text.
#[derive(Clone, Copy)]
enum Ground {
    Color(Rgb),
    Image,
}

/// The paper and ink of the notes of the home, which are the same in both themes.
const NOTES: [(Rgb, Rgb); 4] = [
    (Rgb(0x24, 0x4b, 0x5e), Rgb(0xcf, 0xef, 0xfc)),
    (Rgb(0x5c, 0x48, 0x10), Rgb(0xff, 0xf0, 0xa8)),
    (Rgb(0x5a, 0x3b, 0x4b), Rgb(0xff, 0xd4, 0xe7)),
    (Rgb(0x33, 0x51, 0x3f), Rgb(0xd8, 0xef, 0xb6)),
];

/// One way the page can be: a theme and, when rules hold only in some widths, those rules.
struct Scene<'a> {
    rules: Vec<&'a Rule>,
    colors: Colors,
}

impl Style {
    /// The parts it leaves hard to read over `palette`, each once for each theme, with the
    /// worst contrast found.
    #[must_use]
    pub fn faint(&self, palette: &Palette) -> Vec<Faint> {
        let mut widths: Vec<&[String]> = vec![&[]];
        for rule in &self.rules {
            if !widths.contains(&rule.when.widths.as_slice()) {
                widths.push(&rule.when.widths);
            }
        }
        let mut found: Vec<Faint> = Vec::new();
        for (theme, colors) in [(Theme::Light, palette.light), (Theme::Dark, palette.dark)] {
            for width in &widths {
                let holds = |rule: &&Rule| {
                    rule.when.theme.is_none_or(|one| one == theme)
                        && (rule.when.widths.is_empty() || rule.when.widths == *width)
                };
                let scene = Scene {
                    rules: self.rules.iter().filter(holds).collect(),
                    colors,
                };
                for part in PARTS {
                    for hover in [false, true] {
                        let Some(Weak { contrast }) = scene.weak(part, hover) else {
                            continue;
                        };
                        add(
                            &mut found,
                            Faint {
                                part: part.name,
                                hover,
                                theme,
                                contrast,
                            },
                        );
                    }
                }
            }
        }
        // A part that is hard to read all the time is not told again for the pointer.
        let always: Vec<_> = (found.iter().filter(|one| !one.hover))
            .map(|one| (one.part, one.theme))
            .collect();
        found.retain(|one| !one.hover || !always.contains(&(one.part, one.theme)));
        found
    }
}

/// Keeps the worst contrast of each part.
fn add(found: &mut Vec<Faint>, new: Faint) {
    let same = (found.iter_mut())
        .find(|one| (one.part, one.hover, one.theme) == (new.part, new.hover, new.theme));
    match same {
        Some(one) => {
            one.contrast = match (one.contrast, new.contrast) {
                (Some(before), Some(now)) => Some(before.min(now)),
                (before, now) => before.or(now),
            }
        }
        None => found.push(new),
    }
}

/// A part that is hard to read, and its contrast; `None` over an image.
struct Weak {
    contrast: Option<f64>,
}

impl Scene<'_> {
    /// The contrast of `part` when it is under the least, or over an image; `None` when it is
    /// read well, or the style did not touch it.
    fn weak(&self, part: &Part, hover: bool) -> Option<Weak> {
        let text = self.text(part, hover);
        let ground = self.ground(part, hover);
        if part.takes == [super::Takes::Ground] || (text.is_none() && ground.is_none()) {
            return None;
        }
        let pairs: Vec<(Rgb, Ground)> = if part.name == "news-item" {
            (NOTES.iter())
                .map(|(ink, paper)| {
                    (
                        text.unwrap_or(*ink),
                        ground.unwrap_or(Ground::Color(*paper)),
                    )
                })
                .collect()
        } else {
            let own = match part.tone {
                Tone::Text => self.colors.text,
                Tone::Muted => self.colors.muted,
                Tone::Accent => self.colors.accent,
            };
            let behind = if part.on_the_page() {
                self.colors.page
            } else {
                self.colors.surface
            };
            vec![(text.unwrap_or(own), ground.unwrap_or(Ground::Color(behind)))]
        };
        let mut worst: Option<f64> = None;
        for (text, ground) in pairs {
            let Ground::Color(ground) = ground else {
                return Some(Weak { contrast: None });
            };
            let contrast = text.contrast(ground);
            worst = Some(worst.map_or(contrast, |before| before.min(contrast)));
        }
        worst
            .filter(|contrast| *contrast < LEAST_CONTRAST)
            .map(|contrast| Weak {
                contrast: Some(contrast),
            })
    }

    /// The color the style gives the text of `part`.
    fn text(&self, part: &Part, hover: bool) -> Option<Rgb> {
        self.last(part, hover, |means| match means {
            Means::TextColor(color) => Some(color),
            Means::GroundColor(_) | Means::GroundImage(_) | Means::Nothing => None,
        })
    }

    /// What the style puts behind `part`, itself or on the part it is drawn on.
    fn ground(&self, part: &Part, hover: bool) -> Option<Ground> {
        let image = self.last(part, hover, |means| match means {
            Means::GroundImage(_) => Some(Ground::Image),
            Means::GroundColor(_) | Means::TextColor(_) | Means::Nothing => None,
        });
        let color = || {
            self.last(part, hover, |means| match means {
                Means::GroundColor(color) => Some(Ground::Color(color)),
                Means::GroundImage(_) | Means::TextColor(_) | Means::Nothing => None,
            })
        };
        let under = || {
            let on = Part::named(part.on?)?;
            self.ground(on, hover).or_else(|| self.ground(on, false))
        };
        image.or_else(color).or_else(under)
    }

    /// The last thing of a kind set on `part`, where what is set under the pointer goes over
    /// the rest.
    fn last<T>(&self, part: &Part, hover: bool, of: impl Fn(Means) -> Option<T>) -> Option<T> {
        let find = |state: bool| {
            (self.rules.iter().rev())
                .filter(|rule| {
                    rule.parts
                        .iter()
                        .any(|one| *one.0 == *part && one.1 == state)
                })
                .flat_map(|rule| rule.sets.iter().rev())
                .find_map(|set| of(set.means))
        };
        hover.then(|| find(true)).flatten().or_else(|| find(false))
    }
}
