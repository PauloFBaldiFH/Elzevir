// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about and to a patron, through the real store
//! (docs/specs/circulation/patron-messages.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patron_account::PatronAccounts;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_messages::{
    Audience, EARLIER_PAGE, MessageCommand, MessageEnd, PatronMessage, PatronMessageId,
    PatronMessages,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronFields, PatronOutput,
    PatronQuery, PatronRefusal, ReadingHistory,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
    staff: StaffId,
    ana: PatronId,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_797_800_000 + second).unwrap()
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: "bia".to_owned(),
                password_hash: "hash".to_owned(),
                permissions: Permission::ALL.into_iter().collect(),
            }),
        );
        let staff: i64 = Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT id FROM staff_accounts", [], |row| row.get(0))
            .unwrap();
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let mut library = Self {
            dir,
            store,
            branch,
            category,
            staff: StaffId(staff),
            ana: PatronId(0),
        };
        library.ana = library.patron("100", "Ana");
        library
    }

    fn patron(&self, cardnumber: &str, name: &str) -> PatronId {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Ávila".to_owned(),
                first_name: Some(name.to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branch,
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
        patron
    }

    fn change(&self, command: MessageCommand) -> Result<PatronOutput, PatronDeskError> {
        self.store
            .apply(self.staff, PatronCommand::Message(command))
    }

    fn write(&self, audience: Audience, text: &str, second: i64) -> PatronMessageId {
        self.change(MessageCommand::Write {
            patron: self.ana,
            audience,
            text: text.to_owned(),
            branch: Some(self.branch),
            at: at(second),
        })
        .unwrap();
        self.open_messages()
            .into_iter()
            .find(|message| message.written_at == at(second))
            .unwrap()
            .id
    }

    fn close(
        &self,
        message: PatronMessageId,
        second: i64,
    ) -> Result<PatronOutput, PatronDeskError> {
        self.change(MessageCommand::Close {
            patron: self.ana,
            message,
            at: at(second),
        })
    }

    fn open_messages(&self) -> Vec<PatronMessage> {
        self.store.open_messages(self.ana).unwrap()
    }

    fn read(&self, patron: PatronId, message: PatronMessageId) -> Result<(), PatronRefusal> {
        self.store.read_message(patron, message, at(900)).unwrap()
    }
}

#[test]
fn a_message_is_kept_with_who_when_and_where_and_ends_once() {
    let library = Library::new();
    let card = library.write(Audience::Desk, " A carteirinha\r\nfoi achada ", 0);
    let read = library.write(Audience::Patron, "<b>Traga</b> o livro", 60);
    let open = library.open_messages();
    assert_eq!(
        open.iter().map(|message| message.id).collect::<Vec<_>>(),
        [read, card],
        "the latest first"
    );
    let first = open.last().unwrap();
    assert_eq!(first.text, "A carteirinha\nfoi achada");
    assert_eq!(first.author.as_deref(), Some("bia"));
    assert_eq!(first.branch.as_deref(), Some("Central"));
    assert_eq!((first.audience, &first.ended), (Audience::Desk, &None));

    library.close(card, 120).unwrap();
    assert!(matches!(
        library.close(card, 130),
        Err(PatronDeskError::Refused(PatronRefusal::MessageEnded))
    ));
    library.read(library.ana, read).unwrap();
    assert_eq!(
        library.read(library.ana, read),
        Err(PatronRefusal::MessageEnded)
    );
    assert!(library.open_messages().is_empty());
    let earlier = library.store.earlier_messages(library.ana, 1).unwrap();
    assert_eq!((earlier.total, earlier.page), (2, 1));
    let ends: Vec<_> = earlier
        .messages
        .into_iter()
        .map(|message| message.ended.unwrap())
        .collect();
    assert_eq!(
        ends,
        [
            (at(900), MessageEnd::Read),
            (at(120), MessageEnd::Staff(Some("bia".to_owned())))
        ]
    );
}

#[test]
fn bad_texts_and_messages_out_of_reach_are_refused_and_nothing_is_written() {
    let library = Library::new();
    let leo = library.patron("200", "Leo");
    let write = |patron, text: String| {
        library.change(MessageCommand::Write {
            patron,
            audience: Audience::Desk,
            text,
            branch: None,
            at: at(0),
        })
    };
    for text in [String::new(), " \n ".to_owned(), "é".repeat(2_001)] {
        assert!(matches!(
            write(library.ana, text),
            Err(PatronDeskError::Refused(PatronRefusal::MessageText))
        ));
    }
    assert!(matches!(
        write(PatronId(999), "Oi".to_owned()),
        Err(PatronDeskError::Refused(PatronRefusal::UnknownPatron))
    ));
    let desk = library.write(Audience::Desk, "Só do balcão", 10);
    let own = library.write(Audience::Patron, "Para a Ana", 20);
    // The patron never ends a message of the desk, and nobody another patron's.
    assert_eq!(
        library.read(library.ana, desk),
        Err(PatronRefusal::UnknownMessage)
    );
    assert_eq!(library.read(leo, own), Err(PatronRefusal::UnknownMessage));
    assert!(matches!(
        library.change(MessageCommand::Close {
            patron: leo,
            message: own,
            at: at(30),
        }),
        Err(PatronDeskError::Refused(PatronRefusal::UnknownMessage))
    ));
    assert_eq!(library.open_messages().len(), 2);
}

