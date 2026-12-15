// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of card designs and the card plan (docs/specs/circulation/patron-cards.md, items
//! 11 to 21).

use proptest::prelude::*;

use super::*;
use crate::label_design::{Face, Measure, NoSuchPosition, PlannedLine, share};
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
            back: false,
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
            back: false,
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
    assert_eq!(
        plan.warnings,
        [CardWarning::NoImage {
            back: false,
            element: 1
        }]
    );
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
            CardWarning::Outside {
                back: false,
                element: 0
            },
            CardWarning::Outside {
                back: false,
                element: 1
            }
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
    let grid = |design: &CardDesign| planned(design, 1, &[patron("1")]).cards[0].grid;
    let mut design = CardDesign::new_default();
    assert_eq!(grid(&design), None);
    design.grid = true;
    assert_eq!(
        grid(&design),
        Some(Grid {
            step: mm(1),
            unit: LengthUnit::Millimetre
        })
    );
    design.unit = LengthUnit::Point;
    assert_eq!(grid(&design).unwrap().step, Length::from_micrometres(2_540));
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
            CardElement::Qr(QrElement {
                position,
                parts: vec![CardPart::CardNumber],
                size: mm(10),
            }),
        ];
        let plan = planned(&design(elements), start, &[patron("1")]);
        let card = plan.cards.first().unwrap();
        let (left, top) = (card.frame.x.micrometres(), card.frame.y.micrometres());
        for drawn in &card.drawn {
            let (x, y) = match drawn {
                Drawn::Line(line) => (line.x, line.baseline),
                Drawn::Barcode(barcode) => (barcode.x, barcode.top),
                Drawn::Image(image) => (image.x, image.y),
                Drawn::Qr(qr) => (qr.x, qr.y),
            };
            prop_assert_eq!(x.micrometres() - left, across);
            prop_assert_eq!(y.micrometres() - top, down);
        }
    }
}

fn two_sided(
    front: &CardDesign,
    back: Option<&CardDesign>,
    start: u16,
    cards: &[CardValues],
) -> CardPlan {
    let sheet = sheet();
    let print = CardPrint {
        sheet: &sheet,
        adjustment: &Adjustment::NONE,
        front,
        back,
        start,
    };
    card_print_plan(&print, cards, &no_images, &Fixed).unwrap()
}

fn back_design(elements: Vec<CardElement>) -> CardDesign {
    CardDesign {
        side: Side::Back,
        outlines: false,
        ..design(elements)
    }
}

/// Where each card of a plan lands: page, column and left edge.
fn landed(plan: &CardPlan) -> Vec<(usize, u8, Length)> {
    plan.cards
        .iter()
        .map(|card| (card.page, card.frame.column, card.frame.x))
        .collect()
}

#[test]
fn each_page_of_fronts_is_followed_by_its_backs_reflected() {
    let front = CardDesign {
        outlines: true,
        ..design(vec![CardElement::Barcode(barcode())])
    };
    let back = back_design(vec![CardElement::Barcode(barcode())]);
    let cards = [patron("1"), patron("2"), patron("3")];
    let plan = two_sided(&front, Some(&back), 2, &cards);
    // The sheet's columns start 10 and 100 mm in and end 20 mm before the right edge, so
    // a back sits 200 − x − 80 mm in.
    assert_eq!(
        landed(&plan),
        [
            (0, 2, mm(100)),
            (1, 1, mm(20)),
            (0, 1, mm(10)),
            (1, 2, mm(110)),
            (0, 2, mm(100)),
            (1, 1, mm(20)),
        ]
    );
    assert_eq!(plan.pages, 2);
    let outlines: Vec<bool> = plan.cards.iter().map(|card| card.outline).collect();
    assert_eq!(outlines, [true, false, true, false, true, false]);
    let five: Vec<CardValues> = (1..=5).map(|n| patron(&n.to_string())).collect();
    let plan = two_sided(&front, Some(&back), 1, &five);
    assert_eq!(plan.pages, 4);
    let pages: Vec<usize> = plan.cards.iter().map(|card| card.page).collect();
    assert_eq!(pages, [0, 1, 0, 1, 0, 1, 0, 1, 2, 3]);
}

