// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the server's tasks and "Run now", through the running server
//! (docs/specs/operations/tasks.md, items 14 to 20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, OverdueNoticeRule, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::{ToSpan as _, Zoned};
use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const PAGE: &str = "/equipe/admin/tarefas";
/// The numbers of the tasks in the forms and in the addresses.
const FINES: i64 = 1;
const EXPIRED_HOLDS: i64 = 2;
const OVERDUE_NOTICES: i64 = 5;
const AGE_MOVES: i64 = 19;
const IMPORT_BATCHES: i64 = 15;
const BACKUP: i64 = 16;
const COVERS: i64 = 17;
const REMOTE_COPY: i64 = 18;
const RESTORE_REHEARSAL: i64 = 21;
const DATABASE_CHECK: i64 = 28;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn named(store: &ElzevirStore, table: CodeTable, code: &str, name: &str) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table,
            code: code.to_owned(),
            name: name.to_owned(),
        }])),
    );
}

/// A fictional patron and their category.
fn patron(store: &ElzevirStore, branch: BranchId) -> (PatronId, PatronCategoryId) {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Fictícia".to_owned(),
            first_name: Some("Bia".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    (patron, category)
}

/// A library that lends for 14 days, charges a fine a day and sends its first notice on the
/// tenth day late.
fn rules(store: &ElzevirStore, category: PatronCategoryId) {
    let rules = [
        ("maxissueqty", "9"),
        ("issuelength", "14"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
    ];
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
            OverdueNoticeRule {
                branch: None,
                category,
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 10,
                    transports: Transports {
                        print: true,
                        ..Transports::default()
                    },
                    restrict: false,
                }],
                read: None,
            },
        )),
    );
}

/// One book, on the shelf.
fn book(store: &ElzevirStore, barcode: &str) {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Um romance inventado".to_owned(),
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
                title: "Um romance inventado".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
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
    );
}

/// A fictional patron with one loan ten days late, in a library that charges a fine a day
/// and sends its first notice on that day; Ana, who may run the tasks, and an account that
/// only works at the desk.
fn library(data: &Path) {
    // No outside source of covers: a test asks nobody.
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    named(&store, CodeTable::Branch, "B1", "Central");
    named(&store, CodeTable::ItemType, "P1", "Livros");
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let (patron, category) = patron(&store, branch);
    rules(&store, category);
    book(&store, "FIC01");
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: "FIC01".to_owned(),
            desk: branch,
            on_site: false,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
            at: Zoned::now().checked_sub(24.days()).unwrap(),
        })),
    );
    for (login, granted) in [
        ("ana", vec![Permission::Tasks]),
        ("balcao", vec![Permission::OperateDesk]),
        (
            "rita",
            vec![
                Permission::Tasks,
                Permission::ChooseDueDate,
                Permission::OperateDesk,
                Permission::SeePatrons,
            ],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface]
                    .into_iter()
                    .chain(granted)
                    .collect(),
            }),
        );
    }
    store.shutdown().unwrap();
}

/// A person at a browser.
#[derive(Clone)]
struct Person {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Person {
    fn of(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        let headers = format!("{}Accept: text/html\r\n", self.session);
        request(self.address, "GET", path, &headers, "")
    }

    /// Presses "Run now" of a task.
    fn run(&self, task: i64) -> String {
        self.post(PAGE, &format!("tarefa={task}"))
    }

    /// Gives the loan of the library's Item a due date; `sure` is the day the page asked about.
    fn give(&self, day: &str, sure: &str) -> String {
        self.post(
            &format!("{PAGE}/data-de-devolucao"),
            &format!("exemplar=1&dia={day}&certo={sure}"),
        )
    }

