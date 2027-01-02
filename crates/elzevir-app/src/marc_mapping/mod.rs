// SPDX-License-Identifier: GPL-3.0-or-later
//! The MARC21 edge of the catalog: `marc_to_bibframe` (docs/specs/catalog/marc21-mapping.md).
//!
//! This is the only place, with the export that will mirror it, that reads MARC tags.
//! Everything it does not map stays in the preserved source record, and `coverage` says what.

mod admin;
pub use admin::{entered, number, sign};
pub use call_numbers::give_call_numbers;
pub use content_warning::WarningField;
pub use koha_prices::KohaPrices;
mod author_facts;
mod authority;
pub(crate) mod authority_import;
mod books;
pub(crate) use books::{Content, audience, biography, literary_form, nature_of_contents};
mod call_numbers;
mod cancelled;
pub(crate) mod classification;
mod content;
mod content_warning;
mod coverage;
mod koha_prices;
pub use coverage::{Codes, Left, LeftPart, RecordLeft, left_in_source};
mod description;
pub(crate) use description::bibliographic_evidence;
mod dissertation;
mod export;
mod fixed;
mod form;
mod hosts;
mod instance;
pub(crate) mod items;
mod links;
mod local_authorities;
pub use local_authorities::LocalOccurrence;
mod locators;
mod national;
mod notes;
mod numbering;
mod physical;
mod provision;
mod relations;
mod responsibility;
mod summaries;
mod temporal;
mod text;
mod titles;
mod work;
pub(crate) use work::key_name_parts;

use elzevir_marc::{Field, Limits, MarcXmlReader, Record, RecordRef, Subfield, XmlLimits};

use elzevir_domain::statement::{Description, Statement};

use crate::catalog::{HubLink, NewContribution, NewNote, NewRecord, NewSubject, TitleCounts};
use crate::listing::{begins_with, sort_key};

pub use authority::{AuthorityHeading, authority_heading};
pub use cancelled::cancelled_numbers;
pub(crate) use export::{added_entry, insert_in_tag_order, place_entry, says_in};
pub use export::{authority_to_marc, bibframe_to_marc};
pub use notes::{kind_of_label, note_kinds};

/// Why a MARC21 record could not be mapped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MappingError {
    /// The record has no title in `245`.
    #[error("the record has no title (245)")]
    MissingTitle,
    /// An item field has no home branch.
    #[error("item field {position} (952) has no home branch ($a)")]
    MissingHomeBranch {
        /// Zero-based position of the `952` among the record's `952` fields.
        position: usize,
    },
    /// An item field has no item type, and the record has no default one.
    #[error("item field {position} (952) has no item type ($y or 942$c)")]
    MissingItemType {
        /// Zero-based position of the `952` among the record's `952` fields.
        position: usize,
    },
}

/// A heading cleaned as MARC import cleans one: spaces and trailing ISBD
/// punctuation removed; `None` when nothing is left. Import recipes read
/// their link headings through it.
pub(crate) fn clean_heading(value: &str) -> Option<String> {
    text::clean(value.as_bytes())
}

