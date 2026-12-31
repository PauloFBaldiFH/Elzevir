// SPDX-License-Identifier: GPL-3.0-or-later
//! The Work: titles, classification, languages, contributors, subjects (spec §1.1, §1.2).

use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind, NamePartKind, SubjectKind};

use elzevir_marc::Subfield;

use super::{DataField, MappingError, Marc, text};
use crate::catalog::{AuthorityLink, NamePart, NewContribution, NewSubject};

/// What the record says about the Work.
pub(super) struct Work {
    pub(super) title: String,
    /// The Hub the Work is an expression of: the uniform title (`130`, else `240`),
    /// as LC's MARC-to-BIBFRAME conversion makes it (`bf:expressionOf` a `bf:Hub`).
    pub(super) hub: Option<String>,
    pub(super) classification: Option<String>,
    pub(super) classification_scheme: Option<String>,
    pub(super) summary: Option<String>,
    pub(super) audience: Option<String>,
    pub(super) languages: Vec<String>,
    pub(super) contributions: Vec<NewContribution>,
    pub(super) subjects: Vec<NewSubject>,
}

pub(super) fn map(marc: &Marc<'_>) -> Result<Work, MappingError> {
    let uniform = marc
        .first_text(b"130", b'a')
        .or_else(|| marc.first_text(b"240", b'a'));
    // The uniform title names the Hub; the Work of a Hub is told apart from the other
    // expressions by its own title, the title proper with its parts and subtitle
    // (marc21-mapping.md, §1.5). A Work with no Hub keeps the title proper alone.
    let title = if uniform.is_some() {
        marc.first(b"245")
            .map(super::instance::title)
            .filter(|title| !title.is_empty())
            .or_else(|| uniform.clone())
    } else {
        marc.first_text(b"245", b'a')
    }
    .ok_or(MappingError::MissingTitle)?;
    let (classification, classification_scheme) = super::classification::main(marc);
    Ok(Work {
        title,
        hub: uniform,
        classification,
        classification_scheme,
        // Content advice (first indicator 4) is a note of its own.
        summary: marc
            .data(b"520")
            .find(|field| super::summaries::is_summary(field.indicators))
            .and_then(|field| field.text(b'a')),
        audience: marc.first_text(b"521", b'a'),
        languages: languages(marc),
        contributions: contributions(marc),
        subjects: subjects(marc),
    })
}

fn languages(marc: &Marc<'_>) -> Vec<String> {
    let mut codes: Vec<String> = marc
        .data(b"041")
        .flat_map(|field| field.values(b'a'))
        .filter_map(text::trimmed)
        .flat_map(|joined| split_codes(&joined))
        .collect();
    if codes.is_empty()
        && let Some(code) = marc
            .control(*b"008")
            .and_then(|fixed| fixed.get(35..38))
            .and_then(|code| std::str::from_utf8(code).ok())
            .filter(|code| code.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        codes.push(code.to_ascii_lowercase());
    }
    codes.dedup();
    codes
}

/// `porfre` → `por`, `fre`; an incomplete tail is dropped (spec §4, case 5).
pub(super) fn split_codes(joined: &str) -> Vec<String> {
    let letters: Vec<char> = joined.chars().filter(char::is_ascii_alphabetic).collect();
    letters
        .chunks_exact(3)
        .map(|code| code.iter().collect::<String>().to_ascii_lowercase())
        .collect()
}

/// Tags of the contribution fields: main entries first, then added entries.
pub(super) const CONTRIBUTION_TAGS: [&[u8; 3]; 6] =
    [b"100", b"110", b"111", b"700", b"710", b"711"];

/// Tags of the subject fields of a thesaurus, as the model first read them; the stored
/// records' backfills still read these alone.
pub(super) const SUBJECT_TAGS: [&[u8; 3]; 8] = [
    b"600", b"610", b"611", b"630", b"648", b"650", b"651", b"655",
];

/// Tags of every subject field: those of [`SUBJECT_TAGS`], the uncontrolled index terms
/// (`653`) and the local subjects (`690`), read in the record's order
/// (local-subjects.md, item 1).
pub(super) const ALL_SUBJECT_TAGS: [&[u8; 3]; 10] = [
    b"600", b"610", b"611", b"630", b"648", b"650", b"651", b"653", b"655", b"690",
];

