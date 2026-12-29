// SPDX-License-Identifier: GPL-3.0-or-later
//! The linking entries (docs/specs/catalog/unimarc.md, item 9a): MARC21 `762` to `787`
//! and the UNIMARC `4XX` that say the same. UNIMARC has a tag for each relation where
//! MARC21 has an indicator, and gives the publication in three subfields where MARC21 has
//! one.

use elzevir_marc::{Field, Subfield, Tag};

/// The MARC21 tag and second indicator, and the UNIMARC tag. `775`, `830` and a `740`
/// have their own rows in the table of the other fields. UNIMARC tells apart the levels
/// that hold a part (set, subset and piece), where MARC21 has one host: all three are read
/// as the host, and the first, the one of a journal, is written.
const LINKS: [(&[u8; 3], u8, &[u8; 3]); 29] = [
    (b"762", b' ', b"411"),
    (b"765", b' ', b"454"),
    (b"767", b' ', b"453"),
    (b"770", b' ', b"421"),
    (b"772", b' ', b"422"),
    (b"773", b' ', b"461"),
    (b"773", b' ', b"462"),
    (b"773", b' ', b"463"),
    (b"774", b' ', b"464"),
    (b"776", b' ', b"452"),
    (b"777", b' ', b"423"),
    (b"780", b'0', b"430"),
    (b"780", b'1', b"431"),
    (b"780", b'2', b"432"),
    (b"780", b'3', b"433"),
    (b"780", b'4', b"436"),
    (b"780", b'5', b"434"),
    (b"780", b'6', b"435"),
    (b"780", b'7', b"437"),
    (b"785", b'0', b"440"),
    (b"785", b'1', b"441"),
    (b"785", b'2', b"442"),
    (b"785", b'3', b"443"),
    (b"785", b'4', b"444"),
    (b"785", b'5', b"445"),
    (b"785", b'6', b"446"),
    (b"785", b'7', b"447"),
    (b"785", b'8', b"448"),
    (b"787", b' ', b"488"),
];

/// The subfields that correspond one to one, `(MARC21, UNIMARC)`. `$3` is read only: older
/// records keep the number of the other record there.
const PAIRS: [(u8, u8); 11] = [
    (b'a', b'a'),
    (b't', b't'),
    (b'b', b'e'),
    (b'k', b's'),
    (b'h', b'p'),
    (b'g', b'v'),
    (b'x', b'x'),
    (b'z', b'y'),
    (b'y', b'z'),
    (b'w', b'0'),
    (b'w', b'3'),
];

/// Subfields of a field that a linking entry embeds after `$1`, with the subfield of the
/// entry that says the same: the embedded tag, its code and the entry's code.
const EMBEDDED: [(&[u8; 3], u8, u8); 14] = [
    (b"010", b'a', b'y'),
    (b"011", b'a', b'x'),
    (b"040", b'a', b'z'),
    (b"200", b'a', b't'),
    (b"200", b'e', b'o'),
    (b"200", b'h', b'h'),
    (b"200", b'i', b'i'),
    (b"205", b'a', b'e'),
    (b"210", b'a', b'c'),
    (b"210", b'c', b'n'),
    (b"210", b'd', b'd'),
    (b"215", b'a', b'p'),
    (b"225", b'a', b's'),
    (b"700", b'a', b'a'),
];

/// Whether the MARC21 field `tag` is one of the linking entries of this module.
pub(super) fn is_link(tag: [u8; 3]) -> bool {
    LINKS.iter().any(|(marc21, _, _)| **marc21 == tag)
}

/// A MARC21 linking entry as UNIMARC; `None` for any other field.
pub(super) fn to_unimarc(
    tag: [u8; 3],
    indicators: [u8; 2],
    subfields: &[Subfield],
) -> Option<Field> {
    let rows = || LINKS.iter().filter(move |(marc21, _, _)| **marc21 == tag);
    // An indicator with no meaning of its own takes the first row: "continues".
    let (_, _, unimarc) = rows()
        .find(|(_, second, _)| *second == indicators[1])
        .or_else(|| rows().next())?;
    let mut out = Vec::with_capacity(subfields.len() + 2);
    for subfield in subfields {
        if subfield.code == b'd' {
            out.extend(publication_parts(&subfield.value));
        } else if let Some((_, code)) = PAIRS.iter().find(|(marc21, _)| *marc21 == subfield.code) {
            out.push(Subfield {
                code: *code,
                value: subfield.value.clone(),
            });
        }
    }
    // MARC21 `0` displays the note; UNIMARC `1` makes one.
    let note = if indicators[0] == b'1' { b'0' } else { b'1' };
    Some(field(**unimarc, [b' ', note], out))
}

