// SPDX-License-Identifier: GPL-3.0-or-later
//! The journal as a `.koc` 1.0, the file that the server already reads
//! (`docs/specs/circulation/offline.md`, item 7).

use sha2::{Digest, Sha256};

use super::Operation;
use super::act::Act;

/// The file with these acts, in their order. Every line ends, since the server counts one
/// without its end as cut.
pub(crate) fn koc(operations: &[Operation]) -> String {
    let mut text = format!(
        "Version=1.0\tGenerator=elzevir-desktop\tGeneratorVersion={}\n",
        env!("CARGO_PKG_VERSION")
    );
    for operation in operations {
        let at = operation.at.strftime("%Y-%m-%d %H:%M:%S");
        let act = match &operation.act {
            Act::Checkout { card, barcode } => format!("issue\t{card}\t{barcode}"),
            Act::Return { barcode } => format!("return\t{barcode}"),
            Act::Payment { card, cents } => {
                format!("payment\t{card}\t{}.{:02}", cents / 100, cents % 100)
            }
        };
        // The number after the time is Koha's fraction of a second, which the server ignores.
        let line = format!("{at} 0\t{act}\n");
        text.push_str(&line);
    }
    text
}

/// The digest of a file, as the server keeps it (`file_digest` of `elzevir-app`).
pub(crate) fn digest(text: &str) -> String {
    use std::fmt::Write;
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::new(), |mut digest, byte| {
            // Writing to a `String` never fails.
            write!(digest, "{byte:02x}").unwrap_or_default();
            digest
        })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_digest_is_written_in_lower_case_hexadecimal() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(digest(""), empty);
    }

    /// The server's reader has a test over the same file, so the two agree
    /// (`crates/elzevir-app/src/offline_file/tests.rs`).
    #[test]
    fn the_file_is_the_one_the_server_reads() {
        let at = |second| date(2026, 12, 7).at(10, 30, second, 0);
        let (card, barcode) = ("0042".to_owned(), "39001 A".to_owned());
        let acts = [
            Act::Checkout {
                card: card.clone(),
                barcode: barcode.clone(),
            },
            Act::Return { barcode },
            Act::Payment { card, cents: 1005 },
        ];
        let operations: Vec<_> = (1..)
            .zip(acts)
            .map(|(number, act)| Operation {
                number,
                at: at(i8::try_from(number).unwrap()),
                act,
            })
            .collect();
        let text = koc(&operations).replace(env!("CARGO_PKG_VERSION"), "VERSION");
        assert_eq!(text, include_str!("sample.koc"));
    }
}
