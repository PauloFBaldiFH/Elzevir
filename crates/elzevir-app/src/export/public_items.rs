// SPDX-License-Identifier: GPL-3.0-or-later
//! What of an Item leaves the library in a record: what helps to find a copy, and nothing
//! that is the staff's (docs/specs/catalog/opac-visibility.md, item 11a).
//!
//! Koha: `Koha::Filter::MARC::ViewPolicy`, which the OPAC applies and Z39.50 does not
//! (DEV-0032).

/// The subfields that go out. The others stay: the staff's note (`x`), the prices (`g`,
/// `v`, `w`), who sold or gave it (`e`), Koha's own numbers (`6`, `9`), and its counts and
/// dates of circulation (`l`, `m`, `n`, `q`, `r`, `s`), which stopped at the switch. A
/// closed list: a subfield nobody thought of stays too.
pub(super) const SENT: &[u8] = b"01234578abcdfhijoptuyz";

#[cfg(test)]
mod tests {
    use super::*;

    /// What Koha itself sends, recorded on the oracle by `tools/koha-parity/public_items.pl`:
    /// each way out and the subfields its Items had. Ours are the same but for the ones of
    /// DEV-0032, which Koha sends over Z39.50 and SRU.
    #[test]
    fn beside_koha_only_the_subfields_of_the_deviation_are_missing() {
        let recorded = include_str!("../../tests/data/koha-public-items-oracle.tsv");
        let mut ways = 0;
        for line in recorded.lines().filter(|line| !line.starts_with('#')) {
            let (way, codes) = line.split_once('\t').unwrap();
            let missing: String = codes
                .bytes()
                .filter(|code| !SENT.contains(code))
                .map(char::from)
                .collect();
            let expected = match way {
                "z3950_note" => "69elrwx",
                "z3950" => "69elrw",
                "opac_download" => "elrw",
                _ => "a way out this test does not know",
            };
            assert_eq!(missing, expected, "{way}");
            ways += 1;
        }
        assert_eq!(ways, 3);
    }
}
