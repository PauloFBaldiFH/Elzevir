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

/// Whether the code of the header (`UNOC`) is of a set [`decode`] reads: the basic Latin ones,
/// Latin-1 and UTF-8.
pub(crate) fn is_read(code: &str) -> bool {
    matches!(code, "UNOA" | "UNOB" | "UNOC" | "UNOW" | "UNOY")
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn latin_1_and_utf_8_give_the_same_text() {
        assert_eq!(decode("Memórias".as_bytes()), "Memórias");
        assert_eq!(decode(b"Mem\xF3rias"), "Memórias");
    }
}