#[test]
fn a_back_design_printed_alone_is_reflected() {
    let back = back_design(vec![CardElement::Barcode(barcode())]);
    let plan = two_sided(&back, None, 1, &[patron("1"), patron("2")]);
    assert_eq!(landed(&plan), [(0, 2, mm(110)), (0, 1, mm(20))]);
    assert_eq!(plan.pages, 1);
    let front = design(vec![CardElement::Barcode(barcode())]);
    let plan = planned(&front, 1, &[patron("1"), patron("2")]);
    assert_eq!(landed(&plan), [(0, 1, mm(10)), (0, 2, mm(100))]);
}

#[test]
fn on_a_one_card_sheet_fronts_and_backs_alternate() {
    let sheet = Sheet::new(SheetDraft {
        page_width: mm(86),
        page_height: mm(54),
        label_width: mm(86),
        label_height: mm(54),
        top_margin: Length::ZERO,
        left_margin: Length::ZERO,
        top_padding: Length::ZERO,
        left_padding: Length::ZERO,
        columns: 1,
        rows: 1,
        column_gap: Length::ZERO,
        row_gap: Length::ZERO,
    })
    .unwrap();
    let front = design(vec![CardElement::Barcode(barcode())]);
    let back = back_design(vec![CardElement::Barcode(barcode())]);
    let print = CardPrint {
        sheet: &sheet,
        adjustment: &Adjustment::NONE,
        front: &front,
        back: Some(&back),
        start: 1,
    };
    let plan = card_print_plan(&print, &[patron("1"), patron("2")], &no_images, &Fixed).unwrap();
    assert_eq!(
        landed(&plan),
        [
            (0, 1, Length::ZERO),
            (1, 1, Length::ZERO),
            (2, 1, Length::ZERO),
            (3, 1, Length::ZERO)
        ]
    );
    assert_eq!(plan.pages, 4);
}

#[test]
fn warnings_say_which_side_they_come_from() {
    let front = design(vec![CardElement::Barcode(barcode())]);
    let text = text(
        CardPart::FixedText("far away".to_owned()),
        10,
        Position {
            across: mm(500),
            down: mm(5),
        },
    );
    let back = back_design(vec![
        CardElement::Text(text),
        CardElement::Barcode(barcode()),
    ]);
    let plan = two_sided(&front, Some(&back), 1, &[patron("ok")]);
    assert_eq!(
        plan.warnings,
        [
            CardWarning::Barcode {
                card: 0,
                back: false,
                refusal: SymbolRefusal::Code39Character { character: 'o' }
            },
            CardWarning::Outside {
                back: true,
                element: 0
            },
            CardWarning::Barcode {
                card: 0,
                back: true,
                refusal: SymbolRefusal::Code39Character { character: 'o' }
            },
        ]
    );
    let sheet = sheet();
    let print = CardPrint {
        sheet: &sheet,
        adjustment: &Adjustment::NONE,
        front: &front,
        back: Some(&back),
        start: 5,
    };
    assert_eq!(
        card_print_plan(&print, &[patron("OK")], &no_images, &Fixed),
        Err(NoSuchPosition(5))
    );
}

