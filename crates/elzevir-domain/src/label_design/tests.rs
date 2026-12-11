// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of label designs (docs/specs/catalog/labels.md, items 32 to 37).

use super::*;
use crate::length::Length;

/// Every character is a tenth of the size wide, in millimetres: 1 mm at 10 points.
struct Fixed;

impl Measure for Fixed {
    fn width(&self, _face: Face, size: u8, text: &str) -> Length {
        let characters = i64::try_from(text.chars().count()).unwrap();
        Length::from_micrometres(characters * i64::from(size) * 100)
    }
}

const FACE: Face = Face {
    family: FontFamily::Serif,
    style: Style::Regular,
};

fn lines(element: &Element, values: &[(Part, &str)], millimetres: i64) -> Vec<String> {
    let value = |part: &Part| {
        values
            .iter()
            .find(|(key, _)| key == part)
            .map(|(_, text)| (*text).to_owned())
            .or_else(|| match part {
                Part::FixedText(text) => Some(text.clone()),
                _ => None,
            })
    };
    element_lines(
        element,
        value,
        FACE,
        10,
        Length::from_millimetres(millimetres),
        &Fixed,
    )
}

#[test]
fn the_new_and_the_factory_designs_can_be_saved() {
    assert_eq!(Design::new_default().refusals(), []);
    let spine = Design::factory_spine();
    assert_eq!(spine.refusals(), []);
    assert_eq!(spine.arrangement, Arrangement::TextOnly);
    assert_eq!(spine.font, FontFamily::DejaVuSansMono);
    assert_eq!((spine.size, spine.line_spacing), (9, 108));
    assert_eq!((spine.across, spine.down), (Across::Centre, Down::Middle));
    assert!(
        spine
            .elements
            .iter()
            .all(|element| element.split && element.is_call_number())
    );
}

#[test]
fn numbers_outside_their_range_are_refused() {
    let design = Design {
        barcode_width: 99,
        bar_height: 1_001,
        size: 73,
        line_spacing: 79,
        ..Design::new_default()
    };
    let numbers: Vec<_> = design
        .refusals()
        .into_iter()
        .filter_map(|refusal| match refusal {
            DesignRefusal::OutOfRange { number } => Some(number),
            _ => None,
        })
        .collect();
    assert_eq!(
        numbers,
        [
            DesignNumber::BarcodeWidth,
            DesignNumber::BarHeight,
            DesignNumber::Size,
            DesignNumber::LineSpacing
        ]
    );
    let edges = Design {
        barcode_width: 1_000,
        bar_height: 50,
        size: 2,
        line_spacing: 300,
        ..Design::new_default()
    };
    assert_eq!(edges.refusals(), []);
}

#[test]
fn only_barcode_only_may_have_no_element() {
    let empty = |arrangement| Design {
        arrangement,
        elements: Vec::new(),
        ..Design::new_default()
    };
    assert_eq!(empty(Arrangement::BarcodeOnly).refusals(), []);
    for arrangement in Arrangement::ALL.into_iter().filter(|a| a.prints_text()) {
        assert_eq!(empty(arrangement).refusals(), [DesignRefusal::NoElements]);
    }
    let crowded = Design {
        elements: vec![Element::of(Part::Title); MAX_ELEMENTS + 1],
        ..Design::new_default()
    };
    assert_eq!(crowded.refusals(), [DesignRefusal::TooManyElements]);
}

#[test]
fn elements_are_checked_one_by_one() {
    let design = Design {
        elements: vec![
            Element {
                parts: Vec::new(),
                ..Element::of(Part::Title)
            },
            Element {
                parts: vec![Part::Title; MAX_PARTS + 1],
                ..Element::of(Part::Title)
            },
            Element {
                most_lines: 0,
                ..Element::of(Part::Title)
            },
            Element {
                most_lines: MAX_LINES + 1,
                ..Element::of(Part::Title)
            },
            Element::of(Part::FixedText("  ".to_owned())),
            Element::of(Part::FixedText("x".repeat(MAX_FIXED_TEXT + 1))),
            Element {
                split: true,
                parts: vec![Part::CallNumber, Part::Location],
                ..Element::of(Part::CallNumber)
            },
            Element::of(Part::FixedText("x".repeat(MAX_FIXED_TEXT))),
        ],
        ..Design::new_default()
    };
    assert_eq!(
        design.refusals(),
        [
            DesignRefusal::NoParts { element: 0 },
            DesignRefusal::TooManyParts { element: 1 },
            DesignRefusal::MostLines { element: 2 },
            DesignRefusal::MostLines { element: 3 },
            DesignRefusal::FixedText { element: 4 },
            DesignRefusal::FixedText { element: 5 },
            DesignRefusal::SplitNotCallNumber { element: 6 },
        ]
    );
}

