// SPDX-License-Identifier: GPL-3.0-or-later
//! A field of which one thing changed (docs/specs/catalog/marc21-mapping.md, §7, items 4a
//! and 4b).
//!
//! A corrected authority changes the name in every record that cites it. The model does not
//! say everything the field said: a second relator term, the title of a contained work, the
//! parts of a uniform title, the indicator of a name without a surname. So only the name is
//! written over the original field, as `C4::AuthoritiesMarc::merge` does in Koha. The same
//! goes for the role of a contribution, the qualifier of a number and an Item.
use elzevir_marc::{Field, Subfield};

use super::super::DataField;
use super::super::instance::identifier_of;
use super::super::work::{contribution_of, name_codes, subdivision_kind, subjects_in};
use super::{heading_subfields, link_subfield, name_subfields, replace_fields, role_subfields};
use crate::catalog::{AuthorityLink, ItemData, NewContribution, NewIdentifier, NewSubject};
use crate::name_correction::share_a_word;
use elzevir_marc::Record;

/// The field of a contribution whose name was corrected or whose role is another, with the
/// new one.
pub(super) fn contribution(
    was: &NewContribution,
    now: &NewContribution,
    field: &Field,
) -> Option<Field> {
    renamed(was, now, field).or_else(|| in_another_role(was, now, field))
}

/// The field with the new name: the one it had with the same place, kind and role, when the
/// two names have a word in common.
fn renamed(was: &NewContribution, now: &NewContribution, field: &Field) -> Option<Field> {
    let same = was.kind == now.kind
        && was.primary == now.primary
        && was.role == now.role
        && was.role_term == now.role_term;
    if !same || !share_a_word(&was.heading, &now.heading) {
        return None;
    }
    let name = name_subfields(now.kind, &now.heading, &now.name_parts);
    let written = edited(field, |subfields| {
        put(
            subfields,
            |code| name_codes(now.kind).contains(&code),
            &name,
        );
        links(subfields, &was.identifiers, &now.identifiers);
    })?;
    // What the field says now is exactly what the model says, or it is written anew.
    let (tag, data) = read(&written)?;
    (contribution_of(tag, data).as_ref() == Some(now)).then_some(written)
}

/// The field of the same name in another role, which takes the place of the first one; the
/// roles after it stay when they are said in codes.
fn in_another_role(was: &NewContribution, now: &NewContribution, field: &Field) -> Option<Field> {
    let same = was.kind == now.kind
        && was.primary == now.primary
        && was.heading == now.heading
        && was.name_parts == now.name_parts
        && was.identifiers == now.identifiers;
    if !same {
        return None;
    }
    let (term, code) = role_subfields(now);
    let written = edited(field, |subfields| {
        let at = |subfields: &[Subfield], code| subfields.iter().position(|s| s.code == code);
        let code_at = at(subfields, b'4');
        if let Some(at) = code_at {
            subfields.remove(at);
        }
        subfields.retain(|s| s.code != b'4' || code.is_none_or(|c| s.value != c.as_bytes()));
        if let Some(code) = code {
            let at = code_at.unwrap_or(subfields.len()).min(subfields.len());
            subfields.insert(at, subfield(b'4', code));
        }
        // A term says the role in words, and only the first one is known to be this one.
        let term_at = at(subfields, b'e');
        subfields.retain(|s| s.code != b'e');
        let names = name_codes(now.kind);
        let name = subfields.iter().rposition(|s| names.contains(&s.code));
        if let Some(term) = term {
            let at = term_at.or(name.map(|at| at + 1)).unwrap_or(0);
            subfields.insert(at.min(subfields.len()), subfield(b'e', term));
        }
        // ISBD puts a comma between the name and the relator term alone.
        if let Some(name) = name.and_then(|at| subfields.get_mut(at)) {
            let comma = name.value.ends_with(b",");
            if term.is_some() && !comma && !name.value.ends_with(b"-") {
                name.value.push(b',');
            } else if term.is_none() && term_at.is_some() && comma {
                name.value.pop();
            }
        }
    })?;
    let (tag, data) = read(&written)?;
    (contribution_of(tag, data).as_ref() == Some(now)).then_some(written)
}

