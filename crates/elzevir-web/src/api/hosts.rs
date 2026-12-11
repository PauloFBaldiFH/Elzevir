// SPDX-License-Identifier: GPL-3.0-or-later
//! The hosts and the part count of a record in the API (docs/specs/catalog/parts-and-host.md,
//! item 26): the "In:" lines as the OPAC shows them, read for each request like the record
//! page's.

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::host_view::{HostEntry, HostReader, ShownHost, public_entries};
use elzevir_domain::catalog::InstanceId;
use serde::Serialize;

/// One host the record is part of.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct HostJson {
    /// The host's number, when it is a record the OPAC shows.
    instance: Option<i64>,
    title: Option<String>,
    author: Option<String>,
    publication: Option<String>,
    /// The description's control numbers, as `(AGENCY)NUMBER`.
    numbers: Vec<String>,
    /// The entry's relationship text, `null` for "In".
    relationship: Option<String>,
    place: Option<String>,
}

impl HostJson {
    fn new(entry: HostEntry) -> Self {
        let HostEntry {
            relationship,
            host,
            place,
        } = entry;
        match host {
            ShownHost::Linked(linked) => Self {
                instance: Some(linked.instance.0),
                title: Some(linked.title),
                author: None,
                publication: None,
                numbers: Vec::new(),
                relationship,
                place,
            },
            ShownHost::Described(described) => Self {
                instance: None,
                title: described.title,
                author: described.author,
                publication: described.publication,
                numbers: described.numbers,
                relationship,
                place,
            },
        }
    }
}

/// The hosts of `id` as the OPAC shows them, and how many of its parts the OPAC shows;
/// none of either when the server reads no hosts.
///
/// # Errors
///
/// When the hosts or parts cannot be read: the API then answers `unavailable` rather than
/// a record that looks complete.
pub(super) fn record_hosts(
    reader: Option<&dyn HostReader>,
    id: InstanceId,
) -> Result<(Vec<HostJson>, usize), CatalogReadError> {
    let Some(reader) = reader else {
        return Ok((Vec::new(), 0));
    };
    let found = reader.hosts_of(&[id])?.remove(&id).unwrap_or_default();
    let parts = if found.parts == 0 {
        0
    } else {
        reader
            .parts_of(id)?
            .map_or(0, |listed| listed.public_total())
    };
    let hosts = public_entries(found.entries)
        .into_iter()
        .map(HostJson::new)
        .collect();
    Ok((hosts, parts))
}
