// SPDX-License-Identifier: GPL-3.0-or-later
//! MARC-8 and ISO 5426 conversion (docs/specs/marc/character-conversion.md). The MARC-8
//! cases citing `MARC::Charset` tests (`t/…`) are the expectations of that library's own tests.

use std::borrow::Cow;

use elzevir_marc::{
    DetectedEncoding, Field, Record, SourceCharset, Subfield, Tag, iso5426_to_utf8, marc8_to_utf8,
    unusual_word,
};

const ESC: &str = "\x1b";

fn marc8(bytes: &[u8]) -> String {
    let decoded = marc8_to_utf8(bytes);
    assert!(
        decoded.unmapped.is_empty(),
        "unmapped bytes at {:?}",
        decoded.unmapped
    );
    decoded.text.into_owned()
}

#[test]
fn plain_ascii_is_borrowed() {
    assert!(matches!(
        marc8_to_utf8(b"Dom Casmurro\t1899").text,
        Cow::Borrowed(_)
    ));
    assert!(matches!(iso5426_to_utf8(b"Dom Casmurro"), Cow::Borrowed(_)));
}

#[test]
fn ansel_diacritics_move_after_their_letter() {
    assert_eq!(
        marc8(b"Cora\xf0cao, Jos\xe2e"),
        "Corac\u{327}ao, Jose\u{301}"
    );
    // Two diacritics on one letter keep their order.
    assert_eq!(marc8(b"\xe3\xe2a"), "a\u{302}\u{301}");
}

#[test]
fn double_diacritics_drop_the_second_half() {
    // `MARC::Charset` t/double-diacritics.t
    assert_eq!(
        marc8(b"Ha\xfan\xfbgin Il\xebi\xecushin"),
        "Han\u{360}gin Ili\u{361}ushin"
    );
}

#[test]
fn trailing_diacritics_are_lost_and_spaces_do_not_take_them() {
    assert_eq!(marc8(b"abc\xe2"), "abc");
    assert_eq!(marc8(b"\xe2 e"), " e\u{301}");
}

#[test]
fn escapes_switch_character_sets() {
    // `MARC::Charset` t/escape1.t and t/escape2.t
    let greek = [
        b"it is all greek ",
        ESC.as_bytes(),
        b"gabc",
        ESC.as_bytes(),
        b"s to me",
    ]
    .concat();
    assert_eq!(marc8(&greek), "it is all greek \u{3b1}\u{3b2}\u{3b3} to me");
    let subscript = [
        b"x".as_slice(),
        ESC.as_bytes(),
        b"b10",
        ESC.as_bytes(),
        b"s",
    ]
    .concat();
    assert_eq!(marc8(&subscript), "x\u{2081}\u{2080}");
    let arabic = [ESC.as_bytes(), b"(3", ESC.as_bytes(), b")4M\xba"].concat();
    assert_eq!(marc8(&arabic), "\u{62d}\u{68e}");
    let mixed = [
        ESC.as_bytes(),
        b"(3",
        ESC.as_bytes(),
        b")4G",
        ESC.as_bytes(),
        b"(2q\xe9",
    ]
    .concat();
    assert_eq!(marc8(&mixed), "\u{627}\u{5e1}\u{6bb}");
}

#[test]
fn cjk_and_the_iii_additions() {
    let cjk = [
        b"a ".as_slice(),
        ESC.as_bytes(),
        b"$1!0!",
        ESC.as_bytes(),
        b"(B z",
    ]
    .concat();
    assert_eq!(marc8(&cjk), "a \u{4e00} z");
    // `MARC::Charset` t/iii.t
    let iii = [
        b"a ".as_slice(),
        ESC.as_bytes(),
        b"$1! =! @\x7f \x14\x7f \x19\x7f  \x7f!\"",
        ESC.as_bytes(),
        b"(B z",
    ]
    .concat();
    assert_eq!(
        marc8(&iii),
        "a \u{2026}\u{201c}\u{2014}\u{2019}\u{201d}\u{2122} z"
    );
}

#[test]
fn multibyte_g1_escapes_designate_g0_as_marc_charset_does() {
    // `ESC $ ) 1` should put EACC in G1; MARC::Charset makes `)` the G0 set instead, so the
    // `1` and the letters after it have no mapping.
    let decoded = marc8_to_utf8(b"\x1b$)1ab");
    assert_eq!(decoded.text, "");
    assert_eq!(decoded.unmapped, vec![3, 4, 5]);
}

