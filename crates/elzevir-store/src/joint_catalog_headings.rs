// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare an occurrence with existing nodes and the authority document selected with it.
use crate::{
    authority_matching::{self, Usage},
    catalog::HeadingSource,
};
use elzevir_app::{
    catalog::AuthorityLink,
    import::authority::{Document, Unit},
};
use elzevir_domain::catalog::AuthorityLinkKind;
use rusqlite::Connection;
use std::collections::BTreeMap;

pub(super) struct Claims<'a> {
    units: &'a [Unit],
    by_identifier: BTreeMap<(u8, String), usize>,
}

impl<'a> Claims<'a> {
    pub(super) fn new(doc: Option<&'a Document>) -> Result<Self, String> {
        let units = doc.map_or(&[][..], |doc| doc.prepared().units.as_slice());
        let mut by_identifier = BTreeMap::new();
        for (index, unit) in units.iter().enumerate() {
            let key = unit.key.as_ref().ok_or("missing authority identity")?;
            let identifiers = unit
                .authorized
                .identifiers
                .iter()
                .map(|i| (i.kind.code(), i.value.clone()))
                .chain(std::iter::once((
                    AuthorityLinkKind::AuthorityRecord.code(),
                    format!("({}){}", key.agency, key.number),
                )));
            for id in identifiers {
                if by_identifier
                    .insert(id, index)
                    .is_some_and(|old| old != index)
                {
                    return Err("ambiguous authority identity".into());
                }
            }
        }
        Ok(Self {
            units,
            by_identifier,
        })
    }

    /// Existing target and selected document position, both bound into the native review.
    pub(super) fn resolve(
        &self,
        c: &Connection,
        origin: &str,
        usage: Usage<'_>,
        links: &[AuthorityLink],
    ) -> Result<(Option<i64>, Option<usize>), String> {
        let source = HeadingSource::Import(Some(origin));
        let existing = authority_matching::resolve(c, source, usage, links)
            .map_err(|_| "incompatible bibliographic authority links")?;
        let mut planned = None;
        for link in links {
            if let Some(&index) = self
                .by_identifier
                .get(&(link.kind.code(), link.value.clone()))
            {
                if planned.replace(index).is_some_and(|old| old != index) {
                    return Err("conflicting bibliographic authority links".into());
                }
                let unit = self.units.get(index).ok_or("missing selected authority")?;
                let compatible = match usage {
                    Usage::Contributor(kind) => {
                        !unit.compound && unit.authorized.kind.agent() == Some(kind)
                    }
                    Usage::Subject(form) => {
                        form.kind == unit.authorized.kind
                            && form.subdivisions == unit.authorized.subdivisions
                    }
                };
                if !compatible {
                    return Err("incompatible selected authority".into());
                }
                if existing.is_some()
                    && authority_matching::resolve(c, source, usage, std::slice::from_ref(link))
                        .map_err(|_| "incompatible authority")?
                        != existing
                {
                    return Err("selected and existing authority disagree".into());
                }
            }
        }
        Ok((existing, planned))
    }
}
