// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of card designs and the card plan (docs/specs/circulation/patron-cards.md, items
//! 11 to 21).

use proptest::prelude::*;

use super::*;
use crate::label_design::{Face, Measure, NoSuchPosition, PlannedLine};
use crate::print_sheet::{Adjustment, Sheet, SheetDraft};
use crate::symbology::SymbolRefusal;

/// Every character is a tenth of the size wide, in millimetres: 1 mm at 10 points.
struct Fixed;

impl Measure for Fixed {
    fn width(&self, _face: Face, size: u8, text: &str) -> Length {
        let characters = i64::try_from(text.chars().count()).unwrap();
        Length::from_micrometres(characters * i64::from(size) * 100)
    }

    fn ascent(&self, _face: Face, size: u8) -> Length {
        Length::from_micrometres(i64::from(size) * 300)
    }

    fn descent(&self, _face: Face, size: u8) -> Length {
        Length::from_micrometres(i64::from(size) * 100)
    }
}

fn mm(millimetres: i64) -> Length {
    Length::from_millimetres(millimetres)
}

/// Two columns and two rows of 80 × 50 mm cards, 10 mm in from the page's corner, 10 mm
/// apart, with padding the cards ignore.
fn sheet() -> Sheet {
    Sheet::new(SheetDraft {
        page_width: mm(200),
        page_height: mm(200),
        label_width: mm(80),
        label_height: mm(50),
        top_margin: mm(10),
        left_margin: mm(10),
        top_padding: mm(4),
        left_padding: mm(4),
        columns: 2,
        rows: 2,
        column_gap: mm(10),
        row_gap: mm(10),
    })
    .unwrap()
}

fn patron(card_number: &str) -> CardValues {
    CardValues(vec![
        (CardPart::GivenName, "Bia".to_owned()),
        (CardPart::Surname, "Fictícia".to_owned()),
        (CardPart::FullName, "Bia Fictícia".to_owned()),
        (CardPart::CardNumber, card_number.to_owned()),
        (CardPart::Category, "Adulto".to_owned()),
        (CardPart::ExpiresOn, "12/03/2027".to_owned()),
    ])
}

fn no_images(_image: i64) -> Option<ImageSize> {
    None
}

fn design(elements: Vec<CardElement>) -> CardDesign {
    CardDesign {
        elements,
        ..CardDesign::new_default()
    }
}

fn planned(design: &CardDesign, start: u16, cards: &[CardValues]) -> CardPlan {
    card_plan(
        &sheet(),
        &Adjustment::NONE,
        design,
        start,
        cards,
        &|image| {
            (image == 7).then_some(ImageSize {
                width: 200,
                height: 100,
            })
        },
        &Fixed,
    )
    .unwrap()
}

fn lines(card: &PlannedCard) -> Vec<&PlannedLine> {
    card.drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Line(line) => Some(line),
            _ => None,
        })
        .collect()
}

#[test]
fn the_new_and_the_factory_designs_can_be_saved() {
    let new = CardDesign::new_default();
    assert_eq!(new.refusals(), []);
    assert_eq!(new.side, Side::Front);
    assert_eq!(new.date_language, DateLanguage::Printer);
    assert_eq!(new.count(ElementKind::Text), 2);
    assert_eq!(new.count(ElementKind::Barcode), 1);
    let factory = CardDesign::factory_card();
    assert_eq!(factory.refusals(), []);
    assert!(factory.outlines);
    assert_eq!(factory.count(ElementKind::Barcode), 1);
    assert_eq!(factory.images(), Vec::<i64>::new());
}

#[test]
fn the_ranges_hold_the_constants() {
    assert_eq!(CardNumber::MostLines.range(), (1, u16::from(MAX_LINES)));
}

#[test]
fn a_design_without_elements_or_with_too_many_is_refused() {
    assert_eq!(design(Vec::new()).refusals(), [CardRefusal::NoElements]);
    let name = || CardElement::Text(text(CardPart::FullName, 10, Position::default()));
    let thirteen = design((0..13).map(|_| name()).collect());
    assert_eq!(
        thirteen.refusals(),
        [CardRefusal::TooManyOfKind {
            kind: ElementKind::Text
        }]
    );
    let image = || {
        CardElement::Image(ImageElement {
            position: Position::default(),
            image: 7,
            height: mm(5),
        })
    };
    let mut many: Vec<CardElement> = (0..12).map(|_| name()).collect();
    many.extend((0..5).map(|_| image()));
    many.extend((0..2).map(|_| CardElement::Barcode(barcode())));
    many.extend((0..2).map(|_| image()));
    let refusals = design(many).refusals();
    assert!(refusals.contains(&CardRefusal::TooManyElements));
    assert!(refusals.contains(&CardRefusal::TooManyOfKind {
        kind: ElementKind::Image
    }));
    assert!(refusals.contains(&CardRefusal::TooManyOfKind {
        kind: ElementKind::Barcode
    }));
}

