// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging a duplicate patron record through the real store
//! (docs/specs/circulation/patrons.md, items 32 to 36).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod patron_merge_changes;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput, MergeChanges, Merged};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronQuery,
    PatronRefusal, ReadingHistory,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::{Connection, params};

const TODAY: Date = date(2026, 12, 5);
const AT: &str = "2026-12-05T10:00:00-03:00[America/Sao_Paulo]";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    instance: InstanceId,
    adults: PatronCategoryId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        for (table, code, name) in [
            (CodeTable::Branch, "B1", "Central"),
            (CodeTable::ItemType, "P1", "Livros"),
        ] {
            submit(
                &store,
                WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                    table,
                    code: code.to_owned(),
                    name: name.to_owned(),
                }])),
            );
        }
        let central = store.codes().unwrap().branches.first().unwrap().id;
        let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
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
        let values = [("maxissueqty", "5"), ("issuelength", "14")]
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values,
            })),
        );
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(adults))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        Self {
            dir,
            store,
            central,
            instance,
            adults,
        }
    }

    fn database(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn patron(&self, card: &str, cpf: Option<&str>) -> PatronId {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Ávila".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: cpf.map(|cpf| Cpf::parse(cpf).unwrap()),
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category: self.adults,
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

    fn lend(&self, patron: PatronId, barcode: &str) {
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
        );
        let WriteOutput::Circulation(CirculationOutput::CheckedOut(_)) = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: AT.parse().unwrap(),
            })),
        ) else {
            panic!("not lent");
        };
    }

    fn merge(&self, keeper: PatronId, cardnumber: &str) -> Result<Merged, PatronRefusal> {
        let command = EnrolmentCommand::Merge {
            keeper,
            cardnumber: cardnumber.to_owned(),
            today: TODAY,
        };
        let result = self
            .store
            .submit(WriteCommand::Patrons(PatronCommand::Enrolment(command)))
            .unwrap()
            .wait();
        match result {
            Ok(WriteOutput::Patrons(PatronOutput::Enrolment(EnrolmentOutput::Merged(done)))) => {
                Ok(done)
            }
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn count(&self, sql: &str, patron: PatronId) -> i64 {
        self.database()
            .query_row(sql, [patron.0], |row| row.get(0))
            .unwrap()
    }
}

/// The rows a merge moves or drops, written by a second connection as fixtures: holds,
/// debts, restrictions, field values, guarantor links, chats and the Koha key.
fn fixtures(library: &Library, keeper: PatronId, merged: PatronId, child: PatronId) {
    let db = library.database();
    db.execute_batch(
        "INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown,
             searchable)
         VALUES (1, 'Escola', 1, 0, 0, 0, 0, 0), (2, 'Apelido', 1, 1, 0, 0, 0, 0),
                (3, 'Curso', 1, 0, 0, 0, 0, 0);
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (99, 'Aluno', 12);
         INSERT INTO patron_field_categories (field_id, category_id) VALUES (3, 99);",
    )
    .unwrap();
    for (patron, field, text) in [
        (keeper, 1, "Escola A"),
        (merged, 1, "Escola B"),
        (keeper, 2, "Aninha"),
        (merged, 2, "Aninha"),
        (merged, 2, "Nina"),
        (merged, 3, "Letras"),
    ] {
        db.execute(
            "INSERT INTO patron_field_values (patron_id, field_id, text) VALUES (?1, ?2, ?3)",
            params![patron.0, field, text],
        )
        .unwrap();
    }
    for (patron, kind, expires, origin) in [
        (keeper, "SUSPENSION", Some("2027-01-10"), None),
        (merged, "SUSPENSION", Some("2027-03-10"), Some("\"koha\"")),
        (merged, "OVERDUES", None, None),
    ] {
        db.execute(
            "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at, origin)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![patron.0, kind, expires, AT, origin],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
         VALUES (?1, ?2, ?3, 1, '2026-12-01', ?4)",
        params![merged.0, library.instance.0, library.central.0, AT],
    )
    .unwrap();
    db.execute(
        "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
             created_at, updated_at)
         VALUES (?1, 'OVERDUE', 'RETURNED', 250, 250, ?2, ?2)",
        params![merged.0, AT],
    )
    .unwrap();
    for (guarantee, guarantor) in [(child, merged), (merged, keeper)] {
        db.execute(
            "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
             VALUES (?1, ?2, '')",
            params![guarantee.0, guarantor.0],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO telegram_links (patron_id, number, chat_id, linked_at)
         VALUES (?1, '5544999990000', 7, ?2)",
        params![merged.0, AT],
    )
    .unwrap();
    db.execute(
        "INSERT INTO suggestions (patron_id, title, suggested_on) VALUES (?1, 'Rios', '2026-12-01')",
        [merged.0],
    )
    .unwrap();
    db.execute_batch(&format!(
        "INSERT INTO offline_files (branch_id, sent_at, digest, lines_read, lines_new, unread)
         VALUES ({branch}, '{AT}', 'd', 1, 1, 0);
         INSERT INTO offline_lines (file_id, branch_id, made_at, act, is_repeat, state, patron_id)
         VALUES (1, {branch}, '2026-12-01T10:00:00', 'payment', 0, 'applied', {patron});",
        branch = library.central.0,
        patron = merged.0,
    ))
    .unwrap();
    db.execute(
        "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (2, '5318', ?1)",
        [merged.0],
    )
    .unwrap();
}

#[test]
fn a_merge_moves_what_the_duplicate_holds_and_deletes_it() {
    let library = Library::open();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", Some("529.982.247-25"));
    let child = library.patron("300", None);
    library.lend(merged, "X1");
    library.lend(keeper, "X2");
    fixtures(&library, keeper, merged, child);

    let done = library.merge(keeper, "200").unwrap();
    assert_eq!(
        done,
        Merged {
            patron: keeper,
            merged,
            cardnumber: "200".to_owned(),
            loans: 1,
            holds: 1,
            account_lines: 1,
            changed: MergeChanges::default(),
        }
    );
    assert_eq!(library.store.patron(merged).unwrap(), None);
    let of = |sql: &str| library.count(sql, keeper);
    assert_eq!(of("SELECT count(*) FROM loans WHERE patron_id = ?1"), 2);
    assert_eq!(of("SELECT count(*) FROM holds WHERE patron_id = ?1"), 1);
    assert_eq!(
        of("SELECT count(*) FROM suggestions WHERE patron_id = ?1"),
        1
    );
    assert_eq!(
        of("SELECT count(*) FROM offline_lines WHERE patron_id = ?1"),
        1
    );
    assert_eq!(
        of("SELECT sum(outstanding) FROM account_lines WHERE patron_id = ?1"),
        250
    );
    // The field that does not repeat keeps the kept value; the repeating one holds all three,
    // and the value of a field of another category comes too.
    assert_eq!(
        of("SELECT count(*) FROM patron_field_values WHERE patron_id = ?1"),
        5
    );
    assert_eq!(
        of("SELECT count(*) FROM patron_field_values WHERE text = 'Escola B' AND ?1 > 0"),
        0
    );
    // One suspension, until the later end and with its origin, and the restriction without
    // an end.
    assert_eq!(
        of(
            "SELECT count(*) FROM patron_restrictions WHERE patron_id = ?1
            AND ((kind = 'SUSPENSION' AND expires = '2027-03-10' AND origin = '\"koha\"')
                 OR (kind = 'OVERDUES' AND expires IS NULL))"
        ),
        2
    );
    // The child has the record kept as guarantor; the link between the two records went.
    assert_eq!(
        of("SELECT count(*) FROM patron_guarantors WHERE guarantor_id = ?1"),
        1
    );
    assert_eq!(of("SELECT count(*) FROM patron_guarantors WHERE ?1 > 0"), 1);
    assert_eq!(of("SELECT count(*) FROM telegram_links WHERE ?1 > 0"), 0);
    assert_eq!(
        of("SELECT count(*) FROM koha_keys WHERE kind = 2 AND local_id = ?1"),
        1
    );
    // Its number stays taken and finds the person kept.
    let query = PatronQuery::parse("200").unwrap();
    let found: Vec<PatronId> = library
        .store
        .search(elzevir_app::staff::StaffId(0), &query)
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(found, vec![keeper]);
    // A former number names the duplicate too: merging it again finds the record itself.
    assert_eq!(
        library.merge(keeper, "200"),
        Err(PatronRefusal::MergeWithItself)
    );
}

#[test]
fn a_merge_is_refused_without_a_duplicate_on_file() {
    let library = Library::open();
    let keeper = library.patron("100", None);
    let gone = library.patron("400", None);
    let WriteOutput::Patrons(PatronOutput::Anonymized(_)) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(gone)),
    ) else {
        panic!("not anonymized");
    };
    assert_eq!(
        library.merge(keeper, "999"),
        Err(PatronRefusal::NoCardholder)
    );
    assert_eq!(
        library.merge(keeper, &format!("anon-{}", gone.0)),
        Err(PatronRefusal::NoCardholder)
    );
    assert_eq!(
        library.merge(keeper, "100"),
        Err(PatronRefusal::MergeWithItself)
    );
    assert_eq!(
        library.merge(gone, "100"),
        Err(PatronRefusal::UnknownPatron)
    );
    // Refused writes roll back, with no line in the log.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.merge' AND ?1 > 0",
            keeper
        ),
        0
    );
}

