// SPDX-License-Identifier: GPL-3.0-or-later
//! The "In:" lines of an Instance block and the parts dialog of a host
//! (docs/specs/catalog/parts-and-host.md, items 19 and 20).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::host_view::{HostEntry, InstanceHosts, LinkedInstance, ShownHost};
use elzevir_app::listing::FamilyHead;
use elzevir_app::search::Sort;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::part_order::PartOrder;
use elzevir_web_templates::{FamilyLine, HostLine, HostPartView, HostPartsDialog};

use crate::editing::family_page;
use crate::staff::current_session;
use crate::{AppState, render};

/// Each Instance's hosts and part count, read for a page at once.
pub(crate) type PageHosts = BTreeMap<InstanceId, InstanceHosts>;

/// The hosts of `instances`; none when the server has no hosts or they cannot be read,
/// so the page still draws (item 19).
pub(crate) fn page_hosts(state: &AppState, instances: &[InstanceId]) -> PageHosts {
    let Some(hosts) = &state.hosts else {
        return PageHosts::new();
    };
    // Unreadable hosts leave the blocks without "In:", as unreadable covers leave the
    // placeholders.
    hosts.hosts_of(instances).unwrap_or_default()
}

/// `line` with each Instance's "In:" lines and part count.
pub(crate) fn with_hosts(mut line: FamilyLine, hosts: &PageHosts) -> FamilyLine {
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        if let Some(found) = hosts.get(&InstanceId(instance.id)) {
            instance.hosts = found
                .entries
                .iter()
                .map(|entry| host_line(entry, family))
                .collect();
            instance.parts = found.parts;
        }
    }
    line
}

/// The family of a linked Instance on the catalog screen.
pub(crate) fn family(linked: &LinkedInstance) -> String {
    family_page(
        linked
            .hub
            .map_or(FamilyHead::Work(linked.work), FamilyHead::Hub),
    )
}

/// One "In:" line, the linked host opened by `link`: its family on the catalog screen, or
/// its OPAC record (item 24).
pub(crate) fn host_line(entry: &HostEntry, link: fn(&LinkedInstance) -> String) -> HostLine {
    let (title, href, detail) = match &entry.host {
        ShownHost::Linked(linked) => (linked.title.clone(), Some(link(linked)), None),
        ShownHost::Described(described) => {
            let detail: Vec<&str> = [&described.author, &described.publication]
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            (
                described
                    .title
                    .clone()
                    .unwrap_or_else(|| described.numbers.join(", ")),
                None,
                (!detail.is_empty()).then(|| detail.join(" · ")),
            )
        }
    };
    HostLine {
        relationship: entry.relationship.clone(),
        title,
        href,
        detail,
        place: entry.place.clone(),
    }
}

/// `GET /equipe/acervo/instancia/{id}/partes`: the parts dialog (item 20).
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    // The dialog only reads the catalog, which every staff member may see.
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let Some(reader) = state.hosts.as_ref().map(Arc::clone) else {
        return (StatusCode::NOT_FOUND, "no parts").into_response();
    };
    let read = tokio::task::spawn_blocking(move || reader.parts_of(InstanceId(id))).await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(read) = read else {
        return (StatusCode::NOT_FOUND, "no such record").into_response();
    };
    render(&HostPartsDialog {
        t: &state.inner.i18n,
        title: read.host.title,
        total: u64::try_from(read.total).unwrap_or(u64::MAX),
        parts: read
            .parts
            .into_iter()
            .map(|part| HostPartView {
                family: family(&part.part),
                title: part.part.title,
                place: part.place,
            })
            .collect(),
        search: parts_search(InstanceId(id), read.order),
    })
}

/// The staff search for every part of `host`, in the search's own order nearest to `order`
/// (items 20a and 25). A search does not know the place of a part in its host.
fn parts_search(host: InstanceId, order: PartOrder) -> String {
    let sort = match order {
        PartOrder::Title | PartOrder::Place | PartOrder::PlaceDesc | PartOrder::Oldest => {
            Sort::Title
        }
        PartOrder::TitleDesc => Sort::TitleDesc,
        PartOrder::Author => Sort::Author,
        PartOrder::AuthorDesc => Sort::AuthorDesc,
        PartOrder::Date => Sort::Date,
        PartOrder::DateAsc => Sort::DateAsc,
        PartOrder::CallNumber => Sort::CallNumber,
        PartOrder::CallNumberDesc => Sort::CallNumberDesc,
        PartOrder::Acquired => Sort::Acquired,
        PartOrder::AcquiredDesc => Sort::AcquiredDesc,
        PartOrder::Newest => Sort::Newest,
    };
    format!(
        "{}?q={}&in={}&{}={}",
        crate::facets::STAFF_LISTING,
        host.0,
        elzevir_app::advanced_search::RowField::Host.name(),
        crate::facets::SORT_PARAM,
        sort.name()
    )
}