fn barcode() -> BarcodeElement {
    BarcodeElement {
        position: Position::micrometres(5_000, 30_000),
        symbology: Symbology::Code39,
        width: 800,
        bar_height: 200,
        number: true,
    }
}

#[test]
fn each_element_is_checked() {
    let mut name = text(CardPart::FullName, 1, Position::micrometres(-1, 0));
    name.line_spacing = 79;
    name.most_lines = 5;
    name.width = Some(Length::ZERO);
    let mut parts = text(
        CardPart::FixedText("  ".to_owned()),
        10,
        Position::default(),
    );
    parts.parts.extend((0..6).map(|_| CardPart::Surname));
    let empty = TextElement {
        parts: Vec::new(),
        ..text(CardPart::Surname, 10, Position::default())
    };
    let narrow = BarcodeElement {
        width: 99,
        bar_height: 19,
        ..barcode()
    };
    let flat = ImageElement {
        position: Position::default(),
        image: 7,
        height: Length::ZERO,
    };
    let far = ImageElement {
        height: Length::from_micrometres(1_000_001),
        ..flat
    };
    let refusals = design(vec![
        CardElement::Text(name),
        CardElement::Text(parts),
        CardElement::Text(empty),
        CardElement::Barcode(narrow),
        CardElement::Image(flat),
        CardElement::Image(far),
    ])
    .refusals();
    assert_eq!(
        refusals,
        [
            CardRefusal::Length { element: 0 },
            CardRefusal::OutOfRange {
                element: 0,
                number: CardNumber::Size
            },
            CardRefusal::OutOfRange {
                element: 0,
                number: CardNumber::LineSpacing
            },
            CardRefusal::OutOfRange {
                element: 0,
                number: CardNumber::MostLines
            },
            CardRefusal::TooManyParts { element: 1 },
            CardRefusal::FixedText { element: 1 },
            CardRefusal::NoParts { element: 2 },
            CardRefusal::OutOfRange {
                element: 3,
                number: CardNumber::BarcodeWidth
            },
            CardRefusal::OutOfRange {
                element: 3,
                number: CardNumber::BarHeight
            },
            CardRefusal::Length { element: 4 },
            CardRefusal::Length { element: 5 },
        ]
    );
}

#[test]
fn a_design_lists_its_images_and_additional_fields_once() {
    let image = |number| {
        CardElement::Image(ImageElement {
            position: Position::default(),
            image: number,
            height: mm(5),
        })
    };
    let fields = TextElement {
        parts: vec![
            CardPart::AdditionalField(3),
            CardPart::FixedText("e".to_owned()),
            CardPart::AdditionalField(3),
            CardPart::AdditionalField(9),
        ],
        ..text(CardPart::Surname, 10, Position::default())
    };
    let design = design(vec![
        image(7),
        image(2),
        image(7),
        CardElement::Text(fields),
    ]);
    assert_eq!(design.images(), [7, 2]);
    assert_eq!(design.additional_fields(), [3, 9]);
}

#[test]
fn dates_are_written_in_the_designs_language() {
    let date = jiff::civil::date(2027, 3, 12);
    assert_eq!(CardLanguage::English.format(date), "3/12/2027");
    assert_eq!(CardLanguage::PortugueseBrazil.format(date), "12/03/2027");
    assert_eq!(
        DateLanguage::Printer.resolve(CardLanguage::English),
        CardLanguage::English
    );
    assert_eq!(
        DateLanguage::Fixed(CardLanguage::PortugueseBrazil).resolve(CardLanguage::English),
        CardLanguage::PortugueseBrazil
    );
}

#[test]
fn texts_start_at_their_position_from_the_cards_corner() {
    let name = TextElement {
        parts: vec![
            CardPart::FixedText("Nome:".to_owned()),
            CardPart::GivenName,
            CardPart::Surname,
        ],
        ..text(CardPart::Surname, 10, Position::micrometres(3_000, 6_000))
    };
    let plan = planned(&design(vec![CardElement::Text(name)]), 2, &[patron("1")]);
    let card = plan.cards.first().unwrap();
    // Position 2 is the second column: 10 + 80 + 10 mm across, 10 mm down.
    assert_eq!(card.frame.x, mm(100));
    let line = *lines(card).first().unwrap();
    assert_eq!(line.text, "Nome: Bia Fictícia");
    assert_eq!(line.x, mm(103));
    assert_eq!(line.baseline, mm(16));
    assert_eq!(plan.warnings, []);
}

