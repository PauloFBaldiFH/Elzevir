// SPDX-License-Identifier: GPL-3.0-or-later
//! The relation map: entities as blocks joined by cords, with the same relations as a list
//! (docs/specs/interface/relation-map.md). A module declares columns, blocks and ties; the
//! drawing and the list both come from that declaration, so no cord lacks its line.

use askama::Template;

use crate::I18n;

/// A relation map and its list.
#[derive(Template)]
#[template(path = "relation_map.html")]
pub struct RelationMap<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the map is of, its heading.
    pub heading: String,
    /// The columns, from left to right.
    pub columns: Vec<RelationColumn>,
}

/// A column: the blocks of one kind of entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationColumn {
    /// Its heading.
    pub heading: String,
    /// Its look, a name of the map's style sheet.
    pub look: &'static str,
    /// Its blocks, from top to bottom.
    pub blocks: Vec<RelationBlock>,
    /// The address and the words of the ones it leaves out.
    pub more: Option<(String, String)>,
}

/// An entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationBlock {
    /// Its name on the page, unique there, such as `fasciculo-12`.
    pub id: String,
    /// What it is, in words.
    pub kind: String,
    /// How it is called.
    pub name: String,
    /// Its page, when the person may open one.
    pub href: Option<String>,
    /// Whether it is the entity of the page shown.
    pub current: bool,
    /// More about it, a line each.
    pub details: Vec<String>,
    /// What ties it to blocks further left.
    pub ties: Vec<Tie>,
}

/// A relation of a block with one further left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tie {
    /// The other block's `id`.
    pub to: String,
    /// What this block says of the other ("issue of").
    pub back: String,
    /// What the other says of this one ("issue").
    pub onward: String,
    /// Which of the two the cord carries.
    pub carries: Carries,
    /// Why the cord is broken, when it is.
    pub broken: Option<String>,
}

/// The words a cord carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carries {
    /// Those of the block on the right.
    Back,
    /// Those of the block on the left.
    Onward,
}

impl Tie {
    /// The words on the cord: the reason it is broken, else the relation.
    #[must_use]
    pub fn label(&self) -> &str {
        self.broken.as_deref().unwrap_or(match self.carries {
            Carries::Back => &self.back,
            Carries::Onward => &self.onward,
        })
    }
}

/// The relations of one block, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationGroup<'m> {
    /// The block.
    pub of: &'m RelationBlock,
    /// One line a relation.
    pub lines: Vec<RelationLine<'m>>,
}

/// A relation as text, read from one of its ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationLine<'m> {
    /// The words of this end.
    pub relation: &'m str,
    /// The block at the other end.
    pub to: &'m RelationBlock,
    /// Why the cord is broken, when it is.
    pub broken: Option<&'m str>,
}

