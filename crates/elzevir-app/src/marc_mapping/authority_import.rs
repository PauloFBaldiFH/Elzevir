// SPDX-License-Identifier: GPL-3.0-or-later
//! MARC21 authority edge. Retain exact source bytes alongside each candidate.
use super::{DataField, work::subject_of};
use crate::{
    author_facts::{Fact, MAX_FACTS},
    authorities::MAX_IDENTIFIERS,
    authority_identity::{MAX_IDENTIFIER_CHARS, addressed, numbered},
    authority_page::{AuthorityNote, MAX_NOTES},
    catalog::{AuthorityLink, NewSubject},
    import::authority::{ControlKey, Identified, Reference, Unit, with_unfollowed},
};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AuthorityLinkKind, SubjectKind};
use elzevir_domain::heading_use::HeadingUse;
use elzevir_marc::{Field, Record};

fn text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes)
        .ok()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn key(agency: &str, number: &str) -> Option<ControlKey> {
    if agency.is_empty()
        || number.is_empty()
        || agency.contains(['(', ')'])
        || agency.chars().chain(number.chars()).any(char::is_control)
    {
        return None;
    }
    Some(ControlKey {
        agency: agency.into(),
        number: number.into(),
    })
}

fn form(tag: [u8; 3], field: DataField<'_>) -> Result<NewSubject, &'static str> {
    // The second authority indicator does not select a bibliographic thesaurus.
    let field = DataField {
        indicators: [field.indicators[0], b' '],
        ..field
    };
    subject_of([b'6', tag[1], tag[2]], field).ok_or("empty authority form")
}

/// The heading a bibliographic `1XX`, `6XX` or `7XX` field names, as the subject its tag's
/// last two digits make (`100` as `600`), to compare it with an authority record's
/// authorized form (authority-merge.md, item 40).
pub(crate) fn heading_form(
    tag: [u8; 3],
    indicators: [u8; 2],
    subfields: &[elzevir_marc::Subfield],
) -> Option<NewSubject> {
    form(
        tag,
        DataField {
            indicators,
            subfields,
        },
    )
    .ok()
}

/// What the target of a `5XX` is to its record, by the first position of its `$w`: `g` for
/// a broader term and `h` for a narrower one. `None` when the field has no `$w`, or one that
/// says something else besides.
///
/// Koha: `C4::AuthoritiesMarc::BuildAuthHierarchies`, which follows the `$w` that is `g`.
fn direction(subfields: &[elzevir_marc::Subfield]) -> Option<AuthorityRelation> {
    let mut controls = subfields.iter().filter(|s| s.code == b'w');
    let (Some(control), None) = (controls.next(), controls.next()) else {
        return None;
    };
    let (first, rest) = control.value.split_first()?;
    let relation = match first {
        b'g' => AuthorityRelation::Broader,
        b'h' => AuthorityRelation::Narrower,
        _ => return None,
    };
    // `n` is "not applicable" in each of the later positions.
    rest.iter()
        .all(|c| matches!(c, b'n' | b' ' | b'|'))
        .then_some(relation)
}

fn reference(
    heading: NewSubject,
    position: usize,
    needs_review: bool,
    relation: AuthorityRelation,
) -> Reference {
    let target = match heading.identifiers.as_slice() {
        [id] if id.kind == AuthorityLinkKind::AuthorityRecord => id
            .value
            .strip_prefix('(')
            .and_then(|value| value.split_once(')'))
            .and_then(|(agency, number)| key(agency, number)),
        _ => None,
    };
    Reference {
        form: Some(heading),
        target,
        field: position,
        needs_review,
        relation,
    }
}

fn unimarc_access_point(tag: &[u8]) -> bool {
    matches!(
        tag,
        b"200"
            | b"210"
            | b"215"
            | b"216"
            | b"220"
            | b"230"
            | b"235"
            | b"240"
            | b"245"
            | b"250"
            | b"260"
            | b"280"
    )
}

fn collect_sources(
    sources: &mut Vec<String>,
    subfields: &[elzevir_marc::Subfield],
) -> Result<bool, &'static str> {
    for subfield in subfields.iter().filter(|s| s.code == b'a') {
        sources.push(
            text(&subfield.value)
                .ok_or("empty authority source")?
                .to_owned(),
        );
    }
    Ok(subfields.is_empty() || subfields.iter().any(|s| s.code != b'a'))
}

