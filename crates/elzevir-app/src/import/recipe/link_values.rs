// SPDX-License-Identifier: GPL-3.0-or-later
//! What a link of a version 3 recipe becomes (spec `import-recipe.md`,
//! "Writing links", points 3 to 5; ADR 0019).
//!
//! [`parts`] reads the links one row gives a mapping, [`check_part`] refuses
//! what the rehearsal can tell without the catalog, and [`link`] turns one
//! link into a contribution, a subject or a place as MARC import reads a
//! heading. Nothing here reads the catalog.
use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind, NoteKind};
use serde::{Deserialize, Serialize};

use super::links::{
    LinkKind, LinkMapping, LinkRelator, LinkRole, agent_kind, is_relator, subject_kind,
};
use super::rehearse::{RefusedLink, values};
use super::{Column, Member};
use crate::catalog::{AuthorityLink, NewContribution, NewNote, NewRecord, NewSubject};
use crate::marc_mapping::clean_heading;

/// Longest control number an identifier cell may hold, in characters.
pub const MAX_CONTROL_NUMBER_CHARS: usize = 64;

/// Most links one title may have over all mappings.
pub const MAX_TITLE_LINKS: usize = 512;

/// Why a link row is refused.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkRefusal {
    /// A `kind` value the recipe's map lacks, or no value at all.
    UnknownKind,
    /// A reference that points to no row.
    DanglingReference,
    /// An identifier that is neither an `http(s)` IRI nor a control number.
    BadIdentifier,
    /// A `kind`, `relator` or `identifier` cell whose values cannot be
    /// paired with the headings, or more than one heading in a row that
    /// gives one link.
    Unpaired,
    /// The title has more than [`MAX_TITLE_LINKS`] links.
    TooManyLinks,
    /// The catalog command would refuse the heading: in the recipe's
    /// origin its identifiers point to an authority of another kind, or to
    /// more than one. Only the write preview, which reads the catalog,
    /// gives it.
    Heading,
}

/// The member and logical row, counting the header as 1, that hold the
/// heading of one link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadingRow {
    /// 1-based member.
    pub member: usize,
    /// Logical row of that member.
    pub row: u64,
}

/// Where the headings of a title's linked contributions and subjects were
/// read, each list in record order. They are the last contributions and
/// subjects of the record, after any its columns give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadingRows {
    /// One per linked contribution.
    pub contributions: Vec<HeadingRow>,
    /// One per linked subject.
    pub subjects: Vec<HeadingRow>,
}

/// One link as read from the cells of one member, before it is checked.
/// A field is `None` when its column is on another member or its cell is
/// blank.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkPart {
    /// The heading, cleaned as MARC import cleans one.
    pub heading: Option<String>,
    /// The source's kind value, looked up in the recipe's map.
    pub kind: Option<String>,
    /// The relator value of a relator column.
    pub relator: Option<String>,
    /// The identifier value.
    pub identifier: Option<String>,
}

impl LinkPart {
    /// This part with the fields it lacks taken from `other`, such as a
    /// junction row's relator beside its authority row's heading.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self {
            heading: self.heading.or(other.heading),
            kind: self.kind.or(other.kind),
            relator: self.relator.or(other.relator),
            identifier: self.identifier.or(other.identifier),
        }
    }
}

/// The links one row of member `number` gives `link`, from the columns of
/// that member it names: one per heading part on the subject member
/// (`split`), one otherwise. Empty when the heading is on this member and
/// blank.
/// # Errors
/// [`LinkRefusal::Unpaired`] when a `kind`, `relator` or `identifier` cell
/// cannot be paired with the headings.
pub fn parts(
    link: &LinkMapping,
    number: usize,
    split: bool,
    columns: &[Column],
    cells: &[String],
) -> Result<Vec<LinkPart>, LinkRefusal> {
    let read = |column: usize| -> Vec<String> {
        column
            .checked_sub(1)
            .and_then(|index| Some(values(columns.get(index)?, cells.get(index)?)))
            .unwrap_or_default()
    };
    let here = |member: usize, column: usize| (member == number).then(|| read(column));
    let headings = here(link.member, link.heading);
    let count = match &headings {
        Some(headings) if headings.is_empty() => return Ok(Vec::new()),
        Some(headings) if !split && headings.len() > 1 => return Err(LinkRefusal::Unpaired),
        Some(headings) => headings.len(),
        None => 1,
    };
    let kind = match &link.kind {
        Some(LinkKind::Column(kind)) => here(kind.member, kind.column),
        _ => None,
    };
    let relator = match &link.relator {
        Some(LinkRelator::Column(relator)) => here(relator.member, relator.column),
        _ => None,
    };
    let identifier = link
        .identifier
        .and_then(|identifier| here(identifier.member, identifier.column));
    let lists = [&kind, &relator, &identifier];
    if lists
        .iter()
        .flat_map(|list| list.iter())
        .any(|list| list.len() > 1 && list.len() != count)
    {
        return Err(LinkRefusal::Unpaired);
    }
    let pick = |list: &Option<Vec<String>>, place: usize| {
        list.as_ref().and_then(|list| match list.as_slice() {
            [one] => Some(one.clone()),
            many => many.get(place).cloned(),
        })
    };
    Ok((0..count)
        .filter_map(|place| {
            let heading = match &headings {
                // A heading the clean-up leaves empty gives no link.
                Some(headings) if link.role == LinkRole::Note => {
                    // A note keeps the punctuation it ends with.
                    Some(headings.get(place)?.trim().to_owned())
                }
                Some(headings) => Some(clean_heading(headings.get(place)?)?),
                None => None,
            };
            Some(LinkPart {
                heading,
                kind: pick(&kind, place),
                relator: pick(&relator, place),
                identifier: pick(&identifier, place),
            })
        })
        .collect())
}

