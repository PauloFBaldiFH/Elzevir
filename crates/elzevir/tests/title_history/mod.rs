// SPDX-License-Identifier: GPL-3.0-or-later
//! A serial that changed its name twice, on the three screens that show it: the family,
//! the OPAC and the page of its closed subscription (docs/specs/catalog/linking-entries.md,
//! items 19 to 21; evolution roadmap item W3-11). Every title is fictional.

use std::collections::BTreeSet;
use std::num::NonZeroU16;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_marc::{Field, Record, Subfield, Tag};
use jiff::civil::date;

use super::{assert_status, library, open, request, sign_in, start, submit};

fn field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn serial(number: &str, title: &str, links: Vec<Field>) -> Record {
    let control = |tag: [u8; 3], value: &str| Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    let mut fields = vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        field(*b"245", *b"00", &[(b'a', title)]),
    ];
    fields.extend(links);
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields,
    }
}

/// The bulletin (1) became a review (2), which became a journal (3) that has a supplement
/// the library does not. Only the first two say so: the journal says nothing of its past.
fn renamed(data: &Path) {
    let store = open(data);
    let mut file = Vec::new();
    for record in [
        serial(
            "1",
            "Boletim do Farol",
            vec![field(
                *b"785",
                *b"00",
                &[(b't', "Revista da Costa"), (b'w', "(XX-Ficticia)2")],
            )],
        ),
        serial(
            "2",
            "Revista da Costa",
            vec![field(
                *b"785",
                *b"00",
                &[(b't', "Jornal das Marés"), (b'w', "(XX-Ficticia)3")],
            )],
        ),
        serial(
            "3",
            "Jornal das Marés",
            vec![field(
                *b"770",
                *b"0 ",
                &[
                    (b't', "Caderno de Conchas"),
                    (b'd', "Recife"),
                    (b'x', "0000-0019"),
                ],
            )],
        ),
    ] {
        record.write_iso2709(&mut file).unwrap();
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
}

/// The text of the first element of `page` that starts with `opening`, up to `closing`.
fn text(page: &str, opening: &str, closing: &str) -> String {
    let (_, rest) = page
        .split_once(opening)
        .unwrap_or_else(|| panic!("no {opening} in {page}"));
    let inner = rest.split_once(closing).unwrap().0;
    let plain: String = inner
        .split('<')
        .map(|part| part.split_once('>').map_or("", |(_, text)| text))
        .collect::<Vec<_>>()
        .join(" ");
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn history(page: &str) -> String {
    text(
        page,
        "<ol class=\"field-value title-history-list\"",
        "</ol>",
    )
}

#[test]
fn a_serial_renamed_twice_shows_its_whole_chain_in_the_family_and_in_the_opac() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    renamed(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let block = |id: i64, level: &str, cookie: &str| {
        let path = format!("/equipe/acervo/instancia/{id}/resumo?level={level}");
        request(address, "GET", &path, cookie, "")
    };
    for (id, expected) in [
        (
            1,
            "Boletim do Farol (this title) continued by Revista da Costa continued by \
             Jornal das Marés",
        ),
        (
            2,
            "continuation of Boletim do Farol Revista da Costa (this title) continued by \
             Jornal das Marés",
        ),
        (
            3,
            "continuation of Boletim do Farol continuation of Revista da Costa Jornal das \
             Marés (this title)",
        ),
    ] {
        let family = block(id, "work", &cat);
        assert_eq!(history(&family), expected, "{family}");
        assert!(!block(id, "instance", &cat).contains("title-history"));
        let record = request(address, "GET", &format!("/record/{id}"), "", "");
        assert_status(&record, 200);
        assert_eq!(history(&record), expected, "{record}");
    }
    // The family opens families, and the OPAC opens records.
    let family = block(1, "work", &cat);
    assert!(family.contains("href=\"/equipe/acervo"), "{family}");
    let record = request(address, "GET", "/record/1", "", "");
    assert!(record.contains("<a href=\"/record/3\">Jornal das Marés</a>"));
    // Nor does the raw statement of the ontology show beside the lines.
    assert!(!family.contains("XX-Ficticia"), "{family}");
    // What the library does not have is said with what helps to look for it.
    let line = text(
        &block(3, "work", &cat),
        "class=\"field-row host-entry link-entry\"",
        "</div>",
    );
    assert!(!line.is_empty());
    let whole = block(3, "work", &cat);
    assert!(
        whole.contains("Caderno de Conchas <span class=\"muted\">· Recife · 0000-0019</span>"),
        "{whole}"
    );
    drop(server);
}

#[test]
fn a_title_hidden_from_the_opac_is_named_without_a_link() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    renamed(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE instances SET opac_hidden = 1 WHERE id = 3", [])
        .unwrap();
    let (server, address) = start(data.path());
    let record = request(address, "GET", "/record/1", "", "");
    assert!(history(&record).ends_with("continued by Jornal das Marés"));
    assert!(!record.contains("/record/3"), "{record}");
    drop(server);
}

#[test]
fn a_closed_subscription_goes_to_the_one_of_the_title_that_continued_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    renamed(data.path());
    let store = open(data.path());
    let WriteOutput::StaffCreated(actor) = submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "assinaturas".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: BTreeSet::from([
                Permission::StaffInterface,
                Permission::CreateSubscriptions,
                Permission::RenewSubscriptions,
            ]),
        }),
    ) else {
        panic!("no staff account")
    };
    for instance in [1, 3] {
        let draft = SubscriptionDraft {
            instance: InstanceId(instance),
            branch: BranchId(1),
            sublocation: None,
            collection: None,
            adds_items: false,
            item_policy: None,
            previous_policy: None,
            vendor: None,
            frequency: FrequencyId(7),
            pattern: PatternId(1),
            language: None,
            terms: Terms {
                first_issue: date(2026, 1, 15),
                start: date(2026, 1, 1),
                length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
                typed_end: None,
                grace_days: 0,
                irregular: BTreeSet::new(),
                skip_numbers: false,
                values: [1, 0, 0],
                inner: [0, 0, 0],
                call_number: None,
                note: None,
                staff_note: None,
            },
            history: HistorySettings::default(),
        };
        let command = SubscriptionCommand::Create {
            draft: Box::new(draft),
        };
        Subscriptions::change(&store, actor, command).unwrap();
    }
    store.shutdown().unwrap();
    let close = |id: i64| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id])
            .unwrap();
    };
    let notice = "class=\"codes-alert subscription-successor\"";
    let (server, address) = start(data.path());
    let session = sign_in(address, "assinaturas");
    let page = |id: i64| {
        let path = format!("/equipe/periodicos/assinaturas/{id}");
        request(address, "GET", &path, &session, "")
    };
    // An open one has the history and says nothing of a successor.
    let open = page(1);
    assert!(history(&open).starts_with("Boletim do Farol (this title)"));
    assert!(!open.contains(notice), "{open}");
    close(1);
    // The review, in between, has no subscription: the journal's is the one that goes on.
    let closed = page(1);
    assert_eq!(
        text(&closed, notice, "</p>"),
        "This title continues as Jornal das Marés · Subscription 2"
    );
    assert!(closed.contains("href=\"/equipe/periodicos/assinaturas/2\""));
    close(2);
    assert_eq!(
        text(&page(1), notice, "</p>"),
        "This title continues as Revista da Costa"
    );
    // The last title was continued by none.
    assert!(!page(2).contains(notice));
    drop(server);
}
