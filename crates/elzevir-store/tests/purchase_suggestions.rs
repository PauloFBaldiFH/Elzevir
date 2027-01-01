// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions through the real store: the reader's limits, the identical
//! suggestion, deleting and the reason lists (docs/specs/acquisitions/suggestions.md, items
//! 9 to 13 and edge cases 1 to 3 and 6), and what reaches the acquisitions' index (item
//! 25).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::acquisition_search::{
    AcquisitionBatch, AcquisitionIndex, LineQuery, SuggestionDocument, index_acquisitions_until,
};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog::CatalogReader;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::notices::{NoticeAbout, NoticeQueue, SuggestionAbout};
use elzevir_app::order_lines::LineId;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::purchase_suggestions::{
    NewSuggestion, PurchaseSuggestions, ReasonChange, ReasonList, SuggestionFields, SuggestionId,
    SuggestionRefusal, TITLES_ASKED_PER_PAGE, VISITOR_SUGGESTIONS_PER_DAY,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::search::SearchError;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_app::suggestion_record::{ManagerChoice, StaffMark, SuggestionUpdate};
use elzevir_app::suggestion_worklist::{
    FundFilter, StaffChange, SuggestionBatch, WorklistQuery, WorklistSearch,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_domain::suggestion::{
    LimitRefusal, SuggestionDecision, SuggestionLimits, SuggestionStatus,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    ana: PatronId,
    staff: StaffId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn titled(title: &str) -> SuggestionFields {
    SuggestionFields {
        title: title.to_owned(),
        ..SuggestionFields::default()
    }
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
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                code: "B1".to_owned(),
                name: "Central".to_owned(),
            }])),
        );
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: "100".to_owned(),
                surname: "Ávila".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: Some("ana@example.org".to_owned()),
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
        let WriteOutput::StaffCreated(staff) = submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: "compras".to_owned(),
                password_hash: String::new(),
                permissions: [Permission::StaffInterface, Permission::PurchaseSuggestions].into(),
            }),
        ) else {
            panic!("no staff account");
        };
        Self {
            dir,
            store,
            branch,
            ana,
            staff,
        }
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn suggest(
        &self,
        fields: SuggestionFields,
        today: Date,
        limits: SuggestionLimits,
    ) -> Result<SuggestionId, SuggestionRefusal> {
        self.store
            .create(
                None,
                NewSuggestion {
                    patron: Some(self.ana),
                    fields,
                    instance: None,
                    today,
                    limits: Some(limits),
                    cost: SuggestionCost::default(),
                },
            )
            .unwrap()
    }

    fn set_status(&self, id: SuggestionId, status: SuggestionStatus) {
        // Ordered and available come from orders and receipts (tasks 11.4 and 11.5).
        self.connection()
            .execute(
                "UPDATE suggestions SET status = ?2 WHERE id = ?1",
                rusqlite::params![id.0, status.as_str()],
            )
            .unwrap();
    }
}

#[test]
fn a_reader_suggestion_is_stored_pending_on_today() {
    let library = Library::open();
    let fields = SuggestionFields {
        author: Some("  Clara Mendes ".to_owned()),
        note: Some("Para o clube de leitura".to_owned()),
        branch: Some(library.branch),
        year: Some(2024),
        ..titled("Rios do interior")
    };
    let id = library
        .suggest(fields, date(2026, 12, 6), SuggestionLimits::default())
        .unwrap();
    let own = PurchaseSuggestions::own(&library.store, library.ana).unwrap();
    assert_eq!(own.len(), 1);
    let stored = own.first().unwrap();
    assert_eq!(stored.id, id);
    assert_eq!(stored.status, SuggestionStatus::Pending);
    assert_eq!(stored.suggested_on, date(2026, 12, 6));
    assert_eq!(stored.fields.author.as_deref(), Some("Clara Mendes"));
    assert_eq!(stored.fields.branch, Some(library.branch));
    // The audit log names the patron, never what the reader typed (item 3).
    let payload: String = library
        .connection()
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'suggestions.create'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("clube"), "{payload}");
    assert!(payload.contains(&library.ana.0.to_string()), "{payload}");
}

#[test]
fn the_period_limit_counts_whole_days() {
    // Edge case 1: two today refuse a third today; tomorrow the reader may suggest again.
    let library = Library::open();
    let limits = SuggestionLimits {
        max_open: None,
        max_total: Some((2, 1)),
    };
    let today = date(2026, 12, 6);
    library.suggest(titled("Um"), today, limits).unwrap();
    library.suggest(titled("Dois"), today, limits).unwrap();
    assert_eq!(
        library.suggest(titled("Três"), today, limits),
        Err(SuggestionRefusal::Limit(LimitRefusal::TooManyInPeriod {
            limit: 2,
            days: 1
        }))
    );
    library
        .suggest(titled("Três"), date(2026, 12, 7), limits)
        .unwrap();
}

#[test]
fn the_open_limit_counts_only_pending_ones() {
    // Edge case 2.
    let library = Library::open();
    let limits = SuggestionLimits {
        max_open: Some(1),
        max_total: None,
    };
    let today = date(2026, 12, 6);
    let first = library.suggest(titled("Um"), today, limits).unwrap();
    assert_eq!(
        library.suggest(titled("Dois"), today, limits),
        Err(SuggestionRefusal::Limit(LimitRefusal::TooManyOpen {
            limit: 1
        }))
    );
    library.set_status(first, SuggestionStatus::Checked);
    library.suggest(titled("Dois"), today, limits).unwrap();
}