/// Keeps the value of a control field that may come once. One with nothing in it says as
/// much as none: Koha writes an empty `003` in every authority when `MARCOrgCode` is empty.
fn take_control<'a>(slot: &mut Option<&'a str>, value: &'a [u8]) -> Result<(), &'static str> {
    if value.trim_ascii().is_empty() {
        return Ok(());
    }
    match slot.replace(text(value).ok_or("invalid control key")?) {
        Some(_) => Err("repeated control key"),
        None => Ok(()),
    }
}

/// The thesaurus a `040` names, in `$f`.
fn thesaurus_of(subfields: &[elzevir_marc::Subfield]) -> Option<String> {
    subfields
        .iter()
        .find(|s| s.code == b'f')
        .and_then(|s| text(&s.value))
        .filter(|code| !code.chars().any(char::is_control))
        .map(str::to_owned)
}

/// The identifier a `024` or a `035` gives the authority: a number of a known dataset, a
/// web address, or a control number with its agency (authority-export.md, items 31 to
/// 33). A field that says more, or whose number is misspelt, gives none.
fn identifier(
    tag: [u8; 3],
    indicators: [u8; 2],
    subfields: &[elzevir_marc::Subfield],
) -> Option<AuthorityLink> {
    let one = |code: u8| {
        let mut values = subfields.iter().filter(|s| s.code == code);
        let value = values.next().and_then(|s| text(&s.value));
        value.filter(|_| values.next().is_none())
    };
    if &tag == b"035" {
        let [number] = subfields else { return None };
        let value = (number.code == b'a').then(|| text(&number.value))??;
        let (agency, control) = value.strip_prefix('(')?.split_once(')')?;
        return (key(agency, control.trim()).is_some()
            && value.chars().count() <= MAX_IDENTIFIER_CHARS)
            .then(|| AuthorityLink {
                kind: AuthorityLinkKind::AuthorityRecord,
                value: value.to_owned(),
            });
    }
    if indicators != *b"7 " || subfields.iter().any(|s| !b"a012".contains(&s.code)) {
        return None;
    }
    let (number, source) = (one(b'a')?, one(b'2')?);
    let entity = subfields.iter().any(|s| s.code == b'1');
    if source == "uri" || number.contains("://") {
        addressed(number, entity)
    } else {
        numbered(source, number)
    }
}

/// Whether a field has a subfield that is no part of a heading of `kind`, nor the `$w` of a
/// relation that is `read`.
fn says_more(kind: SubjectKind, subfields: &[elzevir_marc::Subfield], read: bool) -> bool {
    let supported = match kind.agent() {
        Some(agent) => super::work::name_codes(agent),
        None => b"a".as_slice(),
    };
    subfields
        .iter()
        .filter(|s| !(read && s.code == b'w'))
        .any(|s| !supported.contains(&s.code) && !b"vxyz01".contains(&s.code))
}

/// The uses in `008/14-16`, when the field is long enough to hold them.
fn uses(fixed: &[u8]) -> Option<HeadingUse> {
    let codes: [u8; 3] = fixed.get(14..17)?.try_into().ok()?;
    Some(HeadingUse::read(codes))
}

/// The notes of a `667`, `678` or `680`, and whether they are all the field says
/// (authorities.md, item 116).
fn note(tag: [u8; 3], subfields: &[elzevir_marc::Subfield]) -> Option<(AuthorityNote, bool)> {
    let (kind, codes): (_, &[u8]) = match &tag {
        b"667" => (AuthorityNoteKind::Staff, b"a"),
        b"678" => (AuthorityNoteKind::Biography, b"ab"),
        // `$i` explains and `$a` names a heading, in the order they are read.
        b"680" => (AuthorityNoteKind::Scope, b"ia"),
        _ => return None,
    };
    let words: Vec<&str> = subfields
        .iter()
        .filter(|s| codes.contains(&s.code))
        .filter_map(|s| text(&s.value))
        .collect();
    let text = words.join(" ");
    let whole = subfields.len() == 1 && words.len() == 1;
    (!text.is_empty()).then_some((AuthorityNote { kind, text }, whole))
}

/// What a record says besides its headings and its sources.
#[derive(Default)]
struct Said {
    thesaurus: Option<String>,
    identifiers: Vec<Identified>,
    heading_use: Option<HeadingUse>,
    facts: Vec<(usize, Fact)>,
    notes: Vec<(usize, AuthorityNote)>,
}

