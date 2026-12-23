// SPDX-License-Identifier: GPL-3.0-or-later
//! What the person reads about the place of a previewed call number on the shelf and the
//! ways to tell it from a shared one (docs/specs/catalog/call-number.md, sections 22 and
//! 23). Advisory: it reserves nothing.

use elzevir_app::call_number::{
    LcOrder, Profile, Request, ShelfArea, ShelfItem, ShelfMatch, ShelfPlace, ShelfProbe,
    ShelfQuery, Way, first_free, in_order,
};
use elzevir_app::items::ItemGridSource;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_web_templates::I18n;
use serde::Serialize;

/// The shelf one previewed call number is compared with.
pub(crate) struct Shelf<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) items: &'a dyn ItemGridSource,
    pub(crate) instance: InstanceId,
    pub(crate) profile: &'a Profile,
    pub(crate) scheme: ShelfScheme,
    /// The area of the profile, for any call number.
    pub(crate) area: ShelfProbe,
    /// The saved Item of the row.
    pub(crate) item: Option<ItemId>,
    /// The class whose authors are compared, for a Library of Congress Cutter.
    pub(crate) class: Option<String>,
}

/// The ways out of a shared call number, ready to be drawn.
#[derive(Debug, Serialize)]
pub(crate) struct Alternatives {
    /// What the choice is about.
    heading: String,
    /// The label of keeping the shared number.
    keep: String,
    /// The call numbers no other book of the area has.
    options: Vec<Choice>,
}

#[derive(Debug, Serialize)]
struct Choice {
    number: String,
    why: String,
    place: Place,
}

impl Shelf<'_> {
    /// Where `number` stands.
    pub(crate) fn place(&self, number: &str) -> Place {
        let query = ShelfQuery {
            // Letter case places a work mark; the check for shared numbers ignores it.
            area: ShelfProbe {
                number: number.to_owned(),
                ..self.area.clone()
            },
            scheme: self.scheme,
            item: self.item,
        };
        let found = self.items.shelf_place(&query).ok();
        place(self.t, self.profile.shelf, number, found)
    }

    /// Whether the Cutter keeps the authors of its class in order (section 34). A shelf that
    /// cannot be read has already been said by [`Self::place`].
    pub(crate) fn order(&self, request: &Request<'_>) -> LcOrder {
        let Some(class) = &self.class else {
            return LcOrder::Kept;
        };
        self.items
            .class_entries(self.instance, &self.area, class)
            .ok()
            .and_then(|books| self.profile.lc_order(request, &books).ok())
            .unwrap_or(LcOrder::Kept)
    }

    /// The ways to tell the book from the ones in `hits`, the closest relation first, and
    /// the Cutter that keeps the alphabetical `order`.
    /// `None` when there is nothing to choose: no other book has the number, and the author
    /// has no other number on the shelf and is in order.
    pub(crate) fn alternatives<'m>(
        &self,
        request: &Request<'_>,
        mut hits: impl Iterator<Item = &'m ShelfMatch>,
        order: LcOrder,
    ) -> Option<Alternatives> {
        let closest = hits.next().map(|hit| hit.kind);
        // Without the author's numbers the other ways are still worth offering.
        let author = self
            .items
            .author_numbers(self.instance, &self.area)
            .unwrap_or_default();
        // A record that no longer gives a number has already been refused by the preview.
        let found = self
            .profile
            .alternatives(request, closest, &author)
            .unwrap_or_default();
        let found = in_order(found, order, closest);
        let probes: Vec<ShelfProbe> = found
            .iter()
            .map(|other| ShelfProbe {
                number: other.number.to_ascii_uppercase(),
                ..self.area.clone()
            })
            .collect();
        // Without the check no number can be called free, so none is offered.
        let taken = self
            .items
            .shelf_matches(self.instance, &probes)
            .unwrap_or_default();
        let free = first_free(found, &taken);
        let first = free.first().map(|other| other.way);
        let options: Vec<Choice> = free
            .into_iter()
            .map(|other| Choice {
                why: self.t.get(match other.way {
                    Way::Established => "alternative-established",
                    Way::Ordered => "alternative-ordered",
                    Way::Recorded => "alternative-recorded",
                    Way::WholeNumber => "alternative-whole-number",
                    Way::ExtraDigit => "alternative-extra-digit",
                    Way::Translator => "alternative-translator",
                    Way::LongerMark => "alternative-longer-mark",
                    Way::LongerWriter => "alternative-longer-writer",
                    Way::Year => "alternative-year",
                }),
                place: self.place(&other.number),
                number: other.number,
            })
            .collect();
        let (heading, keep) = match (closest, options.is_empty()) {
            (None, true) => return None,
            (None, false) => (
                match first {
                    Some(Way::Ordered) => "alternatives-order",
                    Some(Way::Recorded) => "alternatives-recorded",
                    _ => "alternatives-author",
                },
                "alternative-keep-generated",
            ),
            (Some(_), true) => ("alternatives-none", "alternative-keep"),
            (Some(_), false) => ("alternatives-heading", "alternative-keep"),
        };
        Some(Alternatives {
            heading: self.t.get(heading),
            keep: self.t.get(keep),
            options,
        })
    }
}

