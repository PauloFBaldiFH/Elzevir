// SPDX-License-Identifier: GPL-3.0-or-later
//! The checkout and check-in notices through the real store
//! (docs/specs/circulation/message-preferences.md, items 10 to 12).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, RenewRequest};
use elzevir_app::notices::{NoticeAbout, NoticeOutcome, NoticeQueue, TelegramChange};
use elzevir_app::patrons::PatronDesk;
use elzevir_app::patrons::{PatronCommand, PatronFields, PatronOutput, ReadingHistory};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

mod event_notices;
mod notice_languages;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn at(day: &str) -> Zoned {
    format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

/// The checkout and check-in notices by e-mail.
const BOTH: DueNotices = DueNotices {
    advance: None,
    due: None,
    renewal: None,
    hold: None,
    checkout: Some(DueNotice::email(false)),
    checkin: Some(DueNotice::email(false)),
    suggestion: None,
    serial: None,
    expiry: None,
    hold_reminder: None,
    request: None,
    recall: None,
};

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

fn named(store: &ElzevirStore, table: CodeTable, code: &str, name: &str) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table,
            code: code.to_owned(),
            name: name.to_owned(),
        }])),
    )
    .unwrap();
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    // In-house uses are recorded, so a check-in of an Item not on loan is a local use.
    let circulation = elzevir_domain::policy::CirculationFile {
        record_local_use: Some(true),
        ..elzevir_domain::policy::CirculationFile::default()
    };
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig {
            circulation,
            ..StoreConfig::default()
        },
        ElzevirHandler,
    )
    .unwrap();
    named(&store, CodeTable::Branch, "B1", "Central");
    named(&store, CodeTable::Branch, "B2", "Anexo");
    named(&store, CodeTable::ItemType, "P1", "Livros");
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let (central, annex) = (branch("Central"), branch("Anexo"));
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(
            elzevir_app::patrons::CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Until(date(2027, 12, 31)),
            },
        )),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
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
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("maxissueqty".to_owned(), Some("9".to_owned())),
                ("issuelength".to_owned(), Some("14".to_owned())),
                ("renewalsallowed".to_owned(), Some("3".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    )
    .unwrap();
    Library {
        dir,
        store,
        central,
        annex,
        category,
        instance,
    }
}

impl Library {
    /// A patron with `notices`.
    fn patron(&self, cardnumber: &str, email: Option<&str>, notices: DueNotices) -> PatronId {
        self.patron_with(cardnumber, (email, None), notices)
    }

    /// A patron with an e-mail address and a mobile number, and `notices`.
    fn patron_with(
        &self,
        cardnumber: &str,
        (email, mobile): (Option<&str>, Option<&str>),
        notices: DueNotices,
    ) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: email.map(str::to_owned),
                phone: None,
                mobile_number: mobile.map(|number| number.to_owned().try_into().unwrap()),
                address: None,
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices,
                read: None,
            }),
        )
        .unwrap();
        patron
    }

    /// A new Item of the central branch.
    fn item(&self, barcode: &str) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn lend(&self, barcode: &str, patron: PatronId, day: &str) {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.annex,
                on_site: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at(day),
            })),
        );
        assert!(
            matches!(
                done,
                Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
            ),
            "{done:?}"
        );
    }

    fn take_back(&self, barcode: &str, desk: BranchId, day: &str) {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk,
                at: at(day),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        );
        assert!(
            matches!(
                done,
                Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(_)))
            ),
            "{done:?}"
        );
    }

    /// Each notice queued: kind, transport, where it goes and status.
    fn destinations(&self) -> Vec<(String, String, Option<String>, String)> {
        let connection = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare("SELECT kind, transport, to_address, status FROM notices ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Each notice queued: kind, branch, status and its barcodes with their due days.
    fn queued(&self) -> Vec<(String, i64, String, String)> {
        let connection = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT n.kind, n.branch_id, n.status,
                        group_concat(i.barcode || coalesce(' ' || substr(x.due, 1, 10), ''),
                                     ',')
                 FROM notices n JOIN notice_items x ON x.notice_id = n.id
                 JOIN items i ON i.id = x.item_id
                 GROUP BY n.id ORDER BY n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn row(kind: &str, branch: BranchId, status: &str, items: &str) -> (String, i64, String, String) {
    (
        kind.to_owned(),
        branch.0,
        status.to_owned(),
        items.to_owned(),
    )
}

#[test]
fn a_visit_gives_one_notice_of_each_kind_until_the_sender_runs() {
    let library = library();
    let ana = library.patron("1", Some(" ana@example.org "), BOTH);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode);
    }
    library.lend("0001", ana, "2026-12-01");
    library.lend("0002", ana, "2026-12-01");
    // Returned at the annex and lent again: one check-in, and the checkout keeps one line
    // with the new due date.
    library.take_back("0001", library.annex, "2026-12-02");
    library.lend("0001", ana, "2026-12-02");
    // A renewal sends nothing until the library turns its notice on (item 12).
    let renewed = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: "0002".to_owned(),
            override_limit: true,
            exception: None,
            desk: None,
            at: at("2026-12-02"),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        })),
    );
    assert!(renewed.is_ok(), "{renewed:?}");
    // From the branch whose rules the loan follows: the Item's, not the desk's.
    assert_eq!(
        library.queued(),
        [
            row(
                "CHECKOUT",
                library.central,
                "pending",
                "0001 2026-12-16,0002 2026-12-15"
            ),
            row("CHECKIN", library.annex, "pending", "0001"),
        ]
    );
    let pending = library.store.pending_emails(10).unwrap();
    assert_eq!(pending[0].to.as_deref(), Some("ana@example.org"));
    assert_eq!(pending[0].about, NoticeAbout::Checkout);
    assert_eq!(pending[1].about, NoticeAbout::Checkin);
    assert_eq!(pending[1].library, "Anexo");
    assert_eq!(pending[1].items[0].due, None);

    // Once it went out, the next checkout starts another.
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::MarkNotice {
            notice: pending[0].id,
            outcome: NoticeOutcome::Sent,
            at: at("2026-12-02"),
        }),
    )
    .unwrap();
    library.lend("0003", ana, "2026-12-02");
    assert_eq!(library.queued().len(), 3);
    assert_eq!(
        library.queued()[2],
        row("CHECKOUT", library.central, "pending", "0003 2026-12-16")
    );
}