/// Keep unmapped local MARC fields across overlay. Source identifiers and holdings
/// are resolved by the matching and Item writers.
///
/// # Errors
/// Refuses a replacement whose local fields cannot be preserved.
pub fn preserve_local_fields(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let parse = |raw: &[u8]| {
        RecordRef::parse(raw, &Limits::default())
            .map(|r| Record::from_ref(&r))
            .map_err(|e| e.to_string())
    };
    let prior = parse(old)?;
    let mut incoming = parse(new)?;
    let mut changed = false;
    // An Item field belongs to its barcode; a holdings field belongs to its linkage.
    // For other repeated local fields, retain the source occurrence order.
    let mut positions = std::collections::BTreeMap::new();
    for field in prior.fields.into_iter().filter(|f| local_tag(f.tag())) {
        let tag = field.tag();
        let mut candidates = incoming.fields.iter_mut().filter(|f| f.tag() == tag);
        let target = match tag.as_bytes() {
            b"952" | b"876" => {
                let Some(key) = local_key(&field, b'p') else {
                    continue;
                };
                candidates.find(|f| local_key(f, b'p') == Some(key))
            }
            b"863" => {
                let Some(key) = local_key(&field, b'8') else {
                    continue;
                };
                candidates.find(|f| local_key(f, b'8') == Some(key))
            }
            b"590" => candidates.find(|f| local_key(f, b'a') == local_key(&field, b'a')),
            _ => {
                let index = positions.entry(tag).or_insert(0);
                let target = candidates.nth(*index);
                *index += 1;
                target
            }
        };
        if let Some(target) = target {
            if let (Field::Data { subfields, .. }, Field::Data { subfields: old, .. }) =
                (target, field)
            {
                let present: std::collections::BTreeSet<_> =
                    subfields.iter().map(|s| s.code).collect();
                let length = subfields.len();
                subfields.extend(old.into_iter().filter(|s| {
                    !(present.contains(&s.code) || tag.as_bytes() == b"952" && s.code == b'9')
                }));
                changed |= subfields.len() != length;
            }
        } else {
            let at = incoming
                .fields
                .iter()
                .rposition(|f| f.tag() <= tag)
                .map_or(0, |i| i + 1);
            incoming.fields.insert(at, field);
            changed = true;
        }
    }
    if !changed {
        return Ok(new.to_vec());
    }
    let mut bytes = Vec::new();
    incoming
        .write_iso2709(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn local_key(field: &Field, code: u8) -> Option<&[u8]> {
    match field {
        Field::Data { subfields, .. } => subfields
            .iter()
            .find(|s| s.code == code)
            .map(|s| s.value.as_slice()),
        Field::Control { .. } => None,
    }
}

fn local_tag(tag: elzevir_marc::Tag) -> bool {
    let t = tag.as_bytes();
    (t.first() == Some(&b'9') || t.get(1) == Some(&b'9') || matches!(t, b"863" | b"876"))
        && t != b"999"
}

/// The local MARC extension fields kept when a native sheet overlays a MARC source.
///
/// # Errors
/// Reports an unreadable source record.
pub fn local_fields_only(old: &[u8]) -> Result<Vec<u8>, String> {
    let mut source =
        Record::from_ref(&RecordRef::parse(old, &Limits::default()).map_err(|e| e.to_string())?);
    source.fields.retain(|f| local_tag(f.tag()));
    let mut bytes = Vec::new();
    source
        .write_iso2709(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Holdings information recoverable from a legacy normalized source record.
#[must_use]
pub fn source_items(source: &[u8]) -> Vec<crate::catalog::ItemData> {
    RecordRef::parse(source, &Limits::default())
        .ok()
        .and_then(|raw| items::map(&Marc(&Record::from_ref(&raw))).ok())
        .unwrap_or_default()
}

/// The notes of a stored source record (UTF-8 ISO 2709), for records stored before the
/// model had notes. A record that no longer parses has none.
#[must_use]
pub fn source_notes(source: &[u8]) -> Vec<NewNote> {
    RecordRef::parse(source, &Limits::default())
        .map(|parsed| instance::notes(&Marc(&Record::from_ref(&parsed))))
        .unwrap_or_default()
}

/// The target audience (`521$a`) of a stored source record, for records stored before
/// the model had it.
#[must_use]
pub fn source_audience(source: &[u8]) -> Option<String> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    Marc(&Record::from_ref(&parsed)).first_text(b"521", b'a')
}

/// The titles of a source record with the characters each says to ignore when titles are
/// put in order (docs/specs/catalog/title-order.md, item 2): `245` second indicator, and
/// `130` first or `240` second. A `0` is not an answer (item 3), so it is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceTitles {
    proper: Option<(String, Option<u8>)>,
    uniform: Option<(String, Option<u8>)>,
}

impl SourceTitles {
    /// Reads them from a stored source record; one that no longer parses says nothing.
    #[must_use]
    pub fn read(source: &[u8]) -> Self {
        let Ok(parsed) = RecordRef::parse(source, &Limits::default()) else {
            return Self::default();
        };
        Self::of_record(&Marc(&Record::from_ref(&parsed)))
    }

    fn of_record(marc: &Marc<'_>) -> Self {
        let counted = |tag, indicator: usize| {
            let field = marc.first(tag)?;
            let digit = field.indicators.get(indicator).copied().unwrap_or(b' ');
            let count = matches!(digit, b'1'..=b'9').then(|| digit - b'0');
            Some((field.text(b'a')?, count))
        };
        Self {
            proper: counted(b"245", 1),
            uniform: counted(b"130", 0).or_else(|| counted(b"240", 1)),
        }
    }

    /// The count of `title`, a Work's or an Instance's, when it still is the title the
    /// record gave.
    #[must_use]
    pub fn of(&self, title: &str) -> Option<u8> {
        self.proper
            .as_ref()
            .filter(|(proper, _)| begins_with(title, proper))
            .and_then(|(_, count)| *count)
    }

    /// The count of `title`, a Hub's, when it still is the uniform title.
    #[must_use]
    pub fn of_hub(&self, title: &str) -> Option<u8> {
        self.uniform
            .as_ref()
            .filter(|(uniform, _)| sort_key(uniform) == sort_key(title))
            .and_then(|(_, count)| *count)
    }
}

/// The Work's and the Instance's classes and coded statements of a stored source record,
/// for records stored before the model had them. A record that no longer parses has none.
#[must_use]
pub fn source_description(source: &[u8]) -> Option<(Description, Description)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((description::work(&marc), description::instance(&marc)))
}

/// The titles other than the preferred one of a stored source record, of the Work and of
/// the Instance, for records stored before the model had them (bibframe-completo.md,
/// item 29, part 5a).
#[must_use]
pub fn source_titles(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((
        titles::of_owner(&marc, titles::Owner::Work),
        titles::of_owner(&marc, titles::Owner::Instance),
    ))
}

/// The typed notes, custodial history and frequency of a stored source record, of the
/// Work and of the Instance, for records stored before the model had them
/// (bibframe-completo.md, item 29, part 5b).
#[must_use]
pub fn source_typed_notes(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((
        notes::of_owner(&marc, titles::Owner::Work),
        notes::of_owner(&marc, titles::Owner::Instance),
    ))
}

/// The first and last issue, numbering notes and former frequency of a stored source
/// record, for records stored before the model had them (bibframe-completo.md, item 29,
/// part 10.2a). The Work gets none.
#[must_use]
pub fn source_numbering(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    let mut instance = numbering::of_instance(&marc);
    instance.extend(
        marc.data(b"321")
            .filter_map(|field| notes::of_field(*b"321", field))
            .map(|(_, statement)| statement),
    );
    Some((Vec::new(), instance))
}

/// Production, distribution, manufacture and copyright dates of a stored source record,
/// for records stored before the model had them (bibframe-completo.md, item 29, part 5c).
/// The Work gets none.
#[must_use]
pub fn source_provision(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), provision::of_instance(&Marc(&record))))
}

