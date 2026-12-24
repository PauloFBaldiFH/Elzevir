// SPDX-License-Identifier: GPL-3.0-or-later
//! The port of authority sources (docs/specs/catalog/authority-sources.md): servers
//! that answer a name of a class with MARC21 authority records, behind the same outcomes
//! as the draft sources.

use elzevir_domain::catalog::SubjectKind;
use elzevir_marc::Record;

use crate::authority_duplicates::folded;
use crate::drafts::{DraftField, DraftQueryError, MAX_QUERY_VALUE_CHARS, SourceResult};
use crate::marc_mapping::{AuthorityHeading, authority_heading};
use crate::source_search::{AskedServer, Listener, Stop, gathered, one_by_one};
use crate::source_servers::ServerId;

/// A search of authority sources: a name and the class it should have (items 5 and 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityQuery {
    name: String,
    kind: SubjectKind,
}

impl AuthorityQuery {
    /// The query of `name`, trimmed, for class `kind`.
    ///
    /// # Errors
    ///
    /// When the name is empty or longer than [`MAX_QUERY_VALUE_CHARS`].
    pub fn new(name: &str, kind: SubjectKind) -> Result<Self, DraftQueryError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DraftQueryError::Empty);
        }
        if name.chars().count() > MAX_QUERY_VALUE_CHARS {
            return Err(DraftQueryError::TooLong);
        }
        Ok(Self {
            name: name.to_owned(),
            kind,
        })
    }

    /// The name searched.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The class searched.
    #[must_use]
    pub const fn kind(&self) -> SubjectKind {
        self.kind
    }

    /// The search field the class chooses, as Koha's authority search names them
    /// (item 6).
    ///
    /// Koha: `C4::Breeding::_auth_build_query`.
    #[must_use]
    pub const fn field(&self) -> DraftField {
        match self.kind {
            SubjectKind::Person => DraftField::PersonalName,
            SubjectKind::Organization => DraftField::CorporateName,
            SubjectKind::Meeting => DraftField::MeetingName,
            SubjectKind::Family => DraftField::Name,
            SubjectKind::Title => DraftField::UniformTitle,
            SubjectKind::Topic
            | SubjectKind::Place
            | SubjectKind::GenreForm
            | SubjectKind::Temporal => DraftField::Subject,
        }
    }
}

/// An authority record found in a source, with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityDraft {
    /// `sru:<server name>` or `z3950:<server name>`.
    pub origin: String,
    /// What the list shows and approval takes.
    pub heading: AuthorityHeading,
}

impl AuthorityDraft {
    /// The draft of `record` from `origin`; `None` when it is not an authority record
    /// with a heading (item 9).
    #[must_use]
    pub fn of(record: &Record, origin: &str) -> Option<Self> {
        authority_heading(record).map(|heading| Self {
            origin: origin.to_owned(),
            heading,
        })
    }
}

/// A reason to check a source record before approval. None decides identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorityObservation {
    /// The source returned a different class from the one requested.
    OtherClass,
    /// No control number accompanies the heading.
    MissingIdentifier,
    /// The query matches a variant but not the heading.
    VariantOnly,
    /// A namesake on this page has different dates.
    DifferentDates,
    /// A namesake on this page has a different control number.
    DifferentIdentifiers,
    /// This number also accompanies a different heading or class.
    ReusedIdentifier,
}

/// A comparison key only. Keep qualifications, titles and subdivisions intact.
fn name<'a>(heading: &AuthorityHeading, full: &'a str) -> &'a str {
    if heading.kind == SubjectKind::Person
        && heading.subdivisions.is_empty()
        && let Some(dates) = &heading.dates
        && let Some(prefix) = full.strip_suffix(folded(dates).as_str())
        && let Some(name) = prefix.strip_suffix(' ')
    {
        return name.trim_end_matches([',', ' ']);
    }
    full
}

