// SPDX-License-Identifier: GPL-3.0-or-later
//! What a change of an authority, a vendor or a registry row changed
//! (docs/specs/catalog/history.md, sections 8 and 10), from the record before it in the
//! same History.

use elzevir_domain::acquisitions::vendor::Vendor;

use super::{AuthorityEdited, Part, PartChange, TrailEntry, What};
use crate::authority_page::AuthorityText;
use crate::catalog::{AgentChange, CatalogCommand};
use crate::commands::WriteCommand;
use crate::registries::RegistryChange;
use crate::vendors::VendorCommand;

/// The kinds of command that hold a vendor's whole record.
pub const VENDOR_RECORD_KINDS: [&str; 2] = ["acquisitions.add_vendor", "acquisitions.edit_vendor"];

/// The kinds of command that set an agent's heading. Undoing does not say which heading it
/// gave back, so the line after it says only what the heading became.
pub const AGENT_HEADING_KINDS: [&str; 2] = ["catalog.update_agent", "catalog.undo_save"];

/// The kinds of command that set a subject's heading, as [`AGENT_HEADING_KINDS`].
pub const SUBJECT_HEADING_KINDS: [&str; 2] = ["catalog.update_subject", "catalog.undo_save"];

/// A part of a vendor's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VendorPart {
    /// The name.
    Name,
    /// Whether it is offered for new subscriptions.
    Active,
    /// The notes.
    Notes,
    /// The contacts, named without values: a list of people is not one value.
    Contacts,
    /// What acquisitions need from it, named without values for the same reason.
    Purchasing,
}

/// The line of a vendor's edit, against the record before it.
pub(super) fn vendor(after: &Vendor, earlier: Option<&str>) -> What {
    let Some(before) = earlier.and_then(vendor_of) else {
        return What::ChangedWhole;
    };
    let mut parts = Vec::new();
    let mut part = |part, values: Option<(String, String)>, changed: bool| {
        if changed {
            parts.push(PartChange {
                part: Part::Vendor(part),
                values,
            });
        }
    };
    let on = |active: bool| if active { "on" } else { "off" }.to_owned();
    part(
        VendorPart::Name,
        Some((before.name.clone(), after.name.clone())),
        before.name != after.name,
    );
    part(
        VendorPart::Active,
        Some((on(before.active), on(after.active))),
        before.active != after.active,
    );
    part(
        VendorPart::Notes,
        Some((before.notes.clone(), after.notes.clone())),
        before.notes != after.notes,
    );
    part(
        VendorPart::Contacts,
        None,
        before.contacts != after.contacts,
    );
    part(
        VendorPart::Purchasing,
        None,
        before.purchasing != after.purchasing,
    );
    What::Changed(parts)
}

/// The whole vendor a logged addition or edit holds.
fn vendor_of(command: &str) -> Option<Vendor> {
    match serde_json::from_str::<WriteCommand>(command).ok()? {
        WriteCommand::Vendors(VendorCommand::Add(vendor) | VendorCommand::Edit { vendor, .. }) => {
            Some(vendor)
        }
        _ => None,
    }
}

/// What was changed or written of an authority, unless it says nothing beyond its kind.
pub(super) fn authority(command: &CatalogCommand, earlier: Option<&TrailEntry>) -> Option<What> {
    let earlier = earlier.map(|earlier| earlier.command.as_str());
    match command {
        CatalogCommand::UpdateAgent(update) => heading(&update.changes, earlier),
        CatalogCommand::UpdateSubject(update) => heading(&update.changes, earlier),
        CatalogCommand::MakeAuthority(new) => Some(written(Some(&new.heading), &new.text)),
        CatalogCommand::DescribeAuthority(described) => {
            Some(written(described.heading.as_deref(), &described.text))
        }
        CatalogCommand::RelateAuthorities(relating) => Some(What::AuthorityRelated {
            one: relating.one.heading.clone(),
            relation: relating.relation,
            other: relating.other.heading.clone(),
        }),
        _ => None,
    }
}

