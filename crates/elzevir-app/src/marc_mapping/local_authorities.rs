// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve explicitly bound local keys at native Work positions, without rewriting the source.
use super::{DataField, Limits, Marc, Record, RecordRef, work};
use crate::{authority_duplicates::folded, import::authority::Document};

/// A controlled heading carrying a local reference. Never expose its text in review output.
pub struct LocalOccurrence {
    /// The Work list containing this heading.
    pub subject: bool,
    /// Zero-based position in that list.
    pub position: usize,
    /// Native heading as projected from the retained source.
    pub heading: String,
    /// Native heading kind code within this list.
    pub kind: u8,
    /// Whether the source also specified typed links.
    pub identified: bool,
    /// Zero-based authority unit in the approved document, if selected.
    pub target: Option<usize>,
}

fn reference(field: DataField<'_>) -> Result<Option<&str>, String> {
    let mut keys = field.subfields.iter().filter(|s| s.code == b'9');
    let Some(first) = keys.next() else {
        return Ok(None);
    };
    if keys.next().is_some() {
        return Err("repeated local authority reference".into());
    }
    let key = std::str::from_utf8(&first.value)
        .ok()
        .filter(|s| {
            !s.is_empty() && s.len() <= 256 && s.trim() == *s && !s.chars().any(char::is_control)
        })
        .ok_or("invalid local authority reference")?;
    Ok(Some(key))
}

impl Document {
    /// Source family and binary prefilter for local reconciliation, when requested.
    #[must_use]
    pub fn local_reference_source(&self) -> Option<(&'static str, &'static [u8])> {
        self.local_keys
            .as_ref()
            .map(|_| ("MARC21", b"\x1f9".as_slice()))
    }

    /// Project positions in the same order as the native bibliographic mapping.
    /// # Errors
    /// Malformed sources, ambiguous references or incompatible authority forms.
    pub fn local_occurrences(&self, source: &[u8]) -> Result<Vec<LocalOccurrence>, String> {
        let Some(keys) = &self.local_keys else {
            return Ok(Vec::new());
        };
        let parsed = RecordRef::parse(source, &Limits::default())
            .map_err(|_| "invalid stored authority reference source")?;
        let record = Record::from_ref(&parsed);
        let marc = Marc(&record);
        let mut result = Vec::new();
        let mut entries: Vec<_> = marc.data_in(&work::CONTRIBUTION_TAGS).collect();
        entries.sort_by_key(|(tag, _)| tag[0] != b'1');
        let mut position = 0;
        for (tag, field) in entries {
            let entry = work::contribution_of(*tag, field);
            if let Some(key) = reference(field)? {
                let form = entry.as_ref().ok_or("missing local contribution heading")?;
                let target = keys.get(key).copied();
                if let Some(unit) = target.and_then(|i| self.prepared().units.get(i))
                    && (unit.compound
                        || field.subfields.iter().any(|s| s.code == b't')
                        || unit.authorized.kind.agent() != Some(form.kind))
                {
                    return Err("incompatible local contribution authority".into());
                }
                result.push(LocalOccurrence {
                    subject: false,
                    position,
                    heading: form.heading.clone(),
                    kind: form.kind.code(),
                    identified: !form.identifiers.is_empty(),
                    target,
                });
            }
            position += usize::from(entry.is_some());
        }
        position = 0;
        for (tag, field) in marc.data_in(&work::ALL_SUBJECT_TAGS) {
            let subjects = work::subjects_in(*tag, field);
            if work::SUBJECT_TAGS.contains(&tag)
                && let Some(key) = reference(field)?
            {
                let [form] = subjects.as_slice() else {
                    return Err("missing local subject heading".into());
                };
                let target = keys.get(key).copied();
                if let Some(unit) = target.and_then(|i| self.prepared().units.get(i)) {
                    let authority = &unit.authorized;
                    // Untyped subdivisions have no entry in the typed subdivision vector.
                    let divided = field.subfields.iter().any(|s| b"vxyz".contains(&s.code));
                    let compound = divided || field.subfields.iter().any(|s| s.code == b't');
                    if authority.kind != form.kind
                        || unit.compound != compound
                        || authority.subdivisions != form.subdivisions
                        || divided != authority.heading.contains(" -- ")
                        || compound && folded(&form.heading) != folded(&authority.heading)
                    {
                        return Err("incompatible local subject authority".into());
                    }
                }
                result.push(LocalOccurrence {
                    subject: true,
                    position,
                    heading: form.heading.clone(),
                    kind: form.kind.code(),
                    identified: !form.identifiers.is_empty(),
                    target,
                });
            }
            position += subjects.len();
        }
        Ok(result)
    }
}