/// Review one authority source page (at most 20 records), keeping source order
/// and all original values for the ordinary approval and linking commands.
/// Numbers are opaque, including agency prefixes and embedded spaces.
#[must_use]
pub fn review_page(
    query: &AuthorityQuery,
    drafts: Vec<AuthorityDraft>,
) -> Vec<(AuthorityDraft, Vec<AuthorityObservation>)> {
    use AuthorityObservation::{
        DifferentDates, DifferentIdentifiers, MissingIdentifier, OtherClass, ReusedIdentifier,
        VariantOnly,
    };

    let searched = folded(query.name());
    let headings: Vec<_> = drafts.iter().map(|d| folded(&d.heading.heading)).collect();
    let page: Vec<_> = drafts
        .iter()
        .zip(&headings)
        .map(|(d, full)| (d, full, name(&d.heading, full)))
        .collect();
    let mut reviews = Vec::with_capacity(page.len());
    for &(draft, full, key) in &page {
        let h = &draft.heading;
        let mut notes = Vec::new();
        if h.kind != query.kind() {
            notes.push(OtherClass);
        }
        if h.identifier.is_none() {
            notes.push(MissingIdentifier);
        }
        if !searched.is_empty()
            && *full != searched
            && h.variants.iter().any(|v| folded(v) == searched)
        {
            notes.push(VariantOnly);
        }
        let mut namesakes = page
            .iter()
            .filter(|(other, _, other_key)| {
                !key.is_empty()
                    && key == *other_key
                    && draft.origin == other.origin
                    && h.kind == other.heading.kind
            })
            .map(|(other, _, _)| &other.heading);
        if h.dates.is_some()
            && namesakes
                .clone()
                .any(|other| other.dates.is_some() && other.dates != h.dates)
        {
            notes.push(DifferentDates);
        }
        if h.identifier.is_some() {
            if namesakes.any(|other| other.identifier.is_some() && other.identifier != h.identifier)
            {
                notes.push(DifferentIdentifiers);
            }
            if page.iter().any(|&(other, other_full, _)| {
                draft.origin == other.origin
                    && h.identifier == other.heading.identifier
                    && (h.kind != other.heading.kind || full != other_full)
            }) {
                notes.push(ReusedIdentifier);
            }
        }
        reviews.push(notes);
    }
    drafts.into_iter().zip(reviews).collect()
}

/// The authority servers configured for the institution.
pub trait AuthoritySource: Send + Sync {
    /// The authority servers in use, in the order of the list.
    fn authority_sources(&self) -> Vec<AskedServer>;