/// The line of an authority made or described: its name, when that was given, and what the
/// library wrote of it (authorities.md, item 114).
fn written(heading: Option<&str>, text: &AuthorityText) -> What {
    What::Authority(AuthorityEdited {
        became: heading.map(str::to_owned),
        text: Some(text.clone()),
        ..AuthorityEdited::default()
    })
}

/// The line of an authority's edit: the heading it got, and the one it had when an
/// earlier edit in the History set it, with the search-only terms and the identifiers.
fn heading(changes: &[AgentChange], earlier: Option<&str>) -> Option<What> {
    let mut edited = AuthorityEdited::default();
    for change in changes {
        match change {
            AgentChange::Heading(heading) => edited.became = Some(heading.clone()),
            AgentChange::DropOldForm(_) | AgentChange::SameName(_) => {}
            AgentChange::SearchTerms(terms) => edited.terms = Some(terms.clone()),
            AgentChange::Identifiers(values) => edited.identifiers = Some(values.clone()),
        }
    }
    if edited == AuthorityEdited::default() {
        return None;
    }
    if edited.became.is_some() {
        edited.was = earlier.and_then(|command| {
            match serde_json::from_str::<WriteCommand>(command).ok()? {
                WriteCommand::Catalog(CatalogCommand::UpdateAgent(update)) => {
                    last_heading(&update.changes)
                }
                WriteCommand::Catalog(CatalogCommand::UpdateSubject(update)) => {
                    last_heading(&update.changes)
                }
                _ => None,
            }
        });
    }
    Some(What::Authority(edited))
}

/// The heading an edit leaves: its last heading change wins.
fn last_heading(changes: &[AgentChange]) -> Option<String> {
    changes.iter().rev().find_map(|change| match change {
        AgentChange::Heading(heading) => Some(heading.clone()),
        AgentChange::DropOldForm(_)
        | AgentChange::SameName(_)
        | AgentChange::SearchTerms(_)
        | AgentChange::Identifiers(_) => None,
    })
}

/// A change of the registries: one command kind for adding, renaming, deleting and the
/// details of a branch, so the line's sentence is the kind followed by what was done.
pub(super) fn registry(kind: &str, change: &RegistryChange) -> What {
    let done = |what: &str| What::Done {
        kind: format!("{kind}.{what}"),
        barcode: None,
        patron: None,
        exception: None,
        chosen_due: None,
    };
    match change {
        RegistryChange::Create { name, .. } => What::Named {
            kind: format!("{kind}.create"),
            name: name.clone(),
        },
        RegistryChange::Rename { name, .. } => What::Named {
            kind: format!("{kind}.rename"),
            name: name.clone(),
        },
        RegistryChange::Delete(_) => done("delete"),
        RegistryChange::Contact { .. } => done("contact"),
        RegistryChange::BarcodePrefix {
            prefix: Some(_), ..
        } => done("prefix"),
        RegistryChange::BarcodePrefix { prefix: None, .. } => done("no_prefix"),
        RegistryChange::WorkNetwork {
            network: Some(_), ..
        } => done("network"),
        RegistryChange::WorkNetwork { network: None, .. } => done("no_network"),
        RegistryChange::RequestsMail { email: Some(_), .. } => done("requests_mail"),
        RegistryChange::RequestsMail { email: None, .. } => done("no_requests_mail"),
        RegistryChange::Registration { offered: true, .. } => done("registration"),
        RegistryChange::Registration { .. } => done("no_registration"),
        RegistryChange::NewItemPlace { place: Some(_), .. }
        | RegistryChange::KohaNewItemPlace { .. } => done("new_item_place"),
        RegistryChange::NewItemPlace { place: None, .. } => done("no_new_item_place"),
        RegistryChange::InTheOpac { shown: true, .. } => done("in_the_opac"),
        RegistryChange::InTheOpac { shown: false, .. } => done("not_in_the_opac"),
        RegistryChange::HoldPickup { taken: true, .. } => done("hold_pickup"),
        RegistryChange::HoldPickup { taken: false, .. } => done("no_hold_pickup"),
    }
}