/// Suggestions, item 24: migration 132 rebuilds the notices for the decision kinds and
/// keeps every notice with its Items.
#[test]
fn migration_132_keeps_the_notices_and_their_items() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"), BOTH);
    library.item("0001");
    library.lend("0001", ana, "2026-12-01");
    let before = library.queued();
    let Library { dir, store, .. } = library;
    drop(store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        // Later migrations run again too, so their tables go as well.
        .execute_batch(
            "DELETE FROM due_notice_preferences WHERE kind IN ('REQUEST', 'RECALL');
             DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies;
             DROP TABLE suggestion_costs; DROP TABLE notice_suggestions; DROP TABLE authority_distinct; DROP TABLE saved_searches;
             DROP TABLE instance_parts; DROP TABLE part_keys; DROP TABLE instance_hosts; DROP TABLE host_keys; DROP TABLE control_numbers; DROP TABLE fund_users; DROP TABLE funds; DROP TABLE budgets;
             DROP TABLE koha_currencies; DROP TABLE currencies;
             DROP TABLE subscription_history; DROP TABLE serial_issues; DROP TABLE subscription_irregular;
             DROP TABLE subscriptions;
             DROP TRIGGER koha_active_hold_ended;
             DROP TABLE import_catalog_cursors; DROP TABLE content_versions; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version = 131;",
        )
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let pending = store.pending_emails(10).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].about, NoticeAbout::Checkout);
    assert_eq!(pending[0].items.len(), before.len());
}

/// docs/specs/circulation/patrons.md, item 77: the notices of the desk, as the holds, the
/// suggestions and the serial alerts, ask the same place for the address.
#[test]
fn the_notice_of_a_checkout_goes_to_the_address_of_the_choice() {
    let library = library();
    let ana = library.patron("1", Some("ana@home.example"), BOTH);
    library.item("0001");
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE patrons SET second_email = 'ana@work.example';
             UPDATE circulation_settings SET notice_email = 'both';",
        )
        .unwrap();
    library.lend("0001", ana, "2026-12-01");
    let sent = library.store.pending_emails(10).unwrap().remove(0);
    assert_eq!(
        sent.to.as_deref(),
        Some("ana@home.example, ana@work.example")
    );
}