#[test]
fn an_identical_suggestion_is_refused_and_named() {
    // Edge case 3: the same fields again are refused; another note makes it new.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let fields = SuggestionFields {
        author: Some("Clara Mendes".to_owned()),
        ..titled("Rios do interior")
    };
    let first = library
        .suggest(fields.clone(), today, SuggestionLimits::default())
        .unwrap();
    assert_eq!(
        library.suggest(fields.clone(), today, SuggestionLimits::default()),
        Err(SuggestionRefusal::Identical(first))
    );
    let noted = SuggestionFields {
        note: Some("Outra edição".to_owned()),
        ..fields
    };
    library
        .suggest(noted, today, SuggestionLimits::default())
        .unwrap();
}

#[test]
fn staff_suggest_without_limits_and_for_the_library_itself() {
    let library = Library::open();
    let limits = SuggestionLimits {
        max_open: Some(1),
        max_total: None,
    };
    let today = date(2026, 12, 6);
    library.suggest(titled("Um"), today, limits).unwrap();
    for patron in [Some(library.ana), None] {
        library
            .store
            .create(
                Some(library.staff),
                NewSuggestion {
                    patron,
                    fields: titled("Dois"),
                    instance: None,
                    today,
                    limits: None,
                    cost: SuggestionCost::default(),
                },
            )
            .unwrap()
            .unwrap();
    }
    let created_by: i64 = library
        .connection()
        .query_row(
            "SELECT created_by FROM suggestions WHERE patron_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(created_by, library.staff.0);
}

/// Item 5a: everybody without an account shares one count a day; staff and patrons are not
/// in it.
#[test]
fn visitors_together_reach_the_limit_of_the_day() {
    let library = Library::open();
    let suggest = |title: &str, today: Date| {
        let new = NewSuggestion {
            patron: None,
            fields: titled(title),
            instance: None,
            today,
            limits: Some(SuggestionLimits::default()),
            cost: SuggestionCost::default(),
        };
        library.store.create(None, new).unwrap()
    };
    let day = date(2026, 12, 6);
    let first = suggest("Pedido 0", day).unwrap();
    assert_eq!(
        suggest("Pedido 0", day),
        Err(SuggestionRefusal::Identical(first))
    );
    for number in 1..VISITOR_SUGGESTIONS_PER_DAY {
        suggest(&format!("Pedido {number}"), day).unwrap();
    }
    let limit = VISITOR_SUGGESTIONS_PER_DAY;
    assert_eq!(
        suggest("Mais um", day),
        Err(SuggestionRefusal::VisitorsReachedLimit { limit })
    );
    library
        .suggest(titled("Da Ana"), day, SuggestionLimits::default())
        .unwrap();
    suggest("Mais um", date(2026, 12, 7)).unwrap();

    // The list of everyone's, newest first, in pages (item 6a).
    let (total, rows) = library.store.all(1).unwrap();
    assert_eq!(total, u64::from(limit) + 2);
    assert_eq!(rows.len(), TITLES_ASKED_PER_PAGE as usize);
    let titles: Vec<&str> = rows.iter().map(|row| row.fields.title.as_str()).collect();
    assert_eq!(titles.get(..2), Some(&["Mais um", "Da Ana"][..]));
    let (_, rest) = library.store.all(2).unwrap();
    assert_eq!(rest.len() as u64, total - u64::from(TITLES_ASKED_PER_PAGE));
    assert!(library.store.all(3).unwrap().1.is_empty());
}

#[test]
fn unknown_references_and_bad_fields_are_refused() {
    let library = Library::open();
    let new = |patron, fields| NewSuggestion {
        patron: Some(patron),
        fields,
        instance: None,
        today: date(2026, 12, 6),
        limits: None,
        cost: SuggestionCost::default(),
    };
    let refused = |suggestion| {
        library
            .store
            .create(Some(library.staff), suggestion)
            .unwrap()
            .unwrap_err()
    };
    assert_eq!(
        refused(new(PatronId(999), titled("Um"))),
        SuggestionRefusal::UnknownPatron
    );
    let elsewhere = SuggestionFields {
        branch: Some(BranchId(999)),
        ..titled("Um")
    };
    assert_eq!(
        refused(new(library.ana, elsewhere)),
        SuggestionRefusal::UnknownBranch
    );
    let mut from_nowhere = new(library.ana, titled("Um"));
    from_nowhere.instance = Some(elzevir_domain::catalog::InstanceId(999));
    assert_eq!(refused(from_nowhere), SuggestionRefusal::UnknownInstance);
    let long = "x".repeat(256);
    assert!(matches!(
        refused(new(library.ana, titled(&long))),
        SuggestionRefusal::BadField(_)
    ));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(
        refused(new(library.ana, titled("Um"))),
        SuggestionRefusal::UnknownPatron
    );
}

#[test]
fn a_reader_deletes_only_their_own_pending_suggestion() {
    // Edge case 6, and a suggestion of another reader answers as unknown.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let pending = library
        .suggest(titled("Um"), today, SuggestionLimits::default())
        .unwrap();
    let checked = library
        .suggest(titled("Dois"), today, SuggestionLimits::default())
        .unwrap();
    library.set_status(checked, SuggestionStatus::Checked);
    let delete = |id, reader| library.store.delete(None, id, Some(reader)).unwrap();
    assert_eq!(
        delete(pending, PatronId(999)),
        Err(SuggestionRefusal::UnknownSuggestion)
    );
    assert_eq!(
        delete(checked, library.ana),
        Err(SuggestionRefusal::NotDeletable)
    );
    assert_eq!(delete(pending, library.ana), Ok(()));
    assert_eq!(
        delete(pending, library.ana),
        Err(SuggestionRefusal::UnknownSuggestion)
    );
    // Staff delete any but an ordered one.
    assert_eq!(
        library
            .store
            .delete(Some(library.staff), checked, None)
            .unwrap(),
        Ok(())
    );
    let ordered = library
        .suggest(titled("Três"), today, SuggestionLimits::default())
        .unwrap();
    library.set_status(ordered, SuggestionStatus::Ordered);
    assert_eq!(
        library
            .store
            .delete(Some(library.staff), ordered, None)
            .unwrap(),
        Err(SuggestionRefusal::HasOrder)
    );
}

#[test]
fn each_reason_list_keeps_its_own_names() {
    let library = Library::open();
    let change = |change| library.store.change_reason(library.staff, change).unwrap();
    let add = |list, name: &str| ReasonChange::Add {
        list,
        name: name.to_owned(),
    };
    assert_eq!(change(add(ReasonList::Reader, " Para pesquisa ")), Ok(()));
    // The same name in the other list is another reason.
    assert_eq!(change(add(ReasonList::Staff, "para pesquisa")), Ok(()));
    assert_eq!(
        change(add(ReasonList::Reader, "PARA PESQUISA")),
        Err(SuggestionRefusal::ReasonTaken)
    );
    assert_eq!(
        change(add(ReasonList::Staff, "  ")),
        Err(SuggestionRefusal::BadReasonName)
    );
    let reasons = library.store.reasons().unwrap();
    let names: Vec<_> = reasons
        .iter()
        .map(|reason| (reason.list, reason.name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (ReasonList::Reader, "Para pesquisa"),
            (ReasonList::Staff, "para pesquisa")
        ]
    );
    let reader = reasons.first().unwrap().id;
    assert_eq!(
        change(ReasonChange::Rename {
            id: reader,
            name: "Para o clube".to_owned()
        }),
        Ok(())
    );
    assert_eq!(change(ReasonChange::Remove { id: reader }), Ok(()));
    assert_eq!(
        change(ReasonChange::Remove { id: reader }),
        Err(SuggestionRefusal::UnknownReason)
    );
    assert_eq!(
        change(ReasonChange::Rename {
            id: reader,
            name: "Outro".to_owned()
        }),
        Err(SuggestionRefusal::UnknownReason)
    );
}

fn change(
    library: &Library,
    ids: &[SuggestionId],
    change: StaffChange,
    today: Date,
) -> Result<usize, SuggestionRefusal> {
    let at = today
        .at(10, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)
        .unwrap();
    let batch = SuggestionBatch::checked(ids.to_vec(), change, at)?;
    library.store.change_many(library.staff, batch).unwrap()
}

fn status(to: SuggestionStatus, reason: Option<&str>) -> StaffChange {
    StaffChange::Status {
        status: to,
        reason: reason.map(str::to_owned),
        note: None,
    }
}

#[test]
fn a_status_change_records_its_days_once() {
    // Items 15 and 17: accepted records managed and accepted; a row already accepted keeps
    // its days when accepted again, but takes the new reason.
    let library = Library::open();
    let first = date(2026, 12, 6);
    let id = library
        .suggest(titled("Rios"), first, SuggestionLimits::default())
        .unwrap();
    let ids = [id];
    let accepted = status(SuggestionStatus::Accepted, Some("Para o acervo"));
    assert_eq!(change(&library, &ids, accepted, first), Ok(1));
    let later = date(2026, 12, 9);
    let again = status(SuggestionStatus::Accepted, Some("Pedido de professor"));
    assert_eq!(change(&library, &ids, again, later), Ok(1));
    let (managed_on, managed_by, accepted_on, reason): (String, i64, String, String) = library
        .connection()
        .query_row(
            "SELECT managed_on, managed_by, accepted_on, staff_reason FROM suggestions
             WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (managed_on.as_str(), accepted_on.as_str()),
        ("2026-12-06", "2026-12-06")
    );
    assert_eq!(managed_by, library.staff.0);
    assert_eq!(reason, "Pedido de professor");
    let rejected = status(SuggestionStatus::Rejected, None);
    assert_eq!(change(&library, &ids, rejected, later), Ok(1));
    let (status_name, rejected_on, reason): (String, String, String) = library
        .connection()
        .query_row(
            "SELECT status, rejected_on, staff_reason FROM suggestions WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(status_name, "rejected");
    assert_eq!(rejected_on, "2026-12-09");
    assert_eq!(
        reason, "Pedido de professor",
        "no reason keeps the last one"
    );
}

#[test]
fn a_change_of_rows_is_all_or_nothing() {
    let library = Library::open();
    let today = date(2026, 12, 6);
    let one = library
        .suggest(titled("Um"), today, SuggestionLimits::default())
        .unwrap();
    let two = library
        .suggest(titled("Dois"), today, SuggestionLimits::default())
        .unwrap();
    // An unknown row refuses the whole change.
    assert_eq!(
        change(
            &library,
            &[one, SuggestionId(999)],
            StaffChange::Archive(true),
            today
        ),
        Err(SuggestionRefusal::UnknownSuggestion)
    );
    // A row with an order cannot be deleted, so neither is the other.
    library.set_status(two, SuggestionStatus::Ordered);
    assert_eq!(
        change(&library, &[one, two], StaffChange::Delete, today),
        Err(SuggestionRefusal::HasOrder)
    );
    assert_eq!(
        PurchaseSuggestions::own(&library.store, library.ana)
            .unwrap()
            .len(),
        2
    );
    // Staff may still bring an ordered one back to accepted by hand (item 15).
    assert_eq!(
        change(
            &library,
            &[two],
            status(SuggestionStatus::Accepted, None),
            today
        ),
        Ok(1)
    );
    assert_eq!(
        change(&library, &[one, two], StaffChange::Delete, today),
        Ok(2)
    );
    assert!(
        PurchaseSuggestions::own(&library.store, library.ana)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_worklist_counts_each_tab_and_hides_the_archived() {
    let library = Library::open();
    let today = date(2026, 12, 6);
    let mut ids = Vec::new();
    for title in ["Um", "Dois", "Três"] {
        let fields = SuggestionFields {
            branch: Some(library.branch),
            ..titled(title)
        };
        ids.push(
            library
                .suggest(fields, today, SuggestionLimits::default())
                .unwrap(),
        );
    }
    let (first, rest) = ids.split_first().unwrap();
    change(
        &library,
        rest,
        status(SuggestionStatus::Checked, None),
        today,
    )
    .unwrap();
    change(&library, &[*first], StaffChange::Archive(true), today).unwrap();
    let query = |status, archived| WorklistQuery {
        status,
        branch: None,
        archived,
        search: None,
        fund: FundFilter::Any,
        asked_by: None,
    };
    let pending = library
        .store
        .worklist(query(SuggestionStatus::Pending, false))
        .unwrap();
    assert!(pending.rows.is_empty(), "the archived one is hidden");
    assert_eq!(
        pending.counts.first(),
        Some(&(SuggestionStatus::Pending, 0))
    );
    let with_archived = library
        .store
        .worklist(query(SuggestionStatus::Pending, true))
        .unwrap();
    let row = with_archived.rows.first().unwrap();
    assert!(row.archived);
    let patron = row.patron.as_ref().unwrap();
    assert_eq!(
        (patron.surname.as_str(), patron.card.as_str()),
        ("Ávila", "100")
    );
    assert_eq!(row.branch.as_deref(), Some("Central"));
    let checked = library
        .store
        .worklist(query(SuggestionStatus::Checked, false))
        .unwrap();
    let titles: Vec<&str> = checked.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Três", "Dois"], "newest first");
    assert!(checked.counts.contains(&(SuggestionStatus::Checked, 2)));
    let elsewhere = WorklistQuery {
        branch: Some(BranchId(library.branch.0 + 100)),
        ..query(SuggestionStatus::Checked, false)
    };
    assert!(library.store.worklist(elsewhere).unwrap().rows.is_empty());
}

#[test]
fn only_staff_with_the_permission_change_rows() {
    let library = Library::open();
    let today = date(2026, 12, 6);
    let id = library
        .suggest(titled("Um"), today, SuggestionLimits::default())
        .unwrap();
    let WriteOutput::StaffCreated(desk) = submit(
        &library.store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "balcao".to_owned(),
            password_hash: String::new(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    ) else {
        panic!("no staff account");
    };
    let at = today
        .at(10, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)
        .unwrap();
    let batch = SuggestionBatch::checked(vec![id], StaffChange::Delete, at).unwrap();
    assert!(library.store.change_many(desk, batch).is_err());
    assert_eq!(
        PurchaseSuggestions::own(&library.store, library.ana)
            .unwrap()
            .len(),
        1
    );
}

impl Library {
    /// A staff account with only circulation, which may not manage suggestions.
    fn desk(&self) -> StaffId {
        let WriteOutput::StaffCreated(desk) = submit(
            &self.store,
            WriteCommand::Staff(StaffCommand::Create {
                login: "balcao".to_owned(),
                password_hash: String::new(),
                permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
            }),
        ) else {
            panic!("no staff account");
        };
        desk
    }
}

#[test]
fn staff_save_a_suggestion_with_its_note_and_manager() {
    // Item 18: every field, the staff note and the manager, with the day and account.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let id = library
        .suggest(titled("Um"), date(2026, 12, 1), SuggestionLimits::default())
        .unwrap();
    let desk = library.desk();
    assert_eq!(
        library.store.managers().unwrap(),
        [ManagerChoice {
            id: library.staff,
            login: "compras".to_owned(),
        }],
        "only who holds the permission"
    );
    let fields = SuggestionFields {
        author: Some("Lima, Rosa".to_owned()),
        branch: Some(library.branch),
        ..titled("Um título melhor")
    };
    let update = |id, fields: SuggestionFields, manager| {
        let update = SuggestionUpdate::checked(
            id,
            fields,
            Some("Ver preço com a editora".to_owned()),
            manager,
            None,
            today,
        )
        .unwrap();
        library.store.update(library.staff, update).unwrap()
    };
    assert_eq!(
        update(id, fields.clone(), Some(desk)),
        Err(SuggestionRefusal::UnknownManager)
    );
    assert_eq!(
        update(SuggestionId(id.0 + 50), fields.clone(), None),
        Err(SuggestionRefusal::UnknownSuggestion)
    );
    let elsewhere = SuggestionFields {
        branch: Some(BranchId(library.branch.0 + 100)),
        ..fields.clone()
    };
    assert_eq!(
        update(id, elsewhere, None),
        Err(SuggestionRefusal::UnknownBranch)
    );
    assert_eq!(update(id, fields.clone(), Some(library.staff)), Ok(()));
    let record = library.store.record(id).unwrap().unwrap();
    assert_eq!(record.suggestion.fields, fields);
    assert_eq!(record.suggestion.suggested_on, date(2026, 12, 1));
    assert_eq!(
        record.staff_note.as_deref(),
        Some("Ver preço com a editora")
    );
    assert_eq!(record.manager, Some(library.staff));
    assert_eq!(
        record.changed,
        Some(StaffMark {
            on: today,
            by: Some("compras".to_owned()),
        })
    );
    assert_eq!(record.managed, None, "an edit is not a status change");
    assert_eq!(record.patron.unwrap().card, "100");
    assert_eq!(library.store.record(SuggestionId(id.0 + 50)).unwrap(), None);
}

/// Two people open the form, and the second to save does not undo what the first did.
#[test]
fn a_suggestion_changed_since_it_was_read_is_not_written_over() {
    let library = Library::open();
    let today = date(2026, 12, 6);
    let id = library
        .suggest(titled("Um título"), today, SuggestionLimits::default())
        .unwrap();
    let stored = || library.store.record(id).unwrap().unwrap();
    let save = |title: &str, note: Option<&str>, read: &ReadMark| {
        let note = note.map(str::to_owned);
        let update = SuggestionUpdate::checked(id, titled(title), note, None, None, today)
            .unwrap()
            .reading(Some(read.clone()));
        library.store.update(library.staff, update).unwrap()
    };
    let opened = stored().mark();
    save("Um título", Some("Ver o preço"), &opened).unwrap();
    assert_eq!(
        save("Um título melhor", None, &opened),
        Err(SuggestionRefusal::Stale)
    );
    assert_eq!(stored().staff_note.as_deref(), Some("Ver o preço"));
    assert_eq!(stored().suggestion.fields.title, "Um título");
    save("Um título melhor", None, &stored().mark()).unwrap();
}

#[test]
fn the_manager_goes_to_selected_rows_only_if_they_may_manage() {
    // Item 19 (Koha `cud-update_manager`, `manager_not_enough_permissions`).
    let library = Library::open();
    let today = date(2026, 12, 6);
    let ids: Vec<SuggestionId> = ["Um", "Dois"]
        .into_iter()
        .map(|title| {
            library
                .suggest(titled(title), today, SuggestionLimits::default())
                .unwrap()
        })
        .collect();
    let desk = library.desk();
    assert_eq!(
        change(&library, &ids, StaffChange::Manager(Some(desk)), today),
        Err(SuggestionRefusal::UnknownManager)
    );
    assert_eq!(
        change(
            &library,
            &ids,
            StaffChange::Manager(Some(library.staff)),
            today
        ),
        Ok(2)
    );
    for id in &ids {
        let record = library.store.record(*id).unwrap().unwrap();
        assert_eq!(record.manager, Some(library.staff));
        assert_eq!(record.managed, None, "Koha leaves the managed day alone");
    }
    let worklist = library
        .store
        .worklist(WorklistQuery {
            status: SuggestionStatus::Pending,
            branch: None,
            archived: false,
            search: None,
            fund: FundFilter::Any,
            asked_by: None,
        })
        .unwrap();
    assert!(
        worklist
            .rows
            .iter()
            .all(|row| row.manager.as_deref() == Some("compras"))
    );
    assert_eq!(
        change(&library, &ids, StaffChange::Manager(None), today),
        Ok(2)
    );
    let first = ids.first().unwrap();
    assert_eq!(library.store.record(*first).unwrap().unwrap().manager, None);
    library
        .connection()
        .execute(
            "INSERT INTO disabled_staff (staff_id) VALUES (?1)",
            [library.staff.0],
        )
        .unwrap();
    assert!(
        library.store.managers().unwrap().is_empty(),
        "a disabled account manages nothing"
    );
}

/// The decision notices queued for Ana: kind, transport, address, status, and what each
/// keeps of the suggestion.
fn decision_notices(library: &Library) -> Vec<NoticeRow> {
    let connection = library.connection();
    let mut statement = connection
        .prepare(
            "SELECT n.kind, n.transport, n.to_address, n.status, n.branch_id, g.title, g.author,
                    g.reason
             FROM notices n JOIN notice_suggestions g ON g.notice_id = n.id
             ORDER BY n.id",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok(NoticeRow {
                kind: row.get(0)?,
                transport: row.get(1)?,
                to: row.get(2)?,
                status: row.get(3)?,
                branch: row.get(4)?,
                title: row.get(5)?,
                author: row.get(6)?,
                reason: row.get(7)?,
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct NoticeRow {
    kind: String,
    transport: String,
    to: Option<String>,
    status: String,
    branch: i64,
    title: String,
    author: Option<String>,
    reason: Option<String>,
}

#[test]
fn a_decision_queues_the_readers_notice_once() {
    // Item 24: accepted and rejected queue a notice by the reader's message, with the title,
    // author and the new reason; checked, the same status again and pending send nothing.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let fields = SuggestionFields {
        author: Some("Clara Mendes".to_owned()),
        ..titled("Rios do interior")
    };
    let id = library
        .suggest(fields, today, SuggestionLimits::default())
        .unwrap();
    let ids = [id];
    assert_eq!(
        change(
            &library,
            &ids,
            status(SuggestionStatus::Checked, None),
            today
        ),
        Ok(1)
    );
    assert!(decision_notices(&library).is_empty());
    let accepted = status(SuggestionStatus::Accepted, Some("Para o acervo"));
    assert_eq!(change(&library, &ids, accepted.clone(), today), Ok(1));
    assert_eq!(change(&library, &ids, accepted, today), Ok(1));
    let rejected = status(SuggestionStatus::Rejected, Some("Fora de catálogo"));
    assert_eq!(change(&library, &ids, rejected, today), Ok(1));
    let row = |kind: &str, reason: &str| NoticeRow {
        kind: kind.to_owned(),
        transport: "email".to_owned(),
        to: Some("ana@example.org".to_owned()),
        status: "pending".to_owned(),
        branch: library.branch.0,
        title: "Rios do interior".to_owned(),
        author: Some("Clara Mendes".to_owned()),
        reason: Some(reason.to_owned()),
    };
    assert_eq!(
        decision_notices(&library),
        vec![
            row("SUGGESTION_ACCEPTED", "Para o acervo"),
            row("SUGGESTION_REJECTED", "Fora de catálogo"),
        ]
    );
    assert_eq!(
        change(
            &library,
            &ids,
            status(SuggestionStatus::Pending, None),
            today
        ),
        Ok(1)
    );
    assert_eq!(decision_notices(&library).len(), 2);
    // The sender reads what the notice kept.
    let pending = library.store.pending_emails(10).unwrap();
    assert_eq!(
        pending.first().unwrap().about,
        NoticeAbout::Suggestion(SuggestionAbout {
            decision: SuggestionDecision::Accepted,
            title: "Rios do interior".to_owned(),
            author: Some("Clara Mendes".to_owned()),
            reason: Some("Para o acervo".to_owned()),
            hold: None,
        })
    );
    assert_eq!(pending.first().unwrap().library, "Central");
}

#[test]
fn no_notice_without_a_reader_or_their_message() {
    // Item 24: a suggestion staff made without a reader sends nothing, nor does one whose
    // reader turned the message off; a reader without an address gets it as failed.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let without_reader = library
        .store
        .create(
            Some(library.staff),
            NewSuggestion {
                patron: None,
                fields: titled("Sem leitor"),
                instance: None,
                today,
                limits: None,
                cost: SuggestionCost::default(),
            },
        )
        .unwrap()
        .unwrap();
    let accepted = || status(SuggestionStatus::Accepted, None);
    assert_eq!(
        change(&library, &[without_reader], accepted(), today),
        Ok(1)
    );
    assert!(decision_notices(&library).is_empty());

    let connection = library.connection();
    connection
        .execute("UPDATE patrons SET email = '  '", [])
        .unwrap();
    let no_address = library
        .suggest(titled("Sem e-mail"), today, SuggestionLimits::default())
        .unwrap();
    let rejected = status(SuggestionStatus::Rejected, None);
    assert_eq!(change(&library, &[no_address], rejected, today), Ok(1));
    let notices = decision_notices(&library);
    assert_eq!(notices.len(), 1);
    let failed = notices.first().unwrap();
    assert_eq!(
        (failed.to.as_deref(), failed.status.as_str()),
        (None, "failed")
    );
    // A message turned off has no row.
    connection
        .execute(
            "DELETE FROM due_notice_preferences WHERE kind = 'SUGGESTION'",
            [],
        )
        .unwrap();
    let turned_off = library
        .suggest(titled("Desligado"), today, SuggestionLimits::default())
        .unwrap();
    assert_eq!(change(&library, &[turned_off], accepted(), today), Ok(1));
    assert_eq!(decision_notices(&library).len(), 1);
    assert_eq!(
        (failed.author.as_deref(), failed.reason.as_deref()),
        (None, None)
    );
}

#[test]
fn the_readers_export_lists_their_suggestions_and_anonymizing_keeps_them_without_the_note() {
    // Items 26 and 27: the export has every field; anonymizing removes the reader and the
    // note in the reader's words, and the suggestion stays.
    use elzevir_app::patrons::PatronDesk;
    let library = Library::open();
    let fields = SuggestionFields {
        author: Some("Clara Mendes".to_owned()),
        note: Some("Para o clube de leitura".to_owned()),
        ..titled("Rios do interior")
    };
    let id = library
        .suggest(fields, date(2026, 12, 6), SuggestionLimits::default())
        .unwrap();
    let export = PatronDesk::export(&library.store, library.ana)
        .unwrap()
        .unwrap();
    let listed = &export["suggestions"][0];
    assert_eq!(listed["id"], id.0);
    assert_eq!(listed["title"], "Rios do interior");
    assert_eq!(listed["note"], "Para o clube de leitura");
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    let (patron, note, title): (Option<i64>, Option<String>, String) = library
        .connection()
        .query_row(
            "SELECT patron_id, note, title FROM suggestions WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (patron, note, title.as_str()),
        (None, None, "Rios do interior")
    );
}

#[test]
fn retention_deletes_the_suggestions_decided_before_the_period() {
    // Item 28 and edge case 11: with 30 days, a suggestion rejected 31 days ago goes; one
    // accepted 30 days ago, one pending from last year and one never managed stay.
    use elzevir_app::patrons::{Retention, RetentionApplied};
    let library = Library::open();
    let today = date(2027, 1, 31);
    let suggest = |title: &str, day: Date| {
        library
            .suggest(titled(title), day, SuggestionLimits::default())
            .unwrap()
    };
    let old_pending = suggest("Pendente antiga", date(2026, 1, 10));
    let rejected = suggest("Recusada", date(2026, 12, 1));
    let accepted = suggest("Aceita", date(2026, 12, 1));
    let unmanaged = suggest("Sem data", date(2026, 12, 1));
    let reject = status(SuggestionStatus::Rejected, None);
    assert_eq!(
        change(&library, &[rejected], reject, date(2026, 12, 31)),
        Ok(1)
    );
    let accept = status(SuggestionStatus::Accepted, None);
    assert_eq!(
        change(&library, &[accepted], accept, date(2027, 1, 1)),
        Ok(1)
    );
    library.set_status(unmanaged, SuggestionStatus::Checked);
    let output = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ApplyRetention {
            today,
            retention: Retention {
                suggestions_days: Some(30),
                ..Retention::default()
            },
        }),
    );
    assert_eq!(
        output,
        WriteOutput::Patrons(PatronOutput::RetentionApplied(RetentionApplied {
            ran: true,
            suggestions: 1,
            ..RetentionApplied::default()
        }))
    );
    let left: Vec<i64> = library
        .connection()
        .prepare("SELECT id FROM suggestions ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(left, [old_pending.0, accepted.0, unmanaged.0]);
}

#[test]
fn a_suggestion_an_order_line_names_is_kept() {
    // Items 15, 20 and 28: staff may move an ordered suggestion back to rejected while its
    // order line stays; then neither the retention run nor a staff delete removes it, so
    // the line keeps its suggestion.
    use elzevir_app::patrons::{Retention, RetentionApplied};
    let library = Library::open();
    let ordered = library
        .suggest(
            titled("Encomendada"),
            date(2026, 12, 1),
            SuggestionLimits::default(),
        )
        .unwrap();
    library
        .connection()
        .execute_batch(&format!(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Ficticia', 1, '');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on)
                 VALUES (1, 1, 'Cesta ficticia', '2026-12-05');
             INSERT INTO order_lines (id, basket_id, fund_id, quantity, rate,
                 list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
                 VALUES (1, 1, 1, 1, 100000, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                     'ordered', '2026-12-05');
             INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (1, {});",
            ordered.0
        ))
        .unwrap();
    let reject = status(SuggestionStatus::Rejected, None);
    assert_eq!(
        change(&library, &[ordered], reject, date(2026, 12, 20)),
        Ok(1)
    );
    let output = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ApplyRetention {
            today: date(2027, 1, 31),
            retention: Retention {
                suggestions_days: Some(30),
                ..Retention::default()
            },
        }),
    );
    assert_eq!(
        output,
        WriteOutput::Patrons(PatronOutput::RetentionApplied(RetentionApplied {
            ran: true,
            ..RetentionApplied::default()
        }))
    );
    assert_eq!(
        change(&library, &[ordered], StaffChange::Delete, date(2027, 1, 31)),
        Err(SuggestionRefusal::HasOrder)
    );
    let linked: i64 = library
        .connection()
        .query_row(
            "SELECT count(*) FROM order_line_suggestions o
             JOIN suggestions s ON s.id = o.suggestion_id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(linked, 1);
}

/// An acquisitions index that keeps its documents in memory, to read what the indexer
/// sends from the real outbox.
#[derive(Default)]
struct KeptIndex {
    cursor: std::sync::Mutex<i64>,
    documents: std::sync::Mutex<std::collections::BTreeMap<i64, SuggestionDocument>>,
}

impl AcquisitionIndex for KeptIndex {
    fn cursor(&self) -> Result<i64, SearchError> {
        Ok(*self.cursor.lock().unwrap())
    }

    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
        let mut documents = self.documents.lock().unwrap();
        for id in batch.removals {
            documents.remove(&id.0);
        }
        for document in batch.upserts {
            documents.insert(document.id.0, document);
        }
        *self.cursor.lock().unwrap() = batch.cursor;
        Ok(())
    }

    fn find_suggestions(&self, _: &str) -> Result<Vec<SuggestionId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_vendors(
        &self,
        _: &str,
        _: bool,
    ) -> Result<Vec<elzevir_app::vendors::VendorId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_lines(&self, _: &LineQuery) -> Result<Vec<LineId>, SearchError> {
        Ok(Vec::new())
    }

    fn find_invoices(&self, _: &str) -> Result<Vec<elzevir_app::invoices::InvoiceId>, SearchError> {
        Ok(Vec::new())
    }
}

impl KeptIndex {
    fn catch_up(&self, library: &Library) -> u64 {
        index_acquisitions_until(
            &library.store,
            &library.store,
            self,
            std::num::NonZeroUsize::MIN,
            || false,
        )
        .unwrap()
        .effects
    }

    fn kept(&self) -> Vec<(i64, String, SuggestionStatus, bool)> {
        self.documents
            .lock()
            .unwrap()
            .values()
            .map(|d| (d.id.0, d.title.clone(), d.status, d.archived))
            .collect()
    }
}

#[test]
fn every_change_of_a_suggestion_reaches_the_acquisitions_index() {
    // Item 25: adding, changing what the index holds and deleting each queue the
    // suggestion; a change of something the index does not hold queues nothing.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let index = KeptIndex::default();
    index.catch_up(&library);
    let fields = SuggestionFields {
        author: Some("Clara Mendes".to_owned()),
        isbn: Some("85-7232-040-x".to_owned()),
        branch: Some(library.branch),
        ..titled("Rios do interior")
    };
    let rios = library
        .suggest(fields, today, SuggestionLimits::default())
        .unwrap();
    let lagoa = library
        .suggest(
            titled("Histórias da lagoa"),
            today,
            SuggestionLimits::default(),
        )
        .unwrap();
    assert_eq!(index.catch_up(&library), 2);
    let pending = SuggestionStatus::Pending;
    assert_eq!(
        index.kept(),
        [
            (rios.0, "Rios do interior".to_owned(), pending, false),
            (lagoa.0, "Histórias da lagoa".to_owned(), pending, false),
        ]
    );
    let document = index.documents.lock().unwrap()[&rios.0].clone();
    assert_eq!(document.isbn.as_deref(), Some("857232040X"));
    assert_eq!(document.author.as_deref(), Some("Clara Mendes"));
    assert_eq!(document.branch, Some(library.branch));

    let accepted = SuggestionStatus::Accepted;
    change(&library, &[rios], status(accepted, Some("Bom")), today).unwrap();
    change(&library, &[lagoa], StaffChange::Archive(true), today).unwrap();
    assert_eq!(index.catch_up(&library), 2);
    assert_eq!(
        index.kept(),
        [
            (rios.0, "Rios do interior".to_owned(), accepted, false),
            (lagoa.0, "Histórias da lagoa".to_owned(), pending, true),
        ]
    );
    // The manager is not in the index, so choosing one queues nothing.
    let manager = StaffChange::Manager(Some(library.staff));
    change(&library, &[rios], manager, today).unwrap();
    assert_eq!(index.catch_up(&library), 0);

    change(&library, &[lagoa], StaffChange::Delete, today).unwrap();
    assert_eq!(index.catch_up(&library), 1);
    assert_eq!(
        index.kept(),
        [(rios.0, "Rios do interior".to_owned(), accepted, false)]
    );
}

#[test]
fn suggestions_stored_before_the_index_are_queued_once_by_its_migration() {
    let library = Library::open();
    let today = date(2026, 12, 6);
    let rios = library
        .suggest(
            titled("Rios do interior"),
            today,
            SuggestionLimits::default(),
        )
        .unwrap();
    // As a database migrated before item 25: no reindex effects, no triggers.
    let connection = library.connection();
    connection
        .execute_batch(
            "DELETE FROM effect_outbox WHERE kind = 'acquisitions.reindex_suggestion';
             DROP TRIGGER suggestion_index_added;
             DROP TRIGGER suggestion_index_changed;
             DROP TRIGGER suggestion_index_removed;",
        )
        .unwrap();
    let index = KeptIndex::default();
    index.catch_up(&library);
    assert_eq!(index.kept(), []);
    connection
        .execute_batch(include_str!("../src/suggestion_index.sql"))
        .unwrap();
    index.catch_up(&library);
    let pending = SuggestionStatus::Pending;
    assert_eq!(
        index.kept(),
        [(rios.0, "Rios do interior".to_owned(), pending, false)]
    );
}

#[test]
fn a_search_keeps_the_found_suggestions_and_the_readers_by_card_number() {
    // Item 25: the index's ids and the card number, on every tab and in every count.
    let library = Library::open();
    let today = date(2026, 12, 6);
    let suggest = |title| {
        library
            .suggest(titled(title), today, SuggestionLimits::default())
            .unwrap()
    };
    let (rios, lagoa, serra) = (suggest("Rios"), suggest("Lagoa"), suggest("Serra"));
    change(
        &library,
        &[serra],
        status(SuggestionStatus::Checked, None),
        today,
    )
    .unwrap();
    let own = library
        .store
        .create(
            Some(library.staff),
            NewSuggestion {
                patron: None,
                fields: titled("Da biblioteca"),
                instance: None,
                today,
                limits: None,
                cost: SuggestionCost::default(),
            },
        )
        .unwrap()
        .unwrap();
    let searched = |found: Vec<SuggestionId>, card: &str, status| {
        let worklist = library
            .store
            .worklist(WorklistQuery {
                status,
                branch: None,
                archived: false,
                search: Some(WorklistSearch {
                    found,
                    card: card.to_owned(),
                }),
                fund: FundFilter::Any,
                asked_by: None,
            })
            .unwrap();
        let ids: Vec<i64> = worklist.rows.iter().map(|row| row.id.0).collect();
        (ids, worklist.counts)
    };
    let pending = SuggestionStatus::Pending;
    let (ids, counts) = searched(vec![rios, own], "lagoa", pending);
    assert_eq!(ids, [own.0, rios.0]);
    assert!(counts.contains(&(pending, 2)) && counts.contains(&(SuggestionStatus::Checked, 0)));
    // Ana's card finds all her suggestions, on each tab.
    let (ids, counts) = searched(Vec::new(), "100", pending);
    assert_eq!(ids, [lagoa.0, rios.0]);
    assert!(counts.contains(&(SuggestionStatus::Checked, 1)));
    let (ids, _) = searched(Vec::new(), "999", pending);
    assert!(ids.is_empty());
}