/// A UNIMARC linking entry as MARC21; `None` for any other field, and for a `464` or a `488`
/// with a title alone, which is a `740`.
pub(super) fn to_marc21(
    tag: [u8; 3],
    indicators: [u8; 2],
    subfields: &[Subfield],
) -> Option<Field> {
    let (marc21, second, _) = LINKS.iter().find(|(_, _, unimarc)| **unimarc == tag)?;
    let subfields = plain(subfields);
    if matches!(&tag, b"464" | b"488") && subfields.iter().all(|s| s.code == b't') {
        return None;
    }
    let mut out: Vec<Subfield> = Vec::with_capacity(subfields.len());
    let mut publication = Vec::new();
    for subfield in subfields {
        let title = out.iter_mut().rev().find(|s| s.code == b't');
        match (subfield.code, title) {
            (b'c' | b'n' | b'd', _) => {
                if publication.is_empty() {
                    out.push(Subfield {
                        code: b'd',
                        value: Vec::new(),
                    });
                } else {
                    publication.extend_from_slice(match subfield.code {
                        b'n' => b" : ".as_slice(),
                        _ => b", ",
                    });
                }
                publication.extend_from_slice(&subfield.value);
            }
            (code @ (b'o' | b'h' | b'i'), Some(title)) => {
                title.value.extend_from_slice(match code {
                    b'o' => b" : ".as_slice(),
                    b'h' => b". ",
                    _ => b", ",
                });
                title.value.extend_from_slice(&subfield.value);
            }
            (code, _) => {
                if let Some((marc21, _)) = PAIRS.iter().find(|(_, unimarc)| *unimarc == code) {
                    out.push(Subfield {
                        code: *marc21,
                        value: subfield.value,
                    });
                }
            }
        }
    }
    if let Some(place) = out.iter_mut().find(|s| s.code == b'd') {
        place.value = publication;
    }
    let display = if indicators[1] == b'0' { b'1' } else { b'0' };
    Some(field(**marc21, [display, *second], out))
}

/// "Place : Publisher, date" as place `$c`, publisher `$n` and date `$d`. What does not
/// have that shape goes whole where it reads best, and comes back the same.
fn publication_parts(value: &[u8]) -> Vec<Subfield> {
    let text = String::from_utf8_lossy(value);
    let has_digit = |part: &str| part.bytes().any(|b| b.is_ascii_digit());
    let (before, date) = match text.rsplit_once(", ") {
        Some((before, date)) if has_digit(date) => (Some(before), Some(date)),
        _ if has_digit(&text) && !text.contains(" : ") => (None, Some(&*text)),
        _ => (Some(&*text), None),
    };
    let (place, publisher) = match before.and_then(|before| before.split_once(" : ")) {
        Some((place, publisher)) => (Some(place), Some(publisher)),
        None => (before, None),
    };
    [(b'c', place), (b'n', publisher), (b'd', date)]
        .into_iter()
        .filter_map(|(code, part)| {
            part.map(|part| Subfield {
                code,
                value: part.as_bytes().to_vec(),
            })
        })
        .collect()
}

/// The subfields of an entry, with those of the fields it embeds (`$1` holds a tag, its
/// indicators and, for `001`, the number itself) under the codes an entry has of its own.
fn plain(subfields: &[Subfield]) -> Vec<Subfield> {
    let mut out: Vec<Subfield> = Vec::with_capacity(subfields.len());
    let mut embedded: Option<[u8; 3]> = None;
    for subfield in subfields {
        if subfield.code == b'1' {
            let tag = subfield.value.first_chunk::<3>().copied();
            if tag == Some(*b"001") {
                out.push(Subfield {
                    code: b'0',
                    value: subfield.value.get(3..).unwrap_or_default().to_vec(),
                });
            }
            embedded = tag;
            continue;
        }
        let Some(tag) = embedded else {
            out.push(subfield.clone());
            continue;
        };
        // Every name field reads as `700` does; `214` is the newer `210`.
        let (tag, name) = match &tag {
            b"214" => (*b"210", false),
            [b'7', _, _] => (*b"700", true),
            _ => (tag, false),
        };
        if name && subfield.code == b'b' {
            if let Some(author) = out.iter_mut().rev().find(|s| s.code == b'a') {
                author.value.extend_from_slice(b", ");
                author.value.extend_from_slice(&subfield.value);
            }
        } else if let Some((_, _, code)) = EMBEDDED
            .iter()
            .find(|(of, code, _)| **of == tag && *code == subfield.code)
        {
            out.push(Subfield {
                code: *code,
                value: subfield.value.clone(),
            });
        }
    }
    out
}

fn field(tag: [u8; 3], indicators: [u8; 2], subfields: Vec<Subfield>) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields,
    }
}