fn contributions(marc: &Marc<'_>) -> Vec<NewContribution> {
    let (main, added): (Vec<_>, Vec<_>) = marc
        .data_in(&CONTRIBUTION_TAGS)
        .filter_map(|(tag, field)| contribution_of(*tag, field))
        .partition(|contribution| contribution.primary);
    main.into_iter().chain(added).collect()
}

/// The contribution one field describes; `1XX` is the main entry.
pub(super) fn contribution_of(tag: [u8; 3], field: DataField<'_>) -> Option<NewContribution> {
    contribution(tag, field, tag[0] == b'1')
}

fn contribution(tag: [u8; 3], field: DataField<'_>, primary: bool) -> Option<NewContribution> {
    let kind = match (tag.get(1..), field.indicators[0]) {
        (Some(b"00"), b'3') => AgentKind::Family,
        (Some(b"00"), _) => AgentKind::Person,
        (Some(b"10"), _) => AgentKind::Organization,
        _ => AgentKind::Meeting,
    };
    let codes = name_codes(kind);
    // Join first and clean once, so inner punctuation (`Ginzberg, Eli, 1911-2002`) stays.
    let heading = text::clean(field.raw_joined(codes)?.as_bytes())?;
    let name_parts = name_parts(kind, field, codes, &heading);
    let term = field.text(b'e');
    let role = field
        .raw(b'4')
        .or_else(|| term.as_ref().map(|role| role.to_lowercase()));
    // The term is kept as written: without it a short term such as `org.` would come back
    // as the code `$4 org`.
    let role_term = term;
    let identifiers = authority_links(field);
    Some(NewContribution {
        kind,
        heading,
        role,
        role_term,
        primary,
        name_parts,
        identifiers,
        authority: None,
    })
}

/// The subfields that make the name of an agent (MARC21 X00, X10, X11).
pub(super) const fn name_codes(kind: AgentKind) -> &'static [u8] {
    match kind {
        AgentKind::Meeting => b"abcdnq",
        AgentKind::Person | AgentKind::Family | AgentKind::Organization => b"abcdq",
    }
}

/// The links a field gives its heading, in order: `$0` an authority record, `$1` the
/// entity itself (the IRI of the agent in the LC conversion).
fn authority_links(field: DataField<'_>) -> Vec<AuthorityLink> {
    field
        .subfields
        .iter()
        .filter_map(|subfield| {
            let kind = match subfield.code {
                b'0' => AuthorityLinkKind::AuthorityRecord,
                b'1' => AuthorityLinkKind::RealWorldObject,
                _ => return None,
            };
            text::trimmed(&subfield.value).map(|value| AuthorityLink { kind, value })
        })
        .collect()
}

/// Where each name subfield after the first starts in `heading`, which joins them with a
/// space. A part the cleaning left out of the heading has none.
fn name_parts(kind: AgentKind, field: DataField<'_>, codes: &[u8], heading: &str) -> Vec<NamePart> {
    let length = heading.chars().count();
    let mut start = 0;
    let mut parts = Vec::new();
    for subfield in field.subfields.iter().filter(|s| codes.contains(&s.code)) {
        let Some(text) = text::trimmed(&subfield.value) else {
            continue;
        };
        if start > 0
            && start < length
            && let Some(kind) = name_part_kind(kind, subfield.code)
        {
            parts.push(NamePart { kind, start });
        }
        start += text.chars().count() + 1;
    }
    parts
}

/// Where the parts of `heading` start, from the MARC field a source writes beside a name in
/// BIBFRAME (`bflc:marcKey`), such as `1001 $aPrado, Lia,$d1950-`: tag, indicators and
/// subfields. Empty when the key does not spell the heading.
pub(crate) fn key_name_parts(key: &str, heading: &str) -> Vec<NamePart> {
    let Some((start, rest)) = key.split_once('$') else {
        return Vec::new();
    };
    let kind = match (start.get(1..3), start.get(3..4)) {
        (Some("00"), Some("3")) => AgentKind::Family,
        (Some("00"), _) => AgentKind::Person,
        (Some("10"), _) => AgentKind::Organization,
        (Some("11"), _) => AgentKind::Meeting,
        _ => return Vec::new(),
    };
    let subfields: Vec<_> = rest
        .split('$')
        .filter_map(|part| {
            let (code, value) = part.as_bytes().split_first()?;
            Some(Subfield {
                code: *code,
                value: value.to_vec(),
            })
        })
        .collect();
    let field = DataField {
        indicators: *b"  ",
        subfields: &subfields,
    };
    let codes = [name_codes(kind), b"t"].concat();
    let spelled = field
        .raw_joined(&codes)
        .and_then(|name| text::clean(name.as_bytes()));
    if spelled.as_deref() == Some(heading) {
        name_parts(kind, field, &codes, heading)
    } else {
        Vec::new()
    }
}