#[test]
fn a_text_wraps_in_its_width_and_aligns_in_it() {
    let words = TextElement {
        parts: vec![CardPart::FixedText("aaaa bbbb cccc".to_owned())],
        width: Some(mm(8)),
        most_lines: 2,
        line_spacing: 100,
        align: Across::Right,
        ..text(CardPart::Surname, 10, Position::micrometres(5_000, 10_000))
    };
    let plan = planned(&design(vec![CardElement::Text(words)]), 1, &[patron("1")]);
    let card = plan.cards.first().unwrap();
    let placed: Vec<(String, Length, Length)> = lines(card)
        .iter()
        .map(|line| (line.text.clone(), line.x, line.baseline))
        .collect();
    // "aaaa bbbb" is 9 mm, wider than 8; each word of 4 mm ends at 10 + 5 + 8 mm, and
    // the lines are 10 points apart.
    assert_eq!(
        placed,
        [
            ("aaaa".to_owned(), mm(19), mm(20)),
            ("bbbb".to_owned(), mm(19), Length::from_micrometres(23_528)),
        ]
    );
    assert_eq!(
        plan.warnings,
        [CardWarning::Cut {
            card: 0,
            element: 0
        }]
    );
}

#[test]
fn a_text_without_width_reaches_the_cards_right_edge() {
    let centred = TextElement {
        align: Across::Centre,
        ..text(
            CardPart::Category,
            10,
            Position::micrometres(20_000, 10_000),
        )
    };
    let plan = planned(&design(vec![CardElement::Text(centred)]), 1, &[patron("1")]);
    let line = *lines(plan.cards.first().unwrap()).first().unwrap();
    // "Adulto" is 6 mm, centred between 30 and 90 mm.
    assert_eq!(line.x, mm(57));
}

#[test]
fn an_empty_text_takes_no_line() {
    let plan = planned(
        &design(vec![CardElement::Text(text(
            CardPart::HomeBranch,
            10,
            Position::micrometres(3_000, 6_000),
        ))]),
        1,
        &[patron("1")],
    );
    assert_eq!(plan.cards.first().unwrap().drawn, []);
}

#[test]
fn the_barcode_takes_its_share_of_the_card() {
    let plan = planned(
        &design(vec![CardElement::Barcode(barcode())]),
        1,
        &[patron("12")],
    );
    let card = plan.cards.first().unwrap();
    let Some(Drawn::Barcode(placed)) = card.drawn.first() else {
        panic!("no barcode");
    };
    assert_eq!(placed.x, mm(15));
    assert_eq!(placed.top, mm(40));
    assert_eq!(placed.width, mm(64));
    assert_eq!(placed.height, mm(10));
    assert_eq!(placed.text, "12");
    assert_eq!(placed.text_size, mm(5));
    let hidden = BarcodeElement {
        number: false,
        ..barcode()
    };
    let plan = planned(
        &design(vec![CardElement::Barcode(hidden)]),
        1,
        &[patron("12")],
    );
    let Some(Drawn::Barcode(placed)) = plan.cards.first().unwrap().drawn.first() else {
        panic!("no barcode");
    };
    assert_eq!(placed.text, "");
}

#[test]
fn a_card_number_the_symbology_refuses_prints_no_bars() {
    let plan = planned(
        &design(vec![CardElement::Barcode(barcode())]),
        1,
        &[patron("ok"), patron("OK")],
    );
    assert_eq!(plan.cards.first().unwrap().drawn, []);
    assert_eq!(plan.cards.get(1).unwrap().drawn.len(), 1);
    assert!(matches!(
        plan.warnings.as_slice(),
        [CardWarning::Barcode {
            card: 0,
            refusal: SymbolRefusal::Code39Character { character: 'o' }
        }]
    ));
}