    fn post(&self, path: &str, fields: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{fields}", self.csrf);
        request(self.address, "POST", path, &headers, &body)
    }
}

/// What a query over the database counts or adds up.
fn number(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const OWED: &str = "SELECT coalesce(sum(amount), 0) FROM account_lines";
const LINES: &str = "SELECT count(*) FROM account_lines";
const NOTICES: &str = "SELECT count(*) FROM notices";

/// Waits for the first round of a server that has just started.
fn first_round(data: &Path) {
    let deadline = Instant::now() + Duration::from_mins(1);
    let ended = "SELECT count(*) FROM task_runs
                 WHERE task = 'patrons.retention' AND outcome = 'done'";
    while number(data, ended) == 0 {
        assert!(Instant::now() < deadline, "the first round did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The row of a task on the page.
fn row(page: &str, task: i64) -> &str {
    let link = format!("<a href=\"{PAGE}/{task}\">");
    let (_, rest) = page
        .split_once(&link)
        .unwrap_or_else(|| panic!("no {task}: {page}"));
    rest.split_once("</tr>").unwrap().0
}

#[track_caller]
fn says(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} not in {html}");
    }
}

/// Item 18: asking again charges nobody and tells nobody twice, whoever asks and at the
/// same time as whom.
#[test]
fn running_a_task_again_neither_charges_nor_notifies_twice() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let ana = Person::of(address, "ana");
    let before = [OWED, LINES, NOTICES].map(|sql| number(data, sql));
    assert_eq!(before, [500, 1, 1], "ten days at 0.50 and one notice");
    let page = ana.get(PAGE);
    says(
        row(&page, FINES),
        &["Handled 1 record.", "Every hour", "Run now"],
    );
    let notices = row(&page, OVERDUE_NOTICES);
    says(notices, &["Handled 1 record.", "Once a day", "Done today"]);
    assert!(!notices.contains("<button"), "{notices}");

    // The fines run every hour: once more goes over the same loan.
    let ran = ana.run(FINES);
    says(
        &ran,
        &["200 OK", "Fines: done now. Handled 1 record.", "autofocus"],
    );
    says(row(&ran, FINES), &["Asked by ana."]);
    // The notices of the day are out: a form sent anyway is refused, with the reason.
    let refused = ana.run(OVERDUE_NOTICES);
    says(
        &refused,
        &["422", "Overdue notices: already done today", "Next time: "],
    );
    // A task the library did not choose says who turns it on.
    says(
        &ana.run(AGE_MOVES),
        &["422", "Category by age: nothing ran.", "Policy choices"],
    );
    // The holds past their day in the queue end whatever the library chose.
    says(
        &ana.run(EXPIRED_HOLDS),
        &["200 OK", "Holds not picked up: done now."],
    );

    // Several people at the same moment: each run is whole, or is refused.
    let answers: Vec<String> = std::thread::scope(|scope| {
        let asked: Vec<_> = (0..4)
            .flat_map(|_| [FINES, OVERDUE_NOTICES])
            .map(|task| {
                let person = ana.clone();
                scope.spawn(move || person.run(task))
            })
            .collect();
        asked.into_iter().map(|one| one.join().unwrap()).collect()
    });
    for answer in &answers {
        assert!(
            ["done now", "already done today", "running at this moment"]
                .iter()
                .any(|end| answer.contains(end)),
            "{answer}"
        );
    }
    assert_eq!([OWED, LINES, NOTICES].map(|sql| number(data, sql)), before);
    let open = "SELECT count(*) FROM task_runs WHERE ended_at IS NULL";
    assert_eq!(number(data, open), 0);

    // Who asked is in the History of the task, and not what the server does every hour.
    let history = ana.get(&format!("{PAGE}/{FINES}/historico"));
    says(&history, &["Fines: who asked for it to run", "ana"]);
    let asked = "SELECT count(*) FROM audit_log WHERE kind = 'tasks.run_now'";
    let told = "SELECT count(*) FROM audit_entities WHERE entity_kind =
                    (SELECT max(entity_kind) FROM audit_entities)";
    assert_eq!(number(data, asked), number(data, told));
    says(
        &ana.get(&format!("{PAGE}/{FINES}")),
        &["Runs 1 to", "The server", "ana"],
    );
    let eventful = ana.get(&format!("{PAGE}/{OVERDUE_NOTICES}?mostrar=com-trabalho"));
    says(&eventful, &["Runs 1 to 1 of 1", "The server"]);
}

/// Item 24a: the check says whether the database is whole, and damage waits for somebody.
#[test]
fn the_database_is_checked_and_damage_is_pending() {
    const HEALTH: &str = "/equipe/admin/saude";
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let ana = Person::of(address, "ana");
    ana.run(DATABASE_CHECK);
    let page = until_done(&ana, DATABASE_CHECK);
    says(row(&page, DATABASE_CHECK), &["The database is whole."]);
    assert!(!ana.get(HEALTH).contains("Delete no backup"));
    // As the check leaves it when it finds damage.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE task_runs SET handled = 0, left_out = 1 WHERE task = 'database_check'",
            [],
        )
        .unwrap();
    let said = ["The database has damaged parts", "Delete no backup"];
    says(row(&ana.get(PAGE), DATABASE_CHECK), &said);
    says(&ana.get(HEALTH), &said);
    says(&ana.get("/equipe/admin"), &["of the system need", HEALTH]);
}

/// Items 19 and 20: a failure is pending work until the task runs well, and the pages are
/// for who has the permission.
#[test]
fn a_failed_task_is_pending_until_it_runs_well() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO task_runs (task, day, started_at, ended_at, outcome)
             VALUES ('import_batches', '2026-12-01', '2026-12-01T11:00:00Z',
                     '2026-12-01T11:00:01Z', 'failed')",
            [],
        )
        .unwrap();
    let ana = Person::of(address, "ana");
    let pending = "1 automatic task needs attention";
    says(&ana.get("/equipe/admin"), &[pending, PAGE]);
    let page = ana.get(PAGE);
    says(&page, &["32 tasks.", "1 needs attention."]);
    says(
        row(&page, IMPORT_BATCHES),
        &["The last try failed.", "Run now"],
    );
    // Neither a path of the disk nor a patron.
    for hidden in [data.to_str().unwrap(), "Fictícia", "00012345"] {
        assert!(!page.contains(hidden), "{hidden} in {page}");
    }
    says(
        &ana.run(IMPORT_BATCHES),
        &["200 OK", "Import batches: done now."],
    );
    let hub = ana.get("/equipe/admin");
    assert!(!hub.contains(pending), "{hub}");

    let desk = Person::of(address, "balcao");
    for answer in [
        desk.get(PAGE),
        desk.get(&format!("{PAGE}/{FINES}")),
        desk.get(&format!("{PAGE}/{FINES}/historico")),
    ] {
        says(&answer, &["403", "Automatic tasks"]);
    }
    says(&desk.run(FINES), &["403"]);
    let by_the_desk = "SELECT count(*) FROM task_runs WHERE staff_id IS NOT NULL
                          AND staff_id <> (SELECT id FROM staff_accounts WHERE login = 'ana')";
    assert_eq!(number(data, by_the_desk), 0);
    says(&ana.get(&format!("{PAGE}/99")), &["404"]);
    says(&ana.get(&format!("{PAGE}/99/historico")), &["404"]);
    says(&ana.get(&format!("{PAGE}/1?mostrar=falhas")), &["400"]);
    says(&ana.run(99), &["404"]);
}

