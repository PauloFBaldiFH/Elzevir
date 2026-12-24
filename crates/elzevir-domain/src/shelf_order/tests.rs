// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;

use super::{Placement, ShelfMark, ShelfScheme};
use ShelfScheme::{Dewey, LibraryOfCongress, Other, Udc};

fn mark(text: &str, scheme: ShelfScheme) -> ShelfMark {
    ShelfMark::read(text, scheme).unwrap()
}

/// Asserts that `shelf`, in shelf order, is read by its scheme and comes back in the same
/// order from the reverse.
fn assert_shelf(scheme: ShelfScheme, shelf: &[&str]) {
    for text in shelf {
        assert_eq!(
            mark(text, scheme).placement(),
            Placement::ByScheme,
            "{text} was not read"
        );
    }
    for pair in shelf.windows(2) {
        assert!(
            mark(pair[0], scheme) < mark(pair[1], scheme),
            "{} should come before {}: {:?} {:?}",
            pair[0],
            pair[1],
            mark(pair[0], scheme),
            mark(pair[1], scheme),
        );
    }
    let mut marks: Vec<ShelfMark> = shelf.iter().rev().map(|text| mark(text, scheme)).collect();
    marks.sort();
    let sorted: Vec<&str> = marks.iter().map(ShelfMark::text).collect();
    assert_eq!(sorted, shelf);
}

#[test]
fn dewey_numbers_are_decimals() {
    assert_shelf(
        Dewey,
        &[
            "015",
            "150",
            "301.45/0973 S1",
            "301.451 S1",
            "869",
            "869 A848d",
            "869.01 A1",
            "869.1 A1",
            "869.10 A1",
            "869.3 A848d",
            "869.93 A848d",
            "970.13",
            "970.3",
        ],
    );
}

#[test]
fn udc_signs_file_in_the_order_of_the_scheme() {
    // The filing table of the UFES handbook, whole.
    assert_shelf(
        Udc,
        &[
            "622.341.1+669.1",
            "622.341.1/.2",
            "622.341.1",
            "622.341.1:338.124.4",
            "622.341.1::338.124.4",
            "622.341.1=30",
            "622.341.1(0.035.22)",
            "622.341.1(430)",
            "622.341.1(=1.366)",
            "622.341.1 “18”",
            "622.341.1*Fe2O3",
            "622.341.1GOE",
            "622.341.1.002.67",
            "622.341.1-057.2",
            "622.341.1.03",
            "622.341.1’17",
            "622.341.11",
        ],
    );
}

#[test]
fn udc_auxiliaries_that_come_first_file_before_the_main_numbers() {
    assert_shelf(
        Udc,
        &[
            "=40",
            "(0.035.22)",
            "(81)",
            "(=411.16)",
            "“18”",
            "0",
            "004.056.55",
            "5",
        ],
    );
}

#[test]
fn udc_shelves_of_real_libraries() {
    // University of the Azores, from its shelving guide.
    assert_shelf(
        Udc,
        &[
            "5/6 M112m",
            "5.01 C845m",
            "51 d251c",
            "51 D269o",
            "511 A253n",
        ],
    );
    assert_shelf(
        Udc,
        &[
            "159.922 C492p V1 E2",
            "159.922 C492p =690 V1 E2",
            "82-31 A848d",
            "82-31 A848d v. 2",
            "821.134.3(81) A848d",
            "821.134.3(81)-31 A848d",
            "821.134.3(811) A1",
            "REF 82-31 A848d",
        ],
    );
}

#[test]
fn library_of_congress_classes_are_whole_numbers_and_cutters_decimals() {
    // The New York Law School and Yale shelving guides.
    assert_shelf(
        LibraryOfCongress,
        &[
            "B 10",
            "BX 2",
            "C 1",
            "PN98 .D43 Z54",
            "PN98 .D43 Z55",
            "PN98 .D48 E54",
            "PN98 .E36 R67",
            "PN98 .E4 D54",
            "QA 70.5",
            "QA 75",
            "QA76",
            "QA 76.15",
            "QA 76.2",
            "QA 76.25",
            "QA 77",
            "QB139",
            "QB1000 .A1",
            "QL 60.5 .E359",
            "QL 60.5 .E39",
            "TR647 .W4",
            "TR647 .W44",
            "TR647 .W45",
            "TR647 .W453",
            "TR647 .W5",
        ],
    );
    assert_shelf(
        LibraryOfCongress,
        &[
            "ML3033.8.B65 M66",
            "ML3033.8.B65 M66 1995",
            "ML3033.8.B65 M66 1995 Suppl.",
            "ML3033.8.B65 M66 1995 Suppl. 2",
            "ML3033.8.B65 M66 1995 Suppl. 10",
            "ML3033.8.B65 M66 1995b",
            "ML3033.8.B65 M66 2012",
            "Ref. QL 45 .A6 2001 c.1",
            "Ref. QL 45 .A6 2001 c.2",
            "Ref. QL 46 .D55 1999 v.1",
            "Ref. QL 46 .D55 1999 v.2",
            "Ref. QL 46 .D55 1999 v.10",
            "Ref. QL 46 .D55 1999 plates",
        ],
    );
    // A second Cutter may start with a letter that is also a label.
    assert_shelf(LibraryOfCongress, &["QE787 .C59 V15", "QE787 .C59 V2"]);
    assert_shelf(LibraryOfCongress, &["WG 120 H125 2001", "WG 1000 A1 2001"]);
}

