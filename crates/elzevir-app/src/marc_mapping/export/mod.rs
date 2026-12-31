// SPDX-License-Identifier: GPL-3.0-or-later
//! `bibframe_to_marc`: the model back to MARC21 (docs/specs/catalog/marc21-mapping.md, §7).
//!
//! The original record is the starting point. Only the parts of the model that differ from
//! what the original maps to are rewritten, and a rewritten list reuses every original field
//! whose mapping did not change. An unedited record therefore comes back byte for byte.

use elzevir_domain::catalog::{
    AgentKind, AuthorityLinkKind, IdentifierKind, NoteKind, SubjectKind,
};
use elzevir_domain::initial_articles::skipped;
use elzevir_domain::statement::{Description, Value};
use elzevir_marc::{Field, Record, Subfield, Tag};
use std::borrow::Cow;

use super::instance::{IDENTIFIER_TAGS, NOTE_TAGS, OCLC_PREFIX, identifier_of, note_of, tidy};
use super::items::{defaults, item_of};
use super::work::{
    ALL_SUBJECT_TAGS, CONTRIBUTION_TAGS, LOCAL_SOURCE, contribution_of, name_part_code,
    subjects_in, uncontrolled_indicator,
};
use super::{DataField, Marc, marc_to_bibframe, responsibility};
use crate::catalog::{
    AuthorityLink, HubLink, ItemData, NamePart, NewContribution, NewIdentifier, NewNote, NewRecord,
    NewSubject,
};
use crate::listing::{hub_nonsort, sort_key};

mod admin;
mod authority;
mod books;
mod cancelled;
mod classification;
mod coded;
mod content;
mod described;
mod dissertation;
mod fields;
mod fixed;
mod form;
mod hosts;
mod links;
mod locators;
mod national;
mod notes;
mod numbering;
mod physical;
mod provision;
mod relations;
mod renamed;
mod summaries;
mod temporal;
mod titles;

pub use authority::authority_to_marc;
use fields::{
    data_field, first_index, insert_in_tag_order, set_008, set_indicator, set_subfield,
    set_subfield_where,
};

/// Writes a model record as MARC21, starting from `original` when there is one.
///
/// Hubs as records of their own are not written in this version (spec §6).
#[must_use]
pub fn bibframe_to_marc(model: &NewRecord, original: Option<&Record>) -> Record {
    let before = original.and_then(|record| marc_to_bibframe(record, None).ok());
    let mut out = original.cloned().unwrap_or_else(|| Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: Vec::new(),
    });
    let changed = |part: &dyn Fn(&NewRecord) -> bool| before.as_ref().is_none_or(|b| !part(b));
    if changed(&|b| b.work_description.classes == model.work_description.classes) {
        set_leader_type(&mut out, &model.work_description.classes);
    }
    if changed(&|b| level_said(b) == level_said(model)) {
        set_leader_level(&mut out, model);
    }
    if changed(&|b| b.instance.description.classes == model.instance.description.classes) {
        set_electronic(&mut out, &model.instance.description.classes);
    }
    if changed(&|b| b.instance.opac_hidden == model.instance.opac_hidden) {
        set_opac_hidden(&mut out, model.instance.opac_hidden);
    }
    coded::write(
        &mut out,
        &model.work_description,
        &model.instance.description,
        before
            .as_ref()
            .map(|b| (&b.work_description, &b.instance.description)),
    );
    for group in [
        &titles::TITLES,
        &notes::NOTES,
        &dissertation::THESES,
        &relations::RELATIONS,
        &locators::LOCATORS,
        &national::NATIONAL,
        &form::FORMS,
    ] {
        described::write(
            &mut out,
            group,
            &model.work_description,
            &model.instance.description,
            before
                .as_ref()
                .map(|b| (&b.work_description, &b.instance.description)),
        );
    }
    write_titles(&mut out, model, before.as_ref());
    summaries::write(
        &mut out,
        model.summary.as_deref(),
        &model.work_description,
        before.as_ref().map(|before| &before.work_description),
    );
    write_publication(&mut out, model, before.as_ref());
    provision::write(
        &mut out,
        &model.instance.description,
        before.as_ref().map(|b| &b.instance.description),
    );
    numbering::write(
        &mut out,
        &model.instance.description,
        before.as_ref().map(|b| &b.instance.description),
    );
    hosts::write(
        &mut out,
        &model.instance.description,
        before.as_ref().map(|b| &b.instance.description),
    );
    write_lists(&mut out, model, before.as_ref());
    cancelled::write(
        &mut out,
        &model.instance.description,
        before.as_ref().map(|b| &b.instance.description),
    );
    content::write(&mut out, &model.work_description);
    temporal::write(&mut out, &model.work_description);
    physical::write(&mut out, &model.instance.description);
    admin::write(&mut out, &model.instance.description);
    books::write(
        &mut out,
        &model.work_description,
        before.as_ref().map(|b| &b.work_description),
    );
    fixed::write(
        &mut out,
        &model.work_description,
        &model.instance.description,
        before
            .as_ref()
            .map(|b| (&b.work_description, &b.instance.description)),
    );
    out
}

