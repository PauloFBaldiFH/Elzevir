// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a harvested record, when the library chose to send them
//! (docs/specs/opac/oai-pmh.md, item 15a): what helps to find a copy, and nothing that is
//! the staff's. In MARC, `export::public_marc_record` already leaves that out.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::item_note::is_staff_note;

use super::OaiCatalog;
use crate::catalog::CatalogReadError;
use crate::rdf::HeldItem;

/// The Items of `instance` the public sees, as BIBFRAME sends them.
pub(super) fn shown(
    catalog: &dyn OaiCatalog,
    instance: InstanceId,
) -> Result<Vec<HeldItem>, CatalogReadError> {
    let hidden = catalog.hidden_items(instance)?;
    Ok(catalog
        .held_items(instance)?
        .into_iter()
        .enumerate()
        .filter(|(position, _)| !hidden.contains(position))
        .map(|(_, mut item)| {
            item.source = None;
            item.description
                .statements
                .retain(|statement| !is_staff_note(statement));
            item
        })
        .collect())
}