#[test]
fn without_an_address_the_days_items_fail_in_one_notice() {
    let library = library();
    let bia = library.patron("2", None, BOTH);
    let sms = Transports {
        email: false,
        sms: true,
    };
    let caio = library.patron(
        "3",
        Some("caio@example.org"),
        DueNotices {
            checkout: Some(DueNotice {
                digest: false,
                by: sms,
            }),
            ..DueNotices::default()
        },
    );
    let dani = library.patron("4", Some("dani@example.org"), DueNotices::default());
    for barcode in ["0001", "0002", "0003", "0004", "0005", "0006"] {
        library.item(barcode);
    }
    for barcode in ["0001", "0002", "0003"] {
        library.lend(barcode, bia, "2026-12-01");
    }
    library.take_back("0001", library.central, "2026-12-02");
    library.take_back("0002", library.central, "2026-12-02");
    library.take_back("0003", library.central, "2026-12-03");
    // By mobile without a number: a failed notice; no preference, no notice.
    library.lend("0004", caio, "2026-12-01");
    library.lend("0005", dani, "2026-12-01");
    library.take_back("0004", library.central, "2026-12-02");
    library.take_back("0005", library.central, "2026-12-02");
    // A local use has no patron.
    library.take_back("0006", library.central, "2026-12-02");
    assert_eq!(
        library.queued(),
        [
            row(
                "CHECKOUT",
                library.central,
                "failed",
                "0001 2026-12-15,0002 2026-12-15,0003 2026-12-15"
            ),
            row("CHECKIN", library.central, "failed", "0001,0002"),
            row("CHECKIN", library.central, "failed", "0003"),
            row("CHECKOUT", library.central, "failed", "0004 2026-12-15"),
        ]
    );
    assert!(library.store.pending_emails(10).unwrap().is_empty());
    assert!(library.store.pending_mobiles(10).unwrap().is_empty());
}

#[test]
fn each_transport_has_its_own_notice_and_the_number_gets_the_mobile_one() {
    let library = library();
    let both = DueNotice {
        digest: false,
        by: Transports {
            email: true,
            sms: true,
        },
    };
    let notices = DueNotices {
        checkout: Some(both),
        ..DueNotices::default()
    };
    let ana = library.patron_with(
        "1",
        (Some("ana@example.org"), Some("+5544998765432")),
        notices,
    );
    // Without a number, the day's checkouts join one failed mobile notice (edge case 17).
    let bia = library.patron_with("2", (Some("bia@example.org"), None), notices);
    for barcode in ["0001", "0002", "0003", "0004"] {
        library.item(barcode);
    }
    library.lend("0001", ana, "2026-12-01");
    library.lend("0002", ana, "2026-12-01");
    library.lend("0003", bia, "2026-12-01");
    library.lend("0004", bia, "2026-12-01");
    let to = |value: &str| Some(value.to_owned());
    let notice = |transport: &str, address: Option<String>, status: &str| {
        (
            "CHECKOUT".to_owned(),
            transport.to_owned(),
            address,
            status.to_owned(),
        )
    };
    assert_eq!(
        library.destinations(),
        [
            notice("email", to("ana@example.org"), "pending"),
            notice("mobile", to("+5544998765432"), "pending"),
            notice("email", to("bia@example.org"), "pending"),
            notice("mobile", None, "failed"),
        ]
    );
    assert_eq!(
        library.queued()[3],
        row(
            "CHECKOUT",
            library.central,
            "failed",
            "0003 2026-12-15,0004 2026-12-15"
        )
    );
    let mobile = library.store.pending_mobiles(10).unwrap();
    assert_eq!(mobile.len(), 1);
    assert_eq!(mobile[0].to.as_deref(), Some("+5544998765432"));
    assert_eq!(mobile[0].items.len(), 2);
    assert_eq!(mobile[0].text, None);
    // The library's short text goes with the mobile notice, not with the e-mail
    // (message-preferences.md, item 23).
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetShortNoticeText {
            kind: elzevir_domain::notice_text::NoticeTextKind::Checkout,
            branch: None,
            language: None,
            text: Some(" {library}: {items} ".to_owned()),
            read: None,
        }),
    )
    .unwrap();
    let mobile = library.store.pending_mobiles(10).unwrap();
    assert_eq!(
        mobile[0].text.as_ref().map(|text| text.body.as_str()),
        Some("{library}: {items}")
    );
    assert_eq!(library.store.pending_emails(10).unwrap()[0].text, None);
    assert_eq!(library.store.pending_emails(10).unwrap().len(), 2);
}