#[test]
fn anonymizing_after_a_merge_removes_the_duplicate_from_the_log() {
    let library = Library::open();
    let keeper = library.patron("100", None);
    library.patron("200", Some("529.982.247-25"));
    library.merge(keeper, "200").unwrap();
    let WriteOutput::Patrons(PatronOutput::Anonymized(_)) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(keeper)),
    ) else {
        panic!("not anonymized");
    };
    let named = library.count(
        "SELECT count(*) FROM audit_log
         WHERE (instr(command, '52998224725') > 0 OR instr(command, '\"200\"') > 0) AND ?1 > 0",
        keeper,
    );
    assert_eq!(named, 0);
}

#[test]
fn an_overdue_notice_of_the_same_day_takes_the_items_of_the_other() {
    let library = Library::open();
    let keeper = library.patron("100", None);
    let merged = library.patron("200", None);
    library.lend(keeper, "X1");
    library.lend(merged, "X2");
    let db = library.database();
    for patron in [keeper, merged] {
        for kind in ["OVERDUE", "CHECKOUT"] {
            db.execute(
                "INSERT INTO notices (patron_id, kind, level, branch_id, transport, day, created_at)
                 VALUES (?1, ?2, CASE ?2 WHEN 'OVERDUE' THEN 1 END, ?3, 'print', '2026-12-04', ?4)",
                params![patron.0, kind, library.central.0, AT],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO notice_items (notice_id, item_id)
             SELECT n.id, l.item_id FROM notices n JOIN loans l ON l.patron_id = n.patron_id
             WHERE n.patron_id = ?1 AND n.kind = 'OVERDUE'",
            [patron.0],
        )
        .unwrap();
    }
    library.merge(keeper, "200").unwrap();
    let of = |sql: &str| library.count(sql, keeper);
    // Both checkout notices, and one overdue notice that lists both items.
    assert_eq!(of("SELECT count(*) FROM notices WHERE patron_id = ?1"), 3);
    assert_eq!(
        of(
            "SELECT count(*) FROM notice_items i JOIN notices n ON n.id = i.notice_id
            WHERE n.patron_id = ?1 AND n.kind = 'OVERDUE'"
        ),
        2
    );
    assert_eq!(of("SELECT count(*) FROM notices WHERE patron_id <> ?1"), 0);
}