#[test]
fn unmapped_bytes_are_skipped_and_reported() {
    // `MARC::Charset` t/ignore_errors.t
    let decoded = marc8_to_utf8(b"Caf\xe2e \xbf x");
    assert_eq!(decoded.text, "Cafe\u{301}  x");
    assert_eq!(decoded.unmapped, vec![6]);
    // A lone ESC is a character.
    assert_eq!(marc8(b"a\x1b"), "a\u{1b}");
}

#[test]
fn iso5426_follows_char_decode5426() {
    // Diacritic + base, a single-byte entry, and an unknown byte kept as its own code point.
    let expected_pair = elzevir_data::iso5426_char(0xc141).unwrap();
    assert_eq!(iso5426_to_utf8(b"\xc1A"), expected_pair.to_string());
    // 0x00, 0x01 and 0x0F are removed.
    assert_eq!(iso5426_to_utf8(b"a\x00b\x01c\x0fd"), "abcd");
    // A diacritic at the end has no pair: the byte alone is looked up.
    let lone = elzevir_data::iso5426_char(0xc1).unwrap_or('\u{c1}');
    assert_eq!(iso5426_to_utf8(b"x\xc1"), format!("x{lone}"));
    // Only the first `ESC x`, `0x0E` and `ESC [` are removed.
    assert_eq!(iso5426_to_utf8(b"a\x1bxb\x1byc"), "ab\u{1b}yc");
    assert_eq!(iso5426_to_utf8(b"\x0ea\x0e"), "a\u{e}");
}

fn record(control: &[u8], values: &[&[u8]]) -> Record {
    let mut fields = vec![Field::Control {
        tag: Tag::new(*b"001"),
        value: control.to_vec(),
    }];
    fields.extend(values.iter().map(|value| Field::Data {
        tag: Tag::new(*b"245"),
        indicators: *b"10",
        subfields: vec![Subfield {
            code: b'a',
            value: value.to_vec(),
        }],
    }));
    Record {
        leader: *b"00000nam  2200000 a 4500",
        fields,
    }
}

fn values(record: &Record) -> Vec<Vec<u8>> {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { subfields, .. } => {
                subfields.first().map(|subfield| subfield.value.clone())
            }
            Field::Control { .. } => None,
        })
        .collect()
}

#[test]
fn records_are_detected_as_utf8_then_marc8_then_latin1() {
    let mut utf8 = record(b"1", &["Coração".as_bytes()]);
    assert_eq!(utf8.marc21_to_utf8(), DetectedEncoding::Utf8);
    assert_eq!(values(&utf8), vec!["Coração".as_bytes().to_vec()]);
    assert_eq!(utf8.leader[9], b'a');

    let mut marc8 = record(b"1", &[b"Cora\xf0cao"]);
    assert_eq!(marc8.marc21_to_utf8(), DetectedEncoding::Marc8);
    assert_eq!(values(&marc8), vec!["Corac\u{327}ao".as_bytes().to_vec()]);

    // One unmapped byte anywhere sends the whole record to ISO-8859-1, including the value
    // that MARC-8 would have converted.
    let mut latin1 = record(b"1", &[b"Cora\xf0cao", b"Ol\xe1 \xbf"]);
    assert_eq!(latin1.marc21_to_utf8(), DetectedEncoding::Latin1);
    assert_eq!(
        values(&latin1),
        vec!["Coraðcao".as_bytes().to_vec(), "Olá ¿".as_bytes().to_vec()]
    );
    assert_eq!(latin1.leader[9], b'a');

    // Control fields are never converted.
    let mut control = record(b"\xe9", &[b"x"]);
    assert_eq!(control.marc21_to_utf8(), DetectedEncoding::Marc8);
    assert_eq!(
        control.fields[0],
        Field::Control {
            tag: Tag::new(*b"001"),
            value: vec![0xe9]
        }
    );
}

