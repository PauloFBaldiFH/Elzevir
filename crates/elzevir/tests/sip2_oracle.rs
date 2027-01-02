// SPDX-License-Identifier: GPL-3.0-or-later
//! Each message of the Koha SIP2 recording is answered the same by the Elzevir server
//! (docs/specs/circulation/sip2.md; `scenarios/circulacao/sip2.koha.json`, recorded with
//! `tools/sip2-recorder`). The greeting is the known deviation
//! DEV-0004.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests: a missing code or field fails the test"
)]

#[expect(
    dead_code,
    reason = "the replay adds its own patron and Item, with the recording's card and call number"
)]
mod oracle;

use std::collections::BTreeSet;
use std::io::{self, Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, ItemNotes, ItemStatus, NewInstance, NewItem,
    NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{PatronCommand, PatronFields, PatronOutput, ReadingHistory};
use elzevir_app::sip_terminals::{FiledTerminal, SipTerminals as _, TerminalCommand, TerminalWays};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_sip2::{Desk, Terminator, checksum, serve, verify_checksum};
use jiff::Zoned;
use jiff::civil::date;
use oracle::{Library, RecordedRules, submit};
use serde::Deserialize;

/// The day of the recording, as SIP2 writes it before the time of day.
const DAY: &str = "20261219    ";
/// The OPAC password of the replay's patron.
const PATRON_PASSWORD: &str = "leitura-segura";

#[derive(Deserialize)]
struct Recording {
    institution: String,
    exchanges: Vec<Exchange>,
}

#[derive(Deserialize)]
struct Exchange {
    name: String,
    request: String,
    response: String,
}

/// The messages a terminal sends, then what the server wrote back.
struct Wire {
    sent: Cursor<Vec<u8>>,
    answered: Vec<u8>,
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.sent.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.answered.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the oracle held: the branch, a patron with the recording's card and an Item with
/// its barcode, title and call number. The oracle has no `renewalperiod`, so its renewal kept
/// the due date, and ours is refused (docs/specs/circulation/renewal.md, item 5a).
/// The one Item of the recording, at `branch`.
fn item(branch: &str) -> ItemData {
    ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some("ITEM".to_owned()),
        inventory_number: None,
        home_branch: branch.to_owned(),
        holding_branch: branch.to_owned(),
        item_type: "BK".to_owned(),
        call_number: Some("310.62 P94".to_owned()),
        location: None,
        collection: None,
        price: None,
        replacement_price: None,
        copy_number: None,
        status: ItemStatus::default(),
        acquired_on: None,
        notes: ItemNotes::default(),
        origin: elzevir_app::catalog::ItemOrigin::default(),
    }
}

/// The replay's patron, who signs in with [`PATRON_PASSWORD`].
fn add_patron(library: &Library, branch: &str) {
    let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "PATRON".to_owned(),
            surname: "Leitora".to_owned(),
            first_name: Some("Ana".to_owned()),
            second_email: None,
            // Koha sends the first name even so (patrons.md, section 5).
            preferred_name: Some("Bia".to_owned()),
            external_id: None,
            cpf: None,
            date_of_birth: Some(date(1990, 1, 1)),
            email: Some("ana@example.org".to_owned()),
            phone: Some("4499990000".to_owned()),
            mobile_number: None,
            address: Some("Rua A, 1".to_owned()),
            branch: library.branches[branch],
            category: library.category,
            enrolled: date(2026, 1, 1),
            // Far away: near its end, the terminal also says when the enrolment ends.
            expires: Some(date(2099, 12, 31)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PATRON_PASSWORD).unwrap()),
        }),
    )
    .unwrap();
}

fn library(dir: &tempfile::TempDir, branch: &str) -> Library {
    let codes: BTreeSet<(bool, String)> =
        [(true, branch.to_owned()), (false, "BK".to_owned())].into();
    // The recording shows the category's code, `B`; Elzevir shows its name.
    let library = Library::new(dir, &codes, branch, "B");
    let rules: Vec<RecordedRules> = serde_json::from_str(
        r#"[{"context": {"library_id": "*", "patron_category_id": "*", "item_type_id": "*"},
             "rules": {"issuelength": "14", "maxissueqty": "5", "renewalsallowed": "2",
                       "lengthunit": "days", "daysmode": "Datedue"}}]"#,
    )
    .unwrap();
    library.set_rules(&rules).unwrap();
    // The oracle's branch closes on weekends, so a loan due on a Saturday is due on Monday
    // (`scenarios/circulacao/devolucao-renovacao.koha.json`, `calendar`).
    for weekday in [0, 6] {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch: library.branches[branch],
                action: CalendarAction::CloseWeekday {
                    weekday,
                    text: HolidayText {
                        title: "Fim de semana".to_owned(),
                        description: None,
                    },
                },
            })),
        )
        .unwrap();
    }
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "ITEMTITLE".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "ITEMTITLE".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: item(branch),
        }))),
    )
    .unwrap();
    add_patron(&library, branch);
    submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "LOGIN".to_owned(),
            password_hash: hash_password("PASSWORD").unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    )
    .unwrap();
    library
}