/// The series and related works of a stored source record, for records stored before the
/// model had them (bibframe-completo.md, item 29, part 5d). The Instance gets none.
#[must_use]
pub fn source_relations(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((
        relations::of_owner(&Marc(&record), titles::Owner::Work),
        Vec::new(),
    ))
}

/// The linking entries (`760` to `787`, but `773`, `774` and `775`) of a stored source
/// record, for records stored before the model had them
/// (docs/specs/catalog/linking-entries.md, item 11).
#[must_use]
pub fn source_links(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some(links::of_record(&Marc(&record)))
}

/// The host entries (`773`) of a stored source record, for records stored before the
/// model had them (docs/specs/catalog/parts-and-host.md, item 13). The Work gets none.
#[must_use]
pub fn source_hosts(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), hosts::of_tag(&Marc(&record), *b"773")))
}

/// The host entry that links `host`, a record of this catalog as the export writes it, with
/// `place` as its place: the `773` Koha's `generate_marc_host_field` writes, read back as
/// an entry (docs/specs/catalog/parts-and-host.md, item 16). `None` when the host has
/// neither a title nor a control number.
#[must_use]
pub fn linked_host_entry(host: &Record, place: Option<&str>) -> Option<Statement> {
    hosts::linked_entry(&Marc(host), place)
}

/// The named parts (`774`) of a stored source record, for records stored before the model
/// had them (docs/specs/catalog/parts-and-host.md, item 12). The Work gets none.
#[must_use]
pub fn source_parts(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), hosts::of_tag(&Marc(&record), *b"774")))
}