/// Findings I-5 and I-11: a word that ends in an accented letter of Latin-1 lost it, read as
/// a MARC-8 accent waiting for its letter.
#[test]
fn an_accent_without_a_letter_says_that_the_record_is_not_in_marc8() {
    for (latin1, text) in [
        (b"Caf\xe9".as_slice(), "Café"),
        (b"Sof\xe1", "Sofá"),
        (b"Irm\xe3", "Irmã"),
        (b"Mar\xe9, Jos\xe9", "Maré, José"),
        (b"Sof\xe1 azul", "Sofá azul"),
        (b"N\xba 1\xe7", "Nº 1ç"),
    ] {
        let mut read = record(b"1", &[latin1]);
        assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Latin1, "{text}");
        assert_eq!(values(&read), vec![text.as_bytes().to_vec()]);
    }
    // One such word settles the whole record: "praça" alone would pass for MARC-8.
    let mut read = record(b"1", &[b"A pra\xe7a", b"Jos\xe9"]);
    assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Latin1);
    assert_eq!(
        values(&read),
        vec!["A praça".as_bytes().to_vec(), "José".as_bytes().to_vec()]
    );
    // In MARC-8 each accent comes right before its letter.
    let mut read = record(b"1", &[b"Mar\xe2e, Jos\xe2e"]);
    assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Marc8);
}

/// OP-04: a record with no byte above ASCII can still be in MARC-8.
#[test]
fn the_escapes_of_a_record_in_plain_ascii_are_converted() {
    let mut read = record(b"1", &[b"H\x1bb2\x1bsO", b"\x1bgabc\x1bs"]);
    assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Marc8);
    assert_eq!(
        values(&read),
        vec![
            "H\u{2082}O".as_bytes().to_vec(),
            "\u{3b1}\u{3b2}\u{3b3}".as_bytes().to_vec()
        ]
    );
    // An ESC that designates nothing stays, and so does one beside accents in UTF-8.
    for kept in [b"a\x1bz".as_slice(), "é\x1bb2".as_bytes()] {
        let mut read = record(b"1", &[kept]);
        assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Utf8);
        assert_eq!(values(&read), vec![kept.to_vec()]);
    }
}

#[test]
fn a_chosen_character_set_is_followed() {
    let mut read = record(b"1", &[b"Educa\xe7\xe3o na pra\xe7a", b"\x93aspas\x94"]);
    assert_eq!(read.clone().marc21_to_utf8(), DetectedEncoding::Latin1);
    assert_eq!(
        read.to_utf8_from(SourceCharset::Latin1),
        Some(DetectedEncoding::Latin1)
    );
    assert_eq!(
        values(&read),
        vec![
            "Educação na praça".as_bytes().to_vec(),
            "“aspas”".as_bytes().to_vec()
        ]
    );
    assert_eq!(read.leader[9], b'a');

    // What is in UTF-8 stays as it is.
    for charset in [
        SourceCharset::Utf8,
        SourceCharset::Marc8,
        SourceCharset::Latin1,
    ] {
        let mut read = record(b"1", &["praça".as_bytes()]);
        assert_eq!(read.to_utf8_from(charset), Some(DetectedEncoding::Utf8));
        assert_eq!(values(&read), vec!["praça".as_bytes().to_vec()]);
    }

    // A record that is not in the chosen set is refused, not mangled.
    let latin1 = record(b"1", &[b"Ol\xe1 \xbf"]);
    for charset in [SourceCharset::Utf8, SourceCharset::Marc8] {
        let mut read = latin1.clone();
        assert_eq!(read.to_utf8_from(charset), None);
        assert_eq!(read, latin1);
    }
    let mut read = record(b"1", &[b"Cora\xf0c\xe4ao"]);
    assert_eq!(
        read.to_utf8_from(SourceCharset::Marc8),
        Some(DetectedEncoding::Marc8)
    );
}

#[test]
fn a_letter_no_portuguese_word_has_is_found() {
    let mut read = record(b"1", &[b"Educa\xe7\xe3o ambiental na pra\xe7a"]);
    assert_eq!(read.marc21_to_utf8(), DetectedEncoding::Marc8);
    let text = String::from_utf8(values(&read)[0].clone()).unwrap();
    assert!(unusual_word(&text).is_some_and(|word| word.starts_with("Educa")));
    for usual in [
        "Educação ambiental na praça de São João",
        "Educac\u{327}a\u{303}o",
        "Škoda, Łódź, Ñandú, Gödel, naïve",
        "\u{3b1}\u{301}, שָׁלוֹם",
        "plain",
    ] {
        assert_eq!(unusual_word(usual), None, "{usual}");
    }
    assert_eq!(unusual_word("na prac\u{307}a, sim"), None);
    assert_eq!(unusual_word("na pra\u{227}, sim"), Some("pra\u{227}"));
}