impl RelationMap<'_> {
    fn blocks(&self) -> impl Iterator<Item = &RelationBlock> {
        self.columns.iter().flat_map(|column| &column.blocks)
    }

    /// The ties of `block` to blocks that are in the map.
    fn ties<'m>(
        &'m self,
        block: &'m RelationBlock,
    ) -> impl Iterator<Item = (&'m Tie, &'m RelationBlock)> {
        block
            .ties
            .iter()
            .filter_map(|tie| Some((tie, self.blocks().find(|other| other.id == tie.to)?)))
    }

    /// The names of the blocks `block` is tied to, separated by spaces, as the drawing
    /// reads them.
    #[must_use]
    pub fn parents(&self, block: &RelationBlock) -> String {
        self.joined(block, " ", |tie| Some(&tie.to))
    }

    /// The words of its cords, in the same order, separated by `|`.
    #[must_use]
    pub fn labels(&self, block: &RelationBlock) -> String {
        self.joined(block, "|", |tie| Some(tie.label()))
    }

    /// The names of the blocks it has a broken cord with, separated by spaces.
    #[must_use]
    pub fn broken(&self, block: &RelationBlock) -> String {
        self.joined(block, " ", |tie| tie.broken.as_ref().map(|_| &*tie.to))
    }

    fn joined<'m>(
        &'m self,
        block: &'m RelationBlock,
        separator: &str,
        part: impl Fn(&'m Tie) -> Option<&'m str>,
    ) -> String {
        self.ties(block)
            .filter_map(|(tie, _)| part(tie))
            .collect::<Vec<_>>()
            .join(separator)
    }

    /// The list: every relation, once at each of its ends.
    #[must_use]
    pub fn groups(&self) -> Vec<RelationGroup<'_>> {
        self.blocks()
            .map(|of| {
                let back = self.ties(of).map(|(tie, to)| RelationLine {
                    relation: &tie.back,
                    to,
                    broken: tie.broken.as_deref(),
                });
                let onward = self.blocks().flat_map(|to| {
                    to.ties
                        .iter()
                        .filter(|tie| tie.to == of.id)
                        .map(move |tie| RelationLine {
                            relation: &tie.onward,
                            to,
                            broken: tie.broken.as_deref(),
                        })
                });
                RelationGroup {
                    of,
                    lines: back.chain(onward).collect(),
                }
            })
            .filter(|group| !group.lines.is_empty())
            .collect()
    }

    /// "8 relationships", each counted once.
    #[must_use]
    pub fn total(&self) -> String {
        let cords: usize = self.blocks().map(|block| self.ties(block).count()).sum();
        self.t.get_numbers(
            "relation-map-total",
            &[("count", u64::try_from(cords).unwrap_or(u64::MAX))],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, ties: Vec<Tie>) -> RelationBlock {
        RelationBlock {
            id: id.to_owned(),
            kind: "Kind".to_owned(),
            name: format!("Name of {id}"),
            href: None,
            current: false,
            details: Vec::new(),
            ties,
        }
    }

    fn tie(to: &str, broken: Option<&str>) -> Tie {
        Tie {
            to: to.to_owned(),
            back: "issue of".to_owned(),
            onward: "issue".to_owned(),
            carries: Carries::Back,
            broken: broken.map(str::to_owned),
        }
    }

    fn map(t: &I18n) -> RelationMap<'_> {
        let column = |blocks| RelationColumn {
            heading: "Column".to_owned(),
            look: "issue",
            blocks,
            more: None,
        };
        RelationMap {
            t,
            heading: "Map".to_owned(),
            columns: vec![
                column(vec![block("a-1", Vec::new())]),
                column(vec![
                    block("b-1", vec![tie("a-1", None)]),
                    block("b-2", vec![tie("a-1", Some("late")), tie("gone-9", None)]),
                ]),
            ],
        }
    }

    #[test]
    fn every_cord_is_a_line_at_both_of_its_ends() {
        let t = I18n::english().unwrap();
        let map = map(&t);
        let lines: Vec<(&str, &str, &str, Option<&str>)> = map
            .groups()
            .iter()
            .flat_map(|group| {
                group
                    .lines
                    .iter()
                    .map(|line| (&*group.of.id, line.relation, &*line.to.id, line.broken))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            lines,
            [
                ("a-1", "issue", "b-1", None),
                ("a-1", "issue", "b-2", Some("late")),
                ("b-1", "issue of", "a-1", None),
                ("b-2", "issue of", "a-1", Some("late")),
            ]
        );
    }

    #[test]
    fn a_tie_to_a_block_outside_the_map_is_not_drawn() {
        let t = I18n::english().unwrap();
        let map = map(&t);
        let blocks: Vec<&RelationBlock> = map.blocks().collect();
        let drawn: Vec<(String, String, String)> = blocks
            .iter()
            .map(|block| (map.parents(block), map.labels(block), map.broken(block)))
            .collect();
        let of = |parents: &str, labels: &str, broken: &str| {
            (parents.to_owned(), labels.to_owned(), broken.to_owned())
        };
        assert_eq!(
            drawn,
            [
                of("", "", ""),
                of("a-1", "issue of", ""),
                of("a-1", "late", "a-1"),
            ]
        );
    }
}
