// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a harvested record, when the library chose to send them
//! (docs/specs/opac/oai-pmh.md, item 15a). What of them is the staff's is taken out with the
//! rest of the record, by the rule of every public copy.

use elzevir_domain::catalog::InstanceId;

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
        .map(|(_, item)| item)
        .collect())
}
