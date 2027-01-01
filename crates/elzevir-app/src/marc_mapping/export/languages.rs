// SPDX-License-Identifier: GPL-3.0-or-later
//! The languages of the Work back to `008/35-37` and `041 $a`
//! (docs/specs/catalog/marc21-mapping.md, §7, item 6).
use elzevir_marc::{Field, Record, Subfield, Tag};

use super::super::text;
use super::super::work::split_codes;
use super::fields::{first_index, insert_in_tag_order, set_008};

/// Writes `languages`. What a `041` says beside them (the language of the original, of the
/// abstract, whether the record is of a translation) is not in the model, and stays.
pub(super) fn write(out: &mut Record, languages: &[String]) {
    // `008/35-37` holds the first language, which a three-letter code fills.
    let first_code = languages
        .first()
        .filter(|code| code.len() == 3)
        .map_or("   ", String::as_str);
    if !languages.is_empty() || first_index(out, *b"008").is_some() {
        set_008(out, 35, first_code.as_bytes());
    }
    let first = first_index(out, *b"041");
    // The first language is the one the first field begins with; the others stay in the
    // field that says them, as one in another list of codes does (`$2`).
    let mut rest = languages.to_vec();
    let main = (!rest.is_empty()).then(|| rest.remove(0));
    let mut at = 0;
    out.fields.retain_mut(|field| {
        let own = at;
        at += 1;
        let Field::Data { tag, subfields, .. } = field else {
            return true;
        };
        if tag.as_bytes() != b"041" || Some(own) == first {
            return true;
        }
        subfields.retain(|subfield| {
            if subfield.code != b'a' {
                return true;
            }
            let codes = codes_of(subfield);
            let kept = !codes.is_empty() && codes.iter().all(|code| rest.contains(code));
            rest.retain(|code| !kept || !codes.contains(code));
            kept
        });
        // A source or a link alone says nothing.
        subfields.iter().any(|s| s.code.is_ascii_alphabetic())
    });
    let wanted = main.into_iter().chain(rest).map(|code| Subfield {
        code: b'a',
        value: code.into_bytes(),
    });
    let Some(first) = first else {
        // As the LC way back, `041` is written only for more than one language; a single
        // one is already in `008`.
        if languages.len() > 1 {
            let field = Field::Data {
                tag: Tag::new(*b"041"),
                indicators: *b"0 ",
                subfields: wanted.collect(),
            };
            insert_in_tag_order(out, vec![field]);
        }
        return;
    };
    let Some(Field::Data {
        indicators,
        subfields,
        ..
    }) = out.fields.get_mut(first)
    else {
        return;
    };
    subfields.retain(|subfield| subfield.code != b'a');
    let said = !subfields.iter().all(|s| s.code.is_ascii_digit()) || indicators[0] == b'1';
    if languages.len() < 2 && !said {
        out.fields.remove(first);
        return;
    }
    let before = subfields
        .iter()
        .take_while(|s| s.code.is_ascii_digit())
        .count();
    subfields.splice(before..before, wanted);
    if subfields.is_empty() {
        out.fields.remove(first);
    }
}

fn codes_of(subfield: &Subfield) -> Vec<String> {
    text::trimmed(&subfield.value)
        .map(|joined| split_codes(&joined))
        .unwrap_or_default()
}
