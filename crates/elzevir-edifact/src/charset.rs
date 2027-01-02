// SPDX-License-Identifier: GPL-3.0-or-later
//! The characters of an interchange (docs/specs/acquisitions/edifact.md, item 3).

/// The text of `bytes`. What is valid UTF-8 is read so, whatever the header says: vendors send
/// it under the code of Latin-1, and accents of Latin-1 are hardly ever valid UTF-8. The rest
/// is Latin-1, as Koha reads everything.
///
/// Koha: `Koha::Edifact::Transport::ingest`
pub(crate) fn decode(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes).map_or_else(
        |_| bytes.iter().copied().map(char::from).collect(),
        ToOwned::to_owned,
    )
}

/// The code of Latin-1.
pub(crate) const LATIN_1: &str = "UNOC";
/// The code of UTF-8.
pub(crate) const UTF_8: &str = "UNOW";

/// `text` in Latin-1; `None` when it has a letter that is not there.
pub(crate) fn latin_1(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|one| u8::try_from(one).ok()).collect()
}

/// `text` with the marks of typography as those of a typewriter (item 45).
pub(crate) fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for one in text.chars() {
        match one {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => plain.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => plain.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => plain.push('-'),
            '\u{2022}' => plain.push('*'),
            '\u{2026}' => plain.push_str("..."),
            '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => plain.push(' '),
            '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' => {}
            other => plain.push(other),
        }
    }
    plain
}

/// Whether the code of the header (`UNOC`) is of a set [`decode`] reads: the basic Latin ones,
/// Latin-1 and UTF-8.
pub(crate) fn is_read(code: &str) -> bool {
    matches!(code, "UNOA" | "UNOB" | "UNOC" | "UNOW" | "UNOY")
}

#[cfg(test)]
mod tests {
    use super::{decode, latin_1, plain};

    #[test]
    fn latin_1_and_utf_8_give_the_same_text() {
        assert_eq!(decode("Memórias".as_bytes()), "Memórias");
        assert_eq!(decode(b"Mem\xF3rias"), "Memórias");
    }

    #[test]
    fn typography_becomes_plain_and_other_letters_stay() {
        assert_eq!(
            plain("\u{201C}D\u{2019}Água\u{201D} \u{2014} 2\u{2026}"),
            "\"D'Água\" - 2..."
        );
        assert_eq!(latin_1("Água").unwrap(), b"\xC1gua");
        assert_eq!(latin_1("Čapek"), None);
    }
}
