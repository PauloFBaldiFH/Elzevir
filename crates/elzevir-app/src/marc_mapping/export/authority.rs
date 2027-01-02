// SPDX-License-Identifier: GPL-3.0-or-later
//! An authority back to a MARC21 authority record (docs/specs/catalog/authority-export.md,
//! items 10 to 14).

use elzevir_domain::author_facts::FactKind;
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AuthorityLinkKind, SubjectKind};
use elzevir_marc::{Field, Record, Subfield, Tag};
use jiff::civil::Date;

use super::fields::{data_field, first_index, insert_in_tag_order, set_008, set_subfield};
use super::heading_subfields;
use crate::authority_export::{AuthorityLinkOut, Original, StoredAuthority};
use crate::authority_page::AuthorityNote;
use crate::catalog::{AuthorityLink, NewSubject};
use crate::import::authority::Unit;
use crate::marc_mapping::authority::HEADING_TAGS;
use crate::marc_mapping::authority_import;
use crate::marc_mapping::work::name_codes;

/// Writes `authority` as a MARC21 authority record: its original with what changed here
/// rewritten (item 11), or a record made from the model on `today` (item 13).
#[must_use]
pub fn authority_to_marc(authority: &StoredAuthority, today: Date) -> Record {
    let mut out = match &authority.original {
        Original::Record(original) => {
            let mut out = original.clone();
            // The links first: their fields are known by position.
            rewrite_links(&mut out, authority);
            rewrite_identifiers(&mut out, original, authority);
            rewrite_forms(&mut out, original, authority, today);
            // Those the library wrote are in no field of the original.
            let written = authority.links.iter().filter(|link| link.field == 0);
            insert_in_tag_order(&mut out, written.map(link_field).collect());
            out
        }
        Original::Missing | Original::Unreadable(_) => from_model(authority, today),
    };
    if let Some(coding) = out.leader.get_mut(9) {
        *coding = b'a';
    }
    set_control(&mut out, *b"001", &authority.key.number);
    set_control(&mut out, *b"003", &authority.key.agency);
    if let Some(first) = authority
        .source_key
        .as_ref()
        .filter(|k| **k != authority.key)
    {
        let number = first.qualified();
        let held = out.fields.iter().any(|field| {
            field.tag().as_bytes() == b"035" && has_value(field, b'a', number.as_bytes())
        });
        if !held {
            insert_in_tag_order(
                &mut out,
                vec![data_field(*b"035", *b"  ", &[(b'a', &number)])],
            );
        }
    }
    out
}

fn has_value(field: &Field, code: u8, value: &[u8]) -> bool {
    match field {
        Field::Data { subfields, .. } => {
            subfields.iter().any(|s| s.code == code && s.value == value)
        }
        Field::Control { .. } => false,
    }
}

fn set_control(out: &mut Record, tag: [u8; 3], text: &str) {
    let value = text.as_bytes();
    let present = out.fields.iter_mut().find_map(|field| match field {
        Field::Control { tag: t, value } if *t.as_bytes() == tag => Some(value),
        _ => None,
    });
    match present {
        // The import reads the number trimmed: one that differs only by spaces is the same.
        Some(present) if present.trim_ascii() == value => {}
        Some(present) => *present = value.to_vec(),
        None => insert_in_tag_order(
            out,
            vec![Field::Control {
                tag: Tag::new(tag),
                value: value.to_vec(),
            }],
        ),
    }
}

/// The last two digits of a class's tags and its two indicators in the authority format,
/// where the second one is blank but for the characters a title ignores.
const fn tag_of(kind: SubjectKind) -> ([u8; 2], [u8; 2]) {
    match kind {
        SubjectKind::Person => (*b"00", *b"1 "),
        SubjectKind::Family => (*b"00", *b"3 "),
        SubjectKind::Organization => (*b"10", *b"2 "),
        SubjectKind::Meeting => (*b"11", *b"2 "),
        SubjectKind::Title => (*b"30", *b" 0"),
        SubjectKind::Temporal => (*b"48", *b"  "),
        SubjectKind::Topic => (*b"50", *b"  "),
        SubjectKind::Place => (*b"51", *b"  "),
        SubjectKind::GenreForm => (*b"55", *b"  "),
    }
}

