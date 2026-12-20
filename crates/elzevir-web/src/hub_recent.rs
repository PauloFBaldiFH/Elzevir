// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Recent" section of a hub page (interface §22 item 19; evolution roadmap item
//! W1-5b): the records of the hub this account changed last, read from its own commands in
//! the audit trail. A patron is never named: a patron's record shows as one "Desk service"
//! line, with no link, so the page carries no patron data (§18, doc 05 section 6 rule 3).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::trail::{RecentRecord, TrailReader};
use elzevir_web_templates::HubLink;

use crate::AppState;
use crate::generated::staff_screens::SCREENS;
use crate::session::ActiveSession;

/// Lines the section shows at most.
pub(crate) const RECENT_LINES: usize = 5;

/// The Item's own page in Circulation, by its barcode.
const ITEM_PAGE: &str = "/equipe/circulacao/exemplar";

/// The kinds of record `hub`'s section lists.
fn entities(hub: &str) -> Vec<AuditEntity> {
    let mut entities = crate::entity_trail::recent_entities(hub);
    match hub {
        "circulation" => entities.push(AuditEntity::Item),
        "patrons" => entities.push(AuditEntity::Patron),
        _ => {}
    }
    entities
}

/// Whether the operator may open the screen at `route`, as the registry says.
fn opens(route: &str, state: &AppState, session: &ActiveSession) -> bool {
    SCREENS
        .iter()
        .any(|screen| screen.route == route && (screen.allowed)(state, session))
}

/// What a recent record is called, as the trail reads it.
enum Named {
    /// A patron: one "Desk service" line, never a name.
    Desk,
    /// An Item: its barcode, if any, and its title.
    Item(Option<String>, String),
    /// Another record: its name, empty for an entity there is one of.
    Record(String),
}

/// What a recent record is called. `None` for a record that is gone.
fn named(trail: &dyn TrailReader, record: &RecentRecord) -> Option<Named> {
    match record.entity {
        AuditEntity::Patron => Some(Named::Desk),
        AuditEntity::Item => {
            let item = trail.item(record.id).ok().flatten()?;
            Some(Named::Item(item.barcode, item.title))
        }
        entity => trail
            .name(entity, record.id)
            .ok()
            .flatten()
            .map(Named::Record),
    }
}

/// A named record as a line's words and where it leads; `None` when an entity there is
/// one of cannot be named by its page.
fn line(
    named: Named,
    record: &RecentRecord,
    hub: &str,
    state: &AppState,
    session: &ActiveSession,
) -> Option<(String, Option<String>)> {
    let t = &state.inner.i18n;
    match named {
        Named::Desk => Some((t.get("hub-recent-desk"), None)),
        Named::Item(barcode, title) => {
            let href = barcode
                .as_deref()
                .filter(|_| opens(ITEM_PAGE, state, session))
                .map(|barcode| format!("{ITEM_PAGE}?codigo={barcode}"));
            let name = match barcode {
                Some(barcode) => t.get_texts(
                    "hub-recent-item",
                    &[("barcode", &barcode), ("title", &title)],
                ),
                None => title,
            };
            Some((name, href))
        }
        Named::Record(name) => {
            let href =
                crate::entity_trail::recent_link(hub, record.entity, record.id, state, session);
            // An entity there is one of has no name of its own: its page's name stands.
            let name = if name.is_empty() {
                let route = href.as_deref()?;
                SCREENS
                    .iter()
                    .find(|screen| screen.route == route)
                    .map(|screen| t.get(screen.name_key))?
            } else {
                name
            };
            Some((name, href))
        }
    }
}

/// The "Recent" lines of `hub` for this operator, the latest first. A reading that fails
/// leaves the section out.
pub(crate) async fn lines(hub: &str, state: &AppState, session: &ActiveSession) -> Vec<HubLink> {
    let entities = entities(hub);
    let Some(trail) = state.trail.clone().filter(|_| !entities.is_empty()) else {
        return Vec::new();
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let records = trail.recent(actor, &entities, RECENT_LINES).ok()?;
        let mut desk = false;
        let mut named_records = Vec::new();
        for record in records {
            // Patrons make one line, at the place of the latest.
            if record.entity == AuditEntity::Patron {
                if desk {
                    continue;
                }
                desk = true;
            }
            if let Some(named) = named(trail.as_ref(), &record) {
                named_records.push((named, record));
            }
        }
        Some(named_records)
    })
    .await;
    let t = &state.inner.i18n;
    read.ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(named, record)| {
            let (name, href) = line(named, &record, hub, state, session)?;
            Some(HubLink {
                text: match &record.at {
                    Some(at) => t.get_texts(
                        "hub-recent-line",
                        &[
                            ("name", &name),
                            ("when", &crate::label_batches::moment(state, t, at)),
                        ],
                    ),
                    None => name,
                },
                href,
                keys: None,
            })
        })
        .collect()
}