/// Koha's `942 $n`, the reverse of the import: `1` when hidden; when shown, `0` only where
/// the record already has the subfield, so that a record that never had it gains none.
fn set_opac_hidden(out: &mut Record, hidden: bool) {
    let has_subfield = first_index(out, *b"942")
        .and_then(|index| out.fields.get(index))
        .is_some_and(|field| match field {
            Field::Data { subfields, .. } => subfields.iter().any(|subfield| subfield.code == b'n'),
            Field::Control { .. } => false,
        });
    if hidden || has_subfield {
        set_subfield(
            out,
            *b"942",
            *b"  ",
            b'n',
            Some(if hidden { "1" } else { "0" }),
        );
    }
}

/// Leader/06 from the Work's classes, the reverse of the import (bibframe-
/// completo.md, item 10j). A position no class speaks for keeps its byte.
fn set_leader_type(out: &mut Record, classes: &[String]) {
    let has = |class: &str| classes.iter().any(|name| name == class);
    let manuscript = has("Manuscript");
    let record_type = classes.iter().find_map(|class| match class.as_str() {
        "Text" if manuscript => Some(b't'),
        "Text" => Some(b'a'),
        "NotatedMusic" if manuscript => Some(b'd'),
        "NotatedMusic" => Some(b'c'),
        "Cartography" if manuscript => Some(b'f'),
        "Cartography" => Some(b'e'),
        "MovingImage" => Some(b'g'),
        "NonMusicAudio" => Some(b'i'),
        "MusicAudio" | "Audio" => Some(b'j'),
        "StillImage" => Some(b'k'),
        "Multimedia" | "Kit" => Some(b'm'),
        "MixedMaterial" => Some(b'p'),
        "Object" => Some(b'r'),
        _ => None,
    });
    if let (Some(slot), Some(byte)) = (out.leader.get_mut(6), record_type) {
        *slot = byte;
    }
}

/// What Leader/07 is written from: the Work's class of level, and whether the Instance
/// names what it is in (`773`).
fn level_said(record: &NewRecord) -> (Option<&str>, bool) {
    let level = record
        .work_description
        .classes
        .iter()
        .map(String::as_str)
        .find(|class| {
            matches!(
                *class,
                "Monograph" | "Serial" | "Collection" | "Integrating"
            )
        });
    let in_host = (record.instance.description.statements.iter())
        .any(|statement| crate::hosts::described_host(statement).is_some());
    (level, in_host)
}

/// Whether an Instance that names its host is a part with nothing of its own, such as an
/// article or a chapter: a volume of a set has Items or an ISBN.
fn is_component(record: &NewRecord) -> bool {
    record.items.is_empty()
        && !(record.instance.identifiers.iter()).any(|id| id.kind == IdentifierKind::Isbn)
}

/// Leader/07, the reverse of the import (marc21-mapping.md, §1.1): `a` and `b` are the parts
/// of a book and of a serial. A level no class speaks for keeps its byte.
fn set_leader_level(out: &mut Record, model: &NewRecord) {
    let (level, in_host) = level_said(model);
    let was_part = matches!(out.leader.get(7), Some(b'a' | b'b'));
    let byte = match (level, in_host && (was_part || is_component(model))) {
        (None, false) => return,
        (Some("Serial"), true) => b'b',
        (Some("Serial"), false) => b's',
        (Some("Collection"), _) => b'c',
        (Some("Integrating"), _) => b'i',
        (_, true) => b'a',
        (Some(_), false) => b'm',
    };
    if let Some(slot) = out.leader.get_mut(7) {
        *slot = byte;
    }
}

/// An electronic Instance gets a `007` for a remote electronic resource when it has none.
fn set_electronic(out: &mut Record, classes: &[String]) {
    let has_007 = out.fields.iter().any(|f| f.tag().as_bytes() == b"007");
    if classes.iter().any(|class| class == "Electronic") && !has_007 {
        insert_in_tag_order(
            out,
            vec![Field::Control {
                tag: Tag::new(*b"007"),
                value: b"cr".to_vec(),
            }],
        );
    }
}

