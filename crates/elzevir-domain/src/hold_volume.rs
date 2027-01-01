// SPDX-License-Identifier: GPL-3.0-or-later
//! The volumes of a title that a hold may ask for (docs/specs/circulation/volume-holds.md).

use crate::catalog::ItemId;

/// A volume a hold may ask for, with the Item the hold is placed through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldVolume {
    /// An Item of the volume, that has a barcode.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// The volume as the Item says it.
    pub volume: String,
}

/// Whether two texts say the same volume: the capitals and the spaces do not count.
#[must_use]
pub fn same_volume(one: &str, other: &str) -> bool {
    let key = |text: &str| -> String {
        text.chars()
            .filter(|c| *c != ' ')
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    key(one) == key(other)
}

/// The volumes of a title in the order of their numbers, one line each, from what each of its
/// Items says. None when there is nothing to choose: every Item says the same, or none says
/// anything (item 2).
#[must_use]
pub fn volumes_of(items: &[(ItemId, Option<String>, Option<String>)]) -> Vec<HoldVolume> {
    let mut found: Vec<HoldVolume> = Vec::new();
    let mut said: Vec<&str> = Vec::new();
    let mut silent = false;
    for (item, barcode, volume) in items {
        let Some(volume) = volume else {
            silent = true;
            continue;
        };
        if !said.iter().any(|said| same_volume(said, volume)) {
            said.push(volume);
        }
        if let Some(barcode) = barcode
            && !found.iter().any(|seen| same_volume(&seen.volume, volume))
        {
            found.push(HoldVolume {
                item: *item,
                barcode: barcode.clone(),
                volume: volume.clone(),
            });
        }
    }
    if said.len() < 2 && !silent {
        return Vec::new();
    }
    found.sort_by_cached_key(|volume| in_order(&volume.volume));
    found
}

/// A piece of a text to sort by: numbers count as numbers, and come before words.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number(u64),
    Words(String),
}

/// The text cut into numbers and words, so that volume 10 comes after volume 2.
fn in_order(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let end = if digits > 0 {
            digits
        } else {
            rest.find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len())
        };
        let (piece, after) = rest.split_at(end);
        pieces.push(match piece.parse() {
            Ok(number) if digits > 0 => Piece::Number(number),
            _ => Piece::Words(piece.trim().to_lowercase()),
        });
        rest = after.trim_start();
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(items: &[Option<&str>]) -> Vec<String> {
        let items: Vec<_> = (1..)
            .zip(items)
            .map(|(id, volume)| {
                (
                    ItemId(id),
                    Some(format!("{id:04}")),
                    volume.map(str::to_owned),
                )
            })
            .collect();
        volumes_of(&items)
            .into_iter()
            .map(|volume| format!("{} by {}", volume.volume, volume.barcode))
            .collect()
    }

    #[test]
    fn each_volume_is_offered_once_in_the_order_of_its_number() {
        assert_eq!(
            names(&[Some("v. 10"), Some("v. 2"), Some("V.2"), Some("v. 1")]),
            ["v. 1 by 0004", "v. 2 by 0002", "v. 10 by 0001"]
        );
    }

    #[test]
    fn a_title_whose_items_say_the_same_has_nothing_to_choose() {
        assert!(names(&[]).is_empty());
        assert!(names(&[None, None]).is_empty());
        assert!(names(&[Some("v. 1"), Some("v.1")]).is_empty());
        assert_eq!(names(&[Some("index"), None]), ["index by 0001"]);
    }

    #[test]
    fn a_volume_whose_items_have_no_barcode_is_not_offered() {
        let items = [
            (ItemId(1), None, Some("v. 1".to_owned())),
            (ItemId(2), Some("0002".to_owned()), Some("v. 2".to_owned())),
        ];
        assert_eq!(volumes_of(&items).len(), 1);
    }

    #[test]
    fn a_number_past_every_counter_is_sorted_as_words() {
        let long = "v. 99999999999999999999999";
        assert_eq!(names(&[Some(long), Some("v. 1")]).len(), 2);
    }
}