/// The geographic coverage, the languages of the parts and the scripts of the Work and the
/// electronic locations of the Instance of a stored source record, for records stored
/// before the model had them (bibframe-completo.md, item 29, part 5e).
#[must_use]
pub fn source_content(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((content::of_work(&marc), locators::of_instance(&marc)))
}

/// The coded publication of `008` of a stored source record: the original date of a
/// reprint for the Work, the publication and a copyright date for the Instance, for records
/// stored before the model had them (bibframe-completo.md, item 29, part 5e).
#[must_use]
pub fn source_fixed(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((fixed::of_work(&marc), fixed::of_instance(&marc)))
}

/// The statement of responsibility of a stored source record, for records stored before
/// the model had it (bibframe-completo.md, item 29, part 5f). The Work gets none.
#[must_use]
pub fn source_responsibility(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), responsibility::of_instance(&Marc(&record))))
}

/// The contributions of a stored source record, for records stored before the model kept
/// the parts of an agent's heading (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_contributions(source: &[u8]) -> Option<Vec<NewContribution>> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some(
        marc.data_in(&work::CONTRIBUTION_TAGS)
            .filter_map(|(tag, field)| work::contribution_of(*tag, field))
            .collect(),
    )
}

/// The subjects of a stored source record, for records stored before the model kept what
/// their subdivisions name (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_subjects(source: &[u8]) -> Option<Vec<NewSubject>> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some(
        marc.data_in(&work::SUBJECT_TAGS)
            .filter_map(|(tag, field)| work::subject_of(*tag, field))
            .collect(),
    )
}

/// Every subject of a stored source record, its uncontrolled terms (`653`) and local
/// subjects (`690`) in their places, for the records stored before the model read them
/// (local-subjects.md, item 14).
#[must_use]
pub fn source_all_subjects(source: &[u8]) -> Option<Vec<NewSubject>> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some(
        marc.data_in(&work::ALL_SUBJECT_TAGS)
            .flat_map(|(tag, field)| work::subjects_in(*tag, field))
            .collect(),
    )
}

/// The administrative metadata of a stored source record, for records stored before the
/// model had it (bibframe-completo.md, item 29, part 5e). The Work gets none.
#[must_use]
pub fn source_admin(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), admin::of_instance(&Marc(&record))))
}

/// The classifications of a stored source record, for records stored before the model had
/// them (bibframe-completo.md, item 29, part 5f). The Instance gets none.
#[must_use]
pub fn source_classification(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((classification::of_work(&Marc(&record)), Vec::new()))
}

/// The statements of the Work that `008/18-34` of a book codes, of a stored source record,
/// for records stored before the model read them (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_books(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((books::of_work(&Marc(&record)), Vec::new()))
}

/// The time periods of the Work (`045`) and the numbers of national bibliographic agencies
/// of the Instance (`016`) of a stored source record, for records stored before the model
/// read them (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_periods_and_numbers(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    Some((temporal::of_work(&marc), national::of_instance(&marc)))
}

/// The cancelled and wrong numbers of the Instance (`020 $z`, `022 $y` and `$z`) of a stored
/// source record, for records stored before the model read them
/// (docs/specs/catalog/cancelled-numbers.md, item 4). The Work gets none.
#[must_use]
pub fn source_cancelled(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), cancelled::of_instance(&Marc(&record))))
}

/// The forms of the Work (`380`) of a stored source record, for records stored before the
/// model read them (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_forms(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((form::of_work(&Marc(&record)), Vec::new()))
}

/// The description conventions Leader/18 of a stored source record names, for records
/// stored before the model read them (bibframe-completo.md, item 29, part 5f).
#[must_use]
pub fn source_leader_conventions(source: &[u8]) -> Option<Statement> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    admin::leader_conventions(&Marc(&record))
}

/// Whether a stored source record hides its Instance from the OPAC (`942 $n`), for
/// records stored before the model kept it (docs/specs/catalog/opac-visibility.md).
#[must_use]
pub fn source_opac_hidden(source: &[u8]) -> bool {
    RecordRef::parse(source, &Limits::default()).is_ok_and(|parsed| {
        let record = Record::from_ref(&parsed);
        instance::map(&Marc(&record)).opac_hidden
    })
}