fn write_titles(out: &mut Record, model: &NewRecord, before: Option<&NewRecord>) {
    let instance = &model.instance;
    let statement = responsibility::of_description(&instance.description);
    if before.is_none_or(|b| {
        b.instance.title != instance.title
            || responsibility::of_description(&b.instance.description) != statement
            || title_added(b) != title_added(model)
            || counted_again(b, model)
    }) {
        write_245(out, model, before, &statement);
    }
    // The uniform title (`130`, else `240`) is the Hub's title: a Work of a Hub keeps its
    // own title in the model, and the Hub comes back on import (marc21-mapping.md, §1.5).
    let hub_title = |record: &NewRecord| match &record.hub {
        Some(HubLink::Titled(title)) => Some(title.clone()),
        _ => None,
    };
    // A Work taken out of its Hub into a series (series.md, item 10) drops the uniform
    // title that named the Hub, language included; a `240` comes back below only for a
    // Work title of its own. Records stored before Hubs came from `240` have no Hub either,
    // so the new series relation is what tells the two apart.
    let left_hub = model.hub.is_none()
        && before.is_some_and(|b| {
            b.hub.is_some()
                && series_count(&model.work_description) > series_count(&b.work_description)
        });
    if left_hub {
        out.fields
            .retain(|field| !matches!(field.tag().as_bytes(), b"130" | b"240"));
    }
    let uniform = match (&model.hub, hub_title(model)) {
        (_, Some(title)) => before
            .is_none_or(|b| hub_title(b).as_ref() != Some(&title))
            .then_some(title),
        // A stored Hub keeps the uniform title the record already has.
        (Some(_), None) => None,
        (None, None) if left_hub => {
            let main_title = instance.title.split(" : ").next().unwrap_or_default();
            let own = sort_key(&model.work_title);
            (own != sort_key(&instance.title) && own != sort_key(main_title))
                .then(|| model.work_title.clone())
        }
        (None, None) => {
            let main_title = instance.title.split(" : ").next().unwrap_or_default();
            (before.is_none_or(|b| b.work_title != model.work_title)
                && (first_index(out, *b"240").is_some() || model.work_title != main_title))
                .then(|| model.work_title.clone())
        }
    };
    if let Some(uniform) = uniform {
        let main_entry = model.contributions.iter().any(|c| c.primary);
        let tag = if first_index(out, *b"130").is_some() {
            *b"130"
        } else if first_index(out, *b"240").is_some() || main_entry {
            *b"240"
        } else {
            *b"130"
        };
        let said = hub_nonsort(
            &uniform,
            model.instance.nonsort.hub,
            &model.work_title,
            &model.languages,
        );
        let ignored = nonfiling::<&str>(&uniform, said, &[]);
        // `130`: second indicator blank; `240`: printed.
        let (indicators, at) = if tag == *b"130" {
            ([ignored, b' '], 0)
        } else {
            ([b'1', ignored], 1)
        };
        set_subfield(out, tag, indicators, b'a', Some(&uniform));
        set_indicator(out, tag, at, ignored);
    }
    let scalar =
        |part: fn(&NewRecord) -> &Option<String>| before.is_none_or(|b| part(b) != part(model));
    if scalar(|r| &r.instance.edition) {
        set_subfield(out, *b"250", *b"  ", b'a', instance.edition.as_deref());
    }
    if scalar(|r| &r.summary) {
        let summary = (b'a', model.summary.as_deref());
        // Content advice is a note (`export::notes`).
        set_subfield_where(out, *b"520", *b"  ", summary, |of| of[0] != b'4');
    }
    if scalar(|r| &r.audience) {
        set_subfield(out, *b"521", *b"  ", b'a', model.audience.as_deref());
    }
    if scalar(|r| &r.instance.extent) {
        set_subfield(out, *b"300", *b"  ", b'a', instance.extent.as_deref());
        // The extent is `$a $f $g`; `$b`, `$c` and `$e` are statements.
        set_subfield(out, *b"300", *b"  ", b'f', None);
        set_subfield(out, *b"300", *b"  ", b'g', None);
    }
    if scalar(|r| &r.instance.series) {
        let (name, number) = match instance
            .series
            .as_deref()
            .map(|s| s.rsplit_once(" ; ").unwrap_or((s, "")))
        {
            Some((name, number)) => (Some(name), (!number.is_empty()).then_some(number)),
            None => (None, None),
        };
        set_subfield(out, *b"490", *b"0 ", b'a', name);
        set_subfield(out, *b"490", *b"0 ", b'v', number);
    }
    classification::write(out, model, before);
}

/// How many series the Work is in (`relation` of relationship `series`).
fn series_count(work: &Description) -> usize {
    work.statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .filter(|statement| match &statement.value {
            Value::Resource(relation) => relation.statements.iter().any(|part| {
                part.property == "relationship"
                    && matches!(&part.value, Value::Concept { scheme, code }
                        if scheme == "relationship" && code == "series")
            }),
            _ => false,
        })
        .count()
}

