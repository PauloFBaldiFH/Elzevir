// SPDX-License-Identifier: GPL-3.0-or-later
//! The code of a patron's card on a telephone (docs/specs/opac/virtual-card.md, items 4 and
//! 5): the twelve kinds Koha draws (`OPACVirtualCardBarcode`), each as `bwip-js` draws it.

use super::Symbology;
use super::ean13::{check_digit, eight, runs, upc_a, upc_e};
use super::two_of_five::{iata, interleaved_14, matrix};
use crate::card_design::{QrSymbol, qr_symbol};

/// What the card's code is drawn in; the names are Koha's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CardCode {
    /// Code 39, Koha's default.
    #[default]
    Code39,
    /// Code 128.
    Code128,
    /// EAN-13.
    Ean13,
    /// UPC-A.
    UpcA,
    /// UPC-E.
    UpcE,
    /// EAN-8.
    Ean8,
    /// ITF-14.
    Itf14,
    /// QR code.
    QrCode,
    /// Matrix 2 of 5.
    Matrix2Of5,
    /// Industrial 2 of 5.
    Industrial2Of5,
    /// IATA 2 of 5.
    Iata2Of5,
    /// COOP 2 of 5.
    Coop2Of5,
}

/// A card's code ready to draw, quiet zone left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardDrawing {
    /// Bar and space widths in modules, bar first and alternating.
    Bars(Vec<u8>),
    /// The squares of a QR code.
    Squares(QrSymbol),
}

impl CardCode {
    /// Every kind, in the order of Koha's list.
    pub const ALL: [Self; 12] = [
        Self::Code39,
        Self::Code128,
        Self::Ean13,
        Self::UpcA,
        Self::UpcE,
        Self::Ean8,
        Self::Itf14,
        Self::QrCode,
        Self::Matrix2Of5,
        Self::Industrial2Of5,
        Self::Iata2Of5,
        Self::Coop2Of5,
    ];

    /// Koha's name of the kind.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Code39 => "code39",
            Self::Code128 => "code128",
            Self::Ean13 => "ean13",
            Self::UpcA => "upca",
            Self::UpcE => "upce",
            Self::Ean8 => "ean8",
            Self::Itf14 => "itf14",
            Self::QrCode => "qrcode",
            Self::Matrix2Of5 => "matrix2of5",
            Self::Industrial2Of5 => "industrial2of5",
            Self::Iata2Of5 => "iata2of5",
            Self::Coop2Of5 => "coop2of5",
        }
    }

    /// The kind of Koha's `name`.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.koha_name() == name)
    }

    /// The card number in this kind; `None` when the kind cannot carry it, as letters in
    /// EAN-13 or a wrong check digit.
    #[must_use]
    pub fn draw(self, cardnumber: &str) -> Option<CardDrawing> {
        let printed = |symbology: Symbology| {
            symbology
                .encode(cardnumber)
                .ok()
                .map(|symbol| symbol.widths)
        };
        let widths = match self {
            Self::QrCode => return qr_symbol(cardnumber).ok().map(CardDrawing::Squares),
            Self::Code39 => printed(Symbology::Code39),
            Self::Code128 => printed(Symbology::Code128),
            Self::Ean13 => printed(Symbology::Ean13),
            Self::Industrial2Of5 => printed(Symbology::Industrial2Of5),
            Self::Coop2Of5 => printed(Symbology::Coop2Of5),
            Self::UpcA => checked(cardnumber, 12).map(|digits| runs(&upc_a(&digits))),
            Self::Ean8 => checked(cardnumber, 8).map(|digits| runs(&eight(&digits))),
            Self::Itf14 => checked(cardnumber, 14).map(|digits| interleaved_14(&digits)),
            Self::UpcE => upc_e_digits(cardnumber).map(|digits| runs(&upc_e(&digits))),
            Self::Matrix2Of5 => digits_of(cardnumber).map(|digits| matrix(&digits)),
            Self::Iata2Of5 => digits_of(cardnumber).map(|digits| iata(&digits)),
        };
        widths.map(CardDrawing::Bars)
    }
}

/// The digits of `text`; `None` when it is empty or has anything else.
fn digits_of(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text
        .chars()
        .map(|character| {
            character
                .to_digit(10)
                .and_then(|digit| digit.try_into().ok())
        })
        .collect();
    digits.filter(|digits| !digits.is_empty())
}

/// The check digit of `body`, whose last digit weighs three, as in every code of the family.
fn check_of(body: &[u8]) -> u8 {
    if body.len().is_multiple_of(2) {
        return check_digit(body);
    }
    let mut padded = vec![0];
    padded.extend(body);
    check_digit(&padded)
}

/// `text` as `length` digits with the right check digit, which is added when left out.
fn checked(text: &str, length: usize) -> Option<Vec<u8>> {
    let mut digits = digits_of(text)?;
    if digits.len() + 1 == length {
        digits.push(check_of(&digits));
        return Some(digits);
    }
    let (given, body) = digits.split_last()?;
    (digits.len() == length && check_of(body) == *given).then_some(digits)
}