impl Said {
    /// Reads a field, and says whether nothing of it is left in the original only.
    fn hear(&mut self, position: usize, field: &Field) -> bool {
        let tag = field.tag();
        let tag = tag.as_bytes();
        match field {
            Field::Control { value, .. } if tag == b"008" => {
                self.heading_use = self.heading_use.or_else(|| uses(value));
                false
            }
            Field::Data { subfields, .. } if tag == b"040" => {
                let taken = self.thesaurus.take();
                self.thesaurus = taken.or_else(|| thesaurus_of(subfields));
                false
            }
            Field::Data {
                subfields,
                indicators,
                ..
            } if matches!(tag, b"024" | b"035") => {
                let read = identifier(*tag, *indicators, subfields);
                let kept = read.filter(|_| self.identifiers.len() < MAX_IDENTIFIERS);
                let field = position;
                self.identifiers
                    .extend(kept.clone().map(|link| Identified { field, link }));
                kept.is_some()
            }
            Field::Data { subfields, .. } if matches!(tag, b"667" | b"678" | b"680") => {
                let fits = self.notes.len() < MAX_NOTES;
                match note(*tag, subfields).filter(|_| fits) {
                    Some((note, whole)) => {
                        self.notes.push((position, note));
                        whole
                    }
                    None => false,
                }
            }
            Field::Data { subfields, .. } => {
                let (read, whole) = super::author_facts::read(*tag, subfields);
                let fits = read.len() <= MAX_FACTS.saturating_sub(self.facts.len());
                if fits {
                    let read = read.into_iter().map(|fact| (position, fact));
                    self.facts.extend(read);
                }
                fits && whole
            }
            Field::Control { .. } => false,
        }
    }
}

/// A title that ignores no character says nothing more in its second indicator.
fn second_indicator_says(tag: &[u8], indicator: u8) -> bool {
    indicator != b' ' && !(tag.ends_with(b"30") && indicator == b'0')
}

pub(crate) fn project(
    record: &Record,
    original: Vec<u8>,
    offset: u64,
    decoded: String,
) -> Result<Unit, &'static str> {
    if record.leader[6] != b'z' {
        return Err("expected authority leader");
    }
    let (mut number, mut agency, mut authorized) = (None, None, None);
    let mut compound = false;
    let mut variants = Vec::new();
    let mut relations = Vec::new();
    let mut sources = Vec::new();
    let mut unprojected = Vec::new();
    let mut said = Said::default();
    for (i, field) in record.fields.iter().enumerate() {
        let position = i + 1;
        let tag = field.tag();
        let tag = tag.as_bytes();
        match field {
            Field::Control { value, .. } if tag == b"001" => take_control(&mut number, value)?,
            Field::Control { value, .. } if tag == b"003" => take_control(&mut agency, value)?,
            Field::Data {
                indicators,
                subfields,
                ..
            } if matches!(tag[0], b'1' | b'4' | b'5')
                && matches!(
                    [tag[1], tag[2]].as_ref(),
                    b"00" | b"10" | b"11" | b"30" | b"48" | b"50" | b"51" | b"55"
                ) =>
            {
                let field = DataField {
                    indicators: *indicators,
                    subfields,
                };
                let heading = form(*tag, field)?;
                let relation = direction(subfields).filter(|_| tag[0] == b'5');
                let additional = says_more(heading.kind, subfields, relation.is_some());
                if additional || indicators[1] != b' ' {
                    unprojected.push(position);
                }
                match tag[0] {
                    b'1' => {
                        compound = subfields.iter().any(|s| b"tvxyz".contains(&s.code));
                        if authorized.replace(heading).is_some() {
                            return Err("multiple authorized forms");
                        }
                    }
                    b'4' => variants.push(heading),
                    _ => {
                        let needs_review = additional || second_indicator_says(tag, indicators[1]);
                        let relation = relation.unwrap_or_default();
                        relations.push(reference(heading, position, needs_review, relation));
                    }
                }
            }
            Field::Data {
                subfields,
                indicators,
                ..
            } if tag == b"670" => {
                if collect_sources(&mut sources, subfields)? || indicators != b"  " {
                    unprojected.push(position);
                }
            }
            // UNIMARC authority access points have their own meanings.
            _ if unimarc_access_point(tag) => {
                return Err("incompatible authority family");
            }
            _ => {
                if !said.hear(position, field) {
                    unprojected.push(position);
                }
            }
        }
    }
    let mut authorized = authorized.ok_or("missing authorized form")?;
    // `008/11` alone says little: Koha writes `a` there in every record
    // (authority-export.md, item 15).
    authorized.thesaurus = said.thesaurus;
    Ok(Unit {
        key: agency.zip(number).and_then(|(a, n)| key(a, n)),
        authorized,
        compound,
        variants,
        identifiers: said.identifiers,
        heading_use: said.heading_use,
        facts: said.facts,
        notes: said.notes,
        unprojected: with_unfollowed(unprojected, &relations),
        relations,
        sources,
        original,
        offset,
        decoded,
    })
}