/// `message` as the recorder sent it: with the sequence and the checksum.
fn checksummed(message: &str, sequence: usize) -> String {
    let body = format!("{message}AY{}AZ", sequence % 10);
    format!("{body}{:04X}", checksum(body.as_bytes()))
}

/// The response without its time of day, which differs by the second, and without the
/// checksum, which covers it; the sequence stays.
fn comparable(response: &str) -> String {
    let mut text = response.to_owned();
    if let Some(at) = text.rfind("AZ")
        && text.len() - at == 6
    {
        text.truncate(at + 2);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find(DAY) {
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let time = after.get(12..18).unwrap_or_default();
        if time == "235900" {
            out.push_str(after.get(..18).unwrap_or(after));
        } else {
            out.push_str(DAY);
            out.push_str("NOW___");
        }
        rest = after.get(18..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The recording's placeholders for the patron's personal fields, and the deviations.
fn as_recorded(ours: &str) -> String {
    ours.replace("Ana Leitora", "NAME")
        .replace("|BDRua A, 1|", "|BDADDRESS|")
        .replace("|BEana@example.org|", "|BEEMAIL|")
        .replace("|BF4499990000|", "|BFPHONE|")
        .replace("|PB19900101|", "|PBBIRTH|")
}

fn with_deviations(koha: &str) -> String {
    // DEV-0004: the greeting.
    let koha = koha.replace("Greetings from Koha.", "Greetings from Elzevir.");
    // DEV-0086: the checkout recorded twice in one second is one checkout.
    if koha.starts_with("121YNY") {
        koha.replacen("121YNY", "121NNY", 1)
            .replace("|AFItem already checked out to you: renewing item.|", "|")
    } else if koha.starts_with("301YNN") {
        // DEV-0090: without `renewalperiod` the renewal gives no more time, so it is refused.
        let (start, dated) = koha.split_once("|AH").unwrap();
        let (_, branch) = dated.split_once("|AO").unwrap();
        let (branch, rest) = branch.split_once("|AY").unwrap();
        format!("{start}|AH|AO{branch}|AFRenewal gives no later due date|AY{rest}")
            .replacen("301YNN", "300NUN", 1)
    } else {
        koha
    }
}

#[test]
fn every_recorded_message_is_answered_as_koha_answered_it() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/circulacao/sip2.koha.json");
    let recording: Recording =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir, &recording.institution);
    let store = Arc::new(library.store);
    let terminal = FiledTerminal {
        login: "LOGIN".to_owned(),
        branch: recording.institution.clone(),
        ways: TerminalWays {
            terminator: Terminator::Cr,
            ..TerminalWays::default()
        },
    };
    store
        .change_terminals(None, TerminalCommand::EnterFromFile(vec![terminal]))
        .unwrap();
    let desk = Desk {
        staff: Arc::clone(&store) as _,
        patrons: Arc::clone(&store) as _,
        messages: Arc::clone(&store) as _,
        accounts: Arc::clone(&store) as _,
        loans: Arc::clone(&store) as _,
        self_check: Arc::clone(&store) as _,
        policy: Arc::clone(&store) as _,
        currency: Some("REA".to_owned()),
        terminals: Arc::clone(&store) as _,
        sign_ins: Arc::default(),
        attempts: Arc::default(),
        clock: Arc::new(|| {
            "2026-12-19T20:37:36-03:00[America/Sao_Paulo]"
                .parse::<Zoned>()
                .unwrap()
        }),
        board: Arc::default(),
        log: Arc::new(|_| {}),
    };
    let mut sent = Vec::new();
    for (sequence, exchange) in recording.exchanges.iter().enumerate() {
        // The recording hides the password the terminal sent; the replay sends its patron's.
        let request = exchange
            .request
            .replace("|ADPATRON-PASSWORD|", &format!("|AD{PATRON_PASSWORD}|"));
        sent.extend_from_slice(checksummed(&request, sequence).as_bytes());
        sent.push(b'\r');
    }
    let mut wire = Wire {
        sent: Cursor::new(sent),
        answered: Vec::new(),
    };
    serve(&mut wire, None, &desk).unwrap();
    let answered = String::from_utf8(wire.answered).unwrap();
    let ours: Vec<&str> = answered.split_terminator('\r').collect();
    assert_eq!(ours.len(), recording.exchanges.len(), "{answered}");
    let mut differences = Vec::new();
    for (exchange, ours) in recording.exchanges.iter().zip(ours) {
        if ours.contains("AY") {
            assert!(
                verify_checksum(ours.as_bytes()),
                "{}: {ours}",
                exchange.name
            );
        }
        let koha = comparable(&with_deviations(&exchange.response));
        let ours = comparable(&as_recorded(ours));
        if koha != ours {
            differences.push(format!("{}\n  koha: {koha}\n  ours: {ours}", exchange.name));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