/// `form` as the `1XX` (`first` is `1`), `4XX` or `5XX` of its class.
fn form_field(first: u8, form: &NewSubject) -> Field {
    let ([tens, units], indicators) = tag_of(form.kind);
    data_field([first, tens, units], indicators, &heading_subfields(form))
}

/// Whether two forms are the same heading: the parts of a name follow from its subfields.
fn same_heading(a: &NewSubject, b: &NewSubject) -> bool {
    a.kind == b.kind && a.heading == b.heading && a.subdivisions == b.subdivisions
}

/// Whether a subfield is part of a heading of `kind`.
fn in_heading(kind: SubjectKind, code: u8) -> bool {
    b"avxyz".contains(&code)
        || kind
            .agent()
            .is_some_and(|agent| code == b't' || name_codes(agent).contains(&code))
}

/// Writes `form` over `field`, keeping the subfields that are not of a heading.
fn replace_heading(field: &mut Field, form: &NewSubject) {
    let first = field.tag().as_bytes()[0];
    let new = form_field(first, form);
    let (
        Field::Data {
            tag,
            indicators,
            subfields,
        },
        Field::Data {
            tag: new_tag,
            indicators: new_indicators,
            subfields: mut heading,
        },
    ) = (field, new)
    else {
        return;
    };
    // What came before the heading (`$w`, `$i`) stays before it.
    let at = subfields
        .iter()
        .position(|s| in_heading(form.kind, s.code))
        .unwrap_or(0);
    subfields.retain(|s| !in_heading(form.kind, s.code));
    subfields.splice(at..at, heading.drain(..));
    if *tag != new_tag || form.kind == SubjectKind::Title {
        *indicators = new_indicators;
    }
    *tag = new_tag;
}

/// A link as the `5XX` its record lacks: the direction in `$w` and the target in `$0`.
fn link_field(link: &AuthorityLinkOut) -> Field {
    let mut field = form_field(b'5', &link.form);
    if let Field::Data { subfields, .. } = &mut field {
        let direction = match link.relation {
            AuthorityRelation::Related => None,
            AuthorityRelation::Broader => Some(b'g'),
            AuthorityRelation::Narrower => Some(b'h'),
        };
        if let Some(direction) = direction {
            let control = Subfield {
                code: b'w',
                value: vec![direction],
            };
            subfields.insert(0, control);
        }
        subfields.push(Subfield {
            code: b'0',
            value: link.target.qualified().into_bytes(),
        });
    }
    field
}

/// The `5XX` fields: each link names its target by `$0`, and no Koha `$9` is left
/// (items 11 and 12).
fn rewrite_links(out: &mut Record, authority: &StoredAuthority) {
    for link in &authority.links {
        let Some(field) = link
            .field
            .checked_sub(1)
            .and_then(|index| out.fields.get_mut(index))
            .filter(|field| field.tag().as_bytes()[0] == b'5')
        else {
            continue;
        };
        if link.changed {
            replace_heading(field, &link.form);
        }
        if let Field::Data { subfields, .. } = field {
            let number = link.target.qualified().into_bytes();
            let known = subfields
                .iter()
                .any(|s| s.code == b'0' && s.value.trim_ascii() == number);
            subfields.retain(|s| s.code != b'9' && (known || s.code != b'0'));
            if !known {
                subfields.push(Subfield {
                    code: b'0',
                    value: number,
                });
            }
        }
    }
    for field in &mut out.fields {
        let Field::Data { tag, subfields, .. } = field else {
            continue;
        };
        if tag.as_bytes()[0] != b'5' || !subfields.iter().any(|s| s.code == b'9') {
            continue;
        }
        let numbers: Vec<Subfield> = subfields
            .iter()
            .filter(|s| s.code == b'9')
            .filter_map(|s| {
                let number = std::str::from_utf8(&s.value).ok()?.trim();
                authority.local_links.get(number)
            })
            .map(|key| Subfield {
                code: b'0',
                value: key.qualified().into_bytes(),
            })
            .collect();
        subfields.retain(|s| s.code != b'9');
        subfields.extend(numbers);
    }
}

