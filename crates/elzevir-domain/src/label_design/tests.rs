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

    fn ascent(&self, _face: Face, size: u8) -> Length {
        Length::from_micrometres(i64::from(size) * 300)
    }

    fn descent(&self, _face: Face, size: u8) -> Length {
        Length::from_micrometres(i64::from(size) * 100)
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
        spine.elements.iter().all(
            |element| element.split == Some(CallNumberSplit::Dewey) && element.is_call_number()
        )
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
                split: Some(CallNumberSplit::LibraryOfCongress),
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
        split: Some(CallNumberSplit::Dewey),
        ..Element::of(Part::CallNumber)
    };
    let values = [(Part::CallNumber, "869.3 A474d v.2 ex.3")];
    // Every piece has its line, beyond the most lines and the width.
    assert_eq!(
        lines(&element, &values, 1),
        ["869.3", "A474d", "v.2", "ex.3"]
    );
    let lc = Element {
        split: Some(CallNumberSplit::LibraryOfCongress),
        ..element
    };
    let values = [(Part::CallNumber, "HE8700.7 .P6T44 1983")];
    assert_eq!(
        lines(&lc, &values, 1),
        ["HE", "8700.7", ".P6", "T44", "1983"]
    );
}

#[test]
fn the_split_method_is_kept_so_older_designs_read_unchanged() {
    let kept = |split: Option<CallNumberSplit>| {
        let element = Element {
            split,
            ..Element::of(Part::CallNumber)
        };
        let json = serde_json::to_value(&element).unwrap();
        let back: Element = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, element);
        json["split"].clone()
    };
    assert_eq!(kept(None), serde_json::json!(false));
    assert_eq!(kept(Some(CallNumberSplit::Dewey)), serde_json::json!(true));
    for method in CallNumberSplit::ALL.into_iter().skip(1) {
        assert_eq!(kept(Some(method)), serde_json::json!(method.code()));
    }
    let mut unknown = serde_json::to_value(Element::of(Part::CallNumber)).unwrap();
    unknown["split"] = serde_json::json!("udc");
    assert!(serde_json::from_value::<Element>(unknown.clone()).is_err());
    unknown["split"] = serde_json::json!("lc");
    assert!(serde_json::from_value::<Element>(unknown).is_ok());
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

mod plans {
    use super::*;
    use crate::print_sheet::{Adjustment, Sheet, SheetDraft};
    use crate::symbology::{QUIET_ZONE, SymbolRefusal, Symbology};

    fn mm(value: i64) -> Length {
        Length::from_millimetres(value)
    }

    fn um(value: i64) -> Length {
        Length::from_micrometres(value)
    }

    /// Two columns and two rows of 40 × 20 mm labels from 10 mm, 5 mm gaps, padding 2 mm
    /// down and 3 mm across.
    fn sheet() -> Sheet {
        Sheet::new(SheetDraft {
            page_width: mm(100),
            page_height: mm(100),
            label_width: mm(40),
            label_height: mm(20),
            top_margin: mm(10),
            left_margin: mm(10),
            top_padding: mm(2),
            left_padding: mm(3),
            columns: 2,
            rows: 2,
            column_gap: mm(5),
            row_gap: mm(5),
        })
        .unwrap()
    }

    fn book(barcode: &str) -> LabelValues {
        LabelValues(vec![
            (Part::Title, "Livro fictício".to_owned()),
            (Part::CallNumber, "869.3 A474d".to_owned()),
            (Part::Barcode, barcode.to_owned()),
        ])
    }

    fn text_design() -> Design {
        Design {
            arrangement: Arrangement::TextOnly,
            elements: vec![Element::of(Part::Title), Element::of(Part::CallNumber)],
            ..Design::new_default()
        }
    }

    fn plan_of(design: &Design, start: u16, labels: &[LabelValues]) -> Plan {
        plan(&sheet(), &Adjustment::NONE, design, start, labels, &Fixed).unwrap()
    }

    #[test]
    fn the_start_must_be_on_the_sheet() {
        for start in [0, 5] {
            assert_eq!(
                plan(
                    &sheet(),
                    &Adjustment::NONE,
                    &text_design(),
                    start,
                    &[],
                    &Fixed
                ),
                Err(NoSuchPosition(start))
            );
        }
    }

    #[test]
    fn labels_fill_the_sheet_from_the_start_and_go_on_to_the_next_page() {
        let plan = plan_of(&text_design(), 3, &[book("1"), book("2"), book("3")]);
        let places: Vec<_> = plan
            .labels
            .iter()
            .map(|label| (label.page, label.frame.position))
            .collect();
        assert_eq!(places, [(0, 3), (0, 4), (1, 1)]);
        assert_eq!(plan.pages, 2);
    }