#[test]
fn ended_messages_are_paged_and_the_last_page_stands_for_those_after_it() {
    let library = Library::new();
    for second in 0..=20 {
        let message = library.write(Audience::Desk, &format!("Recado {second}"), second);
        library.close(message, 100 + second).unwrap();
    }
    let page = |page| library.store.earlier_messages(library.ana, page).unwrap();
    let first = page(1);
    assert_eq!((first.total, first.messages.len()), (21, EARLIER_PAGE));
    assert_eq!(first.messages.first().unwrap().text, "Recado 20");
    let last = page(9);
    assert_eq!(last.page, 2);
    assert_eq!(last.messages.first().unwrap().text, "Recado 0");
}

#[test]
fn the_text_goes_in_the_export_never_in_the_audit_log_and_leaves_with_the_patron() {
    let library = Library::new();
    library.write(Audience::Patron, "Texto reservado", 0);
    let export = library.store.own_data(library.ana).unwrap().unwrap();
    assert_eq!(export["messages"][0]["text"], "Texto reservado");
    let database = library.dir.path().join("elzevir.db");
    let count = |sql: &str| -> i64 {
        Connection::open(&database)
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.write_message'
             AND command NOT LIKE '%reservado%'"
        ),
        1
    );
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(count("SELECT count(*) FROM patron_messages"), 0);
}

#[test]
fn merging_two_records_brings_the_messages() {
    let library = Library::new();
    library.write(Audience::Desk, "Da ficha repetida", 0);
    let kept = library.patron("200", "Ana Maria");
    library
        .store
        .apply(
            library.staff,
            PatronCommand::Enrolment(EnrolmentCommand::Merge {
                keeper: kept,
                cardnumber: "100".to_owned(),
                today: date(2026, 12, 21),
            }),
        )
        .unwrap();
    let messages = library.store.open_messages(kept).unwrap();
    assert_eq!(messages.first().unwrap().text, "Da ficha repetida");
}

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
/// Koha 26.05's `messages`: one for the desk, one the patron read, one without text, one of
/// a type Koha does not have, and one of a patron that does not exist.
const MESSAGES: &str = "CREATE TABLE `messages` (
  `message_id` int(11) NOT NULL AUTO_INCREMENT,
  `borrowernumber` int(11) NOT NULL,
  `branchcode` varchar(10) DEFAULT NULL,
  `message_type` varchar(1) NOT NULL,
  `message` mediumtext NOT NULL,
  `message_date` timestamp NOT NULL DEFAULT current_timestamp(),
  `manager_id` int(11) DEFAULT NULL,
  `patron_read_date` timestamp NULL DEFAULT NULL,
  PRIMARY KEY (`message_id`)
);
INSERT INTO `messages` VALUES
(1,1,'CTR','L','Documento em falta\\r\\nver gaveta','2026-11-20 13:00:00',2,NULL),
(2,1,'NRT','B','Seu livro foi achado','2026-11-21 13:00:00',NULL,'2026-11-22 13:00:00'),
(3,1,'CTR','L','','2026-11-22 13:00:00',NULL,NULL),
(4,1,'CTR','X','Outro tipo','2026-11-22 13:00:00',NULL,NULL),
(5,99,'CTR','L','De quem não veio','2026-11-22 13:00:00',NULL,NULL);
";

fn koha(dump: &str) -> KohaPlan {
    plan(
        dump.as_bytes(),
        date(2026, 12, 3),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

#[test]
fn the_messages_of_koha_come_with_their_authors_and_what_was_left_is_counted() {
    let plan = koha(&format!("{PATRONS}\n{MESSAGES}"));
    assert_eq!(plan.messages_left, 3);
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    let ana = store
        .search(
            elzevir_app::staff::StaffId(0),
            &PatronQuery::parse("A0001").unwrap(),
        )
        .unwrap()
        .into_iter()
        .find(|patron| patron.cardnumber == "A0001")
        .unwrap()
        .id;
    let open = store.open_messages(ana).unwrap();
    assert_eq!(open.len(), 1);
    let desk = open.first().unwrap();
    assert_eq!(desk.text, "Documento em falta\nver gaveta");
    assert_eq!(desk.author.as_deref(), Some("Escola Municipal Exemplo"));
    assert_eq!(desk.branch.as_deref(), Some("Biblioteca Central"));
    assert_eq!(
        desk.written_at,
        "2026-11-20T13:00:00Z".parse::<Timestamp>().unwrap()
    );
    let earlier = store.earlier_messages(ana, 1).unwrap();
    let read = earlier.messages.first().unwrap();
    assert_eq!(read.text, "Seu livro foi achado");
    assert_eq!(
        read.ended,
        Some((
            "2026-11-22T13:00:00Z".parse::<Timestamp>().unwrap(),
            MessageEnd::Read
        ))
    );
    let logged: i64 = Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE instr(command, 'ver gaveta') > 0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 0, "the text is not in the log");
    // A dump without the table brings none and leaves none.
    assert_eq!(koha(PATRONS).messages_left, 0);
}
