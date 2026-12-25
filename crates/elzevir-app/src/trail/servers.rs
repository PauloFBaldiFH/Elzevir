// SPDX-License-Identifier: GPL-3.0-or-later
//! What a change of the list of servers did (docs/specs/catalog/copy-cataloging.md,
//! item 4), from the entry before it in the same History.

use super::{Part, PartChange, TrailEntry, What};
use crate::commands::WriteCommand;
use crate::source_servers::{
    QuerySettings, ServerAccess, ServerCommand, ServerEntry, ServerState, Step,
};

/// The kinds of command that hold everything written about one server.
pub const SERVER_RECORD_KINDS: [&str; 2] = ["sources.add_server", "sources.edit_server"];

/// A part of what the library wrote about a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ServerPart {
    /// The name.
    Name,
    /// The protocol.
    Protocol,
    /// What it answers with, by its stored name.
    Records,
    /// The address: the URL, or the host and the port.
    Address,
    /// The databases searched.
    Databases,
    /// The record format asked for: the SRU version and schema, or the syntax.
    Format,
    /// The character set.
    Charset,
    /// The search indexes, named without values: a list is not one value.
    Indexes,
    /// The attributes of a Z39.50 search, without values for the same reason.
    Attributes,
    /// The time limit, in seconds.
    TimeLimit,
    /// The country.
    Country,
    /// The group and the login.
    Login,
    /// The password, never with a value.
    Password,
    /// Whether it may be on the library's own network, `true` or `false`.
    OwnNetwork,
}

/// The parts of `entry` in the order of the form, each with its text.
#[must_use]
pub fn server_parts(entry: &ServerEntry) -> [(ServerPart, String); 11] {
    let (protocol, address, databases, format, charset) = match &entry.access {
        ServerAccess::Sru(sru) => (
            "SRU",
            sru.url.clone(),
            String::new(),
            format!("{} {}", sru.version.as_str(), sru.record_schema),
            String::new(),
        ),
        ServerAccess::Z3950(z3950) => (
            "Z39.50",
            format!("{}:{}", z3950.host, z3950.port),
            z3950.databases.join(", "),
            z3950.syntax.as_str().to_owned(),
            z3950.charset.as_str().to_owned(),
        ),
    };
    let login = [&entry.login.group, &entry.login.name]
        .into_iter()
        .filter(|text| !text.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" / ");
    [
        (ServerPart::Name, entry.name.clone()),
        (ServerPart::Protocol, protocol.to_owned()),
        (ServerPart::Records, entry.records.as_str().to_owned()),
        (ServerPart::Address, address),
        (ServerPart::Databases, databases),
        (ServerPart::Format, format),
        (ServerPart::Charset, charset),
        (ServerPart::TimeLimit, entry.timeout_seconds.to_string()),
        (
            ServerPart::Country,
            entry.country.clone().unwrap_or_default(),
        ),
        (ServerPart::Login, login),
        (ServerPart::OwnNetwork, entry.own_network.to_string()),
    ]
}

/// The parts that differ between two entries, in the order of the form. The state is not
/// one of them: it has its own command.
#[must_use]
pub fn server_changes(before: &ServerEntry, after: &ServerEntry) -> Vec<PartChange> {
    let mut changes: Vec<PartChange> = server_parts(before)
        .into_iter()
        .zip(server_parts(after))
        .filter(|((_, was), (_, became))| was != became)
        .map(|((part, was), (_, became))| PartChange {
            part: Part::Server(part),
            values: Some((was, became)),
        })
        .collect();
    let indexes = |entry: &ServerEntry| match &entry.access {
        ServerAccess::Sru(sru) => sru.fields.clone(),
        ServerAccess::Z3950(_) => std::collections::BTreeMap::new(),
    };
    if indexes(before) != indexes(after) {
        changes.push(PartChange {
            part: Part::Server(ServerPart::Indexes),
            values: None,
        });
    }
    let query = |entry: &ServerEntry| match &entry.access {
        ServerAccess::Sru(_) => QuerySettings::default(),
        ServerAccess::Z3950(z3950) => z3950.query.clone(),
    };
    if query(before) != query(after) {
        changes.push(PartChange {
            part: Part::Server(ServerPart::Attributes),
            values: None,
        });
    }
    if before.login.password != after.login.password {
        changes.push(PartChange {
            part: Part::Server(ServerPart::Password),
            values: None,
        });
    }
    changes
}

/// The line of a change of the list, against the entry before it.
pub(super) fn line(
    entry: &TrailEntry,
    command: &ServerCommand,
    earlier: Option<&TrailEntry>,
) -> What {
    let kind = entry.kind.as_str();
    let done = |what: &str| What::Done {
        kind: format!("{kind}.{what}"),
        barcode: None,
        patron: None,
        exception: None,
        chosen_due: None,
    };
    match command {
        ServerCommand::Edit { entry: after, .. } => match earlier.and_then(entry_of) {
            Some(before) => What::Changed(server_changes(&before, after)),
            None => What::ChangedWhole,
        },
        ServerCommand::SetState { state, .. } => done(match state {
            ServerState::InUse => "in_use",
            ServerState::Listed => "listed",
            ServerState::Hidden => "hidden",
        }),
        ServerCommand::Move { step, .. } => done(match step {
            Step::Up => "up",
            Step::Down => "down",
        }),
        ServerCommand::Add(_)
        | ServerCommand::Remove { .. }
        | ServerCommand::Mark { .. }
        | ServerCommand::Heard(_)
        | ServerCommand::Discovery(_)
        | ServerCommand::EnterFromFile(_)
        | ServerCommand::MigrateKoha(_)
        | ServerCommand::Import(_) => What::Done {
            kind: kind.to_owned(),
            barcode: None,
            patron: None,
            exception: None,
            chosen_due: None,
        },
    }
}

/// Everything a logged addition or edit wrote about its server.
fn entry_of(logged: &TrailEntry) -> Option<ServerEntry> {
    match serde_json::from_str::<WriteCommand>(&logged.command).ok()? {
        WriteCommand::SourceServers(
            ServerCommand::Add(entry) | ServerCommand::Edit { entry, .. },
        ) => Some(*entry),
        _ => None,
    }
}