/// Item 6a: the run goes on without the loan it cannot read, says so until it can, and the log
/// has its number.
#[test]
fn a_loan_that_cannot_be_read_is_told_and_does_not_stop_the_fines() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let due = "SELECT due FROM loans";
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let was: String = database.query_row(due, [], |row| row.get(0)).unwrap();
    database
        .execute("UPDATE loans SET due = 'soon'", [])
        .unwrap();
    let (_server, address) = start(data);
    first_round(data);
    assert_eq!(number(data, LINES), 0);
    // The page tells how the last run ended, also once the record was put right.
    database
        .execute("UPDATE loans SET due = ?1", [was])
        .unwrap();
    let ana = Person::of(address, "ana");
    let page = ana.get(PAGE);
    for task in [FINES, OVERDUE_NOTICES] {
        says(
            row(&page, task),
            &["Had to leave 1.", "The last run left 1 record out"],
        );
    }
    says(&page, &["2 need attention."]);
    let log: String = std::fs::read_dir(data.join("logs"))
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    let unread = log
        .lines()
        .find(|line| line.contains("task.record_unread") && line.contains("\"fines\""))
        .unwrap();
    says(unread, &["\"kind\":\"loan\"", "\"number\":1"]);
    says(&ana.run(FINES), &["200 OK"]);
    assert_eq!(number(data, OWED), 500);
    assert!(!row(&ana.get(PAGE), FINES).contains("record out"));
}