/// The `245` with the ISBD punctuation of the LC way back: ` :` before the subtitle, ` /`
/// before the statement of responsibility and a period at the end of `$b` or `$c`. The
/// first indicator says whether the title is an added entry: it is when the Work has a main
/// entry or a preferred title of its own; the second is the characters to ignore
/// (title-order.md, item 13). Exporting from a stored source keeps its `245`, changes the
/// first indicator only when the main entry came or went, and the second only when the
/// title or its count did.
fn write_245(out: &mut Record, model: &NewRecord, before: Option<&NewRecord>, statements: &[&str]) {
    let statement = statements.first();
    let title = model.instance.title.as_str();
    let (main, rest) = match title.split_once(" : ") {
        Some((main, rest)) => (main, Some(rest)),
        None => (title, None),
    };
    let added = title_added(model);
    let ignored = nonfiling(title, model.instance.nonsort.instance, &model.languages);
    let indicators = [if added { b'1' } else { b'0' }, ignored];
    let main = match (rest, statement) {
        (Some(_), _) => format!("{main} :"),
        (None, Some(_)) => format!("{main} /"),
        (None, None) => main.to_owned(),
    };
    let rest = rest.map(|rest| match statement {
        Some(_) => format!("{rest} /"),
        None => closed(rest),
    });
    if let Some(previous) = before
        && let Some(index) = first_index(out, *b"245")
        && let Some(Field::Data {
            subfields,
            indicators: kept,
            ..
        }) = out.fields.get_mut(index)
    {
        // The source's indicator stays unless the main entry came or went (authorities.md,
        // item 26): a record catalogued without a `1XX` has its title as main entry.
        if title_added(previous) != added {
            kept[0] = indicators[0];
        }
        if counted_again(previous, model) {
            kept[1] = ignored;
        }
        let (old_main, old_rest) = previous
            .instance
            .title
            .split_once(" : ")
            .map_or((previous.instance.title.as_str(), None), |(a, b)| {
                (a, Some(b))
            });
        let (new_main, new_rest) = title
            .split_once(" : ")
            .map_or((title, None), |(a, b)| (a, Some(b)));
        if old_main != new_main {
            // The display title includes subsequent $n/$p and repeated $a. Leave those
            // occurrences in place when the main title is edited in the catalog.
            let suffix = subfields
                .iter()
                .filter(|s| b"anp".contains(&s.code))
                .skip(1)
                .filter_map(|s| super::text::clean(&s.value))
                .collect::<Vec<_>>()
                .join(" ");
            let value = new_main
                .strip_suffix(&format!(" {suffix}"))
                .unwrap_or(new_main);
            edit_first(subfields, b'a', Some(value));
        }
        if old_rest != new_rest {
            edit_first(subfields, b'b', rest.as_deref());
        }
        let prior = responsibility::of_description(&previous.instance.description);
        if prior != statements {
            edit_responsibilities(subfields, &prior, statements);
        }
        return;
    }
    set_subfield(out, *b"245", indicators, b'a', Some(&main));
    set_subfield(out, *b"245", indicators, b'b', rest.as_deref());
    if let Some(index) = first_index(out, *b"245")
        && let Some(Field::Data { subfields, .. }) = out.fields.get_mut(index)
    {
        edit_responsibilities(subfields, &[], statements);
    }
}

/// The digit that says how many characters of `title` a list ignores. An indicator holds
/// one digit: a longer article, which no list has, is written as none.
fn nonfiling<L: AsRef<str>>(title: &str, said: Option<u8>, languages: &[L]) -> u8 {
    skipped(title, said, languages)
        .filter(|count| *count <= 9)
        .map_or(b'0', |count| b'0' + count)
}

/// Whether the characters to ignore of the Instance's title are to be written again: the
/// main title is another, or somebody said another count.
fn counted_again(before: &NewRecord, model: &NewRecord) -> bool {
    let main = |record: &NewRecord| {
        let title = record.instance.title.as_str();
        title
            .split_once(" : ")
            .map_or(title, |(main, _)| main)
            .to_owned()
    };
    let said = model.instance.nonsort.instance;
    main(before) != main(model) || (said.is_some() && said != before.instance.nonsort.instance)
}

/// Whether the `245` is an added entry: the Work has a main entry, or a preferred title
/// other than the Instance's main title (up to ` : `).
fn title_added(record: &NewRecord) -> bool {
    let title = record.instance.title.as_str();
    let main = title.split_once(" : ").map_or(title, |(main, _)| main);
    record.contributions.iter().any(|c| c.primary) || record.work_title != main
}

fn edit_responsibilities(fields: &mut Vec<Subfield>, prior: &[&str], edited: &[&str]) {
    let mut values = edited.iter();
    let mut old = prior.iter();
    fields.retain_mut(|s| {
        if s.code != b'c' {
            return true;
        }
        let Some(value) = values.next() else {
            return false;
        };
        if old.next() != Some(value) {
            s.value = closed(value).into_bytes();
        }
        true
    });
    fields.extend(values.map(|value| Subfield {
        code: b'c',
        value: closed(value).into_bytes(),
    }));
}

fn edit_first(subfields: &mut Vec<Subfield>, code: u8, value: Option<&str>) {
    let at = subfields.iter().position(|s| s.code == code);
    match (at, value) {
        (Some(i), Some(text)) => {
            if let Some(s) = subfields.get_mut(i) {
                s.value = text.as_bytes().to_vec();
            }
        }
        (Some(i), None) => {
            subfields.remove(i);
        }
        (None, Some(text)) => subfields.push(Subfield {
            code,
            value: text.as_bytes().to_vec(),
        }),
        (None, None) => {}
    }
}

/// The ISBD punctuation of the publication area, as the LC way back writes it: ` ;`
/// between places, ` :` before a publisher, `,` before the date and a period at the end.
fn with_publication_punctuation(subfields: Vec<(u8, String)>) -> Vec<(u8, String)> {
    let next_codes: Vec<Option<u8>> = subfields
        .iter()
        .skip(1)
        .map(|(code, _)| Some(*code))
        .chain([None])
        .collect();
    subfields
        .into_iter()
        .zip(next_codes)
        .map(|((code, value), next)| {
            let value = match next {
                Some(b'a') => format!("{value} ;"),
                Some(b'b') => format!("{value} :"),
                Some(_) => format!("{value},"),
                None => closed(&value),
            };
            (code, value)
        })
        .collect()
}