/// Refuses what can be told of one part of member `number` without the
/// catalog: a kind its map lacks and an identifier of another form.
/// # Errors
/// [`LinkRefusal::UnknownKind`] or [`LinkRefusal::BadIdentifier`].
pub fn check_part(link: &LinkMapping, number: usize, part: &LinkPart) -> Result<(), LinkRefusal> {
    if let Some(LinkKind::Column(kind)) = &link.kind
        && kind.member == number
        && !part
            .kind
            .as_ref()
            .is_some_and(|value| kind.values.contains_key(value))
    {
        return Err(LinkRefusal::UnknownKind);
    }
    if part
        .identifier
        .as_deref()
        .is_some_and(|value| !valid_identifier(value))
    {
        return Err(LinkRefusal::BadIdentifier);
    }
    Ok(())
}

/// One row of another member that gives a title a link, as the caller of
/// [`crate::import::recipe::project::Projector::window_linked`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRow {
    /// 0-based place of its mapping in `mapping.links`.
    pub mapping: usize,
    /// For an N:N mapping, the junction row: its logical row, counting the
    /// header as 1, and its cells.
    pub via: Option<(u64, Vec<String>)>,
    /// The row the reference points to, as for `via`; `None` when it
    /// points to no row.
    pub authority: Option<(u64, Vec<String>)>,
}

/// The rows of other members that give one title its links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkRows {
    /// In mapping order, and for N:N in the order of the junction's rows.
    Rows(Vec<LinkRow>),
    /// More than [`MAX_TITLE_LINKS`] rows refer to the title; none is read.
    TooMany,
    /// The rows were not read for this page: the title starts the next one.
    Later,
}

/// The part one row of another member gives `mapping`: the heading and
/// the columns on the authority member, with those on the junction row.
/// `None` for a blank heading. `subject` is the subject member and the
/// title's logical row, where an N:1 reference to no row is refused.
/// # Errors
/// The refused link row: the junction row for its own cells or a reference
/// to no row, the authority row for its cells.
pub fn outside_part(
    mapping: &LinkMapping,
    subject: (usize, u64),
    row: &LinkRow,
    members: &[Member],
) -> Result<Option<LinkPart>, RefusedLink> {
    let columns = |number: usize| {
        number
            .checked_sub(1)
            .and_then(|index| members.get(index))
            .map_or(&[][..], |member| member.columns.as_slice())
    };
    let at = |member: usize, row: u64| {
        move |reason| RefusedLink {
            member,
            row,
            reason,
        }
    };
    let via = match (mapping.via, &row.via) {
        (Some(number), Some((via_row, cells))) => {
            let refuse = at(number, *via_row);
            // The heading is not on the junction, so it gives one part.
            let part = parts(mapping, number, false, columns(number), cells)
                .map_err(refuse)?
                .into_iter()
                .next()
                .unwrap_or_default();
            check_part(mapping, number, &part).map_err(refuse)?;
            Some((part, number, *via_row))
        }
        _ => None,
    };
    let Some((authority_row, cells)) = &row.authority else {
        let (member, place) = via
            .as_ref()
            .map_or(subject, |&(_, number, via_row)| (number, via_row));
        return Err(at(member, place)(LinkRefusal::DanglingReference));
    };
    let refuse = at(mapping.member, *authority_row);
    let Some(part) = parts(
        mapping,
        mapping.member,
        false,
        columns(mapping.member),
        cells,
    )
    .map_err(refuse)?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    check_part(mapping, mapping.member, &part).map_err(refuse)?;
    Ok(Some(match via {
        Some((junction, ..)) => part.or(junction),
        None => part,
    }))
}

/// What one link becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A contribution of the Work.
    Contribution(NewContribution),
    /// A subject of the Work.
    Subject(NewSubject),
    /// A place of publication of the Instance.
    Place(String),
    /// A publisher of the Instance.
    Publisher(String),
    /// A note of the Instance.
    Note(String),
}