#[test]
fn volumes_and_copies_are_whole_numbers_and_book_numbers_decimals() {
    assert_shelf(
        Dewey,
        &[
            "869.3 A848",
            "869.3 A848d",
            "869.3 A848d ex. 2",
            "869.3 A848d ex. 10",
            "869.3 A848d v. 1",
            "869.3 A848d v. 1 ex. 2",
            "869.3 A848d v. 1-2",
            "869.3 A848d v. II",
            "869.3 A848d v.3",
            "869.3 A848d V10",
            "869.3 A848d v. 10a",
            "869.3 A848d t. 1 v. 1",
            "869.3 A848d 1999",
            "869.3 A848d 2. ed. v. 1",
            "869.3 A848d 3ª ed.",
            "869.3 A848d 10. ed.",
            "869.3 A8481d",
            "869.3 A85",
            "869.3 A9",
        ],
    );
}

#[test]
fn a_translation_stands_right_after_its_original() {
    for sign in [".", ":", ""] {
        let shelf = [
            "813 S544r".to_owned(),
            "813 S544s".to_owned(),
            "813 S544s ex. 2".to_owned(),
            "813 S544s 2. ed.".to_owned(),
            format!("813 S544s{sign}E"),
            // The language is not the label of a copy, an issue or a volume.
            format!("813 S544s{sign}E v. 2"),
            format!("813 S544s{sign}E 2. ed."),
            format!("813 S544s{sign}P"),
            format!("813 S544s{sign}P ex. 2"),
            format!("813 S544s{sign}V 2. ed."),
            "813 S544t".to_owned(),
        ];
        let shelf: Vec<&str> = shelf.iter().map(String::as_str).collect();
        assert_shelf(Dewey, &shelf);
    }
    // A volume written against the book number is still a volume.
    assert_shelf(Dewey, &["869 A848d.V2", "869 A848d.V10"]);
}

#[test]
fn criticism_stands_after_every_book_of_its_author() {
    assert_shelf(
        Dewey,
        &[
            "869.3 A481",
            "869.3 A481c",
            "869.3 A481z",
            "869.3 A481z 2. ed.",
            "869.3 A481Z",
            "869.3 A481Z 2. ed.",
            "869.3 A481Zs",
            "869.3 A481Zso",
            "869.3 A482a",
        ],
    );
    // A capital that starts a book number is only its author's.
    assert_shelf(Dewey, &["869.3 Y1a", "869.3 Z68n", "869.3 Z68Z"]);
}

#[test]
fn a_prefix_sets_a_collection_apart() {
    assert_shelf(
        Dewey,
        &[
            "869.3 A848d",
            "B869.3 A848d",
            "F A848d",
            "F A848d v. 2",
            "F B1",
            "REF 030 E1",
            "Ref. 869.3 A848d",
            "T 621.3 A1",
            "YR DVD 800.1",
            "YR DVD 900",
        ],
    );
    assert_shelf(Dewey, &["F ASS", "F ASS v. 2", "F ASS v. 10", "F BOR"]);
}

#[test]
fn what_does_not_read_comes_last_as_written() {
    let read = mark("999 Z999z", Dewey);
    for legacy in ["82-31 A1", "86.3 A1", "869.3.2 A1", "[sem número]", "12"] {
        let legacy = mark(legacy, Dewey);
        assert_eq!(legacy.placement(), Placement::AsWritten, "{legacy:?}");
        assert!(read < legacy);
    }
    assert_eq!(
        mark("869.3 A848d", LibraryOfCongress).placement(),
        Placement::AsWritten
    );
    assert_eq!(mark("82(81", Udc).placement(), Placement::AsWritten);
    let local = ["Estante 2", "Estante 10", "Estante 10-B"];
    for pair in local.windows(2) {
        assert!(mark(pair[0], Other) < mark(pair[1], Other));
        assert_eq!(mark(pair[0], Other).placement(), Placement::AsWritten);
    }
}

#[test]
fn the_separator_of_a_profile_does_not_change_the_place() {
    for scheme in [Dewey, Udc] {
        let spaced = mark("869.3 A848d v. 2", scheme);
        for text in [
            "869.3-A848d-v. 2",
            "869.3/A848d/v. 2",
            "869.3 / A848d / v. 2",
        ] {
            assert_eq!(mark(text, scheme).reading, spaced.reading, "{text}");
        }
    }
}