/// The field of the same number with another qualifier: its price stays.
pub(super) fn identifier(was: &NewIdentifier, now: &NewIdentifier, field: &Field) -> Option<Field> {
    if was.kind != now.kind || was.value != now.value {
        return None;
    }
    let written = edited(field, |subfields| {
        let Some(at) = subfields.iter().position(|s| s.code == b'a') else {
            return;
        };
        let own = subfields.iter().position(|s| s.code == b'q');
        let last = own.unwrap_or(at);
        // The punctuation before the next subfield goes after the new qualifier.
        let end: Vec<u8> = subfields.get(last).map_or_else(Vec::new, |s| {
            let end = s.value.iter().rposition(|b| !b" :;,=/".contains(b));
            s.value
                .get(end.map_or(0, |end| end + 1)..)
                .unwrap_or_default()
                .to_vec()
        });
        let bare = subfields.get(at).is_some_and(|s| !s.value.contains(&b'('));
        if let Some(own) = own {
            subfields.remove(own);
        }
        let with_end = |text: String| [text.as_bytes(), &end].concat();
        let (number, qualifier) = match now.qualifier.as_deref() {
            None => (with_end(now.value.clone()), None),
            // `$a 857... (pbk.)`, as the records before 2013 write it.
            Some(text) if !bare && text.starts_with('(') => {
                (with_end(format!("{} {text}", now.value)), None)
            }
            Some(text) => (
                now.value.clone().into_bytes(),
                Some(with_end(text.to_owned())),
            ),
        };
        if let Some(s) = subfields.get_mut(at) {
            s.value = number;
        }
        if let Some(value) = qualifier {
            let place = own.filter(|own| *own > at).unwrap_or(at + 1);
            subfields.insert(place.min(subfields.len()), Subfield { code: b'q', value });
        }
    })?;
    let (tag, data) = read(&written)?;
    (identifier_of(tag, data).as_ref() == Some(now)).then_some(written)
}

/// Whether `now`, one of the Items `all`, is the one that `was` was: the same barcode, or
/// another one in its place with the same inventory number or everything else the same.
pub(super) fn is_the_item(was: &ItemData, now: &ItemData, all: &[ItemData]) -> bool {
    if was.barcode.is_some() && was.barcode == now.barcode {
        return true;
    }
    // A barcode still in use is another Item's.
    let gone = was.barcode.is_none() || !all.iter().any(|item| item.barcode == was.barcode);
    let same_number =
        was.inventory_number.is_some() && was.inventory_number == now.inventory_number;
    let same_rest = || {
        let barcode = now.barcode.clone();
        ItemData {
            barcode,
            ..was.clone()
        } == *now
    };
    gone && (same_number || same_rest())
}

/// The field of a subject whose name was corrected, and perhaps its subdivisions with it.
pub(super) fn subject(was: &NewSubject, now: &NewSubject, field: &Field) -> Option<Field> {
    let same = was.kind == now.kind
        && was.thesaurus == now.thesaurus
        && was.uncontrolled == now.uncontrolled;
    if !same || now.uncontrolled || !share_a_word(&was.heading, &now.heading) {
        return None;
    }
    let is_name = |code: u8| match now.kind.agent() {
        Some(agent) => code == b't' || name_codes(agent).contains(&code),
        None => code == b'a',
    };
    let (subdivisions, name): (Vec<_>, Vec<_>) = heading_subfields(now)
        .into_iter()
        .partition(|(code, _)| !is_name(*code));
    let after = |heading: &str| heading.split_once(" -- ").map(|(_, rest)| rest.to_owned());
    let kept = after(&was.heading) == after(&now.heading) && was.subdivisions == now.subdivisions;
    let written = edited(field, |subfields| {
        put(subfields, is_name, &name);
        if !kept {
            put(
                subfields,
                |code| subdivision_kind(code).is_some(),
                &subdivisions,
            );
        }
        links(subfields, &was.identifiers, &now.identifiers);
    })?;
    let (tag, data) = read(&written)?;
    (subjects_in(tag, data).as_slice() == std::slice::from_ref(now)).then_some(written)
}

