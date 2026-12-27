// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's overlay rules for the switch: which fields an import may change, by tag, read into
//! the library's four answers by group of fields (docs/specs/catalog/record-matching.md,
//! item 25).

use elzevir_domain::overlay::{Overlay, OverlayRules};

use super::dump::Row;
use super::text;

/// The filter of a rule for the records of a staged import.
const IMPORT: &str = "batchimport";

/// The filter of a rule for every way in, and the tag of one for every field.
const ANY: &str = "*";

/// Whether the switch reads a rule: one of an import, or of every way in, with a tag it
/// understands. Those of one person or one category have no place here.
pub(crate) fn comes(module: &str, filter: &str, tag: &str) -> bool {
    module == "source" && [IMPORT, ANY].contains(&filter) && Tag::read(tag).is_some()
}

/// The tags of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tag {
    /// Every tag no other rule names.
    Any,
    /// One tag.
    One(String),
    /// Those a pattern takes: the digits each of the three places may have, in each of its
    /// alternatives.
    Pattern(Vec<[String; 3]>),
}

impl Tag {
    /// Koha keeps a tag, `*`, or a regular expression matched against the whole tag. Of those,
    /// this reads digits, `.`, `\d` and classes such as `[1-7]` in each place, and
    /// alternatives between bars, which is what a rule about tags is made of.
    fn read(tag: &str) -> Option<Self> {
        if tag == ANY {
            return Some(Self::Any);
        }
        if tag.len() == 3 && tag.bytes().all(|b| b.is_ascii_digit()) {
            return Some(Self::One(tag.to_owned()));
        }
        tag.split('|')
            .map(places)
            .collect::<Option<Vec<_>>>()
            .map(Self::Pattern)
    }

    fn takes(&self, tag: &str) -> bool {
        match self {
            Self::Any => false,
            Self::One(one) => one == tag,
            Self::Pattern(alternatives) => alternatives.iter().any(|places| {
                places
                    .iter()
                    .zip(tag.chars())
                    .all(|(digits, digit)| digits.contains(digit))
            }),
        }
    }
}

/// The digits each place of the pattern may have, or `None` when it is written otherwise.
fn places(pattern: &str) -> Option<[String; 3]> {
    const DIGITS: &str = "0123456789";
    let mut chars = pattern.chars();
    let mut places = Vec::new();
    while let Some(c) = chars.next() {
        places.push(match c {
            '0'..='9' => c.to_string(),
            '.' => DIGITS.to_owned(),
            '\' if chars.next() == Some('d') => DIGITS.to_owned(),
            '[' => {
                let mut class = String::new();
                loop {
                    match chars.next()? {
                        ']' => break,
                        inside => class.push(inside),
                    }
                }
                class_digits(&class)?
            }
            _ => return None,
        });
    }
    places.try_into().ok()
}

/// The digits of a class such as `1-7`, `16` or `^9`.
fn class_digits(class: &str) -> Option<String> {
    let (inverted, class) = match class.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, class),
    };
    let mut named = String::new();
    let mut chars = class.chars().peekable();
    while let Some(from) = chars.next() {
        let to = if chars.next_if_eq(&'-').is_some() {
            chars.next()?
        } else {
            from
        };
        if !from.is_ascii_digit() || !to.is_ascii_digit() {
            return None;
        }
        named.extend(from..=to);
    }
    Some(
        ('0'..='9')
            .filter(|digit| named.contains(*digit) != inverted)
            .collect(),
    )
}

/// The rules of one filter, the latest first, as Koha prefers them.
struct Rules(Vec<(Tag, Overlay)>);

impl Rules {
    fn of(rows: &[Row], filter: &str) -> Self {
        let mut read: Vec<(u64, Tag, Overlay)> = rows
            .iter()
            .filter(|row| {
                text(row, "module").as_deref() == Some("source")
                    && text(row, "filter").as_deref() == Some(filter)
            })
            .filter_map(|row| {
                let mark = |name| text(row, name).is_some_and(|mark| mark != "0");
                Some((
                    super::number(text(row, "id").as_deref()).unwrap_or(0),
                    Tag::read(&text(row, "tag")?)?,
                    Overlay::from_koha(
                        mark("add"),
                        mark("append"),
                        mark("remove"),
                        mark("delete"),
                    ),
                ))
            })
            .collect();
        read.sort_by_key(|(id, _, _)| std::cmp::Reverse(*id));
        Self(read.into_iter().map(|(_, tag, rule)| (tag, rule)).collect())
    }

    fn find(&self, wanted: impl Fn(&Tag) -> bool) -> Option<Overlay> {
        self.0
            .iter()
            .find(|(tag, _)| wanted(tag))
            .map(|(_, rule)| *rule)
    }