/// A record the export wrote as `MARCXML`, read back without Items, for the Instances
/// deleted before the store kept images (docs/specs/catalog/record-bin.md, item 62), with
/// what it says of where its titles start. `None` when it is not MARC the model can hold.
#[must_use]
pub fn exported_record(marcxml: &str) -> Option<(NewRecord, SourceTitles)> {
    let record = MarcXmlReader::new(marcxml.as_bytes(), XmlLimits::default())
        .next()?
        .ok()?;
    let mut read = marc_to_bibframe(&record, None).ok()?;
    read.items = Vec::new().into();
    Some((read, SourceTitles::of_record(&Marc(&record))))
}

/// Whether a record kept as `MARCXML` hides its Instance from the OPAC (`942 $n`), for the
/// Instances deleted before the store kept it (docs/specs/catalog/record-bin.md, item 6).
#[must_use]
pub fn marcxml_opac_hidden(marcxml: &str) -> bool {
    MarcXmlReader::new(marcxml.as_bytes(), XmlLimits::default())
        .next()
        .is_some_and(|read| read.is_ok_and(|record| instance::map(&Marc(&record)).opac_hidden))
}

/// The physical details, dimensions and accompanying material of a stored source record,
/// for records stored before the model had them (bibframe-completo.md, item 29, part 5e).
/// The Work gets none.
#[must_use]
pub fn source_physical(source: &[u8]) -> Option<(Vec<Statement>, Vec<Statement>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    Some((Vec::new(), physical::of_instance(&Marc(&record))))
}

/// The extent of a stored source record as it was mapped before part 5e (`$a $b $c`) and
/// as it is now (`$a $f $g`), in that order.
#[must_use]
pub fn source_extent(source: &[u8]) -> Option<(Option<String>, Option<String>)> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let field = Marc(&record).first(b"300")?;
    Some((physical::former_extent(field), physical::extent(field)))
}

/// The place and the publisher of a stored source record as they were mapped before part
/// 5c (the first `$a` and `$b`) and as they are now (every `$a` and `$b`), in that order.
#[must_use]
pub fn source_publication(source: &[u8]) -> Option<[(Option<String>, Option<String>); 2]> {
    let parsed = RecordRef::parse(source, &Limits::default()).ok()?;
    let record = Record::from_ref(&parsed);
    let marc = Marc(&record);
    let now = instance::map(&marc);
    let field = instance::publication(&marc)?;
    Some([
        (field.text(b'a'), now.place),
        (field.text(b'b'), now.publisher),
    ])
}

/// The Koha item type of a record: `942 $c`, or else the `$y` of its first `952`. Only
/// the edge translation of types reads it (bibframe-completo.md, item 23e).
#[must_use]
pub fn koha_record_type(record: &Record) -> Option<String> {
    let marc = Marc(record);
    marc.first(b"942")
        .and_then(|field| field.raw(b'c'))
        .or_else(|| marc.data(b"952").find_map(|field| field.raw(b'y')))
}

/// Maps one MARC21 record, already in UTF-8, to a Work, its Instance and its Items.
///
/// `source` is the record as it arrived, kept byte for byte in `source_records`. The model
/// takes the text with each accent and its letter in one character ([`Record::composed`]),
/// whatever the file, the server or the character set it came from.
///
/// # Errors
///
/// When the record lacks what the model requires: see [`MappingError`].
pub fn marc_to_bibframe(
    record: &Record,
    source: Option<Vec<u8>>,
) -> Result<NewRecord, MappingError> {
    let record = &*record.composed();
    let marc = Marc(record);
    let work = work::map(&marc)?;
    let mut instance = instance::map(&marc);
    instance.description = description::instance(&marc);
    let items = items::map(&marc)?;
    let titles = SourceTitles::of_record(&marc);
    instance.nonsort = TitleCounts {
        work: titles.of(&work.title),
        hub: work.hub.as_deref().and_then(|title| titles.of_hub(title)),
        instance: titles.of(&instance.title),
    };
    Ok(NewRecord {
        work_title: work.title,
        work_description: description::work(&marc),
        hub: work.hub.map(HubLink::Titled),
        relations: Vec::new(),
        classification: work.classification,
        classification_scheme: work.classification_scheme,
        summary: work.summary,
        audience: work.audience,
        languages: work.languages,
        contributions: work.contributions,
        subjects: work.subjects,
        instance,
        items: items.into(),
        source,
    })
}