/// The `024` and `035`, and the `$0` and `$1` of the `1XX`: without the identifiers the
/// library took from the record, and with those it gave it (authorities.md, items 69 and
/// 71). The fields are known by their position in `original`.
fn rewrite_identifiers(out: &mut Record, original: &Record, authority: &StoredAuthority) {
    let before = authority_import::project(original, Vec::new(), 0, String::new()).ok();
    let (heading, fields) = before.as_ref().map_or((&[][..], &[][..]), |before| {
        (
            before.authorized.identifiers.as_slice(),
            before.identifiers.as_slice(),
        )
    });
    let gained: Vec<Field> = authority
        .form
        .identifiers
        .iter()
        .filter(|link| !heading.contains(link) && !fields.iter().any(|held| held.link == **link))
        .map(identifier_field)
        .collect();
    if !authority.withdrawn.is_empty() {
        let mut position = 0;
        out.fields.retain_mut(|field| {
            position += 1;
            if HEADING_TAGS.contains(&field.tag().as_bytes()) {
                withdraw_from_heading(field, &authority.withdrawn);
            }
            !fields
                .iter()
                .any(|held| held.field == position && authority.withdrawn.contains(&held.link))
        });
    }
    insert_in_tag_order(out, gained);
}

/// Takes the `$0` and `$1` of a `1XX` that say one of `withdrawn`.
fn withdraw_from_heading(field: &mut Field, withdrawn: &[AuthorityLink]) {
    let Field::Data {
        tag,
        indicators,
        subfields,
    } = field
    else {
        return;
    };
    let (tag, indicators) = (*tag.as_bytes(), *indicators);
    let (links, heading): (Vec<Subfield>, Vec<Subfield>) = subfields
        .iter()
        .cloned()
        .partition(|s| matches!(s.code, b'0' | b'1'));
    let gone: Vec<Subfield> = links
        .into_iter()
        .filter(|link| {
            let alone: Vec<Subfield> = heading.iter().chain([link]).cloned().collect();
            authority_import::heading_form(tag, indicators, &alone)
                .is_some_and(|form| form.identifiers.iter().any(|id| withdrawn.contains(id)))
        })
        .collect();
    subfields.retain(|s| !gone.contains(s));
}

/// The authorized form, the variants gained and the thesaurus, where they differ from what
/// `original` says (item 11).
fn rewrite_forms(out: &mut Record, original: &Record, authority: &StoredAuthority, today: Date) {
    let before = authority_import::project(original, Vec::new(), 0, String::new()).ok();
    let renamed = before
        .as_ref()
        .is_none_or(|before| !same_heading(&before.authorized, &authority.form));
    if renamed {
        let heading = out
            .fields
            .iter_mut()
            .find(|field| HEADING_TAGS.contains(&field.tag().as_bytes()));
        match heading {
            Some(field) => replace_heading(field, &authority.form),
            None => insert_in_tag_order(out, vec![form_field(b'1', &authority.form)]),
        }
    }
    let held = |variant: &&NewSubject| {
        before.as_ref().is_some_and(|before| {
            before
                .variants
                .iter()
                .any(|present| present.kind == variant.kind && present.heading == variant.heading)
        })
    };
    let gained = authority
        .variants
        .iter()
        .filter(|variant| !held(variant))
        .map(|variant| form_field(b'4', variant))
        .chain(
            authority
                .notes
                .iter()
                .filter(|note| !before.as_ref().is_some_and(|before| says(before, note)))
                .filter_map(note_field),
        )
        .collect();
    insert_in_tag_order(out, gained);
    if let Some(thesaurus) = &authority.form.thesaurus
        && before
            .as_ref()
            .is_none_or(|before| before.authorized.thesaurus.as_ref() != Some(thesaurus))
    {
        if first_index(out, *b"008").is_none() {
            set_008(out, 0, &fixed_field(authority.form.kind, today));
        }
        set_thesaurus(out, thesaurus);
    }
}

/// Whether the original already says `note`.
fn says(original: &Unit, note: &AuthorityNote) -> bool {
    match note.kind {
        AuthorityNoteKind::Source => original.sources.contains(&note.text),
        AuthorityNoteKind::Fact(kind) => original
            .facts
            .iter()
            .any(|(_, fact)| fact.kind == kind && fact.text == note.text),
        AuthorityNoteKind::Biography | AuthorityNoteKind::Scope | AuthorityNoteKind::Staff => {
            original.notes.iter().any(|(_, held)| held == note)
        }
    }
}

