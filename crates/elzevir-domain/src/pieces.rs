// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces of a kit that the desk counts (docs/specs/circulation/kits.md).
//!
//! A kit is an Item with parts: each piece is a `bf:hasPart` of the Item, a `bf:Item`
//! described in place with its name as the label and `bf:count`. What is missing of each is
//! not description, and is kept apart from it.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::statement::{Resource, Statement, Value};

/// The property of the Item that has its pieces.
pub const PIECES_PROPERTY: &str = "hasPart";
/// Most pieces an Item has (item 1).
pub const MAX_PIECES: usize = 100;
/// Longest name of a piece, in characters (item 1).
pub const MAX_PIECE_NAME: usize = 200;
/// Most units of one piece (item 1).
pub const MAX_PIECE_COUNT: u32 = 9_999;

/// One piece of a kit and how many of it the kit has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// What it is, such as "cards".
    pub name: String,
    /// How many there are.
    pub count: u32,
}

/// A piece of which some are missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingPiece {
    /// The piece's name.
    pub name: String,
    /// How many are missing.
    pub missing: u32,
    /// The day it was first missed.
    pub since: Date,
}

/// A piece as the desk counted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountedPiece {
    /// The piece as it was read, so that a list changed meanwhile is noticed (item 6).
    pub piece: Piece,
    /// How many are here.
    pub here: u32,
}

/// The parts of an Item, as a checkout and a return tell them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartsTold {
    /// The pieces to count and the note of the parts.
    pub parts: String,
    /// What the last count of its pieces already missed (items 8 and 9).
    pub missing: Option<String>,
}

/// Why a list of pieces cannot be written (item 1).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum PiecesRefusal {
    /// More pieces than an Item has.
    #[error("an Item has at most {MAX_PIECES} pieces")]
    TooMany,
    /// A name past its longest.
    #[error("the name of a piece on line {0} is too long")]
    LongName(usize),
    /// None of a piece, or more than [`MAX_PIECE_COUNT`].
    #[error("the number of a piece on line {0} is out of range")]
    BadCount(usize),
    /// A number with no name after it.
    #[error("line {0} has no name")]
    NoName(usize),
    /// The same name twice.
    #[error("{0} is there twice")]
    Repeated(String),
}

/// Why a count cannot be recorded (item 6).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum CountRefusal {
    /// The list is not the one that was counted.
    #[error("the list of pieces changed")]
    Stale,
    /// More of a piece than the kit has.
    #[error("{here} of {name} counted, and the kit has {count}")]
    MoreThanThereAre {
        /// The piece.
        name: String,
        /// How many were counted.
        here: u32,
        /// How many the kit has.
        count: u32,
    },
}

/// The piece `statement` is, when it has exactly the shape of one (item 2).
fn piece(statement: &Statement) -> Option<Piece> {
    let Value::Resource(part) = &statement.value else {
        return None;
    };
    if statement.property != PIECES_PROPERTY || part.class != "Item" {
        return None;
    }
    let [counted] = part.statements.as_slice() else {
        return None;
    };
    let Value::Literal { text, .. } = &counted.value else {
        return None;
    };
    let count = text
        .parse()
        .ok()
        .filter(|count| (1..=MAX_PIECE_COUNT).contains(count))?;
    (counted.property == "count").then_some(Piece {
        name: part.label.clone()?,
        count,
    })
}

/// The pieces in the statements of an Item, in order.
#[must_use]
pub fn pieces_of(statements: &[Statement]) -> Vec<Piece> {
    statements.iter().filter_map(piece).collect()
}

/// Every `bf:hasPart` the Item has once `pieces` is its list: the parts that are no piece to
/// count stay, before them (item 2).
#[must_use]
pub fn parts_with(statements: &[Statement], pieces: &[Piece]) -> Vec<Statement> {
    let others = statements
        .iter()
        .filter(|statement| statement.property == PIECES_PROPERTY && piece(statement).is_none())
        .cloned();
    let pieces = pieces.iter().map(|piece| Statement {
        property: PIECES_PROPERTY.to_owned(),
        value: Value::Resource(Resource {
            class: "Item".to_owned(),
            label: Some(piece.name.clone()),
            statements: vec![Statement {
                property: "count".to_owned(),
                value: Value::Literal {
                    text: piece.count.to_string(),
                    language: None,
                },
            }],
        }),
    });
    others.chain(pieces).collect()
}

/// `name` as two of them are compared (item 1).
fn folded(name: &str) -> String {
    name.to_lowercase()
}