#[test]
fn an_image_keeps_its_proportions() {
    let logo = ImageElement {
        position: Position::micrometres(60_000, 2_000),
        image: 7,
        height: mm(8),
    };
    let missing = ImageElement { image: 8, ..logo };
    let plan = planned(
        &design(vec![CardElement::Image(logo), CardElement::Image(missing)]),
        1,
        &[patron("1"), patron("2")],
    );
    let card = plan.cards.first().unwrap();
    assert_eq!(
        card.drawn,
        [Drawn::Image(PlannedImage {
            image: 7,
            x: mm(70),
            y: mm(12),
            width: mm(16),
            height: mm(8),
        })]
    );
    assert_eq!(plan.warnings, [CardWarning::NoImage { element: 1 }]);
}

#[test]
fn an_element_wholly_outside_the_card_is_reported_once() {
    let off = text(
        CardPart::FullName,
        10,
        Position::micrometres(80_000, 10_000),
    );
    let below = BarcodeElement {
        position: Position::micrometres(0, 50_000),
        ..barcode()
    };
    let partly = text(
        CardPart::FullName,
        10,
        Position::micrometres(79_000, 10_000),
    );
    let plan = planned(
        &design(vec![
            CardElement::Text(off),
            CardElement::Barcode(below),
            CardElement::Text(partly),
        ]),
        1,
        &[patron("1"), patron("2")],
    );
    let outside: Vec<CardWarning> = plan
        .warnings
        .iter()
        .copied()
        .filter(|warning| matches!(warning, CardWarning::Outside { .. }))
        .collect();
    assert_eq!(
        outside,
        [
            CardWarning::Outside { element: 0 },
            CardWarning::Outside { element: 1 }
        ]
    );
    // What is off the card is not drawn; the element partly on it is.
    let card = plan.cards.first().unwrap();
    assert!(
        card.drawn
            .iter()
            .all(|drawn| matches!(drawn, Drawn::Line(line) if line.x == mm(89)))
    );
    assert!(!card.drawn.is_empty());
}

#[test]
fn cards_fill_the_sheet_from_the_starting_position_onto_new_pages() {
    let cards: Vec<CardValues> = (1..=4).map(|number| patron(&number.to_string())).collect();
    let plan = planned(&CardDesign::new_default(), 3, &cards);
    let placed: Vec<(usize, u16)> = plan
        .cards
        .iter()
        .map(|card| (card.page, card.frame.position))
        .collect();
    assert_eq!(placed, [(0, 3), (0, 4), (1, 1), (1, 2)]);
    assert_eq!(plan.pages, 2);
    let refused = card_plan(
        &sheet(),
        &Adjustment::NONE,
        &CardDesign::new_default(),
        5,
        &cards,
        &no_images,
        &Fixed,
    );
    assert_eq!(refused, Err(NoSuchPosition(5)));
}

#[test]
fn the_grid_follows_the_unit() {
    let mut design = CardDesign::new_default();
    assert_eq!(planned(&design, 1, &[]).grid, None);
    design.grid = true;
    assert_eq!(
        planned(&design, 1, &[]).grid,
        Some(Grid {
            step: mm(1),
            unit: LengthUnit::Millimetre
        })
    );
    design.unit = LengthUnit::Point;
    assert_eq!(
        planned(&design, 1, &[]).grid.unwrap().step,
        Length::from_micrometres(2_540)
    );
}

#[test]
fn a_design_reads_back_from_json() {
    let factory = CardDesign::factory_card();
    let json = serde_json::to_string(&factory).unwrap();
    assert_eq!(serde_json::from_str::<CardDesign>(&json).unwrap(), factory);
}

proptest! {
    #[test]
    fn what_is_drawn_starts_on_its_card_when_the_position_is_on_it(
        across in 0_i64..80_000,
        down in 0_i64..50_000,
        start in 1_u16..=4,
    ) {
        let position = Position::micrometres(across, down);
        let elements = vec![
            CardElement::Text(text(CardPart::FullName, 8, position)),
            CardElement::Barcode(BarcodeElement { position, ..barcode() }),
            CardElement::Image(ImageElement { position, image: 7, height: mm(3) }),
        ];
        let plan = planned(&design(elements), start, &[patron("1")]);
        let card = plan.cards.first().unwrap();
        let (left, top) = (card.frame.x.micrometres(), card.frame.y.micrometres());
        for drawn in &card.drawn {
            let (x, y) = match drawn {
                Drawn::Line(line) => (line.x, line.baseline),
                Drawn::Barcode(barcode) => (barcode.x, barcode.top),
                Drawn::Image(image) => (image.x, image.y),
            };
            prop_assert_eq!(x.micrometres() - left, across);
            prop_assert_eq!(y.micrometres() - top, down);
        }
    }
}