/// A note or a fact in its field, where the import reads it (authorities.md, item 115).
fn note_field(note: &AuthorityNote) -> Option<Field> {
    let (tag, code) = match note.kind {
        AuthorityNoteKind::Source => (b"670", b'a'),
        AuthorityNoteKind::Biography => (b"678", b'a'),
        AuthorityNoteKind::Scope => (b"680", b'i'),
        AuthorityNoteKind::Staff => (b"667", b'a'),
        AuthorityNoteKind::Fact(fact) => match fact {
            FactKind::BirthPlace => (b"370", b'a'),
            FactKind::DeathPlace => (b"370", b'b'),
            FactKind::Address => (b"371", b'a'),
            FactKind::Email => (b"371", b'm'),
            FactKind::Web => (b"371", b'u'),
            FactKind::Activity => (b"372", b'a'),
            FactKind::Group => (b"373", b'a'),
            FactKind::Occupation => (b"374", b'a'),
            // The identifiers go in `024` and `035`.
            FactKind::Identifiers | FactKind::History => return None,
        },
    };
    Some(data_field(*tag, *b"  ", &[(code, &note.text)]))
}

/// `008/11` and `040 $f` (item 14).
fn set_thesaurus(out: &mut Record, thesaurus: &str) {
    let code = match thesaurus {
        "lcsh" => b'a',
        "lcac" => b'b',
        "mesh" => b'c',
        "nal" => b'd',
        "cash" => b'k',
        "aat" => b'r',
        "sears" => b's',
        "rvm" => b'v',
        _ => b'z',
    };
    set_008(out, 11, &[code]);
    set_subfield(out, *b"040", *b"  ", b'f', Some(thesaurus));
}

/// The `008` of a record made here, entered `today`: an established heading (`09`), used as
/// an entry when it is a name (`14`) and as a subject (`15`), not a series (`12`, `13`,
/// `16`), free to be used (`31`); the fill character where Elzevir makes no statement, blank
/// where the format defines nothing.
fn fixed_field(kind: SubjectKind, today: Date) -> Vec<u8> {
    let entry = if kind.agent().is_some() { 'a' } else { 'b' };
    format!(
        "{:02}{:02}{:02}|||a||nn{entry}abn          || a||     d",
        today.year().rem_euclid(100),
        today.month(),
        today.day()
    )
    .into_bytes()
}

/// A record for an authority that has no MARC21 original (item 13).
fn from_model(authority: &StoredAuthority, today: Date) -> Record {
    let form = &authority.form;
    let agency = authority.key.agency.as_str();
    let mut out = Record {
        leader: *b"00000nz  a2200000o  4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: fixed_field(form.kind, today),
            },
            data_field(*b"040", *b"  ", &[(b'a', agency), (b'c', agency)]),
        ],
    };
    let mut fields: Vec<Field> = form.identifiers.iter().map(identifier_field).collect();
    fields.push(form_field(b'1', form));
    fields.extend(authority.variants.iter().map(|v| form_field(b'4', v)));
    fields.extend(authority.links.iter().map(link_field));
    fields.extend(
        authority
            .sources
            .iter()
            .map(|source| data_field(*b"670", *b"  ", &[(b'a', source)])),
    );
    fields.extend(authority.notes.iter().filter_map(note_field));
    insert_in_tag_order(&mut out, fields);
    if let Some(thesaurus) = &form.thesaurus {
        set_thesaurus(&mut out, thesaurus);
    }
    out
}

/// An identifier a heading carries in the catalog: the authority format has no `$0` or
/// `$1` in the `1XX` (item 13).
fn identifier_field(link: &AuthorityLink) -> Field {
    let value = link.value.as_str();
    if value.contains("://") {
        let code = match link.kind {
            AuthorityLinkKind::AuthorityRecord => b'0',
            AuthorityLinkKind::RealWorldObject => b'1',
        };
        return data_field(
            *b"024",
            *b"7 ",
            &[(b'a', value), (code, value), (b'2', "uri")],
        );
    }
    let control = value
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .is_some_and(|(agency, number)| !agency.is_empty() && !number.is_empty());
    if control {
        data_field(*b"035", *b"  ", &[(b'a', value)])
    } else {
        data_field(*b"024", *b"8 ", &[(b'a', value)])
    }
}

#[cfg(test)]
#[path = "authority_tests.rs"]
mod tests;
