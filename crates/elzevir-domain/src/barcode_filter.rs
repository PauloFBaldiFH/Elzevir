// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library does to a scanned barcode before it looks for the Item
//! (docs/specs/circulation/checkout.md, item 12a).

use std::borrow::Cow;

/// How a scanned barcode is read (Koha: `itemBarcodeInputFilter`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BarcodeFilter {
    /// As it was scanned.
    #[default]
    Off,
    /// Without any space, those inside it included.
    Whitespace,
    /// From what a `CueCat` reader sends.
    CueCat,
    /// From a letter T, a digit and a number to the T and seven digits.
    TPrefix,
    /// As an EAN-13, with zeros before a shorter valid code such as a UPC-A.
    Ean13,
}

impl BarcodeFilter {
    /// The filter for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"OFF" => Some(Self::Off),
            b"whitespace" => Some(Self::Whitespace),
            b"cuecat" => Some(Self::CueCat),
            b"T-prefix" => Some(Self::TPrefix),
            b"EAN13" => Some(Self::Ean13),
            _ => None,
        }
    }

    /// Koha's name of the filter.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Whitespace => "whitespace",
            Self::CueCat => "cuecat",
            Self::TPrefix => "T-prefix",
            Self::Ean13 => "EAN13",
        }
    }

    /// The barcode to look for when `scanned` was read, without the spaces around it. Text
    /// that is not in the form the filter reads stays as it is.
    ///
    /// Koha: `C4::Circulation::barcodedecode`.
    #[must_use]
    pub fn read(self, scanned: &str) -> Cow<'_, str> {
        let scanned = scanned.trim();
        let read = match self {
            Self::Off => None,
            Self::Whitespace => scanned
                .contains(char::is_whitespace)
                .then(|| scanned.split_whitespace().collect()),
            Self::CueCat => cuecat(scanned),
            Self::TPrefix => t_prefix(scanned),
            Self::Ean13 => {
                (scanned.len() < 13 && is_ean(scanned)).then(|| format!("{scanned:0>13}"))
            }
        };
        read.map_or(Cow::Borrowed(scanned), Cow::Owned)
    }
}

/// The third of the three parts that a `CueCat` reader sends between points.
fn cuecat(scanned: &str) -> Option<String> {
    let mut fields: Vec<&str> = scanned.split('.').skip(1).collect();
    while fields.last().is_some_and(|field| field.is_empty()) {
        fields.pop();
    }
    let [_, _, code] = fields.as_slice() else {
        return None;
    };
    fields
        .iter()
        .all(|field| decode_cuecat(field).is_some())
        .then(|| decode_cuecat(code))
        .flatten()
}

/// Koha: `C4::Circulation::_decode`: six bits a character, four characters to three bytes,
/// each byte under a fixed mask.
fn decode_cuecat(field: &str) -> Option<String> {
    if field.len() % 4 == 1 {
        return None;
    }
    let mut decoded = String::with_capacity(field.len());
    let (mut bits, mut held) = (0_u32, 0_u32);
    for character in field.bytes() {
        let value = match character {
            b'a'..=b'z' => character - b'a',
            b'A'..=b'Z' => character - b'A' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' => 62,
            b'-' => 63,
            _ => return None,
        };
        bits = (bits << 6 | u32::from(value)) & 0xFFFF;
        held += 6;
        if held >= 8 {
            held -= 8;
            let byte = u8::try_from(bits >> held & 0xFF).ok()?;
            decoded.push(char::from(byte ^ 0x43));
        }
    }
    Some(decoded)
}

/// `T` and seven digits. A `T` followed by a digit other than zero loses that digit, as in
/// Koha, whose preference says so; a number gets the letter.
fn t_prefix(scanned: &str) -> Option<String> {
    let number = match scanned.strip_prefix(['T', 't']) {
        Some(rest) if rest.starts_with('0') => return None,
        Some(rest) => rest
            .get(1..)
            .filter(|_| rest.starts_with(|c: char| c.is_ascii_digit()))?,
        None => scanned,
    };
    // Koha turns text that is no number into T0000000, a barcode nobody has; here it stays.
    let number: u64 = number.parse().ok()?;
    Some(format!("T{number:07}"))
}