/// The eight digits of a UPC-E, whose check digit is the one of the UPC-A it shortens.
fn upc_e_digits(text: &str) -> Option<Vec<u8>> {
    let digits = digits_of(text)?;
    let (body, given) = digits.split_first_chunk::<7>()?;
    let [system, first, second, third, fourth, fifth, last] = *body;
    let long = match last {
        0..=2 => [
            system, first, second, last, 0, 0, 0, 0, third, fourth, fifth,
        ],
        3 => [system, first, second, third, 0, 0, 0, 0, 0, fourth, fifth],
        4 => [system, first, second, third, fourth, 0, 0, 0, 0, 0, fifth],
        _ => [
            system, first, second, third, fourth, fifth, 0, 0, 0, 0, last,
        ],
    };
    let check = check_of(&long);
    let right = system < 2
        && match given {
            [] => true,
            [found] => *found == check,
            _ => false,
        };
    right.then(|| body.iter().copied().chain([check]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(kind: CardCode, number: &str) -> String {
        match kind.draw(number) {
            Some(CardDrawing::Bars(widths)) => widths.iter().map(ToString::to_string).collect(),
            other => panic!("{kind:?} {number}: {other:?}"),
        }
    }

    /// The widths Koha's `bwip-js` gives for the same numbers (`raw`, its `sbs`), read with
    /// Node from the pinned `koha-tmpl/opac-tmpl/lib/bwip-js`; for Code 39 and
    /// ITF-14 without the space it leaves after the last bar.
    const KOHA: &[(CardCode, &str, &str)] = &[
        (
            CardCode::Code39,
            "LIA-42",
            "1311313111113111133111311331113111131131131111313111133111311133111131131131311",
        ),
        (
            CardCode::Code128,
            "LIA-4",
            "2112141321312313111113231221322212311122142331112",
        ),
        (
            CardCode::Code128,
            "123456",
            "2112321122321311233311211321312331112",
        ),
        (
            CardCode::Ean13,
            "2000000000015",
            "11132113211112311233211112311111321132113211321122211231111",
        ),
        (
            CardCode::UpcA,
            "036000291452",
            "11132111411111432113211321111111212231122221113212312122111",
        ),
        (
            CardCode::UpcA,
            "03600029145",
            "11132111411111432113211321111111212231122221113212312122111",
        ),
        (
            CardCode::UpcE,
            "01234565",
            "111122221221411231113211114111111",
        ),
        (
            CardCode::UpcE,
            "0123456",
            "111122221221411231113211114111111",
        ),
        (
            CardCode::UpcE,
            "01234505",
            "111122221221411231113213211111111",
        ),
        (
            CardCode::UpcE,
            "01234531",
            "111122222121411231112311411111111",
        ),
        (
            CardCode::UpcE,
            "01234543",
            "111122222121411113212312311111111",
        ),
        (
            CardCode::Ean8,
            "96385074",
            "1113112111414111213111111231321113121132111",
        ),
        (
            CardCode::Ean8,
            "9638507",
            "1113112111414111213111111231321113121132111",
        ),
        (
            CardCode::Itf14,
            "15400141288763",
            "11112211121121111122122112112121121211211122122111122121111122121222211111211",
        ),
        (
            CardCode::Itf14,
            "1540014128876",
            "11112211121121111122122112112121121211211122122111122121111122121222211111211",
        ),
        (
            CardCode::Matrix2Of5,
            "0123456789",
            "31111111331131113113113133111111313131311113311111133131131113131131111",
        ),
        (
            CardCode::Industrial2Of5,
            "0123456789",
            "313111111131311131111111311131111131313111111111113111313111311111113131111111111131313111113111113111311131113",
        ),
        (
            CardCode::Iata2Of5,
            "0123456789",
            "11111111313111311111113111311111313131111111111131113131113111111131311111111111313131111131111131113111311",
        ),
        (
            CardCode::Coop2Of5,
            "0123456789",
            "3131331111111331113131113311131131131311133111311131311311313111133",
        ),
    ];

    #[test]
    fn each_kind_is_drawn_as_koha_draws_it() {
        for &(kind, number, expected) in KOHA {
            assert_eq!(bars(kind, number), expected, "{kind:?} {number}");
        }
        assert!(matches!(
            CardCode::QrCode.draw("LIA-42"),
            Some(CardDrawing::Squares(_))
        ));
    }

    #[test]
    fn a_number_the_kind_cannot_carry_is_not_drawn() {
        for (kind, number) in [
            (CardCode::Ean13, "LIA-42"),
            (CardCode::Ean8, "96385075"),
            (CardCode::UpcA, "036"),
            (CardCode::UpcE, "11234563"),
            (CardCode::UpcE, "2123456"),
            (CardCode::Itf14, ""),
            (CardCode::Iata2Of5, "12A"),
            (CardCode::Code39, ""),
            (CardCode::QrCode, ""),
        ] {
            assert_eq!(kind.draw(number), None, "{kind:?} {number}");
        }
    }

    #[test]
    fn every_name_is_read_back() {
        for kind in CardCode::ALL {
            assert_eq!(CardCode::from_koha(kind.koha_name()), Some(kind));
        }
        assert_eq!(CardCode::from_koha("pdf417"), None);
    }
}