/// What a name subfield is, by the kind of agent (MARC21 X00, X10, X11).
pub(super) const fn name_part_kind(agent: AgentKind, code: u8) -> Option<NamePartKind> {
    match (agent, code) {
        (AgentKind::Person | AgentKind::Family, b'b') => Some(NamePartKind::Numeration),
        (AgentKind::Person | AgentKind::Family, b'c') => Some(NamePartKind::TermsOfAddress),
        (AgentKind::Person | AgentKind::Family, b'q') => Some(NamePartKind::FullerForm),
        (AgentKind::Organization, b'b') | (AgentKind::Meeting, b'q') => {
            Some(NamePartKind::Subordinate)
        }
        (AgentKind::Organization | AgentKind::Meeting, b'c') => Some(NamePartKind::Place),
        (_, b'd') => Some(NamePartKind::Date),
        (_, b'n') => Some(NamePartKind::Number),
        (_, b't') => Some(NamePartKind::Title),
        _ => None,
    }
}

/// The subfield of a name part, by the kind of agent: the way back of [`name_part_kind`].
pub(super) const fn name_part_code(agent: AgentKind, part: NamePartKind) -> u8 {
    match (agent, part) {
        (_, NamePartKind::Numeration) | (AgentKind::Organization, NamePartKind::Subordinate) => {
            b'b'
        }
        (_, NamePartKind::TermsOfAddress | NamePartKind::Place) => b'c',
        (_, NamePartKind::Date) => b'd',
        (_, NamePartKind::FullerForm | NamePartKind::Subordinate) => b'q',
        (_, NamePartKind::Number) => b'n',
        (_, NamePartKind::Title) => b't',
    }
}

fn subjects(marc: &Marc<'_>) -> Vec<NewSubject> {
    marc.data_in(&ALL_SUBJECT_TAGS)
        .flat_map(|(tag, field)| subjects_in(*tag, field))
        .collect()
}

/// The subjects one field of [`ALL_SUBJECT_TAGS`] describes: one for each `$a` of a `653`,
/// at most one otherwise (local-subjects.md, items 5 and 6).
pub(super) fn subjects_in(tag: [u8; 3], field: DataField<'_>) -> Vec<NewSubject> {
    match &tag {
        b"653" => uncontrolled_terms(field),
        b"690" => local_subject(field).into_iter().collect(),
        _ => subject_of(tag, field).into_iter().collect(),
    }
}

/// A `690`: a topic read like a `650`, whose source is its `$2` or else `local`, the LC
/// code of a locally assigned term (local-subjects.md, items 2 and 5).
fn local_subject(field: DataField<'_>) -> Option<NewSubject> {
    let mut subject = subject(SubjectKind::Topic, field)?;
    subject.thesaurus = Some(field.raw(b'2').unwrap_or_else(|| LOCAL_SOURCE.to_owned()));
    Some(subject)
}

/// The LC code of a locally assigned term (`id.loc.gov/vocabulary/subjectSchemes/local`).
pub(super) const LOCAL_SOURCE: &str = "local";

/// Each `$a` of a `653` as an uncontrolled term of the kind its second indicator gives,
/// as LC's conversion reads it (`ConvSpec-600-662.xsl`; local-subjects.md, items 4 and 6).
fn uncontrolled_terms(field: DataField<'_>) -> Vec<NewSubject> {
    let kind = uncontrolled_kind(field.indicators[1]);
    let identifiers = authority_links(field);
    field
        .subfields
        .iter()
        .filter(|subfield| subfield.code == b'a')
        .filter_map(|subfield| text::clean(&subfield.value))
        .map(|heading| NewSubject {
            kind,
            heading,
            thesaurus: None,
            uncontrolled: true,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: identifiers.clone(),
            authority: None,
        })
        .collect()
}