#[test]
fn cards_are_ordered_ignoring_case_and_accents_and_ties_keep_their_place() {
    let keys = [
        OrderKey {
            card_number: "B2",
            given_name: "Íris",
            surname: "Zélia",
        },
        OrderKey {
            card_number: "a10",
            given_name: "bia",
            surname: "Álvares",
        },
        OrderKey {
            card_number: "A1",
            given_name: "Bia",
            surname: "alvares",
        },
        OrderKey {
            card_number: "b2",
            given_name: "",
            surname: "Mota",
        },
    ];
    assert_eq!(ordered(&keys, CardOrder::AsListed), [0, 1, 2, 3]);
    assert_eq!(ordered(&keys, CardOrder::CardNumber), [2, 1, 0, 3]);
    assert_eq!(ordered(&keys, CardOrder::GivenName), [3, 1, 2, 0]);
    assert_eq!(ordered(&keys, CardOrder::Surname), [1, 2, 3, 0]);
    for order in CardOrder::ALL {
        assert_eq!(CardOrder::from_code(order.code()), Some(order));
    }
    assert_eq!(CardOrder::from_code("borrowernumber"), None);
}

proptest! {
    /// Item 41: with a back design every card has a front and a back on the next page, in
    /// the same row, their left edges as far from the page's two sides.
    #[test]
    fn every_back_lands_behind_its_front(count in 0_usize..12, start in 1_u16..=4) {
        let front = design(vec![CardElement::Barcode(barcode())]);
        let back = back_design(vec![CardElement::Barcode(barcode())]);
        let cards: Vec<CardValues> = (0..count).map(|n| patron(&n.to_string())).collect();
        let plan = two_sided(&front, Some(&back), start, &cards);
        prop_assert_eq!(plan.cards.len(), count * 2);
        for pair in plan.cards.chunks(2) {
            let [front, back] = pair else { continue };
            prop_assert_eq!(front.page % 2, 0);
            prop_assert_eq!(back.page, front.page + 1);
            prop_assert_eq!(back.frame.y, front.frame.y);
            prop_assert_eq!(
                front.frame.x.micrometres() + front.frame.width.micrometres() + back.frame.x.micrometres(),
                200_000
            );
        }
        let sheets = (usize::from(start) - 1 + count).div_ceil(4);
        prop_assert_eq!(plan.pages, if count == 0 { 0 } else { sheets * 2 });
    }
}

fn qr(parts: Vec<CardPart>, size: i64, across: i64, down: i64) -> QrElement {
    QrElement {
        position: Position::micrometres(across, down),
        parts,
        size: Length::from_micrometres(size),
    }
}

fn qrs(card: &PlannedCard) -> Vec<&PlannedQr> {
    card.drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Qr(qr) => Some(qr),
            _ => None,
        })
        .collect()
}

#[test]
fn a_qr_code_takes_the_smallest_version_at_level_m() {
    // Version 3 (29 modules) holds 42 bytes at level M, version 10 (57) holds 213.
    let address = qr_symbol("https://biblioteca.exemplo.org/entrar").unwrap();
    assert_eq!(address.side, 29);
    assert_eq!(address.dark.len(), 29 * 29);
    assert_eq!(qr_symbol(&"a".repeat(213)).unwrap().side, 57);
    assert_eq!(qr_symbol(&"a".repeat(214)).unwrap().side, 61);
    // UTF-8 counts bytes: 106 two-byte letters fit version 10, 107 do not.
    assert_eq!(qr_symbol(&"é".repeat(106)).unwrap().side, 57);
    assert_eq!(qr_symbol(&"é".repeat(107)).unwrap().side, 61);
    assert_eq!(qr_symbol(""), Err(QrRefusal::Empty));
    assert_eq!(qr_symbol(&"a".repeat(2_332)), Err(QrRefusal::TooLong));
    // The finder pattern's top row is dark from the top-left corner for 7 modules.
    assert_eq!(address.runs().first(), Some(&(0, 0, 7)));
}

