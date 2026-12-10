// SPDX-License-Identifier: GPL-3.0-or-later
//! Catalog headings that name a Koha authority by `$9`, followed in the switch
//! (docs/specs/catalog/authority-merge.md, items 39 to 41).

use super::koha::KohaAuthorities;
use crate::authority_duplicates::folded;
use crate::catalog::NewSubject;
use crate::marc_mapping::authority_import::heading_form;
use elzevir_marc::{Field, Record, Subfield};
use std::collections::BTreeMap;

/// What an authority record gives a heading that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    /// `$0` the import follows: `(agency)authid`.
    control: String,
    /// The record's authorized form.
    authorized: NewSubject,
    /// The authorized form joins a name and a title.
    compound: bool,
    /// The authorized form has subject subdivisions (`$v`, `$x`, `$y`, `$z`).
    subdivided: bool,
}

/// The records moved, by `authid`, for the catalog's `$9` (item 39).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHeadings {
    targets: BTreeMap<u64, Target>,
}

/// Why a field's `$9` is not followed (item 40).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotFollowed {
    /// No record moved with that `authid`, or `$9` is not a number (another system's
    /// identifier).
    NoRecord,
    /// The field names another class or kind than the record.
    OtherKind,
    /// A `6XX` with subdivisions the record's heading does not have, or the reverse.
    Subdivisions,
    /// A contribution naming a record that joins a name and a title.
    NameTitle,
    /// More than one `$9` in the field.
    Repeated,
}

/// What following `$9` did to one record's fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Followed {
    /// Fields that now name a record.
    pub linked: usize,
    /// Linked fields whose own heading differs from the record's, after folding.
    pub other_text: usize,
    /// Fields with `$9` left as typed headings, by reason.
    pub not_followed: BTreeMap<NotFollowed, usize>,
}

impl Followed {
    /// Adds another record's counts.
    pub fn add(&mut self, other: &Self) {
        self.linked += other.linked;
        self.other_text += other.other_text;
        for (why, count) in &other.not_followed {
            *self.not_followed.entry(*why).or_default() += count;
        }
    }
}

impl KohaAuthorities {
    /// The records by `authid`, for the catalog import (item 39).
    #[must_use]
    pub fn headings(&self) -> KohaHeadings {
        let targets = self
            .units
            .iter()
            .filter_map(|unit| {
                let key = unit.key.as_ref()?;
                let authid = key.number.parse().ok()?;
                let target = Target {
                    control: format!("({}){}", key.agency, key.number),
                    authorized: unit.authorized.clone(),
                    compound: unit.compound && unit.authorized.kind.agent().is_some(),
                    subdivided: unit.authorized.heading.contains(" -- "),
                };
                Some((authid, target))
            })
            .collect();
        KohaHeadings { targets }
    }
}

impl KohaHeadings {
    /// Whether no record moved.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// Gives each `1XX`, `6XX` and `7XX` field whose `$9` names a record that moved the
    /// `$0` the import follows to that record's authority, when the field names the same
    /// class, kind and subdivisions (items 39 and 40). The record the import keeps as its
    /// source is the one read before this, so `$9` stays as Koha had it.
    pub fn follow(&self, record: &mut Record) -> Followed {
        let mut followed = Followed::default();
        for field in &mut record.fields {
            let Field::Data {
                tag,
                indicators,
                subfields,
            } = field
            else {
                continue;
            };
            let tag = *tag.as_bytes();
            if !followed_tag(tag) {
                continue;
            }
            let mut nines = subfields.iter().filter(|s| s.code == b'9');
            let Some(first) = nines.next() else {
                continue;
            };
            let answer = if nines.next().is_some() {
                Err(NotFollowed::Repeated)
            } else {
                self.target(first)
                    .ok_or(NotFollowed::NoRecord)
                    .and_then(|target| compare(tag, *indicators, subfields, target))
            };
            match answer {
                Ok((target, same_text)) => {
                    followed.linked += 1;
                    followed.other_text += usize::from(!same_text);
                    subfields.push(Subfield {
                        code: b'0',
                        value: target.control.clone().into_bytes(),
                    });
                }
                Err(why) => *followed.not_followed.entry(why).or_default() += 1,
            }
        }
        followed
    }

    fn target(&self, subfield: &Subfield) -> Option<&Target> {
        let authid: u64 = std::str::from_utf8(&subfield.value)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        self.targets.get(&authid)
    }
}

/// Contributions (`X00`, `X10`, `X11` of `1XX` and `7XX`) and subjects (`6XX` the
/// authority records' headings can name).
fn followed_tag(tag: [u8; 3]) -> bool {
    let name = matches!(&tag[1..], b"00" | b"10" | b"11");
    match tag[0] {
        b'1' | b'7' => name,
        b'6' => name || matches!(&tag[1..], b"30" | b"48" | b"50" | b"51" | b"55"),
        _ => false,
    }
}

fn compare<'a>(
    tag: [u8; 3],
    indicators: [u8; 2],
    subfields: &[Subfield],
    target: &'a Target,
) -> Result<(&'a Target, bool), NotFollowed> {
    let form = heading_form(tag, indicators, subfields).ok_or(NotFollowed::OtherKind)?;
    let authority = &target.authorized;
    if tag[0] == b'6' {
        if form.kind != authority.kind {
            return Err(NotFollowed::OtherKind);
        }
        // An untyped subdivision (`$x`) leaves `subdivisions` empty, so the fields
        // themselves say whether the heading has any; when both do, they must be the same.
        let subdivided = subfields.iter().any(|s| b"vxyz".contains(&s.code));
        if form.subdivisions != authority.subdivisions
            || subdivided != target.subdivided
            || subdivided && folded(&form.heading) != folded(&authority.heading)
        {
            return Err(NotFollowed::Subdivisions);
        }
    } else {
        if form.kind.agent().is_none() || form.kind.agent() != authority.kind.agent() {
            return Err(NotFollowed::OtherKind);
        }
        if target.compound {
            return Err(NotFollowed::NameTitle);
        }
    }
    Ok((target, folded(&form.heading) == folded(&authority.heading)))
}

#[cfg(test)]
#[path = "koha_headings_tests.rs"]
mod tests;