/// The link one whole part gives `link`; `None` when it has no heading.
/// `primary` marks the title's main entry.
/// # Errors
/// [`LinkRefusal::UnknownKind`] or [`LinkRefusal::BadIdentifier`].
pub fn link(
    link: &LinkMapping,
    part: &LinkPart,
    primary: bool,
) -> Result<Option<Link>, LinkRefusal> {
    let Some(heading) = part.heading.clone() else {
        return Ok(None);
    };
    let identifiers = match part.identifier.as_deref() {
        Some(value) if valid_identifier(value) => vec![AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: value.to_owned(),
        }],
        Some(_) => return Err(LinkRefusal::BadIdentifier),
        None => Vec::new(),
    };
    Ok(Some(match link.role {
        LinkRole::Contribution => {
            let (role, role_term) = relator(link.relator.as_ref(), part.relator.as_deref());
            Link::Contribution(NewContribution {
                kind: agent(link, part).ok_or(LinkRefusal::UnknownKind)?,
                heading,
                role,
                role_term,
                primary,
                name_parts: Vec::new(),
                identifiers,
                authority: None,
            })
        }
        LinkRole::Subject => Link::Subject(NewSubject {
            kind: match &link.kind {
                Some(LinkKind::Fixed(name)) => subject_kind(name),
                _ => None,
            }
            .ok_or(LinkRefusal::UnknownKind)?,
            heading,
            thesaurus: link.thesaurus.clone(),
            uncontrolled: link.uncontrolled,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers,
            authority: None,
        }),
        LinkRole::Place => Link::Place(heading),
        LinkRole::Publisher => Link::Publisher(heading),
        LinkRole::Note => Link::Note(match &link.label {
            Some(label) => format!("{label}: {heading}"),
            None => heading,
        }),
    }))
}

fn agent(link: &LinkMapping, part: &LinkPart) -> Option<AgentKind> {
    match link.kind.as_ref()? {
        LinkKind::Fixed(name) => agent_kind(name),
        LinkKind::Column(kind) => kind.values.get(part.kind.as_deref()?).copied(),
    }
}

/// The relator code and term, as MARC `$e` is read: a value whose lowercase
/// form is on the LC relator list is the code, kept as written as the term
/// when it says more; any other value is the term alone.
fn relator(mapping: Option<&LinkRelator>, value: Option<&str>) -> (Option<String>, Option<String>) {
    match (mapping, value) {
        (Some(LinkRelator::Code(code)), _) => (Some(code.clone()), None),
        (_, Some(value)) => {
            let code = value.to_lowercase();
            if is_relator(&code) {
                let term = (code != value).then(|| value.to_owned());
                (Some(code), term)
            } else {
                (None, Some(value.to_owned()))
            }
        }
        (_, None) => (None, None),
    }
}

/// Adds `links` to `record` in order: contributions and subjects after the
/// ones it has, places joined with ` ; ` and publishers with ` : ` after its
/// own, as MARC `260`/`264` `$a` and `$b` are, and notes each on its own,
/// with no word on who may read them, so only staff do.
/// Each link comes with the row that holds its heading; returns where the
/// headings of the contributions and subjects were read.
pub fn apply(record: &mut NewRecord, links: Vec<(Link, HeadingRow)>) -> HeadingRows {
    let mut places: Vec<String> = record.instance.place.take().into_iter().collect();
    let mut publishers: Vec<String> = record.instance.publisher.take().into_iter().collect();
    let mut headings = HeadingRows::default();
    for (link, at) in links {
        match link {
            Link::Contribution(contribution) => {
                record.contributions.push(contribution);
                headings.contributions.push(at);
            }
            Link::Subject(subject) => {
                record.subjects.push(subject);
                headings.subjects.push(at);
            }
            Link::Place(place) => places.push(place),
            Link::Publisher(publisher) => publishers.push(publisher),
            Link::Note(text) => record.instance.notes.push(NewNote {
                visibility: None,
                kind: NoteKind::General,
                text,
            }),
        }
    }
    record.instance.place = (!places.is_empty()).then(|| places.join(" ; "));
    record.instance.publisher = (!publishers.is_empty()).then(|| publishers.join(" : "));
    headings
}

/// Whether `value` is an `http` or `https` IRI, or a control number of at
/// most [`MAX_CONTROL_NUMBER_CHARS`] printable characters.
#[must_use]
pub fn valid_identifier(value: &str) -> bool {
    match value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    {
        Some(rest) => {
            !rest.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        }
        None => {
            (1..=MAX_CONTROL_NUMBER_CHARS).contains(&value.chars().count())
                && !value.chars().any(char::is_control)
        }
    }
}
