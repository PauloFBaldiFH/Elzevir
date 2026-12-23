// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers the switch from Koha brings, against what Koha 26.05 answered about the same
//! ones (docs/specs/catalog/copy-cataloging.md, items 9 to 9i): which servers its search
//! pages offer, in which order, which are marked, and where and what each one is asked.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test over a recording"
)]

use std::collections::{BTreeSet, HashMap};

use elzevir_app::drafts::{DraftField, DraftQuery, TypedQuery};
use elzevir_app::koha_migration::{ServerLeftOut, ServerNote, SourceServersRead, plan};
use elzevir_app::source_servers::{
    MAX_TIMEOUT_SECONDS, RecordCharset, RecordSyntax, ServerAccess, ServerEntry, ServerState,
};
use elzevir_sources::cql;
use jiff::civil::date;
use jiff::tz::TimeZone;

const RECORDED: &str = include_str!("data/koha-source-servers-oracle.sql");

/// A server as one of Koha's search pages offers it.
struct Offered {
    records: &'static str,
    name: &'static str,
    marked: bool,
    address: &'static str,
    /// The query of an SRU server, or the databases of a Z39.50 one.
    asked: &'static str,
    syntax: &'static str,
    user: bool,
}

fn offered() -> Vec<Offered> {
    RECORDED
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.strip_prefix("-- ")?.split('\t').collect();
            let [records, name, mark, address, asked, syntax, user] = cells[..] else {
                return None;
            };
            Some(Offered {
                records,
                name,
                marked: mark == "marked",
                address,
                asked,
                syntax,
                user: user == "user",
            })
        })
        .collect()
}

fn read() -> SourceServersRead {
    plan(RECORDED.as_bytes(), date(2026, 12, 23), &TimeZone::UTC)
        .unwrap()
        .source_servers
}

/// The clauses of a query, whose order says nothing: they are joined by `and`.
fn clauses(query: &str) -> BTreeSet<&str> {
    query.split(" and ").collect()
}

/// The query of the recording, for a server with these indexes.
fn query(entry: &ServerEntry, fields: &HashMap<DraftField, String>) -> String {
    if entry.records.as_str() == "authority" {
        // The words of the recording, each under the index of its field or of any field.
        return [
            (DraftField::PersonalName, "Assis"),
            (DraftField::Name, "Machado"),
            (DraftField::Any, "Capitu"),
        ]
        .map(
            |(field, value)| match fields.get(&field).or_else(|| fields.get(&DraftField::Any)) {
                Some(index) => format!("{index}=\"{value}\""),
                None => format!("\"{value}\""),
            },
        )
        .join(" and ");
    }
    let typed = TypedQuery {
        title: "Dom Casmurro",
        isbn: "9788535902771",
        author: "Assis",
        any: "Capitu",
        ..TypedQuery::default()
    };
    cql(&DraftQuery::new(&typed).unwrap(), fields)
}

#[test]
fn each_server_is_asked_as_koha_asked_it() {
    let read = read();
    for records in ["biblio", "authority"] {
        let offered: Vec<Offered> = offered()
            .into_iter()
            .filter(|server| server.records == records)
            // Elzevir does not read its format, and the report says so.
            .filter(|server| server.syntax != "PICAMARC")
            .collect();
        let servers: Vec<&ServerEntry> = read
            .servers
            .iter()
            .filter(|server| (server.records.as_str() == "authority") == (records == "authority"))
            .collect();
        let names = |servers: Vec<&str>| servers.join(", ");
        assert_eq!(
            names(servers.iter().map(|s| s.name.as_str()).collect()),
            names(offered.iter().map(|s| s.name).collect()),
        );
        for (server, koha) in servers.into_iter().zip(offered) {
            let name = koha.name;
            // The one difference: a server that needs a password waits for it.
            let asked = koha.marked && !koha.user;
            assert_eq!(server.state == ServerState::InUse, asked, "{name}");
            match &server.access {
                ServerAccess::Z3950(access) => {
                    let address = format!("{} {}", access.host, access.port);
                    assert_eq!(address, koha.address, "{name}");
                    assert_eq!(access.databases.join("+"), koha.asked, "{name}");
                    assert_eq!(
                        access.syntax.as_str().to_ascii_uppercase(),
                        koha.syntax,
                        "{name}"
                    );
                }
                ServerAccess::Sru(access) => {
                    // Koha writes the usual port of the scheme too.
                    let usual = koha.address.replacen(".org:80/", ".org/", 1);
                    let usual = usual.replacen(".org:443/", ".org/", 1);
                    assert_eq!(access.url, usual, "{name}");
                    let fields = access.fields.clone().into_iter().collect();
                    assert_eq!(
                        clauses(&query(server, &fields)),
                        clauses(koha.asked),
                        "{name}"
                    );
                }
            }
        }
    }
}

#[test]
fn what_koha_had_and_the_list_does_not_take_is_named() {
    let read = read();
    let named = |note| read.notes.get(&note).cloned().unwrap_or_default();
    assert_eq!(named(ServerNote::Password), ["Alfa"]);
    assert_eq!(named(ServerNote::Transformation), ["Seguro"]);
    assert_eq!(named(ServerNote::Libraries), ["Zeta"]);
    assert_eq!(named(ServerNote::TimeLimit), ["beta"]);
    assert_eq!(named(ServerNote::SearchFields), ["Nomes SRU", "Beta SRU"]);
    assert_eq!(read.notes.len(), 5);
    assert_eq!(
        read.left,
        [("Outro formato".to_owned(), ServerLeftOut::Format)]
    );
    let one = |name: &str| read.servers.iter().find(|s| s.name == name).unwrap();
    assert_eq!(one("beta").timeout_seconds, MAX_TIMEOUT_SECONDS);
    // Two servers have the name, and only the second had attributes.
    let every: Vec<String> = read
        .servers
        .iter()
        .filter(|server| server.name == "Alfa")
        .map(|server| match &server.access {
            ServerAccess::Z3950(access) => access.query.every.to_string(),
            ServerAccess::Sru(_) => panic!("{server:?}"),
        })
        .collect();
    assert_eq!(every, ["", "4=1"]);
    let ServerAccess::Z3950(access) = &one("Sem ordem").access else {
        panic!("{read:?}");
    };
    assert_eq!(
        (access.syntax, access.charset),
        (RecordSyntax::Unimarc, RecordCharset::Iso5426)
    );
    let kept = format!("{read:?}");
    assert!(RECORDED.contains("segredo-ficticio") && !kept.contains("segredo"));
    let with_login = read.servers.iter().find(|s| s.needs_password()).unwrap();
    assert_eq!(
        (&*with_login.name, &*with_login.login.name),
        ("Alfa", "ficticio")
    );
}
