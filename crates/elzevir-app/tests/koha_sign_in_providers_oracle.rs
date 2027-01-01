// SPDX-License-Identifier: GPL-3.0-or-later
//! The providers the switch from Koha brings, against what Koha 26.05 did with the same ones
//! (docs/specs/operations/institutional-login.md, items 45 to 48): who entered by each, in
//! which interface, and what was done with them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test over a recording"
)]

use std::collections::BTreeSet;

use elzevir_app::koha_migration::{ProviderLeftOut, ProviderNote, SignInProvidersRead, plan};
use elzevir_app::sign_in_providers::SecretState;
use jiff::civil::date;
use jiff::tz::TimeZone;

const RECORDED: &str = include_str!("data/koha-sign-in-providers-oracle.sql");

/// The description of each provider of the recording, by its code.
const NAMES: [(&str, &str); 6] = [
    ("campus", "Universidade Fictícia"),
    ("google", "Conta Google"),
    ("todos", "Google de todos"),
    ("alunos", "Só alunos"),
    ("antigo", "Protocolo antigo"),
    ("ninguem", "Sem domínio"),
];

fn read() -> SignInProvidersRead {
    plan(RECORDED.as_bytes(), date(2026, 12, 31), &TimeZone::UTC)
        .unwrap()
        .sign_in_providers
}

/// The lines of the recording that begin with `kind`, without it.
fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    RECORDED
        .lines()
        .filter_map(|line| line.strip_prefix("-- ")?.strip_prefix(kind))
        .map(|line| line.trim_start_matches('\t').split('\t').collect())
        .collect()
}

/// The providers of which a line `is` so, by name.
fn told(is: impl Fn(&str, bool, bool, bool) -> bool) -> BTreeSet<&'static str> {
    lines("enters")
        .into_iter()
        .filter_map(|cells| {
            let [code, interface, _, enters, made, changed] = cells[..] else {
                panic!("{cells:?}");
            };
            is(
                interface,
                enters == "yes",
                made == "made",
                changed == "changed",
            )
            .then(|| NAMES.iter().find(|(known, _)| *known == code).unwrap().1)
        })
        .collect()
}

#[test]
fn what_each_provider_did_in_koha_is_what_the_report_says() {
    let read = read();
    let left: BTreeSet<&str> = read.left.iter().map(|(name, _)| name.as_str()).collect();
    let noted = |notes: &[ProviderNote]| -> BTreeSet<&str> {
        notes
            .iter()
            .filter_map(|note| read.notes.get(note))
            .flatten()
            .map(String::as_str)
            .collect()
    };
    let brought = |names: BTreeSet<&'static str>| -> BTreeSet<&str> {
        names.difference(&left).copied().collect()
    };
    assert_eq!(
        noted(&[
            ProviderNote::PatronsByEmail,
            ProviderNote::PatronsByCardNumber,
            ProviderNote::PatronsByUserName,
        ]),
        brought(told(|interface, enters, _, _| interface == "opac" && enters))
    );
    assert_eq!(
        noted(&[ProviderNote::Staff]),
        brought(told(
            |interface, enters, _, _| interface == "staff" && enters
        ))
    );
    assert_eq!(
        noted(&[ProviderNote::MadePatrons, ProviderNote::MadeStaff]),
        brought(told(|_, _, made, _| made))
    );
    assert_eq!(
        noted(&[ProviderNote::Updated]),
        brought(told(|_, _, _, changed| changed))
    );
    let entered = told(|_, enters, _, _| enters);
    let nobody: BTreeSet<&str> = NAMES
        .iter()
        .map(|(_, name)| *name)
        .filter(|name| !entered.contains(name) && !left.contains(name))
        .collect();
    assert_eq!(noted(&[ProviderNote::Unused]), nobody);
}

#[test]
fn the_patron_was_found_by_what_the_report_says_and_the_first_of_two_was_taken() {
    let read = read();
    for cells in lines("finds") {
        let [code, by, found] = cells[..] else {
            panic!("{cells:?}");
        };
        let (_, name) = NAMES.iter().find(|(known, _)| *known == code).unwrap();
        let (note, patron) = match by {
            "email" => (ProviderNote::PatronsByEmail, "Primeira"),
            "cardnumber" => (ProviderNote::PatronsByCardNumber, "Segunda"),
            _ => (ProviderNote::PatronsByUserName, "Segunda"),
        };
        assert_eq!(found, patron, "{code}");
        let silent = read.left.iter().any(|(left, _)| left == name)
            || read.notes[&ProviderNote::Unused]
                .iter()
                .any(|unused| unused == name);
        let named = read
            .notes
            .get(&note)
            .is_some_and(|names| names.iter().any(|one| one == name));
        assert_eq!(named, !silent, "{code}");
    }
}

#[test]
fn what_comes_is_the_address_without_its_ending_and_never_the_secret() {
    let read = read();
    let brought: Vec<(&str, &str, &str, String)> = read
        .providers
        .iter()
        .map(|entry| {
            assert_eq!(entry.secret, SecretState::Needed);
            (
                &*entry.name,
                &*entry.issuer,
                &*entry.client_id,
                entry.domains.join(" "),
            )
        })
        .collect();
    let none = String::new;
    assert_eq!(
        brought,
        [
            (
                "Universidade Fictícia",
                "https://login.ficticia.example/realms/campus",
                "biblioteca",
                none()
            ),
            (
                "Conta Google",
                "https://accounts.google.com",
                "biblioteca",
                "ficticia.example aluno.ficticia.example".to_owned()
            ),
            (
                "Só alunos",
                "https://alunos.ficticia.example",
                "biblioteca",
                none()
            ),
            (
                "Sem domínio",
                "https://ninguem.ficticia.example",
                "biblioteca",
                none()
            ),
        ]
    );
    assert_eq!(
        read.left,
        [
            ("Google de todos".to_owned(), ProviderLeftOut::Domains),
            ("Protocolo antigo".to_owned(), ProviderLeftOut::NoDocument),
        ]
    );
    assert!(RECORDED.contains("segredo-ficticio"));
    assert!(!format!("{read:?}").contains("segredo-ficticio"));
}