#[test]
fn arrangement_codes_are_koha_s() {
    let codes: Vec<_> = Arrangement::ALL
        .into_iter()
        .map(Arrangement::code)
        .collect();
    assert_eq!(codes, ["BIB", "BAR", "BARBIB", "BIBBAR", "ALT"]);
    for arrangement in Arrangement::ALL {
        assert_eq!(
            Arrangement::from_code(arrangement.code()),
            Some(arrangement)
        );
    }
    assert_eq!(Arrangement::from_code("bib"), None);
}

#[test]
fn a_design_is_stored_as_json_and_read_back() {
    let design = Design {
        elements: vec![Element::of(Part::FixedText(
            "Biblioteca fictícia".to_owned(),
        ))],
        ..Design::factory_spine()
    };
    let json = serde_json::to_string(&design).unwrap();
    assert_eq!(serde_json::from_str::<Design>(&json).unwrap(), design);
}

#[test]
fn parts_are_joined_and_empty_ones_left_out() {
    let element = Element {
        parts: vec![
            Part::CallNumber,
            Part::Location,
            Part::FixedText("ex.".to_owned()),
        ],
        ..Element::of(Part::CallNumber)
    };
    let values = [(Part::CallNumber, " 869.3 A474d "), (Part::Location, "")];
    assert_eq!(lines(&element, &values, 100), ["869.3 A474d ex."]);
    assert_eq!(
        lines(&Element::of(Part::Subject), &values, 100),
        Vec::<String>::new()
    );
}

#[test]
fn a_trailing_slash_goes_except_on_the_call_number() {
    let values = [
        (Part::Title, "Memórias fictícias /"),
        (Part::CallNumber, "869.3/"),
    ];
    assert_eq!(
        lines(&Element::of(Part::Title), &values, 100),
        ["Memórias fictícias"]
    );
    assert_eq!(
        lines(&Element::of(Part::CallNumber), &values, 100),
        ["869.3/"]
    );
}

#[test]
fn the_call_number_split_for_the_spine_takes_every_piece() {
    let element = Element {
        split: true,
        ..Element::of(Part::CallNumber)
    };
    let values = [(Part::CallNumber, "869.3 A474d v.2 ex.3")];
    // Every piece has its line, beyond the most lines and the width.
    assert_eq!(
        lines(&element, &values, 1),
        ["869.3", "A474d", "v.2", "ex.3"]
    );
}

#[test]
fn text_wraps_between_words_up_to_the_most_lines() {
    // 10 mm wide: ten characters at 10 points.
    let values = [(Part::Title, "Um livro de exemplo para etiquetas")];
    let two = Element {
        most_lines: 2,
        ..Element::of(Part::Title)
    };
    assert_eq!(lines(&two, &values, 10), ["Um livro", "de exemplo"]);
    let four = Element {
        most_lines: 4,
        ..two.clone()
    };
    assert_eq!(
        lines(&four, &values, 10),
        ["Um livro", "de exemplo", "para", "etiquetas"]
    );
    let cut = Element {
        ellipsis: true,
        ..two
    };
    assert_eq!(lines(&cut, &values, 10), ["Um livro", "de exempl…"]);
}

#[test]
fn a_word_longer_than_a_line_is_broken_at_the_edge() {
    let element = Element {
        most_lines: 3,
        ..Element::of(Part::Title)
    };
    let values = [(Part::Title, "Anticonstitucionalissimamente sim")];
    assert_eq!(
        lines(&element, &values, 10),
        ["Anticonsti", "tucionalis", "simamente"]
    );
    // A line too narrow for one character still takes one, so wrapping ends.
    let narrow = [(Part::Title, "ab")];
    assert_eq!(lines(&element, &narrow, 0), ["a", "b"]);
}