    /// Asks one authority server for page `page` (from 1) of `query`. `None` when it is not
    /// among those in use.
    fn search_one_authority(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>>;

    /// As [`DraftSource::search_again`](crate::drafts::DraftSource::search_again).
    fn search_authority_again(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        self.search_one_authority(server, query, page)
    }

    /// As [`DraftSource::search_each`](crate::drafts::DraftSource::search_each).
    fn search_each_authority(
        &self,
        query: &AuthorityQuery,
        page: u32,
        stop: &Stop,
        hear: &Listener<'_, AuthorityDraft>,
    ) {
        one_by_one(self.authority_sources(), stop, hear, |server| {
            self.search_one_authority(server, query, page)
        });
    }

    /// Asks every authority server in use, and answers in the order of the list.
    fn search_authorities(
        &self,
        query: &AuthorityQuery,
        page: u32,
    ) -> Vec<SourceResult<AuthorityDraft>> {
        gathered(|hear| self.search_each_authority(query, page, &Stop::default(), hear))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Field, Subfield, Tag};

    use super::*;

    fn record(leader06: u8, fields: Vec<Field>) -> Record {
        let mut leader = *b"00000nz  a2200000n  4500";
        if let Some(position) = leader.get_mut(6) {
            *position = leader06;
        }
        Record { leader, fields }
    }

    fn control(tag: [u8; 3], value: &str) -> Field {
        Field::Control {
            tag: Tag::new(tag),
            value: value.as_bytes().to_vec(),
        }
    }

    fn data(tag: [u8; 3], indicator: u8, subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: [indicator, b' '],
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.as_bytes().to_vec(),
                })
                .collect(),
        }
    }

    #[test]
    fn the_class_chooses_kohas_search_field() {
        let field = |kind| AuthorityQuery::new("x", kind).unwrap().field();
        assert_eq!(field(SubjectKind::Person), DraftField::PersonalName);
        assert_eq!(field(SubjectKind::Family), DraftField::Name);
        assert_eq!(field(SubjectKind::Place), DraftField::Subject);
        assert_eq!(field(SubjectKind::Title), DraftField::UniformTitle);
        assert_eq!(
            AuthorityQuery::new("  ", SubjectKind::Topic),
            Err(DraftQueryError::Empty)
        );
        assert_eq!(
            AuthorityQuery::new(&"a".repeat(257), SubjectKind::Topic),
            Err(DraftQueryError::TooLong)
        );
    }

    #[test]
    fn an_authority_record_gives_its_heading_class_dates_and_control_number() {
        let person = record(
            b'z',
            vec![
                control(*b"001", "n  00000001 "),
                control(*b"003", "DLC"),
                data(*b"100", b'1', &[(b'a', "Lemos, Teodora,"), (b'd', "1950-")]),
                data(*b"400", b'1', &[(b'a', "Lemos, T."), (b'd', "1950-")]),
                data(*b"400", b'1', &[(b'a', "Teodora Lemos")]),
            ],
        );
        let draft = AuthorityDraft::of(&person, "z3950:Exemplo").unwrap();
        assert_eq!(draft.origin, "z3950:Exemplo");
        assert_eq!(
            draft.heading,
            AuthorityHeading {
                kind: SubjectKind::Person,
                heading: "Lemos, Teodora, 1950-".to_owned(),
                subdivisions: Vec::new(),
                dates: Some("1950-".to_owned()),
                identifier: Some("(DLC)n  00000001".to_owned()),
                variants: vec!["Lemos, T. 1950-".to_owned(), "Teodora Lemos".to_owned()],
            }
        );

        let family = record(
            b'z',
            vec![data(*b"100", b'3', &[(b'a', "Lemos (Família)")])],
        );
        let heading = AuthorityDraft::of(&family, "sru:A").unwrap().heading;
        assert_eq!(
            (heading.kind, heading.identifier),
            (SubjectKind::Family, None)
        );

        let topic = record(
            b'z',
            vec![
                control(*b"001", "sh00000002"),
                data(
                    *b"150",
                    b' ',
                    &[(b'a', "Rios"), (b'z', "Paraná"), (b'y', "Século XX")],
                ),
            ],
        );
        let heading = AuthorityDraft::of(&topic, "sru:A").unwrap().heading;
        assert_eq!(heading.kind, SubjectKind::Topic);
        assert_eq!(heading.heading, "Rios -- Paraná -- Século XX");
        // The subfields say the kind of each subdivision (editing.md, item 53).
        assert_eq!(
            heading.subdivisions,
            [SubjectKind::Place, SubjectKind::Temporal]
        );
        assert_eq!(heading.identifier.as_deref(), Some("sh00000002"));
        assert_eq!(heading.dates, None);

        let bibliographic = record(b'a', vec![data(*b"100", b'1', &[(b'a', "Lemos")])]);
        assert_eq!(AuthorityDraft::of(&bibliographic, "sru:A"), None);
        assert_eq!(AuthorityDraft::of(&record(b'z', Vec::new()), "sru:A"), None);
    }

    fn person(name: &str, dates: &str, number: &str) -> AuthorityDraft {
        let record = record(
            b'z',
            vec![
                control(*b"001", number),
                data(*b"100", b'1', &[(b'a', name), (b'd', dates)]),
            ],
        );
        AuthorityDraft::of(&record, "sru:Nomes").unwrap()
    }

    #[test]
    fn namesakes_are_evidence_only_within_a_source_and_class() {
        use AuthorityObservation::{DifferentDates, DifferentIdentifiers, OtherClass};

        let query = AuthorityQuery::new("Lia", SubjectKind::Person).unwrap();
        let first = person("Lía Vale,", "1901-1980.", "n  7");
        let second = person("LIA  VALE", "1937-", "n 7");
        let mut elsewhere = person("Lia Vale", "1924-", "n  7");
        elsewhere.origin = "z3950:Other".into();
        let mut topic = person("Lia Vale", "", "n 8");
        topic.heading.kind = SubjectKind::Topic;
        let drafts = vec![first.clone(), second, first, elsewhere, topic];
        let rows = review_page(&query, drafts.clone());
        assert!(rows.iter().map(|(draft, _)| draft).eq(&drafts));
        let namesake = vec![DifferentDates, DifferentIdentifiers];
        assert_eq!(
            rows.into_iter().map(|(_, notes)| notes).collect::<Vec<_>>(),
            [
                namesake.clone(),
                namesake.clone(),
                namesake,
                vec![],
                vec![OtherClass]
            ]
        );
    }

    #[test]
    fn missing_values_and_duplicates_do_not_manufacture_conflicts() {
        let query = AuthorityQuery::new("Lía Vale", SubjectKind::Person).unwrap();
        let mut first = person("Lia Vale", "", "n 7");
        first.heading.variants.push("Lia Vale.".into());
        let missing = person("Lia Vale", "1937-", "");
        let rows = review_page(&query, vec![first.clone(), first, missing]);
        assert_eq!(
            rows.into_iter().map(|(_, notes)| notes).collect::<Vec<_>>(),
            [
                vec![],
                vec![],
                vec![AuthorityObservation::MissingIdentifier]
            ]
        );
    }

    #[test]
    fn one_control_number_on_different_headings_needs_review() {
        use AuthorityObservation::{ReusedIdentifier, VariantOnly};

        let query = AuthorityQuery::new("Lía Vale", SubjectKind::Person).unwrap();
        let first = person("Lia Vale", "", "7");
        let mut second = person("Vale, Lia", "", "7");
        second.heading.variants.push("LIA  VALE.".into());
        let rows = review_page(&query, vec![first, second]);
        assert_eq!(
            rows.into_iter().map(|(_, notes)| notes).collect::<Vec<_>>(),
            [vec![ReusedIdentifier], vec![VariantOnly, ReusedIdentifier]]
        );
    }
}