/// Item 19a: the page shows the loan, whoever may choose a due date gives it another, and the
/// patron's record opens again.
#[test]
fn a_loan_that_cannot_be_read_gets_a_new_due_date_on_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let (ana, rita) = (Person::of(address, "ana"), Person::of(address, "rita"));
    let title = "Loans whose due date cannot be read";
    assert!(!rita.get(PAGE).contains(title));
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    database
        .execute("UPDATE loans SET due = 'soon'", [])
        .unwrap();
    let patron = "/equipe/leitores/1";
    says(&rita.get(patron), &["503"]);
    // No run has met the loan yet, and the page already asks for attention.
    let page = rita.get(PAGE);
    says(&page, &["200 OK", title, "FIC01", "1 needs attention."]);
    says(
        &page,
        &["name=\"dia\" required value=\"\"", "Give this date"],
    );
    assert!(!page.contains("Fictícia"), "{page}");
    // Who may not choose a due date sees the loan and who gives it one.
    let page = ana.get(PAGE);
    says(&page, &[title, "FIC01", "“Choose the due date”"]);
    assert!(!page.contains("name=\"dia\""), "{page}");
    says(&ana.give("2030-01-10", ""), &["403"]);

    let today = Zoned::now().date();
    let (past, soon) = (
        today.checked_sub(3.days()).unwrap().to_string(),
        today.checked_add(5.days()).unwrap().to_string(),
    );
    says(
        &rita.give("amanha", ""),
        &["422", "the due date is missing or is not a date"],
    );
    let asked = rita.give(&past, "");
    says(&asked, &["422", "has passed", "Yes, give this date"]);
    says(&asked, &[&format!("name=\"certo\" value=\"{past}\"")]);
    // The answer was about another day.
    let other = today.checked_sub(9.days()).unwrap().to_string();
    says(&rita.give(&other, &past), &["422", "has passed"]);
    assert_eq!(number(data, "SELECT due = 'soon' FROM loans"), 1);

    let given = rita.give(&soon, "");
    says(&given, &["200 OK", "is now due on", "returned and renewed"]);
    assert!(!given.contains(title), "{given}");
    says(&rita.get(patron), &["200 OK"]);
    let due = format!("SELECT due LIKE '{soon}T23:59:00%' AND renewals = 0 FROM loans");
    assert_eq!(number(data, &due), 1);
    // The same form again, and the History of the Item.
    says(
        &rita.give(&past, &past),
        &["422", "already has a due date that can be read"],
    );
    assert_eq!(number(data, &due), 1);
    says(
        &rita.get("/equipe/circulacao/exemplar/1/historico"),
        &["200 OK", "Got a new due date", "rita"],
    );
}

/// The book of such a loan is on loan, on a day nobody can read, and its pages open
/// (docs/specs/catalog/listing.md, item 6a).
#[test]
fn the_catalog_opens_with_a_loan_that_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    let ana = Person::of(address, "ana");
    let day = "pill-due\">Due ";
    says(&ana.get("/equipe/acervo"), &["200 OK", day]);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute("UPDATE loans SET due = 'soon'", [])
        .unwrap();
    let list = ana.get("/equipe/acervo");
    says(
        &list,
        &["200 OK", "pill-due\">Due (unreadable date)", "On loan"],
    );
    says(&ana.get("/record/1"), &["200 OK", "On loan"]);
    let told = ana.get("/api/v1/instances/1");
    says(&told, &["200 OK", "\"status\":\"on_loan\""]);
    assert!(!told.contains("\"due\""), "{told}");
}