#[test]
fn a_qr_codes_rules_are_checked() {
    let address = CardPart::FixedText("https://biblioteca.exemplo.org/entrar?c=".to_owned());
    let good = qr(
        vec![address.clone(), CardPart::CardNumber],
        20_000,
        3_000,
        3_000,
    );
    assert!(
        design(vec![CardElement::Qr(good.clone())])
            .refusals()
            .is_empty()
    );
    let cases = [
        (
            qr(vec![CardPart::FullName], 20_000, 0, 0),
            CardRefusal::QrPart { element: 0 },
        ),
        (
            qr(Vec::new(), 20_000, 0, 0),
            CardRefusal::NoParts { element: 0 },
        ),
        (
            qr(vec![CardPart::CardNumber; 4], 20_000, 0, 0),
            CardRefusal::TooManyParts { element: 0 },
        ),
        (
            qr(vec![CardPart::FixedText(" ".to_owned())], 20_000, 0, 0),
            CardRefusal::FixedText { element: 0 },
        ),
        (
            // Two fixed texts of 101 characters are 202 together.
            qr(vec![CardPart::FixedText("x".repeat(101)); 2], 20_000, 0, 0),
            CardRefusal::FixedText { element: 0 },
        ),
        (
            qr(vec![CardPart::CardNumber], 9_999, 0, 0),
            CardRefusal::QrSize { element: 0 },
        ),
        (
            qr(vec![CardPart::CardNumber], 100_001, 0, 0),
            CardRefusal::QrSize { element: 0 },
        ),
        (
            qr(vec![CardPart::CardNumber], 20_000, -1, 0),
            CardRefusal::Length { element: 0 },
        ),
    ];
    for (element, refusal) in cases {
        let refusals = design(vec![CardElement::Qr(element.clone())]).refusals();
        assert_eq!(refusals, [refusal], "{element:?}");
    }
    let three = design(vec![CardElement::Qr(good); 3]);
    assert_eq!(
        three.refusals(),
        [CardRefusal::TooManyOfKind {
            kind: ElementKind::Qr
        }]
    );
    assert_eq!(three.count(ElementKind::Qr), 3);
}

#[test]
fn a_qr_code_is_placed_with_its_quiet_zone() {
    let address = CardPart::FixedText("https://biblioteca.exemplo.org/entrar?c=".to_owned());
    let element = qr(vec![address, CardPart::CardNumber], 30_000, 45_000, 5_000);
    let plan = planned(
        &design(vec![CardElement::Qr(element)]),
        1,
        &[patron("900001")],
    );
    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
    let placed = qrs(&plan.cards[0]);
    let [placed] = placed.as_slice() else {
        panic!("{placed:?}");
    };
    assert_eq!(
        placed.text,
        "https://biblioteca.exemplo.org/entrar?c=900001"
    );
    // The first card is 10 mm from the page's corner.
    assert_eq!((placed.x, placed.y), (mm(55), mm(15)));
    assert_eq!(placed.size, mm(30));
    // 46 bytes take version 4 (33 modules) at level M, with 4 modules of quiet zone each
    // side; the dark modules start inside it.
    assert_eq!(placed.modules, 41);
    assert_eq!(placed.runs.first(), Some(&(4, 4, 7)));
    assert!(
        placed
            .runs
            .iter()
            .all(|(row, column, length)| *row >= 4 && *row < 37 && column + length <= 37)
    );
}

#[test]
fn a_small_qr_code_warns_and_an_empty_one_prints_nothing() {
    let small = qr(
        vec![CardPart::FixedText("x".repeat(200))],
        10_000,
        3_000,
        3_000,
    );
    let plan = planned(&design(vec![CardElement::Qr(small)]), 1, &[patron("1")]);
    // Version 10 is 57 modules and 65 with the quiet zone: 0.154 mm a module.
    assert_eq!(plan.warnings, [CardWarning::NarrowModules]);
    let number = qr(vec![CardPart::CardNumber], 20_000, 3_000, 3_000);
    let plan = planned(
        &design(vec![CardElement::Qr(number)]),
        1,
        &[patron(""), patron("2")],
    );
    assert_eq!(
        plan.warnings,
        [CardWarning::Qr {
            card: 0,
            back: false,
            refusal: QrRefusal::Empty
        }]
    );
    assert!(qrs(&plan.cards[0]).is_empty());
    assert_eq!(qrs(&plan.cards[1]).len(), 1);
}

