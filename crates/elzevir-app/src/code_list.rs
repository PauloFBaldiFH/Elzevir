// SPDX-License-Identifier: GPL-3.0-or-later
//! A list of codes sent at once, one per line (docs/specs/catalog/barcode-scan.md, items
//! 21 to 25). Only the reading of the text lives here: each code is then an operation of
//! its own.

/// The most codes one list may have.
pub const LIMIT: usize = 100;

/// Why a list was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CodeListRefusal {
    /// There is no code in it.
    #[error("the list has no code")]
    Empty,
    /// It has more codes than [`LIMIT`].
    #[error("the list has {count} codes, over the limit of {LIMIT}")]
    TooMany {
        /// How many codes the list has.
        count: usize,
    },
}

/// The codes of `text`, one per line, in order, without the blank lines and the spaces
/// around each.
fn codes(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r'])
        .map(str::trim)
        .filter(|code| !code.is_empty())
}

/// Reads a list. A list over the limit is refused whole, so nothing of it is done.
///
/// # Errors
///
/// [`CodeListRefusal`] for a list with no code or with too many.
pub fn read(text: &str) -> Result<Vec<String>, CodeListRefusal> {
    match codes(text).count() {
        0 => Err(CodeListRefusal::Empty),
        count if count > LIMIT => Err(CodeListRefusal::TooMany { count }),
        _ => Ok(codes(text).map(str::to_owned).collect()),
    }
}

/// `text` without `code`, for a list whose code was dealt with on its own. The rest stays
/// as typed when the code is not in it.
#[must_use]
pub fn without(text: &str, code: &str) -> String {
    let code = code.trim();
    if codes(text).any(|listed| listed == code) {
        codes(text)
            .filter(|listed| *listed != code)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_code_per_line_in_order_without_blanks() {
        assert_eq!(
            read("\n 0003 \r\n0001\r\n\n\t0002\n0001").unwrap(),
            ["0003", "0001", "0002", "0001"]
        );
        // Only a line break separates codes.
        assert_eq!(read("A 1, B 2").unwrap(), ["A 1, B 2"]);
    }

    #[test]
    fn an_empty_list_and_one_over_the_limit_are_refused_whole() {
        assert_eq!(read(" \r\n\n"), Err(CodeListRefusal::Empty));
        let full = "0001\n".repeat(LIMIT);
        assert_eq!(read(&full).unwrap().len(), LIMIT);
        assert_eq!(
            read(&format!("{full}0002")),
            Err(CodeListRefusal::TooMany { count: LIMIT + 1 })
        );
    }

    #[test]
    fn a_code_dealt_with_leaves_the_list() {
        assert_eq!(without("0001\r\n0002\r\n0001\r\n", " 0001 "), "0002");
        assert_eq!(without("0001\r\n 0002\r\n", "0003"), "0001\r\n 0002\r\n");
    }
}
