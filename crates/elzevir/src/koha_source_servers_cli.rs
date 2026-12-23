// SPDX-License-Identifier: GPL-3.0-or-later
//! The Z39.50 and SRU servers of `switch-from-koha`
//! (docs/specs/catalog/copy-cataloging.md, items 9 to 9i).

use std::fmt::Write as _;

use elzevir_app::koha_migration::{KohaPlan, ServerLeftOut, ServerNote, SourceServersRead};
use elzevir_app::source_servers::{Brought, ServerCommand, ServerOutput, SourceServers as _};
use elzevir_store::ElzevirStore;

/// The servers, in one command, after those the list already has.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<Brought, String> {
    let servers = &plan.source_servers.servers;
    if servers.is_empty() {
        return Ok(Brought::default());
    }
    match store.change_server(None, ServerCommand::MigrateKoha(servers.clone())) {
        Ok(ServerOutput::Brought(brought)) => Ok(brought),
        Ok(_) => Err("unexpected answer from the store".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

const fn left_out(why: ServerLeftOut) -> &'static str {
    match why {
        ServerLeftOut::Address => "the host or the port is not an address",
        ServerLeftOut::Database => "the database name cannot be asked",
        ServerLeftOut::Format => "Elzevir does not read its record format",
    }
}

const fn note(note: ServerNote) -> &'static str {
    match note {
        ServerNote::Password => {
            "need a user or a password, which does not come: type it again, then ask the server"
        }
        ServerNote::Transformation => {
            "had an XSLT over their records, which has no equivalent: check a record of each"
        }
        ServerNote::Attributes => {
            "had query attributes that Elzevir does not read: check a search of each"
        }
        ServerNote::Libraries => {
            "were limited to some libraries and come for all: each operator chooses the servers asked"
        }
        ServerNote::Options => "had SRU options that Elzevir does not have",
        ServerNote::SearchFields => "had search indexes for fields that Elzevir does not search",
        ServerNote::Charset => {
            "had a character set that Elzevir does not read in this format: each record says its own"
        }
        ServerNote::TimeLimit => "had a time limit above 60 seconds, now 60",
        ServerNote::Name => "had no name or one too long: check it",
    }
}

/// The report: counts, and the names of the servers that need attention, which are the
/// library's settings. A user, a password or the value of an option is never in it.
pub(crate) fn report(read: &SourceServersRead, done: &Brought) -> String {
    let mut text = format!(
        "servers to copy records from: {} brought, {} of them in use\n",
        done.entered.len(),
        done.in_use
    );
    // Writing to a String cannot fail.
    for (why, names) in &read.notes {
        writeln!(text, "servers that {}: {}", note(*why), names.join("; ")).unwrap_or_default();
    }
    for (name, new) in &done.renamed {
        writeln!(
            text,
            "server with the name of another, now \"{new}\": {name}"
        )
        .unwrap_or_default();
    }
    if !done.listed.is_empty() {
        writeln!(
            text,
            "servers not brought again, at an address already in the list: {}",
            done.listed.join("; ")
        )
        .unwrap_or_default();
    }
    for (name, why) in &read.left {
        writeln!(text, "server left out because {}: {name}", left_out(*why)).unwrap_or_default();
    }
    text
}