#[test]
fn a_blank_call_number_has_no_place() {
    assert_eq!(ShelfMark::read(" \n ", Dewey), None);
    assert_eq!(ShelfMark::read("", Other), None);
}

#[test]
fn only_the_same_text_ties() {
    assert_eq!(mark(" 869.3  A848d ", Dewey), mark("869.3 A848d", Dewey));
    // They share a place, and the text still tells them apart, always the same way.
    for (one, other) in [
        ("869.3 A848d", "869.3 a848D"),
        ("869.3 A848d v.2", "869.3 A848d v. 02"),
        ("869.3 Á848", "869.3 A848"),
    ] {
        let (one, other) = (mark(one, Dewey), mark(other, Dewey));
        assert_eq!(one.reading, other.reading);
        assert_ne!(one, other);
        assert_eq!(one.cmp(&other), other.cmp(&one).reverse());
    }
}

#[test]
fn a_source_code_picks_the_rule() {
    assert_eq!(ShelfScheme::from_code("ddc"), Dewey);
    assert_eq!(ShelfScheme::from_code(" UDC "), Udc);
    assert_eq!(ShelfScheme::from_code("lcc"), LibraryOfCongress);
    assert_eq!(ShelfScheme::from_code("nlm"), LibraryOfCongress);
    assert_eq!(ShelfScheme::from_code("local"), Other);
}

fn any_scheme() -> impl Strategy<Value = ShelfScheme> {
    prop_oneof![Just(Dewey), Just(Udc), Just(LibraryOfCongress), Just(Other)]
}

/// Call numbers close to each other, so that comparisons go past the class.
fn call_number() -> impl Strategy<Value = String> {
    prop_oneof![
        "(REF |F )?(QA ?|B)?[0-9]{1,4}([.:/+=(\"'-][0-9]{1,2}[)\"]?){0,2}( [A-C][0-9]{1,3}[a-c]?)?( (v|ex|t|n)\\.? ?[0-9IVX]{1,2}){0,2}( [12][0-9]{3}[a-b]?| [0-9]\\. ed\\.)?",
        "\\PC{0,20}",
    ]
}

#[test]
fn a_walk_goes_by_the_scheme_then_by_the_text_and_ends_with_no_call_number() {
    let read = |text: &str| ShelfMark::read(text, Dewey);
    let mut marks = [
        read(""),
        read("Gibi 2"),
        read("869.3 A1"),
        read("Gibi 1"),
        read("150 B2"),
    ];
    marks.sort_by(|a, b| ShelfMark::walk(a.as_ref(), b.as_ref()));
    let texts = marks
        .each_ref()
        .map(|mark| mark.as_ref().map_or("", ShelfMark::text));
    assert_eq!(texts, ["150 B2", "869.3 A1", "Gibi 1", "Gibi 2", ""]);
}

proptest! {
    #[test]
    fn the_order_is_total(
        texts in proptest::collection::vec(call_number(), 3),
        scheme in any_scheme(),
    ) {
        let marks: Vec<_> = texts.iter().map(|text| ShelfMark::read(text, scheme)).collect();
        for a in &marks {
            for b in &marks {
                prop_assert_eq!(a.cmp(b), b.cmp(a).reverse());
                prop_assert_eq!(a == b, a.cmp(b).is_eq());
                for c in &marks {
                    if a <= b && b <= c {
                        prop_assert!(a <= c);
                    }
                }
            }
        }
    }

    #[test]
    fn the_shelf_does_not_depend_on_the_order_items_came_in(
        (texts, shuffled) in proptest::collection::vec(call_number(), 0..12)
            .prop_flat_map(|texts| (Just(texts.clone()), Just(texts).prop_shuffle())),
        scheme in any_scheme(),
    ) {
        let shelf = |texts: &[String]| {
            let mut marks: Vec<_> =
                texts.iter().filter_map(|text| ShelfMark::read(text, scheme)).collect();
            marks.sort();
            marks
        };
        prop_assert_eq!(shelf(&texts), shelf(&shuffled));
    }

    #[test]
    fn dewey_classes_follow_their_value(
        a in 0_u32..1_000_000, b in 0_u32..1_000_000,
    ) {
        let text = |n: u32| format!("{:03}.{:03} A1", n / 1000, n % 1000);
        let order = mark(&text(a), Dewey).cmp(&mark(&text(b), Dewey));
        prop_assert_eq!(order, a.cmp(&b));
    }

    #[test]
    fn volumes_follow_their_number(a in 1_u32..5000, b in 1_u32..5000, scheme in any_scheme()) {
        let text = |n: u32| match scheme {
            LibraryOfCongress => format!("QA76 .C66 v. {n}"),
            _ => format!("510 C66 v. {n}"),
        };
        let order = mark(&text(a), scheme).cmp(&mark(&text(b), scheme));
        prop_assert_eq!(order, a.cmp(&b));
    }
}