/// The page once the row of `task` says that it was done.
fn until_done(person: &Person, task: i64) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = person.get(PAGE);
        if row(&page, task).contains(": done.") {
            return page;
        }
        assert!(Instant::now() < deadline, "{page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Items 21 to 23: the backup of the server's own worker, what leaves the computer, the
/// covers and the search index.
#[test]
fn the_copies_the_covers_and_the_index_are_on_the_same_page() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let ana = Person::of(address, "ana");
    let page = ana.get(PAGE);
    // No days were chosen: it is not late, and may be asked for.
    says(
        row(&page, BACKUP),
        &["Has not run yet", "No days chosen", "Run now"],
    );
    let remote = row(&page, REMOTE_COPY);
    says(remote, &["no copy leaves this computer by itself"]);
    assert!(!remote.contains("<button"), "{remote}");
    says(row(&page, COVERS), &["no outside source of covers"]);
    says(&page, &["Search index", "change", "Follows each change"]);
    assert!(!page.contains("needs attention"), "{page}");
    says(&ana.run(REMOTE_COPY), &["422", "nothing ran."]);
    says(&ana.run(COVERS), &["422", "nothing ran."]);

    let ran = ana.run(BACKUP);
    says(&ran, &["200 OK", "Backup: "]);
    let ready = until_done(&ana, BACKUP);
    let copies = std::fs::read_dir(data.join("backups")).unwrap().count();
    assert!(copies > 0, "the copy is on the disk");
    // Another history keeps it, with nothing of the server's disk on the page.
    let runs = "SELECT count(*) FROM task_runs WHERE task = 'backup'";
    assert_eq!(number(data, runs), 0);
    let copies = ana.get(&format!("{PAGE}/{BACKUP}"));
    says(&copies, &["Copies 1 to 1 of 1", "done", "Not kept here"]);
    for shown in [&ready, &copies] {
        assert!(!shown.contains(data.to_str().unwrap()), "{shown}");
        assert!(!shown.contains(".zst"), "{shown}");
    }
    let history = ana.get(&format!("{PAGE}/{BACKUP}/historico"));
    says(&history, &["Backup: who asked for it to run", "ana"]);
    let refused = Person::of(address, "balcao").run(BACKUP);
    says(&refused, &["403"]);
}

/// Item 24: the last backup is opened aside, and a damaged one is told before it is needed
/// (docs/specs/operations/system-health.md, items 7 and 18).
#[test]
fn the_backup_is_rehearsed_and_a_damaged_one_is_pending() {
    const HEALTH: &str = "/equipe/admin/saude";
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    first_round(data);
    let ana = Person::of(address, "ana");
    let page = ana.get(PAGE);
    let waits = "Waits for the first backup made on this server.";
    says(row(&page, RESTORE_REHEARSAL), &[waits]);
    says(&ana.run(RESTORE_REHEARSAL), &["422", "nothing ran."]);
    says(&ana.get(HEALTH), &["No backup was ever made"]);
    let home = "/equipe";
    says(
        &ana.get(home),
        &[&format!(r#"href="{HEALTH}">No backup was ever made</a>"#)],
    );
    says(&ana.get("/equipe/admin"), &["of the system need", HEALTH]);

    ana.run(BACKUP);
    until_done(&ana, BACKUP);
    let after = ana.get(home);
    assert!(!after.contains("No backup was ever made"), "{after}");
    says(&ana.get(HEALTH), &["it was never rehearsed"]);
    let loans = number(data, "SELECT count(*) FROM loans");
    says(
        &ana.run(RESTORE_REHEARSAL),
        &["200 OK", "Restore rehearsal: "],
    );
    let page = until_done(&ana, RESTORE_REHEARSAL);
    // The library of this test has one record.
    says(
        row(&page, RESTORE_REHEARSAL),
        &["Handled 1 record.", "Once every 30 days"],
    );
    let health = ana.get(HEALTH);
    says(&health, &["Restore rehearsal: "]);
    assert!(!health.contains("never rehearsed"), "{health}");
    assert_eq!(number(data, "SELECT count(*) FROM loans"), loans);

    for backup in std::fs::read_dir(data.join("backups")).unwrap() {
        std::fs::write(backup.unwrap().path(), "damaged").unwrap();
    }
    ana.run(RESTORE_REHEARSAL);
    let deadline = Instant::now() + Duration::from_mins(1);
    while !ana.get(HEALTH).contains("did not open in the rehearsal") {
        assert!(Instant::now() < deadline, "{}", ana.get(HEALTH));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!ana.get(HEALTH).contains(data.to_str().unwrap()));
}
