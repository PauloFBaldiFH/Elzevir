// SPDX-License-Identifier: GPL-3.0-or-later
//! What a change of the institution's sign-in did
//! (docs/specs/operations/institutional-login.md, item 7), from the entry before it in the
//! same History.

use super::{Part, PartChange, TrailEntry, What};
use crate::commands::WriteCommand;
use crate::sign_in_providers::{PatronOffer, ProviderCommand, ProviderEntry};

/// The kinds of command that hold everything written about one provider.
pub const PROVIDER_RECORD_KINDS: [&str; 3] = [
    "sign_in.add_provider",
    "sign_in.bring_provider",
    "sign_in.edit_provider",
];

/// A part of what the library wrote about a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ProviderPart {
    /// The name.
    Name,
    /// The issuer's address.
    Issuer,
    /// The client identifier.
    ClientId,
    /// The domains of the institution.
    Domains,
    /// Whether it may be on the library's own network, `true` or `false`.
    OwnNetwork,
    /// The client secret, never with a value.
    Secret,
}

/// The parts that differ between two entries, in the order of the form.
#[must_use]
pub fn provider_changes(before: &ProviderEntry, after: &ProviderEntry) -> Vec<PartChange> {
    let parts = |entry: &ProviderEntry| {
        [
            (ProviderPart::Name, entry.name.clone()),
            (ProviderPart::Issuer, entry.issuer.clone()),
            (ProviderPart::Domains, entry.domains.join(" ")),
            (ProviderPart::ClientId, entry.client_id.clone()),
            (ProviderPart::OwnNetwork, entry.own_network.to_string()),
        ]
    };
    let mut changes: Vec<PartChange> = parts(before)
        .into_iter()
        .zip(parts(after))
        .filter(|((_, was), (_, became))| was != became)
        .map(|((part, was), (_, became))| PartChange {
            part: Part::Provider(part),
            values: Some((was, became)),
        })
        .collect();
    if before.secret != after.secret {
        changes.push(PartChange {
            part: Part::Provider(ProviderPart::Secret),
            values: None,
        });
    }
    changes
}

/// The line of a change, against the entry before it.
pub(super) fn line(
    entry: &TrailEntry,
    command: &ProviderCommand,
    earlier: Option<&TrailEntry>,
) -> What {
    match command {
        ProviderCommand::Edit { entry: after, .. } => match earlier.and_then(entry_of) {
            Some(before) => What::Changed(provider_changes(&before, after)),
            None => What::ChangedWhole,
        },
        ProviderCommand::OfferToStaff { offered, .. } => What::Turned {
            kind: entry.kind.clone(),
            on: *offered,
        },
        ProviderCommand::OfferToPatrons { offer, .. } => What::Named {
            kind: entry.kind.clone(),
            name: offer.as_ref().map_or_else(String::new, PatronOffer::told),
        },
        ProviderCommand::Add(_)
        | ProviderCommand::BringFromKoha(_)
        | ProviderCommand::Remove { .. }
        | ProviderCommand::Tested { .. } => What::Done {
            kind: entry.kind.clone(),
            barcode: None,
            patron: None,
            exception: None,
            chosen_due: None,
        },
    }
}

/// Everything a logged addition or edit wrote about its provider.
fn entry_of(logged: &TrailEntry) -> Option<ProviderEntry> {
    match serde_json::from_str::<WriteCommand>(&logged.command).ok()? {
        WriteCommand::SignInProviders(
            ProviderCommand::Add(entry)
            | ProviderCommand::BringFromKoha(entry)
            | ProviderCommand::Edit { entry, .. },
        ) => Some(*entry),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign_in_providers::SecretState;

    #[test]
    fn a_change_names_the_secret_without_its_file() {
        let before = ProviderEntry {
            name: "Universidade".to_owned(),
            issuer: "https://login.ficticia.example".to_owned(),
            client_id: "biblioteca".to_owned(),
            domains: Vec::new(),
            own_network: false,
            secret: SecretState::Needed,
        };
        assert_eq!(provider_changes(&before, &before), []);
        let after = ProviderEntry {
            own_network: true,
            secret: SecretState::Kept("0a1b2c".to_owned()),
            ..before.clone()
        };
        let changes = provider_changes(&before, &after);
        assert_eq!(
            changes,
            [
                PartChange {
                    part: Part::Provider(ProviderPart::OwnNetwork),
                    values: Some(("false".to_owned(), "true".to_owned())),
                },
                PartChange {
                    part: Part::Provider(ProviderPart::Secret),
                    values: None,
                },
            ]
        );
        assert!(!format!("{changes:?}").contains("0a1b2c"));
    }
}
