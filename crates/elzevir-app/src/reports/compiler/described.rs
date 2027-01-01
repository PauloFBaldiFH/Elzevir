// SPDX-License-Identifier: GPL-3.0-or-later
//! What a record says of itself in its BIBFRAME classes and statements: what kind of
//! resource it is, and the notes of an Item. The rule of the kind is [`material_of`], which
//! the store lends to the database; the statement only gathers what it reads.

use elzevir_domain::item_note::STAFF_NOTE_TYPE;
use elzevir_domain::statement::{Description, Statement, Value};

use super::joins::Reached;
use crate::material::{Material, material_of};
use crate::reports::model::NoteOf;

/// The numbers of the entities in the tables of classes and statements.
const WORK: u8 = 2;
const INSTANCE: u8 = 3;
const ITEM: u8 = 4;

/// "Academic theses", of the LCGFT.
const THESES: &str = "http://id.loc.gov/authorities/genreForms/gf2014026039";

/// A rule over lists of words, each a text with spaces between them.
pub type WordRule = fn(&[&str]) -> Option<i64>;

/// Each function the database must have to say what kind of resource a record is, with its
/// name, how many lists it takes, and its rule. A list with nothing is given as nothing.
pub const RESOURCE: [(&str, usize, WordRule); 2] = [
    ("content_kind", 3, |given| {
        let [classes, contents, instance] = given else {
            return None;
        };
        let work = described(classes, "content", "contentTypes", contents);
        let kind = material(&work, &described(instance, "", "", "")).content?;
        Some(kind.code().into())
    }),
    ("carrier_kind", 2, |given| {
        let [classes, carriers] = given else {
            return None;
        };
        let instance = described(classes, "carrier", "carriers", carriers);
        let kind = material(&Description::default(), &instance).carrier?;
        Some(kind.code().into())
    }),
];

fn material(work: &Description, instance: &Description) -> Material {
    material_of(work, instance)
}

fn described(classes: &str, property: &str, scheme: &str, codes: &str) -> Description {
    let statement = |code: &str| Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    };
    Description {
        classes: classes.split_whitespace().map(str::to_owned).collect(),
        statements: codes.split_whitespace().map(statement).collect(),
    }
}

/// The content of an Instance: that of its Work, unless the Instance is tactile.
pub(super) fn content(instance: &Reached) -> String {
    content_of(&format!("{}.work_id", instance.alias), &instance.key())
}

/// The number of the content of the Instance `instance` of the Work `work`, both the SQL of
/// an id, by the rules of [`RESOURCE`]. For the fixed reports, which are not compiled.
#[must_use]
pub fn content_of(work: &str, instance: &str) -> String {
    format!(
        "content_kind({}, {}, {})",
        classes(WORK, work),
        codes(WORK, work, "content", "contentTypes"),
        classes(INSTANCE, instance)
    )
}

pub(super) fn carrier(instance: &Reached) -> String {
    let id = instance.key();
    format!(
        "carrier_kind({}, {})",
        classes(INSTANCE, &id),
        codes(INSTANCE, &id, "carrier", "carriers")
    )
}

/// Whether a Work is an academic thesis: what `bf:dissertation` describes, or a Work with the
/// term "Academic theses" of the LCGFT as its genre, which is how a record of a book says so.
pub(super) fn thesis(work: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM statements s JOIN ontology_names n ON n.id = s.property \
         WHERE s.subject_kind = {WORK} AND s.subject_id = {work} AND s.parent IS NULL \
         AND (n.name = 'dissertation' OR (n.name = 'genreForm' AND s.iri = '{THESES}')))"
    )
}

fn classes(of: u8, id: &str) -> String {
    format!(
        "(SELECT group_concat(n.name, ' ' ORDER BY c.position) FROM entity_classes c \
         JOIN ontology_names n ON n.id = c.class WHERE c.subject_kind = {of} \
         AND c.subject_id = {id})"
    )
}

fn codes(of: u8, id: &str, property: &str, scheme: &str) -> String {
    format!(
        "(SELECT group_concat(l.code, ' ' ORDER BY s.position) FROM statements s \
         JOIN ontology_names n ON n.id = s.property AND n.name = '{property}' \
         JOIN lc_concepts l ON l.id = s.concept AND l.scheme = '{scheme}' \
         WHERE s.subject_kind = {of} AND s.subject_id = {id} AND s.parent IS NULL)"
    )
}

/// The first note of this kind of an Item, as `elzevir_domain::item_note::ItemNotes` reads
/// it: one with no type is public, and one whose first type is "internal" is for staff.
pub(super) fn note(item: &Reached, of: NoteOf) -> String {
    let typed = "SELECT t.literal FROM statements t \
                 JOIN ontology_names n ON n.id = t.property AND n.name = 'noteType' \
                 WHERE t.parent = s.id";
    let kind = match of {
        NoteOf::Public => format!("NOT EXISTS ({typed})"),
        NoteOf::Staff => format!("({typed} ORDER BY t.position LIMIT 1) = '{STAFF_NOTE_TYPE}'"),
    };
    format!(
        "nullif((SELECT s.label FROM statements s \
         JOIN ontology_names p ON p.id = s.property AND p.name = 'note' \
         JOIN ontology_names c ON c.id = s.class AND c.name = 'Note' \
         WHERE s.subject_kind = {ITEM} AND s.subject_id = {id} AND s.parent IS NULL \
         AND s.label IS NOT NULL AND {kind} ORDER BY s.position LIMIT 1), '')",
        id = item.key()
    )
}