    /// The rule that names `tag`, itself before a pattern.
    fn named(&self, tag: &str) -> Option<Overlay> {
        self.find(|named| matches!(named, Tag::One(one) if one == tag))
            .or_else(|| self.find(|named| named.takes(tag)))
    }

    fn any(&self) -> Option<Overlay> {
        self.find(|tag| *tag == Tag::Any)
    }
}

/// What the rules of a Koha say of a staged import. A group whose tags have different rules
/// takes the one that keeps more.
///
/// Koha: `Koha::MarcOverlayRules::context_rules`
pub(super) fn read(rows: &[Row]) -> OverlayRules {
    let import = Rules::of(rows, IMPORT);
    let every = Rules::of(rows, ANY);
    // A rule of the import for every field leaves nothing to those of every way in.
    let falls_back = import.any().is_none();
    let rule = |tag: &str| {
        import
            .named(tag)
            .or_else(|| every.named(tag).filter(|_| falls_back))
    };
    let rest = import
        .any()
        .or_else(|| every.any())
        .unwrap_or(Overlay::Replace);
    OverlayRules::from_each(|_, tags| {
        tags.iter()
            .map(|tag| rule(&format!("{tag:03}")).unwrap_or(rest))
            .max()
            .unwrap_or(rest)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of `marc_overlay_rules`: filter, tag and the four marks, in the order they were
    /// made.
    fn rules(rows: &[(&str, &str, &str)]) -> OverlayRules {
        let rows: Vec<Row> = (1..)
            .zip(rows)
            .map(|(id, (filter, tag, marks))| {
                let mut row: Row = [
                    ("id", id.to_string()),
                    ("module", "source".to_owned()),
                    ("filter", (*filter).to_owned()),
                    ("tag", (*tag).to_owned()),
                ]
                .into_iter()
                .map(|(name, value)| (name, Some(value.into_bytes())))
                .collect();
                for (name, mark) in ["add", "append", "remove", "delete"]
                    .into_iter()
                    .zip(marks.chars())
                {
                    row.push((name, Some(mark.to_string().into_bytes())));
                }
                row
            })
            .collect();
        read(&rows)
    }

    #[test]
    fn each_tag_leads_to_its_group() {
        let read = rules(&[
            ("*", "245", "0000"),
            ("batchimport", "6..", "1100"),
            ("batchimport", "520", "1000"),
            ("*", "*", "1110"),
        ]);
        assert_eq!(read.of("title"), Overlay::Protect);
        assert_eq!(read.of("subject"), Overlay::Join);
        assert_eq!(read.of("genre_form"), Overlay::Join);
        assert_eq!(read.of("summary"), Overlay::Fill);
        assert_eq!(read.of("other"), Overlay::KeepMissing);
    }

    #[test]
    fn a_rule_of_the_import_comes_before_one_of_every_way_in() {
        let read = rules(&[
            ("*", "520", "0000"),
            ("batchimport", "5\d\d", "1111"),
            ("*", "250", "0000"),
        ]);
        assert_eq!(read.of("summary"), Overlay::Replace);
        assert_eq!(read.of("edition"), Overlay::Protect);
        // One of the import for every field leaves nothing to the others.
        let read = rules(&[("*", "250", "0000"), ("batchimport", "*", "1111")]);
        assert!(read.replaces_all());
    }

    #[test]
    fn of_two_rules_the_latest_is_followed_and_the_group_keeps_more() {
        let read = rules(&[("*", "250", "0000"), ("*", "250", "1000")]);
        assert_eq!(read.of("edition"), Overlay::Fill);
        let read = rules(&[("*", "700", "0000"), ("*", "100", "1111")]);
        assert_eq!(read.of("contribution"), Overlay::Protect);
        assert!(rules(&[]).replaces_all());
    }

    #[test]
    fn a_pattern_is_read_or_stays_in_the_report() {
        for (pattern, takes, leaves) in [
            ("6..", "650", "560"),
            ("[17]\d\d", "700", "600"),
            ("[^9]..", "856", "952"),
            ("0[1-9].|6..", "082", "008"),
        ] {
            let tag = Tag::read(pattern).unwrap();
            assert!(tag.takes(takes), "{pattern}");
            assert!(!tag.takes(leaves), "{pattern}");
            assert!(comes("source", "*", pattern), "{pattern}");
        }
        for pattern in ["", "6", "6.*", "(100|700)", "[a-z]..", "6[1", "6...", "\w.."] {
            assert_eq!(Tag::read(pattern), None, "{pattern}");
        }
        assert!(!comes("source", "z3950", "245"));
        assert!(!comes("categorycode", "*", "245"));
    }
}