/// Replaces the mapped fields with one field for the wanted values, in their order: the
/// original one when it gives exactly the values that follow, else the one whose name alone
/// `renamed`, else a `new` one.
pub(super) fn rebuild<T: PartialEq>(
    out: &mut Record,
    current: &[(usize, Vec<T>, Field)],
    wanted: &[T],
    new: impl Fn(&T) -> Field,
    renamed: impl Fn(&T, &T, &Field) -> Option<Field>,
) {
    let mut used = vec![false; current.len()];
    // The unchanged ones first, so that a renamed one never takes the field of another.
    let mut places: Vec<Result<Field, &T>> = Vec::new();
    let mut rest = wanted;
    while let Some(value) = rest.first() {
        let reusable = current
            .iter()
            .zip(used.iter_mut())
            .find(|((_, values, _), used)| !**used && rest.starts_with(values));
        if let Some(((_, values, field), used)) = reusable {
            *used = true;
            places.push(Ok(field.clone()));
            rest = rest.get(values.len()..).unwrap_or_default();
        } else {
            places.push(Err(value));
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    let fields = places
        .into_iter()
        .map(|place| {
            place.unwrap_or_else(|value| {
                current
                    .iter()
                    .zip(used.iter_mut())
                    .filter(|(_, used)| !**used)
                    .find_map(|((_, values, field), used)| {
                        let [was] = values.as_slice() else {
                            return None;
                        };
                        let written = renamed(was, value, field)?;
                        *used = true;
                        Some(written)
                    })
                    .unwrap_or_else(|| new(value))
            })
        })
        .collect();
    let indexes: Vec<usize> = current.iter().map(|(index, _, _)| *index).collect();
    replace_fields(out, &indexes, fields);
}

fn subfield(code: u8, value: &str) -> Subfield {
    Subfield {
        code,
        value: value.as_bytes().to_vec(),
    }
}

/// A copy of a data field with its subfields changed.
fn edited(field: &Field, change: impl FnOnce(&mut Vec<Subfield>)) -> Option<Field> {
    let mut field = field.clone();
    let Field::Data { subfields, .. } = &mut field else {
        return None;
    };
    change(subfields);
    Some(field)
}

fn read(field: &Field) -> Option<([u8; 3], DataField<'_>)> {
    let Field::Data {
        tag,
        indicators,
        subfields,
    } = field
    else {
        return None;
    };
    let data = DataField {
        indicators: *indicators,
        subfields,
    };
    Some((*tag.as_bytes(), data))
}

/// Puts `new` where the first subfield of `which` was, in place of all of them; where there
/// was none, before the links and the source, or at the end.
fn put(subfields: &mut Vec<Subfield>, which: impl Fn(u8) -> bool, new: &[(u8, &str)]) {
    let at = subfields
        .iter()
        .position(|subfield| which(subfield.code))
        .or_else(|| subfields.iter().position(|s| s.code.is_ascii_digit()))
        .unwrap_or(subfields.len());
    // The mark that ended the name says what follows it: a comma before the relator term, a
    // period before the title of a work.
    let ended = subfields
        .iter()
        .rfind(|subfield| which(subfield.code))
        .and_then(|last| last.value.last().copied())
        .filter(|mark| matches!(mark, b',' | b'.'));
    subfields.retain(|subfield| !which(subfield.code));
    let mut put: Vec<Subfield> = new
        .iter()
        .map(|(code, value)| Subfield {
            code: *code,
            value: value.as_bytes().to_vec(),
        })
        .collect();
    if let (Some(mark), Some(last)) = (ended, put.last_mut())
        && !last.value.ends_with(b",")
        && !last.value.ends_with(b".")
        && !last.value.ends_with(b"-")
    {
        last.value.push(mark);
    }
    subfields.splice(at..at, put);
}

/// The links of the name (`$0` and `$1`), when they changed with it.
fn links(subfields: &mut Vec<Subfield>, was: &[AuthorityLink], now: &[AuthorityLink]) {
    if was == now {
        return;
    }
    let new: Vec<(u8, &str)> = now.iter().map(link_subfield).collect();
    let at = subfields
        .iter()
        .position(|subfield| matches!(subfield.code, b'0' | b'1'))
        .unwrap_or(subfields.len());
    subfields.retain(|subfield| !matches!(subfield.code, b'0' | b'1'));
    let new = new.into_iter().map(|(code, value)| Subfield {
        code,
        value: value.as_bytes().to_vec(),
    });
    let at = at.min(subfields.len());
    subfields.splice(at..at, new);
}
