// SPDX-License-Identifier: GPL-3.0-or-later
//! The "In:" lines and the parts of an OPAC record (docs/specs/catalog/parts-and-host.md,
//! item 24), read for each request like the copies, so a host's new part or new title
//! shows without changing the cached body of either record.

use elzevir_app::host_view::{LinkedInstance, public_entries, public_parts};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{HostLine, HostPartView};

use crate::AppState;
use crate::host_parts::host_line;

/// What the record shows of its hosts and parts.
#[derive(Default)]
pub(crate) struct RecordHosts {
    /// Its "In:" lines.
    pub(crate) hosts: Vec<HostLine>,
    /// Its parts visible in the OPAC, by title.
    pub(crate) parts: Vec<HostPartView>,
}

/// The hosts and parts of `id` as the OPAC shows them; none when the server has no hosts
/// or they cannot be read, so the record still draws, as with unreadable covers.
pub(crate) fn record_hosts(state: &AppState, id: InstanceId) -> RecordHosts {
    let Some(reader) = &state.hosts else {
        return RecordHosts::default();
    };
    let found = reader
        .hosts_of(&[id])
        .unwrap_or_default()
        .remove(&id)
        .unwrap_or_default();
    let parts = if found.parts == 0 {
        Vec::new()
    } else {
        reader
            .parts_of(id)
            .ok()
            .flatten()
            .map(|listed| public_parts(listed.parts))
            .unwrap_or_default()
            .into_iter()
            .map(|part| HostPartView {
                family: record_page(&part.part),
                title: part.part.title,
                place: part.place,
            })
            .collect()
    };
    RecordHosts {
        hosts: public_entries(found.entries)
            .iter()
            .map(|entry| host_line(entry, record_page))
            .collect(),
        parts,
    }
}

pub(crate) fn record_page(linked: &LinkedInstance) -> String {
    format!("/record/{}", linked.instance.0)
}