/// The pieces typed in `text`, one to a line with the number first (item 3).
///
/// # Errors
///
/// The first line that is no piece, a name given twice, or too many of them.
pub fn read_pieces(text: &str) -> Result<Vec<Piece>, PiecesRefusal> {
    let mut pieces: Vec<Piece> = Vec::new();
    for (line, typed) in (1..).zip(text.lines()) {
        let typed = typed.trim();
        if typed.is_empty() {
            continue;
        }
        let (first, rest) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
        let numbered = first.bytes().all(|byte| byte.is_ascii_digit());
        let (count, name) = if numbered {
            let count = first.parse().map_err(|_| PiecesRefusal::BadCount(line))?;
            (count, rest.trim())
        } else {
            (1, typed)
        };
        if name.is_empty() {
            return Err(PiecesRefusal::NoName(line));
        }
        if !(1..=MAX_PIECE_COUNT).contains(&count) {
            return Err(PiecesRefusal::BadCount(line));
        }
        if name.chars().count() > MAX_PIECE_NAME {
            return Err(PiecesRefusal::LongName(line));
        }
        if pieces
            .iter()
            .any(|piece| folded(&piece.name) == folded(name))
        {
            return Err(PiecesRefusal::Repeated(name.to_owned()));
        }
        pieces.push(Piece {
            name: name.to_owned(),
            count,
        });
    }
    if pieces.len() > MAX_PIECES {
        return Err(PiecesRefusal::TooMany);
    }
    Ok(pieces)
}

/// The pieces as the desk and `952$3` say them: "24 cards, 1 board"; `None` without any.
#[must_use]
pub fn told(pieces: &[Piece]) -> Option<String> {
    let each: Vec<_> = pieces
        .iter()
        .map(|piece| format!("{} {}", piece.count, piece.name))
        .collect();
    (!each.is_empty()).then(|| each.join(", "))
}

/// What is missing, said as [`told`] says the pieces.
#[must_use]
pub fn missing_told(missing: &[MissingPiece]) -> Option<String> {
    let each: Vec<_> = missing
        .iter()
        .map(|piece| format!("{} {}", piece.missing, piece.name))
        .collect();
    (!each.is_empty()).then(|| each.join(", "))
}

/// What of `recorded` still tells of `pieces`, in their order: a piece that left the list is
/// not missed, and no more are missing than there are (section 4, cases 1 and 2).
#[must_use]
pub fn still_missing(pieces: &[Piece], recorded: &[MissingPiece]) -> Vec<MissingPiece> {
    pieces
        .iter()
        .filter_map(|piece| {
            let known = recorded.iter().find(|known| known.name == piece.name)?;
            Some(MissingPiece {
                missing: known.missing.min(piece.count),
                ..known.clone()
            })
        })
        .filter(|piece| piece.missing > 0)
        .collect()
}