    #[test]
    fn alternating_takes_a_text_label_then_a_barcode_label() {
        let design = Design {
            arrangement: Arrangement::Alternating,
            ..text_design()
        };
        let plan = plan_of(&design, 1, &[book("0001"), book("0002")]);
        let kinds: Vec<_> = plan
            .labels
            .iter()
            .map(|label| {
                (
                    label.frame.position,
                    !label.lines.is_empty(),
                    label.barcode.is_some(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                (1, true, false),
                (2, false, true),
                (3, true, false),
                (4, false, true)
            ]
        );
    }

    #[test]
    fn top_lines_start_on_the_padding_and_never_above_the_label() {
        // Ascent 3 mm at 10 points, padding 2 mm: the first baseline moves to 3 mm.
        let plan = plan_of(&text_design(), 1, &[book("1")]);
        let label = &plan.labels[0];
        assert_eq!(label.lines[0].baseline, mm(10 + 3));
        assert_eq!(label.lines[0].x, mm(10 + 3));
        // Line spacing 100 % of 10 points is 3,528 µm.
        assert_eq!(label.lines[1].baseline, um(13_000 + 3_528));
        // A smaller size keeps the baseline on the padding (ascent 1.5 mm).
        let small = Design {
            size: 5,
            ..text_design()
        };
        let plan = plan_of(&small, 1, &[book("1")]);
        assert_eq!(plan.labels[0].lines[0].baseline, mm(10 + 2));
    }

    #[test]
    fn middle_and_right_place_the_block_and_each_line() {
        let design = Design {
            down: Down::Middle,
            across: Across::Right,
            ..text_design()
        };
        let label = &plan_of(&design, 1, &[book("1")]).labels[0];
        // Content area 12..28 mm down; block 3 + 3.528 + 1 mm = 7.528 mm, centred.
        let top = 12_000 + (16_000 - 7_528) / 2;
        assert_eq!(label.lines[0].baseline, um(top + 3_000));
        // "Livro fictício" is 14 characters, 14 mm; the area ends at 10 + 40 - 3 = 47 mm.
        assert_eq!(label.lines[0].x, mm(47 - 14));
    }

    #[test]
    fn text_then_barcode_puts_the_block_at_the_bottom() {
        let design = Design {
            arrangement: Arrangement::TextThenBarcode,
            ..text_design()
        };
        let label = &plan_of(&design, 1, &[book("0001")]).labels[0];
        let barcode = label.barcode.as_ref().unwrap();
        // Bars: 200 thousandths of 20 mm, 4 mm; block 6 mm, ending on the padding at 28 mm.
        assert_eq!(barcode.height, mm(4));
        assert_eq!(barcode.top, mm(22));
        assert_eq!(barcode.text_size, mm(2));
        // Width: 800 thousandths of 40 mm, from the left padding.
        assert_eq!((barcode.x, barcode.width), (mm(13), mm(32)));
        let symbol = Symbology::Code39.encode("0001").unwrap();
        let modules = i64::from(symbol.modules());
        let first = barcode.bars[0].0.micrometres();
        assert_eq!(
            first,
            13_000 + (32_000 * i64::from(QUIET_ZONE) + modules / 2) / modules
        );
        assert_eq!(barcode.bars.len(), symbol.widths.len().div_ceil(2));
        assert_eq!(barcode.text, "0001");
        assert!(label.lines.iter().all(|line| line.baseline < mm(22)));
    }

    #[test]
    fn barcode_then_text_puts_the_text_under_the_block() {
        let design = Design {
            arrangement: Arrangement::BarcodeThenText,
            across: Across::Centre,
            ..text_design()
        };
        let label = &plan_of(&design, 1, &[book("0001")]).labels[0];
        let barcode = label.barcode.as_ref().unwrap();
        assert_eq!(barcode.top, mm(12));
        // Centred in the 34 mm content area.
        assert_eq!(barcode.x, mm(13 + 1));
        assert_eq!(label.lines[0].baseline, mm(12 + 6 + 3));
    }

    #[test]
    fn a_barcode_that_cannot_print_is_reported_and_the_text_kept() {
        let design = Design {
            arrangement: Arrangement::TextThenBarcode,
            ..text_design()
        };
        let plan = plan_of(&design, 1, &[book("lv01"), book("")]);
        assert!(plan.labels.iter().all(|label| label.barcode.is_none()));
        assert!(plan.labels.iter().all(|label| !label.lines.is_empty()));
        assert_eq!(
            plan.warnings,
            [
                PlanWarning::Barcode {
                    label: 0,
                    refusal: SymbolRefusal::Code39Character { character: 'l' }
                },
                PlanWarning::Barcode {
                    label: 1,
                    refusal: SymbolRefusal::Empty
                },
            ]
        );
    }

    #[test]
    fn narrow_bars_tall_blocks_and_cut_lines_are_warned_once_or_per_label() {
        let design = Design {
            arrangement: Arrangement::TextThenBarcode,
            barcode_width: 100,
            bar_height: 1_000,
            ..text_design()
        };
        let plan = plan_of(&design, 1, &[book("0001"), book("0002")]);
        assert_eq!(
            plan.warnings,
            [
                PlanWarning::BarcodeTooTall,
                PlanWarning::NarrowBars,
                PlanWarning::Cut { label: 0 },
                PlanWarning::Cut { label: 1 },
            ]
        );
    }

    #[test]
    fn a_line_longer_than_the_label_is_warned() {
        let mut number = Element::of(Part::CallNumber);
        number.split = Some(CallNumberSplit::Dewey);
        let design = Design {
            arrangement: Arrangement::TextOnly,
            elements: vec![number],
            size: 10,
            ..Design::new_default()
        };
        // At 10 points a character is 1 mm wide, and the label 40 mm.
        for (across, longest) in [(Across::Centre, 40), (Across::Left, 37)] {
            let design = Design {
                across,
                ..design.clone()
            };
            let of = |length: usize| {
                let values = LabelValues(vec![(Part::CallNumber, "9".repeat(length))]);
                plan_of(&design, 1, &[book("1"), values]).warnings
            };
            assert_eq!(of(longest), [], "{across:?}");
            assert_eq!(of(longest + 1), [PlanWarning::Cut { label: 1 }]);
        }
    }

    #[test]
    fn the_first_label_alone_keeps_its_drawing_on_a_page_of_its_size() {
        let design = Design {
            arrangement: Arrangement::TextThenBarcode,
            ..text_design()
        };
        let from = |plan: &Plan| {
            let label = &plan.labels[0];
            let (x, y) = (label.frame.x.micrometres(), label.frame.y.micrometres());
            let barcode = label.barcode.clone().unwrap();
            let lines: Vec<_> = label
                .lines
                .iter()
                .map(|line| {
                    (
                        line.text.clone(),
                        line.x.micrometres() - x,
                        line.baseline.micrometres() - y,
                    )
                })
                .collect();
            let bars: Vec<_> = barcode
                .bars
                .iter()
                .map(|(at, w)| (at.micrometres() - x, *w))
                .collect();
            let block = (
                barcode.x.micrometres() - x,
                barcode.top.micrometres() - y,
                barcode.text_baseline.micrometres() - y,
                barcode.height,
            );
            (lines, bars, block)
        };
        let sheet = plan_of(&design, 4, &[book("0001"), book("0002")]);
        assert_ne!(sheet.labels[0].frame.x, Length::ZERO);
        let alone = sheet.clone().first_alone().unwrap();
        assert_eq!(from(&alone), from(&sheet));
        assert_eq!((alone.page_width, alone.page_height), (mm(40), mm(20)));
        assert_eq!((alone.labels.len(), alone.pages), (1, 1));
        let frame = &alone.labels[0].frame;
        assert_eq!((frame.x, frame.y), (Length::ZERO, Length::ZERO));
        assert_eq!(plan_of(&design, 1, &[]).first_alone(), None);
    }

    #[test]
    fn the_adjustment_moves_the_whole_label() {
        let moved = Adjustment::new(mm(1), mm(2), Length::ZERO, Length::ZERO).unwrap();
        let first = plan(&sheet(), &moved, &text_design(), 1, &[book("1")], &Fixed).unwrap();
        let line = &first.labels[0].lines[0];
        assert_eq!((line.x, line.baseline), (mm(14), mm(15)));
    }

    proptest::proptest! {
        #[test]
        fn every_label_takes_its_positions_and_bars_stay_in_their_block(
            count in 0usize..12,
            start in 1u16..=4,
            arrangement in 0usize..5,
            barcode in "[0-9A-Z]{1,12}",
        ) {
            let design = Design {
                arrangement: Arrangement::ALL[arrangement],
                ..text_design()
            };
            let labels = vec![book(&barcode); count];
            let plan = plan_of(&design, start, &labels);
            let per_item = if design.arrangement == Arrangement::Alternating { 2 } else { 1 };
            proptest::prop_assert_eq!(plan.labels.len(), count * per_item);
            for (slot, label) in plan.labels.iter().enumerate() {
                let index = slot + usize::from(start) - 1;
                proptest::prop_assert_eq!(label.page, index / 4);
                proptest::prop_assert_eq!(usize::from(label.frame.position), index % 4 + 1);
                if let Some(barcode) = &label.barcode {
                    let end = barcode.x.micrometres() + barcode.width.micrometres();
                    for (x, width) in &barcode.bars {
                        proptest::prop_assert!(*x >= barcode.x);
                        proptest::prop_assert!(x.micrometres() + width.micrometres() <= end);
                    }
                }
            }
        }
    }
}