/// Applies what the bot read; how many patrons each change linked.
fn read_telegram(library: &Library, changes: Vec<TelegramChange>, next: i64) -> Vec<usize> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ReadTelegram {
            changes,
            next_update: next,
            at: at("2026-12-01"),
        }),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::TelegramRead { linked })) => linked,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_linked_chat_reaches_every_patron_with_its_number_until_stop() {
    // message-preferences.md, items 25 to 27, edge cases 24, 25 and 27.
    let library = library();
    let mobile = DueNotices {
        checkout: Some(DueNotice {
            digest: false,
            by: Transports {
                email: false,
                sms: true,
            },
        }),
        ..DueNotices::default()
    };
    let number = "+5544998765432";
    let ana = library.patron_with("1", (None, Some(number)), mobile);
    let son = library.patron_with("2", (None, Some(number)), mobile);
    library.item("0001");
    library.lend("0001", ana, "2026-12-01");
    assert_eq!(library.store.telegram_offset().unwrap(), 0);
    let link = |chat| TelegramChange::Link {
        chat,
        number: number.to_owned().try_into().unwrap(),
    };
    let nobody = TelegramChange::Link {
        chat: 9,
        number: "+5544999990000".to_owned().try_into().unwrap(),
    };
    // A second contact from the same chat takes the place of the first.
    assert_eq!(
        read_telegram(&library, vec![link(7), nobody, link(7)], 41),
        [2, 0, 2]
    );
    assert_eq!(library.store.telegram_offset().unwrap(), 41);
    let chat = || library.store.pending_mobiles(10).unwrap()[0].chat;
    assert_eq!(chat(), Some(7));
    let export = library.store.export(son).unwrap().unwrap();
    assert_eq!(export["telegram_links"][0]["chat_id"], 7);

    // The offset never goes back.
    assert_eq!(
        read_telegram(&library, vec![TelegramChange::Unlink { chat: 7 }], 40),
        [0]
    );
    assert_eq!(library.store.telegram_offset().unwrap(), 41);
    assert_eq!(chat(), None);

    assert_eq!(read_telegram(&library, vec![link(8)], 42), [2]);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(son)),
    )
    .unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let links: i64 = connection
        .query_row("SELECT count(*) FROM telegram_links", [], |row| row.get(0))
        .unwrap();
    assert_eq!(links, 1);
    let logged: String = connection
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'circ.read_telegram' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!logged.contains("99876"), "{logged}");
}

/// History and alerts, items 27 and 28: an alert of a new serial issue reads back with the
/// title, issue, published date and branch it was queued with, and with the library's text
/// by e-mail and its short text to the phone; one without a published date reads none.
#[test]
fn a_serial_alert_reads_back_with_its_issue() {
    use elzevir_app::notices::SerialIssueAbout;
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"), DueNotices::default());
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO notices (id, patron_id, kind, branch_id, transport, to_address, day,
                                  created_at)
             VALUES (900, {patron}, 'SERIAL_ALERT', {branch}, 'email', 'ana@example.org',
                     '2026-12-12', '2026-12-12T13:00:00Z'),
                    (901, {patron}, 'SERIAL_ALERT', {branch}, 'mobile', '+5544998765432',
                     '2026-12-12', '2026-12-12T13:00:00Z');
             INSERT INTO notice_serial_issues (notice_id, title, issue, published, branch)
             VALUES (900, 'Revista Fictícia', 'v. 3, n. 2', '2026-11-30', 'Anexo'),
                    (901, 'Revista Fictícia', 'v. 3, n. 2', NULL, 'Anexo');
             INSERT INTO notice_texts (kind, subject, body)
             VALUES ('SERIAL_ALERT', 'Chegou {{title}}', '{{name}}: {{issue}}');
             INSERT INTO notice_short_texts (kind, body)
             VALUES ('SERIAL_ALERT', '{{library}}: {{issue}}');",
            patron = ana.0,
            branch = library.central.0,
        ))
        .unwrap();
    drop(connection);
    let issue = |published| {
        NoticeAbout::SerialIssue(SerialIssueAbout {
            title: "Revista Fictícia".to_owned(),
            issue: "v. 3, n. 2".to_owned(),
            published,
            branch: "Anexo".to_owned(),
        })
    };
    let emails = library.store.pending_emails(10).unwrap();
    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].about, issue(Some(date(2026, 11, 30))));
    assert_eq!(emails[0].library, "Central");
    assert!(emails[0].items.is_empty());
    let text = emails[0].text.as_ref().unwrap();
    assert_eq!(
        (text.subject.as_str(), text.body.as_str()),
        ("Chegou {title}", "{name}: {issue}")
    );
    let mobiles = library.store.pending_mobiles(10).unwrap();
    assert_eq!(mobiles.len(), 1);
    assert_eq!(mobiles[0].about, issue(None));
    assert_eq!(mobiles[0].text.as_ref().unwrap().body, "{library}: {issue}");
}

/// History and alerts, item 27: migration 177 rebuilds the notices for the serial alert,
/// with foreign keys off from a schema past migration 132, and keeps every notice with its
/// Items.
#[test]
fn migration_177_keeps_the_notices_and_their_items() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"), BOTH);
    library.item("0001");
    library.lend("0001", ana, "2026-12-01");
    let before = library.queued();
    let Library { dir, store, .. } = library;
    drop(store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "DELETE FROM due_notice_preferences WHERE kind IN ('REQUEST', 'RECALL');
             DROP TABLE notice_serial_issues; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors;
             DROP TRIGGER koha_active_hold_ended;
             PRAGMA user_version = 176;",
        )
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let pending = store.pending_emails(10).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].about, NoticeAbout::Checkout);
    assert_eq!(pending[0].items.len(), before.len());
}
