// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans and holds of an Instance block: counts on the catalog screen, never who
//! (docs/specs/catalog/listing.md, items 45m to 45o).

use std::collections::BTreeMap;

use elzevir_app::record_use::RecordUse;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::FamilyLine;

use crate::AppState;

/// What Circulation holds of each of `instances`; nothing when it cannot be read, so the
/// page still draws, as with the order lines.
pub(crate) fn page_counts(
    state: &AppState,
    instances: &[InstanceId],
) -> BTreeMap<InstanceId, RecordUse> {
    state
        .record_use
        .as_ref()
        .and_then(|reader| reader.use_of(instances).ok())
        .unwrap_or_default()
}

/// `line` with the loans and holds of each Instance; the holds open the queue of the title
/// for an account `opens_queue` says may see it (docs/specs/circulation/holds.md, item 59).
pub(crate) fn with_counts(
    mut line: FamilyLine,
    counts: &BTreeMap<InstanceId, RecordUse>,
    opens_queue: bool,
) -> FamilyLine {
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        let used = counts
            .get(&InstanceId(instance.id))
            .copied()
            .unwrap_or_default();
        instance.loans = used.loans;
        instance.holds = used.holds;
        instance.queue_href =
            (opens_queue && used.holds > 0).then(|| crate::hold_queue::url(instance.id));
    }
    line
}