#[test]
fn a_qr_code_wholly_outside_the_card_is_reported() {
    let away = qr(vec![CardPart::CardNumber], 20_000, 80_000, 0);
    let plan = planned(&design(vec![CardElement::Qr(away)]), 1, &[patron("1")]);
    assert_eq!(
        plan.warnings,
        [CardWarning::Outside {
            back: false,
            element: 0
        }]
    );
}

#[test]
fn a_design_with_a_qr_code_reads_back_from_json() {
    let element = CardElement::Qr(qr(
        vec![
            CardPart::FixedText("Entrar: ".to_owned()),
            CardPart::CardNumber,
        ],
        25_000,
        2_000,
        2_000,
    ));
    let written = serde_json::to_string(&design(vec![element.clone()])).unwrap();
    let read: CardDesign = serde_json::from_str(&written).unwrap();
    assert_eq!(read.elements, [element]);
}

proptest! {
    #[test]
    fn a_qr_codes_runs_are_its_dark_modules(text in "\\PC{1,120}") {
        let symbol = qr_symbol(&text).unwrap();
        let side = usize::try_from(symbol.side).unwrap();
        let mut dark = vec![false; side * side];
        for (row, column, length) in symbol.runs() {
            for column in column..column + length {
                let at = usize::try_from(row).unwrap() * side + usize::try_from(column).unwrap();
                prop_assert!(!dark[at]);
                dark[at] = true;
            }
        }
        prop_assert_eq!(dark, symbol.dark);
    }
}

#[test]
fn footprints_give_each_element_its_rectangle_on_the_card() {
    let frame = sheet().label_box(&Adjustment::NONE, 1).unwrap();
    let mut name = text(CardPart::FullName, 10, Position::micrometres(2_000, 8_000));
    name.width = Some(mm(30));
    let wide = text(
        CardPart::CardNumber,
        10,
        Position::micrometres(5_000, 20_000),
    );
    let elements = vec![
        CardElement::Text(name),
        CardElement::Text(wide),
        CardElement::Barcode(BarcodeElement {
            position: Position::micrometres(4_000, 30_000),
            ..barcode()
        }),
        CardElement::Qr(qr(vec![CardPart::CardNumber], 15_000, 60_000, 30_000)),
        CardElement::Image(ImageElement {
            position: Position::micrometres(1_000, 1_000),
            image: 7,
            height: mm(5),
        }),
        CardElement::Image(ImageElement {
            position: Position::micrometres(70_000, 1_000),
            image: 9,
            height: mm(6),
        }),
    ];
    let sizes = |image: i64| {
        (image == 7).then_some(ImageSize {
            width: 200,
            height: 100,
        })
    };
    let boxes = footprints(&design(elements), frame, &sizes, &Fixed);
    let at = |left: i64, top: i64, width: i64, height: i64| Footprint {
        left: Length::from_micrometres(left),
        top: Length::from_micrometres(top),
        width: Length::from_micrometres(width),
        height: Length::from_micrometres(height),
    };
    let bars = share(frame.height.micrometres(), barcode().bar_height);
    assert_eq!(
        boxes,
        [
            // From the ascent (3 mm at 10 points) to the descent, across its own width.
            at(2_000, 5_000, 30_000, 4_000),
            // Without a width, up to the card's right edge.
            at(5_000, 17_000, 75_000, 4_000),
            at(
                4_000,
                30_000,
                share(frame.width.micrometres(), barcode().width),
                bars + bars / 2
            ),
            at(60_000, 30_000, 15_000, 15_000),
            // Twice as wide as tall.
            at(1_000, 1_000, 10_000, 5_000),
            // An image of unknown size is a square as tall as it.
            at(70_000, 1_000, 6_000, 6_000),
        ]
    );
}
