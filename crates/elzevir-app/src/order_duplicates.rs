// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying chosen order lines into an open basket (docs/specs/acquisitions/orders.md,
//! item 21; Koha: `Koha::Acquisition::Order::duplicate_to`, `duplicate_orders.pl`). Each
//! copy is a new line with the same record, terms and prices, nothing received,
//! invoiced or cancelled, created by the staff member today; the fund and the two notes
//! may be given once for all copies. The Items of a line are copied without barcodes.

use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{LineRefusal, MAX_LINE_NOTE};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
use crate::order_lines::{LineChangeRefusal, LineId};

/// Most lines copied at once; `duplicate_orders.pl` sets no limit, but a form names
/// each line.
pub const MAX_DUPLICATED_LINES: usize = 500;

/// Lines to copy into an open basket (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineDuplication {
    /// The lines copied, of any basket, vendor or status.
    pub lines: Vec<LineId>,
    /// The open basket the copies go to.
    pub basket: BasketId,
    /// The fund of every copy; each keeps its line's fund when `None`.
    pub fund: Option<FundId>,
    /// The note of every copy; each keeps its line's note when `None`.
    pub note: Option<String>,
    /// The note for the vendor of every copy; each keeps its line's when `None`.
    pub vendor_note: Option<String>,
    /// The library's today, the day the copies are created on.
    pub today: Date,
}

impl LineDuplication {
    /// The duplication with each line named once, in the order given, and its notes
    /// trimmed.
    ///
    /// # Errors
    /// [`LineChangeRefusal::NoLinesChosen`] and [`LineChangeRefusal::TooManyLines`] for no
    /// line or more than [`MAX_DUPLICATED_LINES`], and the note refusals of a line.
    pub fn checked(mut self) -> Result<Self, LineChangeRefusal> {
        let mut seen = std::collections::BTreeSet::new();
        self.lines.retain(|line| seen.insert(*line));
        if self.lines.is_empty() {
            return Err(LineChangeRefusal::NoLinesChosen);
        }
        if self.lines.len() > MAX_DUPLICATED_LINES {
            return Err(LineChangeRefusal::TooManyLines);
        }
        self.note = trimmed(self.note, LineRefusal::NoteTooLong)?;
        self.vendor_note = trimmed(self.vendor_note, LineRefusal::VendorNoteTooLong)?;
        Ok(self)
    }
}

/// A note given for every copy, trimmed, or `refusal` when it is too long.
fn trimmed(
    note: Option<String>,
    refusal: LineRefusal,
) -> Result<Option<String>, LineChangeRefusal> {
    let Some(note) = note else {
        return Ok(None);
    };
    let note = note.trim();
    if note.chars().count() > MAX_LINE_NOTE {
        return Err(refusal.into());
    }
    Ok(Some(note.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(lines: Vec<i64>) -> LineDuplication {
        LineDuplication {
            lines: lines.into_iter().map(LineId).collect(),
            basket: BasketId(1),
            fund: None,
            note: Some("  Para a sala infantil  ".to_owned()),
            vendor_note: None,
            today: jiff::civil::date(2027, 3, 10),
        }
    }

    #[test]
    fn lines_are_named_once_and_notes_trimmed() {
        let checked = asked(vec![3, 1, 3]).checked().unwrap();
        assert_eq!(checked.lines, [LineId(3), LineId(1)]);
        assert_eq!(checked.note.as_deref(), Some("Para a sala infantil"));
        assert_eq!(checked.vendor_note, None);
    }

    #[test]
    fn no_lines_too_many_lines_and_long_notes_are_refused() {
        assert_eq!(
            asked(Vec::new()).checked(),
            Err(LineChangeRefusal::NoLinesChosen)
        );
        let many = (0..=i64::try_from(MAX_DUPLICATED_LINES).unwrap()).collect();
        assert_eq!(asked(many).checked(), Err(LineChangeRefusal::TooManyLines));
        let mut long = asked(vec![1]);
        long.vendor_note = Some("x".repeat(MAX_LINE_NOTE + 1));
        assert_eq!(
            long.checked(),
            Err(LineChangeRefusal::Invalid(LineRefusal::VendorNoteTooLong))
        );
    }
}