/// Whether the last digit of `code` is the check digit of the others, as in an EAN-13 and
/// a UPC-A.
fn is_ean(code: &str) -> bool {
    if code.len() < 2 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let sum: u32 = code
        .bytes()
        .rev()
        .zip([1, 3].into_iter().cycle())
        .map(|(digit, weight)| u32::from(digit - b'0') * weight)
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of Koha's `t/Circulation_barcodedecode.t`, but for `libsuite8`, which
    /// Elzevir does not have.
    #[test]
    fn the_filters_read_what_kohas_tests_read() {
        for (filter, scanned, read) in [
            (BarcodeFilter::CueCat, "26002315", "26002315"),
            (
                BarcodeFilter::CueCat,
                ".C3nZC3nZC3nYD3b6ENnZCNnY.fHmc.C3D1Dxr2C3nZE3n7.",
                "046675000808",
            ),
            (
                BarcodeFilter::CueCat,
                ".C3nZC3nZC3nYD3b6ENnZCNnY.fHmc.C3D1Dxr2C3nZE3n7.\r\n",
                "046675000808",
            ),
            (
                BarcodeFilter::CueCat,
                "q.C3nZC3nZC3nWDNzYDxf2CNnY.fHmc.C3DWC3nZCNjXD3nW.",
                "043000112403",
            ),
            (
                BarcodeFilter::CueCat,
                ".C3nZC3nZC3nWCxjWE3D1C3nX.cGf2.ENr7C3v7D3T3ENj3C3zYDNnZ.",
                "978068484914051500",
            ),
            (BarcodeFilter::Whitespace, "\n\t26002315\n", "26002315"),
            (
                BarcodeFilter::Whitespace,
                "whitespace removed",
                "whitespaceremoved",
            ),
            (BarcodeFilter::TPrefix, "T0031472", "T0031472"),
            (BarcodeFilter::TPrefix, "T32", "T0000002"),
            (BarcodeFilter::Ean13, "892685001928", "0892685001928"),
            (BarcodeFilter::Ean13, "695152", "0000000695152"),
            (BarcodeFilter::Off, "Alpha Num 345", "Alpha Num 345"),
            (
                BarcodeFilter::Off,
                " side spaces removed \n",
                "side spaces removed",
            ),
        ] {
            assert_eq!(filter.read(scanned), read, "{filter:?} {scanned:?}");
        }
    }

    #[test]
    fn what_is_not_in_the_form_stays_as_it_is() {
        for (filter, scanned) in [
            (BarcodeFilter::CueCat, ".C3nZ.fHmc."),
            (BarcodeFilter::CueCat, ".C3nZ.fHmc.C3é."),
            (BarcodeFilter::TPrefix, "B-77"),
            (BarcodeFilter::TPrefix, "T"),
            (BarcodeFilter::TPrefix, "T3"),
            (BarcodeFilter::TPrefix, "Té1"),
            (BarcodeFilter::Ean13, "892685001929"),
            (BarcodeFilter::Ean13, "A12"),
            (BarcodeFilter::Ean13, "9788535910667"),
        ] {
            assert_eq!(filter.read(scanned), scanned, "{filter:?}");
        }
    }

    /// Every barcode of `tools/koha-parity/barcode_filter.pl`, read as Koha's
    /// `barcodedecode` read it; `DEV-0025` says why `TPrefix` leaves some text alone.
    #[test]
    fn reads_what_koha_reads() {
        let mut compared = 0;
        let mut left_alone = 0;
        for line in include_str!("../tests/data/koha-barcode-filter-oracle.tsv")
            .lines()
            .skip(1)
        {
            let [filter, scanned, koha] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line:?}");
            };
            let filter = match filter {
                "OFF" => BarcodeFilter::Off,
                "whitespace" => BarcodeFilter::Whitespace,
                "cuecat" => BarcodeFilter::CueCat,
                "T-prefix" => BarcodeFilter::TPrefix,
                "EAN13" => BarcodeFilter::Ean13,
                other => panic!("{other}"),
            };
            let scanned = scanned.replace("\\t", "\t");
            let typed = scanned.trim();
            let number = typed.trim_start_matches(['T', 't']);
            if filter == BarcodeFilter::TPrefix && number.contains(|c: char| !c.is_ascii_digit()) {
                assert_eq!(filter.read(&scanned), typed);
                assert!(matches!(koha, "T0000000" | "T0002600"), "{line:?}");
                left_alone += 1;
            } else {
                assert_eq!(filter.read(&scanned), koha, "{line:?}");
                compared += 1;
            }
        }
        assert_eq!((compared, left_alone), (151, 14));
    }
}