/// `text` ending with a period, unless it already ends with one.
fn closed(text: &str) -> String {
    if text.ends_with('.') {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

fn write_publication(out: &mut Record, model: &NewRecord, before: Option<&NewRecord>) {
    let instance = &model.instance;
    let parts = |r: &NewRecord| {
        (
            r.instance.place.clone(),
            r.instance.publisher.clone(),
            r.instance.date.clone(),
        )
    };
    if before.is_some_and(|b| parts(b) == parts(model)) {
        return;
    }
    // Several places and publishers were joined as ISBD does; each goes back to its own
    // subfield, in the order `$a`, `$b`, `$c`, before the subfields the model does not hold.
    let split = |text: &Option<String>, separator: &str| -> Vec<String> {
        text.as_deref()
            .map(|t| t.split(separator).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let mut wanted: Vec<(u8, String)> = Vec::new();
    wanted.extend(split(&instance.place, " ; ").into_iter().map(|v| (b'a', v)));
    wanted.extend(
        split(&instance.publisher, " : ")
            .into_iter()
            .map(|v| (b'b', v)),
    );
    wanted.extend(instance.date.iter().map(|v| (b'c', v.clone())));
    let wanted = with_publication_punctuation(wanted);
    let index = out
        .fields
        .iter()
        .position(|f| {
            matches!(f, Field::Data { tag, indicators, .. }
                if tag.as_bytes() == b"264" && indicators[1] == b'1')
        })
        .or_else(|| first_index(out, *b"260"));
    let Some(index) = index else {
        if !wanted.is_empty() {
            let subfields: Vec<(u8, &str)> = wanted.iter().map(|(c, v)| (*c, v.as_str())).collect();
            // AACR 2 publishes in `260`; RDA, and the LC way back, in `264`.
            let field = if admin::description_follows(&instance.description, "aacr") {
                data_field(*b"260", *b"  ", &subfields)
            } else {
                data_field(*b"264", *b" 1", &subfields)
            };
            insert_in_tag_order(out, vec![field]);
        }
        return;
    };
    let Some(Field::Data { subfields, .. }) = out.fields.get_mut(index) else {
        return;
    };
    let kept: Vec<Subfield> = subfields
        .iter()
        .filter(|s| !matches!(s.code, b'a' | b'b' | b'c'))
        .cloned()
        .collect();
    *subfields = wanted
        .into_iter()
        .map(|(code, value)| Subfield {
            code,
            value: value.into_bytes(),
        })
        .chain(kept)
        .collect();
    if subfields.is_empty() {
        out.fields.remove(index);
    }
}

fn write_lists(out: &mut Record, model: &NewRecord, before: Option<&NewRecord>) {
    if before.is_none_or(|b| b.languages != model.languages) {
        write_languages(out, &model.languages);
    }
    if before.is_none_or(|b| b.contributions != model.contributions) {
        let current = mapped_many(out, &CONTRIBUTION_TAGS, |tag, field| {
            contribution_of(tag, field).into_iter().collect()
        });
        renamed::rebuild(
            out,
            &current,
            &model.contributions,
            contribution_field,
            renamed::contribution,
        );
    }
    if before.is_none_or(|b| b.subjects != model.subjects) {
        let current = mapped_many(out, &ALL_SUBJECT_TAGS, subjects_in);
        renamed::rebuild(
            out,
            &current,
            &model.subjects,
            subject_field,
            renamed::subject,
        );
    }
    // A record stored with the punctuation before the price is the same number.
    let identifiers: Vec<NewIdentifier> = model.instance.identifiers.iter().map(tidy).collect();
    if before.is_none_or(|b| b.instance.identifiers != identifiers) {
        let current = mapped(out, &IDENTIFIER_TAGS, |tag, field| {
            identifier_of(tag, field)
        });
        rebuild(out, &current, &identifiers, identifier_field, |_, _| None);
    }
    if before.is_none_or(|b| b.instance.notes != model.instance.notes) {
        let current = mapped(out, &NOTE_TAGS, note_of);
        rebuild(out, &current, &model.instance.notes, note_field, |_, _| {
            None
        });
    }
    if before.is_none_or(|b| b.items != model.items) {
        let defaults = defaults(&Marc(out));
        let mut position = 0;
        let current = mapped(out, &[b"952"], |_, field| {
            let item = item_of(position, field, &defaults).ok();
            position += 1;
            item
        });
        rebuild(
            out,
            &current,
            model.items.marc(),
            |item| item_field(item, None),
            |item, current| {
                // A changed Item keeps the subfields Koha maintains (`$9`, `$6`...) of the
                // original field with the same barcode.
                item.barcode.as_ref().and_then(|barcode| {
                    current
                        .iter()
                        .find(|(_, original, _)| original.barcode.as_ref() == Some(barcode))
                        .map(|(_, _, field)| item_field(item, Some(field)))
                })
            },
        );
    }
}

/// The languages of the Work to `008/35-37` and `041 $a`.
fn write_languages(out: &mut Record, languages: &[String]) {
    let first = first_index(out, *b"041");
    let kept: Vec<Subfield> = first
        .and_then(|index| match out.fields.get(index) {
            Some(Field::Data { subfields, .. }) => Some(
                subfields
                    .iter()
                    .filter(|s| s.code != b'a')
                    .cloned()
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();
    out.fields.retain(|field| field.tag().as_bytes() != b"041");
    // `008/35-37` holds the first language, which a three-letter code fills.
    let first_code = languages
        .first()
        .filter(|code| code.len() == 3)
        .map_or("   ", String::as_str);
    if !languages.is_empty() || first_index(out, *b"008").is_some() {
        set_008(out, 35, first_code.as_bytes());
    }
    // As the LC way back, `041` is written only for more than one language; a single one
    // is already in `008`. Other subfields of the field (the language of the original...)
    // keep it.
    if languages.len() < 2 && kept.is_empty() {
        return;
    }
    let mut subfields: Vec<Subfield> = languages
        .iter()
        .map(|code| Subfield {
            code: b'a',
            value: code.as_bytes().to_vec(),
        })
        .collect();
    subfields.extend(kept);
    let field = Field::Data {
        tag: Tag::new(*b"041"),
        indicators: *b"0 ",
        subfields,
    };
    match first {
        Some(index) if index <= out.fields.len() => out.fields.insert(index, field),
        _ => insert_in_tag_order(out, vec![field]),
    }
}

/// The fields with one of `tags` that map to a value, with their index and a copy.
fn mapped<T>(
    out: &Record,
    tags: &[&[u8; 3]],
    mut map: impl FnMut([u8; 3], DataField<'_>) -> Option<T>,
) -> Vec<(usize, T, Field)> {
    out.fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            let Field::Data {
                tag,
                indicators,
                subfields,
            } = field
            else {
                return None;
            };
            if !tags.contains(&tag.as_bytes()) {
                return None;
            }
            map(
                *tag.as_bytes(),
                DataField {
                    indicators: *indicators,
                    subfields,
                },
            )
            .map(|value| (index, value, field.clone()))
        })
        .collect()
}

/// Replaces the mapped fields with one field per wanted value: an unchanged original field
/// when one maps to exactly that value, else `changed` (from a related original), else `new`.
fn rebuild<T: PartialEq>(
    out: &mut Record,
    current: &[(usize, T, Field)],
    wanted: &[T],
    new: impl Fn(&T) -> Field,
    changed: impl Fn(&T, &[(usize, T, Field)]) -> Option<Field>,
) {
    let mut used = vec![false; current.len()];
    let fields: Vec<Field> = wanted
        .iter()
        .map(|value| {
            let reusable = current
                .iter()
                .zip(used.iter_mut())
                .find(|((_, original, _), used)| !**used && original == value);
            match reusable {
                Some(((_, _, field), used)) => {
                    *used = true;
                    field.clone()
                }
                None => changed(value, current).unwrap_or_else(|| new(value)),
            }
        })
        .collect();
    let indexes: Vec<usize> = current.iter().map(|(index, _, _)| *index).collect();
    replace_fields(out, &indexes, fields);
}

/// Removes the fields at `indexes`, in ascending order, and puts `fields` where the first
/// of them was, or in tag order when there was none.
fn replace_fields(out: &mut Record, indexes: &[usize], fields: Vec<Field>) {
    let insert_at = indexes.first().copied();
    for index in indexes.iter().rev() {
        if *index < out.fields.len() {
            out.fields.remove(*index);
        }
    }
    match insert_at {
        Some(index) if index <= out.fields.len() => {
            out.fields.splice(index..index, fields);
        }
        _ => insert_in_tag_order(out, fields),
    }
}

/// The fields of `tags` with the values each maps to, for a list where one field can give
/// several values (a `653` gives one subject per `$a`); a field that gives none is left
/// alone.
fn mapped_many<T>(
    out: &Record,
    tags: &[&[u8; 3]],
    mut map: impl FnMut([u8; 3], DataField<'_>) -> Vec<T>,
) -> Vec<(usize, Vec<T>, Field)> {
    mapped(out, tags, |tag, field| {
        let values = map(tag, field);
        (!values.is_empty()).then_some(values)
    })
}

fn contribution_field(contribution: &NewContribution) -> Field {
    let (main, added, first_indicator) = match contribution.kind {
        AgentKind::Person => (*b"100", *b"700", b'1'),
        AgentKind::Family => (*b"100", *b"700", b'3'),
        AgentKind::Organization => (*b"110", *b"710", b'2'),
        AgentKind::Meeting => (*b"111", *b"711", b'2'),
    };
    let tag = if contribution.primary { main } else { added };
    // `$e` the term, the identifiers, then `$4` the code, as the records write them.
    let role = contribution.role.as_deref();
    let term = contribution.role_term.as_deref();
    let code = role.filter(|role| {
        role.len() == 3
            && role.bytes().all(|b| b.is_ascii_lowercase())
            && term.is_none_or(|term| term.to_lowercase() != *role)
    });
    let term = term.or(role.filter(|_| code.is_none()));
    let mut name: Vec<(u8, Cow<'_, str>)> = name_subfields(
        contribution.kind,
        &contribution.heading,
        &contribution.name_parts,
    )
    .into_iter()
    .map(|(code, text)| (code, Cow::Borrowed(text)))
    .collect();
    // ISBD puts a comma between the name and the relator term.
    if term.is_some()
        && let Some((_, last)) = name.last_mut()
        && !last.ends_with([',', '-'])
    {
        last.to_mut().push(',');
    }
    let mut subfields: Vec<(u8, &str)> = name.iter().map(|(code, text)| (*code, &**text)).collect();
    subfields.extend(term.map(|term| (b'e', term)));
    subfields.extend(contribution.identifiers.iter().map(link_subfield));
    subfields.extend(code.map(|code| (b'4', code)));
    data_field(tag, [first_indicator, b' '], &subfields)
}

/// The heading as `$a` and a subfield for each name part, cut where the part starts; a
/// heading whose parts do not fit it goes out whole in `$a`.
fn name_subfields<'a>(kind: AgentKind, heading: &'a str, parts: &[NamePart]) -> Vec<(u8, &'a str)> {
    let mut cuts = Vec::new();
    let mut previous = 0;
    for part in parts {
        // Characters to bytes; a part outside the heading or out of order is no cut.
        let Some((at, _)) = heading.char_indices().nth(part.start) else {
            return vec![(b'a', heading)];
        };
        if at <= previous {
            return vec![(b'a', heading)];
        }
        cuts.push((at, name_part_code(kind, part.kind)));
        previous = at;
    }
    let mut subfields = Vec::new();
    let mut from = 0;
    let mut code = b'a';
    for (at, next) in cuts {
        subfields.push((code, heading.get(from..at).unwrap_or_default().trim_end()));
        from = at;
        code = next;
    }
    subfields.push((code, heading.get(from..).unwrap_or_default()));
    subfields
}

/// A link as `$0` (an authority record) or `$1` (the entity itself).
fn link_subfield(link: &AuthorityLink) -> (u8, &str) {
    let code = match link.kind {
        AuthorityLinkKind::AuthorityRecord => b'0',
        AuthorityLinkKind::RealWorldObject => b'1',
    };
    (code, link.value.as_str())
}

fn subject_field(subject: &NewSubject) -> Field {
    if subject.uncontrolled {
        return uncontrolled_field(subject);
    }
    if subject.kind == SubjectKind::Topic && subject.thesaurus.as_deref() == Some(LOCAL_SOURCE) {
        return local_field(subject);
    }
    let (tag, first_indicator) = match subject.kind {
        SubjectKind::Person => (*b"600", b'1'),
        SubjectKind::Family => (*b"600", b'3'),
        SubjectKind::Organization => (*b"610", b'2'),
        SubjectKind::Meeting => (*b"611", b'2'),
        SubjectKind::Title => (*b"630", b'0'),
        SubjectKind::Temporal => (*b"648", b' '),
        SubjectKind::Topic => (*b"650", b' '),
        SubjectKind::Place => (*b"651", b' '),
        SubjectKind::GenreForm => (*b"655", b' '),
    };
    let (second_indicator, source) = match subject.thesaurus.as_deref() {
        None => (b'4', None),
        Some("lcsh") => (b'0', None),
        Some("lcac") => (b'1', None),
        Some("mesh") => (b'2', None),
        Some("nal") => (b'3', None),
        Some("cash") => (b'5', None),
        Some("rvm") => (b'6', None),
        Some(other) => (b'7', Some(other)),
    };
    // The name cut into its parts, the subdivisions, the links, then the thesaurus.
    let mut subfields = heading_subfields(subject);
    subfields.extend(subject.identifiers.iter().map(link_subfield));
    subfields.extend(source.map(|source| (b'2', source)));
    data_field(tag, [first_indicator, second_indicator], &subfields)
}

/// A subject's heading as subfields: the name cut into its parts, then the subdivisions.
fn heading_subfields(subject: &NewSubject) -> Vec<(u8, &str)> {
    let mut subfields: Vec<(u8, &str)> = Vec::new();
    for (kind, part) in subject_parts(subject) {
        match (kind, subject.kind.agent()) {
            (Some(kind), _) => subfields.push((subdivision_code(kind), part)),
            (None, Some(agent)) => {
                subfields.extend(name_subfields(agent, part, &subject.name_parts));
            }
            (None, None) => subfields.push((b'a', part)),
        }
    }
    subfields
}

/// A local topic as `690`, both indicators blank, read back with the source `local`
/// (local-subjects.md, item 9).
fn local_field(subject: &NewSubject) -> Field {
    let mut subfields = heading_subfields(subject);
    subfields.extend(subject.identifiers.iter().map(link_subfield));
    data_field(*b"690", *b"  ", &subfields)
}

/// An uncontrolled term as `653`: no level, the second indicator by its kind, the term in
/// `$a` (local-subjects.md, item 9).
fn uncontrolled_field(subject: &NewSubject) -> Field {
    let mut subfields = vec![(b'a', subject.heading.as_str())];
    subfields.extend(subject.identifiers.iter().map(link_subfield));
    data_field(
        *b"653",
        [b' ', uncontrolled_indicator(subject.kind)],
        &subfields,
    )
}

/// The main heading (`None`) and each subdivision with its kind. The typed subdivisions are
/// the last parts of the heading; the parts before them, after the first, are topics.
fn subject_parts(subject: &NewSubject) -> Vec<(Option<SubjectKind>, &str)> {
    let parts: Vec<&str> = subject.heading.split(" -- ").collect();
    let typed = subject
        .subdivisions
        .len()
        .min(parts.len().saturating_sub(1));
    let untyped = parts.len() - typed;
    let kinds = subject
        .subdivisions
        .iter()
        .skip(subject.subdivisions.len() - typed);
    parts
        .iter()
        .take(untyped)
        .enumerate()
        .map(|(position, part)| ((position > 0).then_some(SubjectKind::Topic), *part))
        .chain(
            parts
                .iter()
                .skip(untyped)
                .zip(kinds)
                .map(|(part, kind)| (Some(*kind), *part)),
        )
        .collect()
}

/// The subfield of a subdivision: `$v` genre or form, `$y` period, `$z` place, `$x` the rest.
const fn subdivision_code(kind: SubjectKind) -> u8 {
    match kind {
        SubjectKind::GenreForm => b'v',
        SubjectKind::Temporal => b'y',
        SubjectKind::Place => b'z',
        SubjectKind::Topic
        | SubjectKind::Title
        | SubjectKind::Person
        | SubjectKind::Organization
        | SubjectKind::Meeting
        | SubjectKind::Family => b'x',
    }
}

fn identifier_field(identifier: &NewIdentifier) -> Field {
    let (tag, indicators, source) = match identifier.kind {
        IdentifierKind::Isbn => (*b"020", *b"  ", None),
        IdentifierKind::Issn => (*b"022", *b"  ", None),
        IdentifierKind::Lccn => (*b"010", *b"  ", None),
        IdentifierKind::Ean => (*b"024", *b"3 ", None),
        IdentifierKind::Ismn => (*b"024", *b"2 ", None),
        IdentifierKind::Doi => (*b"024", *b"7 ", Some("doi")),
        IdentifierKind::SystemControlNumber | IdentifierKind::OclcNumber => (*b"035", *b"  ", None),
    };
    // An OCLC number stored without its prefix (typed, or imported from a
    // sheet) gets it back, so a reader can tell it from other control numbers.
    let oclc;
    let value = if identifier.kind == IdentifierKind::OclcNumber
        && !identifier.value.trim_start().starts_with(OCLC_PREFIX)
    {
        oclc = format!("{OCLC_PREFIX}{}", identifier.value);
        oclc.as_str()
    } else {
        identifier.value.as_str()
    };
    let mut subfields = vec![(b'a', value)];
    subfields.extend(identifier.qualifier.as_deref().map(|q| (b'q', q)));
    subfields.extend(source.map(|s| (b'2', s)));
    data_field(tag, indicators, &subfields)
}

fn note_field(note: &NewNote) -> Field {
    let (tag, indicators) = match note.kind {
        NoteKind::General => (*b"500", *b"  "),
        // First indicator 0: the contents are complete.
        NoteKind::Contents => (*b"505", *b"0 "),
        NoteKind::Local => (*b"590", *b"  "),
    };
    data_field(tag, indicators, &[(b'a', note.text.as_str())])
}

/// A `952` for `item`: the mapped subfields set on `base` (or on a new field).
fn item_field(item: &ItemData, base: Option<&Field>) -> Field {
    let money = |m: Option<elzevir_domain::catalog::Money>| {
        m.map(|m| format!("{}.{:02}", m.0 / 100, m.0 % 100))
    };
    let number = |n: i64| (n != 0).then(|| n.to_string());
    let values: [(u8, Option<String>); 21] = [
        (b'0', number(item.status.withdrawn)),
        (b'1', number(item.status.lost)),
        (b'3', item.notes.parts.clone()),
        (b'4', number(item.status.damaged)),
        (b'5', number(item.status.restricted)),
        (b'7', number(item.status.not_for_loan)),
        (b'8', item.collection.clone()),
        (b'a', Some(item.home_branch.clone())),
        (b'b', Some(item.holding_branch.clone())),
        (b'c', item.location.clone()),
        (b'd', item.acquired_on.clone()),
        (b'g', money(item.price)),
        (b'i', item.inventory_number.clone()),
        (b'o', item.call_number.clone()),
        (b'p', item.barcode.clone()),
        (b't', item.copy_number.clone()),
        (b'h', item.issue_statement.clone()),
        (b'v', money(item.replacement_price)),
        (b'x', item.notes.staff.clone()),
        (b'y', Some(item.item_type.clone())),
        (b'z', item.notes.public.clone()),
    ];
    let mut record = Record {
        leader: [b' '; 24],
        fields: vec![
            base.cloned()
                .unwrap_or_else(|| data_field(*b"952", *b"  ", &[])),
        ],
    };
    for (code, value) in &values {
        let keep_zero = base.is_some() && matches!(code, b'0' | b'1' | b'4' | b'5' | b'7');
        let value = match value {
            None if keep_zero => Some("0".to_owned()),
            other => other.clone(),
        };
        set_subfield(&mut record, *b"952", *b"  ", *code, value.as_deref());
    }
    record
        .fields
        .pop()
        .unwrap_or_else(|| data_field(*b"952", *b"  ", &[]))
}
