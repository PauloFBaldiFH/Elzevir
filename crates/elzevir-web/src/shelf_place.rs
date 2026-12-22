// SPDX-License-Identifier: GPL-3.0-or-later
//! What the person reads about the place of a previewed call number on the shelf
//! (docs/specs/catalog/call-number.md, section 22). Advisory: it reserves nothing.

use elzevir_app::call_number::{ShelfArea, ShelfItem, ShelfPlace};
use elzevir_web_templates::I18n;
use serde::Serialize;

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
pub(crate) fn place(t: &I18n, area: ShelfArea, number: &str, place: Option<ShelfPlace>) -> Place {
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
