// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a routing list (docs/specs/serials/routing-lists.md, items 1 to 4): the
//! patrons who read a subscription's issues, one after the other, each at most once, at
//! positions 1, 2, 3… with no gaps. A list is kept as its patrons in order, so a position
//! is always the place in that order plus one.

/// The most patrons one list holds (item 2).
pub const MAX_PATRONS: usize = 500;

/// The most characters of a list's note (item 5).
pub const MAX_NOTE_CHARS: usize = 2_000;

/// What adding patrons did (item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added<T> {
    /// The list after the change.
    pub list: Vec<T>,
    /// How many patrons joined the end of the list.
    pub joined: usize,
    /// How many were on the list already, or named twice, and changed nothing.
    pub already: usize,
}

/// Why adding patrons was refused (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RoutingRefusal {
    /// The list would hold more than [`MAX_PATRONS`] patrons.
    #[error("a routing list holds at most {MAX_PATRONS} patrons")]
    TooMany,
}

/// `list` with each of `patrons` at its end, in the order given; one already on the list,
/// or named again, is no change.
///
/// Koha: `C4::Serials::addroutingmember` (the highest rank plus one), with the duplicate
/// that `serials/routing.pl` ignores.
///
/// # Errors
/// [`RoutingRefusal::TooMany`] when the list would pass [`MAX_PATRONS`]; nothing is added
/// then.
pub fn with_added<T: Copy + Eq>(list: &[T], patrons: &[T]) -> Result<Added<T>, RoutingRefusal> {
    let mut out = list.to_vec();
    let mut already = 0;
    for patron in patrons {
        if out.contains(patron) {
            already += 1;
        } else {
            out.push(*patron);
        }
    }
    if out.len() > MAX_PATRONS {
        return Err(RoutingRefusal::TooMany);
    }
    Ok(Added {
        joined: out.len() - list.len(),
        list: out,
        already,
    })
}

/// `list` with `patron` moved to `position` (from 1); the others keep their order. A
/// position past the end puts the patron last; position 0, or a patron not on the list,
/// changes nothing.
///
/// Koha: `C4::Serials::reorder_members` (takes the member out, puts it back at `rank - 1`,
/// and numbers the list again; a rank of 0 only numbers it again).
#[must_use]
pub fn moved<T: Copy + Eq>(list: &[T], patron: T, position: usize) -> Vec<T> {
    let mut out = list.to_vec();
    let Some(from) = out.iter().position(|it| *it == patron) else {
        return out;
    };
    if position == 0 {
        return out;
    }
    let taken = out.remove(from);
    let to = (position - 1).min(out.len());
    out.insert(to, taken);
    out
}

/// `list` without `patron`; the others keep their order.
///
/// Koha: `C4::Serials::delroutingmember` with a member, which numbers the list again.
#[must_use]
pub fn removed<T: Copy + Eq>(list: &[T], patron: T) -> Vec<T> {
    list.iter().copied().filter(|it| *it != patron).collect()
}

/// `note` as kept: trimmed, none when empty, refused past [`MAX_NOTE_CHARS`] (item 5).
///
/// # Errors
/// The note's length in characters when it is too long.
pub fn kept_note(note: &str) -> Result<Option<String>, usize> {
    let trimmed = note.trim();
    let count = trimmed.chars().count();
    if count > MAX_NOTE_CHARS {
        return Err(count);
    }
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

#[cfg(test)]
#[path = "routing_tests.rs"]
mod tests;