/// The place of one call number, ready to be drawn.
#[derive(Debug, Serialize)]
pub(crate) struct Place {
    /// The heading, with the area compared.
    heading: String,
    /// The Item before, this call number and the Item after, in shelf order.
    lines: Vec<Line>,
    /// What the list leaves out, or why there is no list.
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

impl Place {
    /// Adds that the authors around the book are out of order, so nothing was suggested.
    pub(crate) fn unclear(mut self, t: &I18n) -> Self {
        let said = t.get("neighbors-unclear");
        self.note = Some(match self.note {
            Some(note) => format!("{note} {said}"),
            None => said,
        });
        self
    }
}

#[derive(Debug, Serialize)]
struct Line {
    /// The call number, empty when nothing stands there.
    number: String,
    /// The title of the Item, or what stands in its place.
    text: String,
    /// Whether this is the call number of the preview.
    here: bool,
}

/// The place of `number` in `area`. `None` for `place` means the shelf could not be read.
fn place(t: &I18n, area: ShelfArea, number: &str, place: Option<ShelfPlace>) -> Place {
    let heading = t.get_with(
        "neighbors-heading",
        "area",
        &t.get(match area {
            ShelfArea::Library | ShelfArea::Off => "shelf-library",
            ShelfArea::Branch => "shelf-branch",
            ShelfArea::Collection => "shelf-collection",
        }),
    );
    let (before, after, unread) = match place {
        Some(ShelfPlace::Between {
            before,
            after,
            unread,
        }) => (before, after, unread),
        other => {
            let key = if other.is_some() {
                "neighbors-unknown"
            } else {
                "neighbors-failed"
            };
            return Place {
                heading,
                lines: Vec::new(),
                note: Some(t.get(key)),
            };
        }
    };
    let neighbor = |item: Option<ShelfItem>, nothing: &str| match item {
        Some(item) => Line {
            number: item.number,
            text: item.title,
            here: false,
        },
        None => Line {
            number: String::new(),
            text: t.get(nothing),
            here: false,
        },
    };
    Place {
        heading,
        lines: vec![
            neighbor(before, "neighbors-first"),
            Line {
                number: number.to_owned(),
                text: t.get("neighbors-here"),
                here: true,
            },
            neighbor(after, "neighbors-last"),
        ],
        note: (unread > 0).then(|| t.get_numbers("neighbors-unread", &[("count", unread)])),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{InstanceId, ItemId};

    use super::*;

    fn read(t: &I18n, found: Option<ShelfPlace>) -> String {
        let shown = place(t, ShelfArea::Branch, "100 B1", found);
        let mut said = vec![shown.heading];
        for line in shown.lines {
            let mark = if line.here { "> " } else { "" };
            said.push(format!("{mark}{} | {}", line.number, line.text));
        }
        said.extend(shown.note);
        said.join("\n")
    }

    #[test]
    fn the_place_reads_in_both_languages() {
        let between = |unread| ShelfPlace::Between {
            before: Some(ShelfItem {
                item: ItemId(1),
                instance: InstanceId(1),
                number: "100 A1".into(),
                title: "Green boat".into(),
            }),
            after: None,
            unread,
        };
        let english = I18n::english().unwrap();
        assert_eq!(
            read(&english, Some(between(0))),
            "Place on the shelf · Home branch\n100 A1 | Green boat\n> 100 B1 | This number\n \
             | Nothing after: it would be the last one"
        );
        assert!(read(&english, Some(between(1))).ends_with(
            "1 saved Item is not in this comparison, because its call number does not follow \
             this classification."
        ));
        let portuguese = I18n::portuguese().unwrap();
        assert_eq!(
            read(&portuguese, Some(between(2))),
            "Lugar na estante · Unidade de origem\n100 A1 | Green boat\n> 100 B1 | Este número\n \
             | Nada depois: seria o último\n2 exemplares salvos ficaram fora desta comparação, \
             porque o número de chamada deles não segue esta classificação."
        );
        for t in [&english, &portuguese] {
            for found in [None, Some(ShelfPlace::Unknown)] {
                let said = read(t, found);
                assert!(
                    !said.contains("neighbors-") && said.lines().count() == 2,
                    "{said}"
                );
            }
        }
    }
}