/// What is missing after `counted`, a count made on `today` of a kit that has `pieces` and
/// missed `before` (item 6).
///
/// # Errors
///
/// When the list counted is not the kit's, or more was counted than there is.
pub fn missing_after(
    (pieces, before): (&[Piece], &[MissingPiece]),
    counted: &[CountedPiece],
    today: Date,
) -> Result<Vec<MissingPiece>, CountRefusal> {
    if !pieces.iter().eq(counted.iter().map(|one| &one.piece)) {
        return Err(CountRefusal::Stale);
    }
    let mut missing = Vec::new();
    for CountedPiece { piece, here } in counted {
        let Some(gone) = piece.count.checked_sub(*here) else {
            return Err(CountRefusal::MoreThanThereAre {
                name: piece.name.clone(),
                here: *here,
                count: piece.count,
            });
        };
        if gone > 0 {
            let known = before.iter().find(|known| known.name == piece.name);
            missing.push(MissingPiece {
                name: piece.name.clone(),
                missing: gone,
                since: known.map_or(today, |known| known.since),
            });
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;
    use crate::statement::{EntityKind, check};

    fn some(count: u32, name: &str) -> Piece {
        Piece {
            name: name.to_owned(),
            count,
        }
    }

    fn missed(missing: u32, name: &str, since: Date) -> MissingPiece {
        MissingPiece {
            name: name.to_owned(),
            missing,
            since,
        }
    }

    fn counted(here: u32, piece: Piece) -> CountedPiece {
        CountedPiece { piece, here }
    }

    #[test]
    fn a_line_is_a_number_and_a_name_or_one_of_what_it_names() {
        assert_eq!(
            read_pieces("24 cards\r\n\n  1   board \n2nd manual\n"),
            Ok(vec![
                some(24, "cards"),
                some(1, "board"),
                some(1, "2nd manual")
            ])
        );
        assert_eq!(read_pieces(" \n"), Ok(Vec::new()));
    }

    #[test]
    fn a_line_that_is_no_piece_is_refused_with_its_number() {
        assert_eq!(read_pieces("2 dice\n24"), Err(PiecesRefusal::NoName(2)));
        assert_eq!(read_pieces("0 dice"), Err(PiecesRefusal::BadCount(1)));
        assert_eq!(read_pieces("10000 dice"), Err(PiecesRefusal::BadCount(1)));
        let past_any_number = format!("{} dice", "9".repeat(40));
        assert_eq!(
            read_pieces(&past_any_number),
            Err(PiecesRefusal::BadCount(1))
        );
        let long = "a".repeat(MAX_PIECE_NAME + 1);
        assert_eq!(read_pieces(&long), Err(PiecesRefusal::LongName(1)));
        assert_eq!(
            read_pieces("2 Peões\n3 peões"),
            Err(PiecesRefusal::Repeated("peões".to_owned()))
        );
        let many: Vec<_> = (0..=MAX_PIECES).map(|n| format!("1 p{n}")).collect();
        assert_eq!(read_pieces(&many.join("\n")), Err(PiecesRefusal::TooMany));
    }

    #[test]
    fn the_pieces_are_parts_of_the_item_and_other_parts_stay() {
        let other = Statement {
            property: PIECES_PROPERTY.to_owned(),
            value: Value::Resource(Resource {
                class: "Item".to_owned(),
                label: Some("Manual".to_owned()),
                statements: Vec::new(),
            }),
        };
        let kept = [other.clone()];
        let pieces = [some(24, "cards"), some(1, "board")];
        let parts = parts_with(&kept, &pieces);
        assert_eq!(parts.first(), Some(&other));
        assert_eq!(check(EntityKind::Item, &parts), Ok(()));
        assert_eq!(pieces_of(&parts), pieces);
        // Written again, the list takes the place of the one before.
        assert_eq!(pieces_of(&parts_with(&parts, &pieces[..1])), pieces[..1]);
        assert_eq!(parts_with(&parts, &[]), kept);
    }

    #[test]
    fn a_count_keeps_the_day_a_piece_was_first_missed() {
        let (then, today) = (date(2027, 1, 5), date(2027, 1, 20));
        let pieces = [some(24, "cards"), some(1, "board"), some(2, "dice")];
        let before = [missed(1, "cards", then), missed(1, "board", then)];
        let [cards, board, dice] = pieces.clone();
        let count = [counted(21, cards), counted(1, board), counted(0, dice)];
        assert_eq!(
            missing_after((&pieces, &before), &count, today),
            Ok(vec![missed(3, "cards", then), missed(2, "dice", today)])
        );
    }

    #[test]
    fn a_count_of_another_list_or_of_too_many_is_refused() {
        let today = date(2027, 1, 20);
        let pieces = [some(24, "cards")];
        let old = [counted(20, some(20, "cards"))];
        assert_eq!(
            missing_after((&pieces, &[]), &old, today),
            Err(CountRefusal::Stale)
        );
        assert_eq!(
            missing_after((&pieces, &[]), &[], today),
            Err(CountRefusal::Stale)
        );
        assert_eq!(
            missing_after((&pieces, &[]), &[counted(25, some(24, "cards"))], today),
            Err(CountRefusal::MoreThanThereAre {
                name: "cards".to_owned(),
                here: 25,
                count: 24
            })
        );
    }

    #[test]
    fn what_was_missing_follows_the_list() {
        let day = date(2027, 1, 5);
        let recorded = [missed(5, "cards", day), missed(1, "figures", day)];
        let pieces = [some(3, "cards"), some(1, "board")];
        assert_eq!(still_missing(&pieces, &recorded), [missed(3, "cards", day)]);
    }

    #[test]
    fn the_desk_says_the_pieces_in_one_line() {
        let pieces = [some(24, "cards"), some(1, "board")];
        assert_eq!(told(&pieces).as_deref(), Some("24 cards, 1 board"));
        assert_eq!(told(&[]), None);
        let missing = [missed(2, "cards", date(2027, 1, 5))];
        assert_eq!(missing_told(&missing).as_deref(), Some("2 cards"));
    }

    proptest! {
        #[test]
        fn what_is_here_and_what_is_missing_add_up(
            counts in prop::collection::vec((1_u32..=MAX_PIECE_COUNT, 0_u32..=MAX_PIECE_COUNT), 0..20)
        ) {
            let pieces: Vec<_> = counts
                .iter()
                .enumerate()
                .map(|(n, (count, _))| some(*count, &format!("p{n}")))
                .collect();
            let count: Vec<_> = pieces
                .iter()
                .zip(&counts)
                .map(|(piece, (count, here))| counted((*here).min(*count), piece.clone()))
                .collect();
            let missing = missing_after((&pieces, &[]), &count, date(2027, 1, 5)).unwrap();
            let gone: u32 = missing.iter().map(|piece| piece.missing).sum();
            let here: u32 = count.iter().map(|one| one.here).sum();
            let all: u32 = pieces.iter().map(|piece| piece.count).sum();
            prop_assert_eq!(gone + here, all);
            prop_assert_eq!(still_missing(&pieces, &missing), missing);
        }

        #[test]
        fn a_list_written_and_read_back_is_the_same(text in "([0-9]{1,4} [a-z]{1,8}\n){0,6}") {
            if let Ok(pieces) = read_pieces(&text) {
                let lines: Vec<_> = pieces.iter().map(|p| format!("{} {}", p.count, p.name)).collect();
                prop_assert_eq!(read_pieces(&lines.join("\n")), Ok(pieces.clone()));
                prop_assert_eq!(pieces_of(&parts_with(&[], &pieces)), pieces);
            }
        }
    }
}