/// The note `field` holds, as the import reads it; `None` for a field that is not one of the
/// notes the record keeps with who may read them.
pub(crate) fn note_in(field: &Field) -> Option<NewNote> {
    let Field::Data {
        tag,
        indicators,
        subfields,
    } = field
    else {
        return None;
    };
    let field = DataField {
        indicators: *indicators,
        subfields,
    };
    instance::note_of(*tag.as_bytes(), field)
}

/// Read helpers over a record.
struct Marc<'a>(&'a Record);

/// One data field: indicators and subfields.
#[derive(Clone, Copy)]
struct DataField<'a> {
    indicators: [u8; 2],
    subfields: &'a [Subfield],
}

impl<'a> Marc<'a> {
    fn leader_byte(&self, position: usize) -> u8 {
        self.0.leader.get(position).copied().unwrap_or(b' ')
    }

    fn control(&self, tag: [u8; 3]) -> Option<&'a [u8]> {
        self.0.fields.iter().find_map(|field| match field {
            Field::Control { tag: t, value } if *t.as_bytes() == tag => Some(value.as_slice()),
            _ => None,
        })
    }

    fn data(&self, tag: &'a [u8; 3]) -> impl Iterator<Item = DataField<'a>> + 'a {
        self.0.fields.iter().filter_map(move |field| match field {
            Field::Data {
                tag: t,
                indicators,
                subfields,
            } if t.as_bytes() == tag => Some(DataField {
                indicators: *indicators,
                subfields,
            }),
            _ => None,
        })
    }

    /// Data fields whose tag is in `tags`, in record order, with their tag.
    fn data_in(
        &self,
        tags: &'a [&'a [u8; 3]],
    ) -> impl Iterator<Item = (&'a [u8; 3], DataField<'a>)> + 'a {
        self.0.fields.iter().filter_map(move |field| match field {
            Field::Data {
                tag,
                indicators,
                subfields,
            } => tags
                .iter()
                .find(|wanted| **wanted == tag.as_bytes())
                .map(|wanted| {
                    (
                        *wanted,
                        DataField {
                            indicators: *indicators,
                            subfields,
                        },
                    )
                }),
            Field::Control { .. } => None,
        })
    }

    fn first(&self, tag: &'a [u8; 3]) -> Option<DataField<'a>> {
        self.data(tag).next()
    }

    /// The cleaned first `$code` of the first `tag` field.
    fn first_text(&self, tag: &'a [u8; 3], code: u8) -> Option<String> {
        self.first(tag).and_then(|field| field.text(code))
    }
}

impl<'a> DataField<'a> {
    fn values(self, code: u8) -> impl Iterator<Item = &'a [u8]> {
        self.subfields
            .iter()
            .filter(move |subfield| subfield.code == code)
            .map(|subfield| subfield.value.as_slice())
    }

    /// The cleaned first `$code`, if any.
    fn text(self, code: u8) -> Option<String> {
        self.values(code).find_map(text::clean)
    }

    /// The first `$code` exactly as written, trimmed of spaces.
    fn raw(self, code: u8) -> Option<String> {
        self.values(code).find_map(text::trimmed)
    }

    /// Trimmed values of the listed codes, in field order, joined by a space, punctuation kept.
    fn raw_joined(self, codes: &[u8]) -> Option<String> {
        let parts: Vec<String> = self
            .subfields
            .iter()
            .filter(|subfield| codes.contains(&subfield.code))
            .filter_map(|subfield| text::trimmed(&subfield.value))
            .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// Cleaned values of the listed codes, in field order, joined by `separator`.
    fn joined(self, codes: &[u8], separator: &str) -> Option<String> {
        let parts: Vec<String> = self
            .subfields
            .iter()
            .filter(|subfield| codes.contains(&subfield.code))
            .filter_map(|subfield| text::clean(&subfield.value))
            .collect();
        (!parts.is_empty()).then(|| parts.join(separator))
    }
}