/// The kind of an uncontrolled term by the `653` second indicator.
pub(super) const fn uncontrolled_kind(indicator: u8) -> SubjectKind {
    match indicator {
        b'1' => SubjectKind::Person,
        b'2' => SubjectKind::Organization,
        b'3' => SubjectKind::Meeting,
        b'4' => SubjectKind::Temporal,
        b'5' => SubjectKind::Place,
        b'6' => SubjectKind::GenreForm,
        _ => SubjectKind::Topic,
    }
}

/// The `653` second indicator of an uncontrolled term's kind: the way back of
/// [`uncontrolled_kind`], a topic blank as the oracle copy writes it.
pub(super) const fn uncontrolled_indicator(kind: SubjectKind) -> u8 {
    match kind {
        SubjectKind::Person | SubjectKind::Family => b'1',
        SubjectKind::Organization => b'2',
        SubjectKind::Meeting => b'3',
        SubjectKind::Temporal => b'4',
        SubjectKind::Place => b'5',
        SubjectKind::GenreForm => b'6',
        SubjectKind::Topic | SubjectKind::Title => b' ',
    }
}

/// The subject one field describes.
pub(super) fn subject_of(tag: [u8; 3], field: DataField<'_>) -> Option<NewSubject> {
    let kind = match (&tag, field.indicators[0]) {
        (b"600", b'3') => SubjectKind::Family,
        (b"600", _) => SubjectKind::Person,
        (b"610", _) => SubjectKind::Organization,
        (b"611", _) => SubjectKind::Meeting,
        (b"630", _) => SubjectKind::Title,
        (b"648", _) => SubjectKind::Temporal,
        (b"651", _) => SubjectKind::Place,
        (b"655", _) => SubjectKind::GenreForm,
        _ => SubjectKind::Topic,
    };
    subject(kind, field)
}

fn subject(kind: SubjectKind, field: DataField<'_>) -> Option<NewSubject> {
    // A name, and the title of a name/title heading (`Brasil. $t Lei de diretrizes…`).
    let codes: Vec<u8> = kind
        .agent()
        .map_or_else(|| b"a".to_vec(), |agent| [name_codes(agent), b"t"].concat());
    let mut heading = text::clean(field.raw_joined(&codes)?.as_bytes())?;
    let name_parts = kind
        .agent()
        .map(|agent| name_parts(agent, field, &codes, &heading))
        .unwrap_or_default();
    let mut subdivisions = Vec::new();
    for subfield in field.subfields {
        let Some(kind) = subdivision_kind(subfield.code) else {
            continue;
        };
        if let Some(text) = text::clean(&subfield.value) {
            heading.push_str(" -- ");
            heading.push_str(&text);
            subdivisions.push(kind);
        }
    }
    let thesaurus = match field.indicators[1] {
        b'0' => Some("lcsh".to_owned()),
        b'1' => Some("lcac".to_owned()),
        b'2' => Some("mesh".to_owned()),
        b'3' => Some("nal".to_owned()),
        b'5' => Some("cash".to_owned()),
        b'6' => Some("rvm".to_owned()),
        b'7' => field.raw(b'2'),
        _ => None,
    };
    // Only subdivisions other than topics need saying; a heading of topics keeps none.
    if subdivisions.iter().all(|kind| *kind == SubjectKind::Topic) {
        subdivisions.clear();
    }
    Some(NewSubject {
        kind,
        heading,
        thesaurus,
        uncontrolled: false,
        subdivisions,
        name_parts,
        identifiers: authority_links(field),
        authority: None,
    })
}

/// What a subdivision subfield names, after the LC conversion (`ConvSpec-600-662.xsl`):
/// `$v` a genre or form, `$x` a topic, `$y` a period, `$z` a place.
pub(super) const fn subdivision_kind(code: u8) -> Option<SubjectKind> {
    match code {
        b'v' => Some(SubjectKind::GenreForm),
        b'x' => Some(SubjectKind::Topic),
        b'y' => Some(SubjectKind::Temporal),
        b'z' => Some(SubjectKind::Place),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_language_codes_split_in_threes() {
        assert_eq!(split_codes("porfre"), ["por", "fre"]);
        assert_eq!(split_codes("POR"), ["por"]);
        assert_eq!(split_codes("porfr"), ["por"]);
    }
}
