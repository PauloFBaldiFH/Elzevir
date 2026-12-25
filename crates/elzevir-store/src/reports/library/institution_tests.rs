// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the institution through the store, as the screens use them.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::institution::{GroupChange, GroupId, ReportRefusal, Shelf};
use elzevir_app::reports::studio::{Draft, LibraryChange, PreviewError};
use elzevir_app::staff::StaffId;
use rusqlite::Connection;

use crate::{ElzevirHandler, ElzevirStore, StoreConfig};

/// Both open the Studio; Rui writes SQL as well.
const ANA: StaffId = StaffId(1);
const RUI: StaffId = StaffId(2);
/// Does not open the Studio.
const EVA: StaffId = StaffId(3);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: Connection,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES
            (1, 'ana', 'x'), (2, 'rui', 'x'), (3, 'eva', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (1, 'staff_interface'), (1, 'report_studio'), (1, 'report_export'),
            (2, 'staff_interface'), (2, 'report_studio'), (2, 'report_sql'),
            (3, 'staff_interface');",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

const BLOCKS: &str = r#"{"version":2,"entity":"hub","show":{"rows":{"columns":[{"field":"id"}]}}}"#;

fn draft(id: i64, revision: i64, name: &str) -> Draft {
    Draft {
        id,
        revision,
        name: name.to_owned(),
        mode: "blocks".to_owned(),
        body: BLOCKS.to_owned(),
    }
}

fn shelf(group: &str, subgroup: Option<&str>) -> Shelf {
    Shelf {
        group: group.to_owned(),
        subgroup: subgroup.map(str::to_owned),
    }
}

impl Library {
    fn save(&self, who: StaffId, id: i64, revision: i64, name: &str) -> Result<i64, PreviewError> {
        self.store.save_draft(who, draft(id, revision, name))
    }

    fn change(&self, who: StaffId, id: i64, change: LibraryChange) -> Result<(), PreviewError> {
        self.store.change_library(who, id, change)
    }

    fn give(&self, name: &str, place: Option<Shelf>) -> i64 {
        let id = self.save(ANA, 0, 0, name).unwrap();
        let give = LibraryChange::Give {
            revision: 1,
            name: name.to_owned(),
            shelf: place,
        };
        self.change(ANA, id, give).unwrap();
        id
    }

    /// Each report of the institution as `group / subgroup: title`, marked with `*`.
    fn listed(&self, who: StaffId) -> Vec<String> {
        let reports = self
            .store
            .institution_reports(who, who == RUI)
            .unwrap()
            .into_iter();
        reports
            .map(|report| {
                let place = report.shelf.map_or_else(String::new, |shelf| {
                    let subgroup = shelf.subgroup.map(|name| format!(" / {name}"));
                    format!("{}{}: ", shelf.group, subgroup.unwrap_or_default())
                });
                let mark = if report.saved.5 { "*" } else { "" };
                format!("{place}{}{mark}", report.saved.1)
            })
            .collect()
    }

    /// Each group with its reports, a subgroup after two spaces.
    fn groups(&self) -> Vec<String> {
        let groups = self.store.report_groups().unwrap().into_iter();
        groups
            .map(|group| {
                let depth = if group.parent.is_some() { "  " } else { "" };
                format!("{depth}{} {}", group.name, group.reports)
            })
            .collect()
    }

    fn group(&self, name: &str) -> GroupId {
        let groups = self.store.report_groups().unwrap();
        groups.iter().find(|group| group.name == name).unwrap().id
    }

    /// The kinds of the commands in the History of a report, the first one first.
    fn history(&self, id: i64) -> Vec<String> {
        self.db
            .prepare(
                "SELECT l.kind FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE e.entity_kind = ?2 AND e.entity_id = ?1 ORDER BY l.seq",
            )
            .unwrap()
            .query_map([id, AuditEntity::Report.number()], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

#[test]
fn a_report_given_to_the_institution_is_everyones_and_says_who_saved_it() {
    let library = library();
    let id = library.save(ANA, 0, 0, "Loans").unwrap();
    library
        .change(ANA, id, LibraryChange::Category("Mine".to_owned()))
        .unwrap();
    library
        .change(ANA, id, LibraryChange::Favorite(true))
        .unwrap();
    let give = |revision| LibraryChange::Give {
        revision,
        name: "Loans of the month".to_owned(),
        shelf: Some(shelf("Desk", None)),
    };
    // Before, it is of nobody else, and only its owner gives it.
    assert_eq!(library.store.draft(RUI, id, true).unwrap(), None);
    assert_eq!(library.change(RUI, id, give(1)), Err(PreviewError::Refused));
    library.change(ANA, id, give(1)).unwrap();

    assert!(library.store.library(ANA, true).unwrap().is_empty());
    assert_eq!(library.listed(ANA), ["Desk: Loans of the month*"]);
    assert_eq!(library.listed(RUI), ["Desk: Loans of the month"]);
    let category = &library.store.institution_reports(ANA, true).unwrap()[0]
        .saved
        .6;
    assert_eq!(category, "");

    // Another person changes it, and whoever started before is told.
    assert_eq!(library.save(RUI, id, 1, "Loans of the month"), Ok(id));
    let behind = library.save(ANA, id, 1, "Loans of the year").unwrap_err();
    let PreviewError::Told(ReportRefusal::Behind { by, .. }) = behind else {
        panic!("{behind:?}");
    };
    assert_eq!(by.as_deref(), Some("rui"));
    let history = library.store.history(ANA, id, None, true).unwrap().unwrap();
    assert!(history.of_institution);
    assert_eq!(history.selected.name, "Loans of the month");
    let savers: Vec<_> = (history.revisions.iter())
        .map(|one| (one.number, one.saved_by.as_deref().unwrap()))
        .collect();
    assert_eq!(savers, [(2, "rui"), (1, "ana")]);
    assert_eq!(
        library.history(id),
        ["reports.save", "reports.give", "reports.save"]
    );
}

#[test]
fn a_report_of_the_institution_is_not_shared_nor_given_again() {
    let library = library();
    let id = library.give("Loans", None);
    let share = LibraryChange::Share {
        revision: 1,
        recipient: RUI,
        grant: true,
    };
    let give = LibraryChange::Give {
        revision: 1,
        name: "Loans".to_owned(),
        shelf: None,
    };
    for change in [share, LibraryChange::Category("Mine".to_owned()), give] {
        assert_eq!(library.change(ANA, id, change), Err(PreviewError::Refused));
    }
    // One of a person has no shelf, and is not removed as one of the institution.
    let own = library.save(ANA, 0, 0, "Mine").unwrap();
    let remove = LibraryChange::Remove {
        revision: 1,
        name: "Mine".to_owned(),
    };
    for change in [LibraryChange::Shelve(Some(shelf("Desk", None))), remove] {
        assert_eq!(library.change(ANA, own, change), Err(PreviewError::Refused));
    }
    assert!(library.groups().is_empty());
}

#[test]
fn two_reports_of_the_institution_have_two_titles() {
    let library = library();
    library.give("Loans", None);
    let id = library.save(ANA, 0, 0, "Loans").unwrap();
    let give = |name: &str| LibraryChange::Give {
        revision: 1,
        name: name.to_owned(),
        shelf: None,
    };
    let taken = Err(PreviewError::Told(ReportRefusal::Taken));
    assert_eq!(library.change(ANA, id, give("Loans")), taken);
    assert_eq!(
        library.change(ANA, id, give(" Loans")),
        Err(PreviewError::Refused)
    );
    library.change(ANA, id, give("Loans 2")).unwrap();
    assert_eq!(library.save(RUI, id, 1, "Loans").map(|_| ()), taken);
    assert_eq!(library.listed(ANA), ["Loans", "Loans 2"]);
}

#[test]
fn a_report_written_in_sql_stays_with_those_who_write_it() {
    let library = library();
    let mut sql = draft(0, 0, "Handwritten");
    sql.mode = "sql".to_owned();
    sql.body = "SELECT count(*) FROM inventory_v1 WHERE withdrawn = :value".to_owned();
    let id = library.store.save_draft(RUI, sql).unwrap();
    let give = LibraryChange::Give {
        revision: 1,
        name: "Handwritten".to_owned(),
        shelf: None,
    };
    library.change(RUI, id, give).unwrap();
    assert_eq!(library.listed(RUI), ["Handwritten"]);
    assert!(library.listed(ANA).is_empty());
    assert_eq!(library.store.draft(ANA, id, false).unwrap(), None);
    let remove = LibraryChange::Remove {
        revision: 1,
        name: "Handwritten".to_owned(),
    };
    assert_eq!(library.change(ANA, id, remove), Err(PreviewError::Refused));
}

#[test]
fn shelves_have_two_levels_and_one_name_each() {
    let library = library();
    library.give("Fines", Some(shelf("Desk", Some("Money"))));
    library.give("Loans", Some(shelf("desk", None)));
    library.give("Empty shelves", None);
    library.give("Weeding", Some(shelf("Árvore", None)));
    let order = [
        "Empty shelves",
        "Árvore: Weeding",
        "Desk: Loans",
        "Desk / Money: Fines",
    ];
    assert_eq!(library.listed(ANA), order);
    assert_eq!(library.groups(), ["Árvore 1", "Desk 2", "  Money 1"]);

    // The name of another group joins the two, subgroups included.
    let id = library.give("Payments", Some(shelf("Till", Some("money"))));
    library.give("Till of the day", Some(shelf("Till", Some("Day"))));
    let rename = |name: &str| GroupChange::Rename(name.to_owned());
    let till = library.group("Till");
    library
        .store
        .change_report_group(RUI, till, rename("DESK"))
        .unwrap();
    assert_eq!(
        library.groups(),
        ["Árvore 1", "Desk 4", "  Day 1", "  Money 2"]
    );
    // A group takes its own name in other letters.
    let desk = library.group("Desk");
    library
        .store
        .change_report_group(RUI, desk, rename("DESK"))
        .unwrap();
    assert!(
        library
            .listed(ANA)
            .contains(&"DESK / Money: Payments".to_owned())
    );

    // Off its shelf, a report leaves the group behind.
    library
        .change(RUI, id, LibraryChange::Shelve(None))
        .unwrap();
    assert_eq!(library.history(id).last().unwrap(), "reports.shelve");
    library
        .store
        .change_report_group(ANA, desk, GroupChange::Remove)
        .unwrap();
    assert_eq!(library.groups(), ["Árvore 1"]);
    assert_eq!(library.listed(ANA).len(), 6);

    for (who, group, change) in [
        (ANA, desk, rename("Gone")),
        (EVA, library.group("Árvore"), GroupChange::Remove),
        (ANA, library.group("Árvore"), rename("  ")),
    ] {
        let refused = library.store.change_report_group(who, group, change);
        assert_eq!(refused, Err(PreviewError::Refused));
    }
}

#[test]
fn the_groups_of_koha_come_once_and_join_those_already_here() {
    let library = library();
    library.give("One", Some(shelf("CIRCULATION", None)));
    let bring = || {
        let shelves = vec![
            shelf("Circulation", None),
            shelf("Circulation", Some("Weekly")),
            shelf("Fines", None),
        ];
        let sent = library
            .store
            .submit(WriteCommand::BringReportGroups(shelves));
        sent.unwrap().wait().unwrap()
    };
    assert_eq!(bring(), WriteOutput::ReportGroupsBrought(2));
    assert_eq!(library.groups(), ["CIRCULATION 1", "  Weekly 0", "Fines 0"]);
    assert_eq!(bring(), WriteOutput::ReportGroupsBrought(0));
}

#[test]
fn a_removed_report_keeps_its_history_and_its_number() {
    let library = library();
    let id = library.give("Loans", None);
    let remove = |revision, name: &str| LibraryChange::Remove {
        revision,
        name: name.to_owned(),
    };
    assert_eq!(
        library.change(RUI, id, remove(1, "Lones")),
        Err(PreviewError::Refused)
    );
    assert!(matches!(
        library.change(RUI, id, remove(2, "Loans")),
        Err(PreviewError::Told(ReportRefusal::Behind { .. }))
    ));
    library.change(RUI, id, remove(1, "Loans")).unwrap();
    assert!(library.listed(ANA).is_empty());
    assert_eq!(library.history(id).last().unwrap(), "reports.remove");
    let said: String = library
        .db
        .query_row(
            "SELECT json_extract(command, '$.name') FROM audit_log WHERE kind = 'reports.remove'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(said, "Loans");
    assert!(library.save(ANA, 0, 0, "Another").unwrap() > id);
}

#[test]
fn the_reports_from_before_keep_their_owner_and_their_marks() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(concat!(
        "CREATE TABLE staff_accounts (id INTEGER PRIMARY KEY, login TEXT) STRICT;
         CREATE TABLE audit_log (seq INTEGER PRIMARY KEY, kind TEXT, command TEXT) STRICT;
         CREATE TABLE audit_entities (entity_kind INTEGER, entity_id INTEGER, audit_seq INTEGER,
             PRIMARY KEY (entity_kind, entity_id, audit_seq)) STRICT;",
        include_str!("../../report_library.sql"),
        include_str!("../../report_groups.sql"),
        "CREATE TABLE report_favorites (
             report_id INTEGER PRIMARY KEY REFERENCES report_definitions(id) ON DELETE CASCADE
         ) STRICT;
         INSERT INTO staff_accounts VALUES (1, 'ana'), (2, 'rui');
         INSERT INTO report_definitions (id, owner, revision, name) VALUES
             (4, 1, 2, 'Loans'), (9, 2, 1, 'Loans');
         INSERT INTO report_revisions (report_id, revision, mode, body) VALUES
             (4, 1, 'blocks', '{}'), (4, 2, 'blocks', '{}'), (9, 1, 'blocks', '{}');
         INSERT INTO report_favorites VALUES (9);
         INSERT INTO audit_log VALUES
             (1, 'reports.save', '{\"report_id\":0,\"previous_revision\":0}'),
             (2, 'reports.save', '{\"report_id\":4,\"previous_revision\":1}');
         PRAGMA foreign_keys = OFF;"
    ))
    .unwrap();
    let read = |sql: &str| -> Vec<String> {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    for _ in 0..2 {
        super::institution::migrate(&db).unwrap();
        let reports = "SELECT id || ' ' || owner || ' ' || revision || ' ' || name
                       FROM report_definitions ORDER BY id";
        assert_eq!(read(reports), ["4 1 2 Loans", "9 2 1 Loans"]);
        let revisions = "SELECT report_id || '.' || revision || ' ' || saved_by
                         FROM report_revisions ORDER BY 1";
        assert_eq!(read(revisions), ["4.1 1", "4.2 1", "9.1 2"]);
        let marks = "SELECT report_id || ' ' || staff_id FROM report_favorites";
        assert_eq!(read(marks), ["9 2"]);
        let history = "SELECT entity_kind || ' ' || entity_id || ' ' || audit_seq
                       FROM audit_entities";
        assert_eq!(
            read(history),
            [format!("{} 4 2", AuditEntity::Report.number())]
        );
        assert!(read("SELECT \"table\" FROM pragma_foreign_key_check").is_empty());
    }
}
