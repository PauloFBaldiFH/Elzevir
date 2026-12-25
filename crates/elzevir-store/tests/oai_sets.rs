// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets offered for harvest in the database (docs/specs/opac/oai-pmh.md, items 11 to
//! 11h): their changes and refusals, and what is written of who enters and leaves.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::oai::{
    MAX_SETS, OaiCatalog, OaiSetCommand, OaiSetFields, OaiSetId, OaiSetRefresh, OaiSetRefusal,
    OaiSetStore,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    _dir: tempfile::TempDir,
    database: std::path::PathBuf,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
        Self {
            _dir: dir,
            database,
            store,
        }
    }

    fn submit(&self, command: OaiSetCommand) -> Result<OaiSetId, OaiSetRefusal> {
        match self
            .store
            .submit(WriteCommand::OaiSets(command))
            .unwrap()
            .wait()
        {
            Ok(WriteOutput::OaiSets(set)) => Ok(set),
            Err(CommandFailed::Rejected(WriteRefusal::OaiSets(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn add(&self, spec: &str) -> OaiSetId {
        self.submit(OaiSetCommand::Add(fields(spec))).unwrap()
    }

    fn change(
        &self,
        set: OaiSetId,
        row_version: i64,
        spec: &str,
    ) -> Result<OaiSetId, OaiSetRefusal> {
        self.submit(OaiSetCommand::Change {
            set,
            row_version,
            fields: fields(spec),
        })
    }

    fn refresh(
        &self,
        set: OaiSetId,
        (row_version, cursor): (i64, i64),
        [joined, left]: [&[i64]; 2],
    ) {
        let records = |ids: &[i64]| ids.iter().copied().map(InstanceId).collect();
        self.store
            .refresh(OaiSetRefresh {
                set,
                row_version,
                cursor,
                joined: records(joined),
                left: records(left),
            })
            .unwrap();
    }

    fn records(&self, set: OaiSetId) -> Vec<i64> {
        let records = self.store.records_of(set).unwrap();
        records.into_iter().map(|instance| instance.0).collect()
    }

    /// The records of the set `spec` as a harvester hears of them, with whether each left.
    fn told(&self, spec: &str) -> Vec<(i64, bool)> {
        let headers = self.store.headers(0, None, None, Some(spec), 100).unwrap();
        headers
            .iter()
            .map(|header| (header.instance.0, header.deleted))
            .collect()
    }

    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(&self.database)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }
}

fn fields(spec: &str) -> OaiSetFields {
    OaiSetFields {
        spec: spec.to_owned(),
        name: "Teses".to_owned(),
        description: String::new(),
        search: "f=genre:Thesis".to_owned(),
    }
}

#[test]
fn a_set_is_added_changed_and_deleted_or_refused_by_name() {
    let library = Library::new();
    let theses = library.add(" theses ");
    let law = library.add("theses:law");
    let sets = library.store.sets().unwrap();
    let specs: Vec<&str> = sets.iter().map(|set| set.fields.spec.as_str()).collect();
    assert_eq!(specs, ["theses", "theses:law"]);

    let taken = OaiSetRefusal::SpecTaken("theses".to_owned());
    assert_eq!(
        library.submit(OaiSetCommand::Add(fields("theses"))),
        Err(taken.clone())
    );
    assert_eq!(library.change(law, 1, "theses"), Err(taken));
    assert_eq!(
        library.change(law, 1, "a b"),
        Err(OaiSetRefusal::BadSpec("a b".to_owned()))
    );
    library.change(law, 1, "law").unwrap();
    assert_eq!(library.change(law, 1, "law"), Err(OaiSetRefusal::Stale));
    let delete = |set, row_version| {
        library.submit(OaiSetCommand::Delete {
            set,
            row_version,
            name: "Teses".to_owned(),
        })
    };
    assert_eq!(delete(law, 1), Err(OaiSetRefusal::Stale));
    delete(law, 2).unwrap();
    assert_eq!(delete(law, 2), Err(OaiSetRefusal::Unknown));
    assert_eq!(library.store.sets().unwrap().len(), 1);

    // The number of a deleted set is not given again: its history stays its own.
    assert!(library.add("law").0 > law.0);
    assert!(theses.0 < law.0);
    for more in 2..MAX_SETS {
        library.add(&format!("s{more}"));
    }
    assert_eq!(
        library.submit(OaiSetCommand::Add(fields("one-more"))),
        Err(OaiSetRefusal::TooMany)
    );
}

#[test]
fn who_left_a_set_is_remembered_until_it_comes_back_or_the_set_is_another() {
    let library = Library::new();
    let set = library.add("a");
    library.add("a:b");
    library.refresh(set, (1, 10), [&[1, 2, 3], &[]]);
    library.refresh(set, (1, 11), [&[], &[2]]);
    assert_eq!(library.records(set), [1, 3]);
    // These records are not in the catalog: they are told as deleted, whoever left.
    assert_eq!(library.told("a"), [(1, true), (2, true), (3, true)]);
    assert!(library.told("a:b").is_empty() && library.told("other").is_empty());

    // Told once: the date is of the leaving, not of a later reading that finds the same.
    let dates = "SELECT count(*) FROM oai_set_records WHERE changed_at LIKE '2020-%'";
    library.sql("UPDATE oai_set_records SET changed_at = '2020-01-02T03:04:05Z'");
    library.refresh(set, (1, 12), [&[1], &[2]]);
    assert_eq!(library.number(dates), 3);
    library.refresh(set, (1, 12), [&[2], &[]]);
    assert_eq!(
        (library.records(set), library.number(dates)),
        (vec![1, 2, 3], 2)
    );

    // An older index, or the search of another version, says nothing.
    library.refresh(set, (1, 11), [&[], &[1]]);
    library.refresh(set, (2, 13), [&[], &[1]]);
    assert_eq!(library.records(set), [1, 2, 3]);
    assert_eq!(library.store.read_up_to().unwrap(), 12);

    // With another setSpec it is another set to a harvester: nobody left it yet.
    library.refresh(set, (1, 12), [&[], &[3]]);
    library.change(set, 1, "c").unwrap();
    assert_eq!(library.told("c"), [(1, true), (2, true)]);
    library
        .submit(OaiSetCommand::Delete {
            set,
            row_version: 2,
            name: "Teses".to_owned(),
        })
        .unwrap();
    assert_eq!(library.number("SELECT count(*) FROM oai_set_records"), 0);
}

/// What people change is history; what the server reads again is not, and the log says how
/// many records and not which.
#[test]
fn only_the_choices_of_people_are_history() {
    let library = Library::new();
    let set = library.add("a");
    library.refresh(set, (1, 1), [&[1, 2, 3], &[]]);
    let said: String = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT command FROM audit_log WHERE kind = 'oai_sets.refresh'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(
        said.contains("\"joined\":3") && !said.contains('['),
        "{said}"
    );
    let touched = "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                   WHERE a.kind = 'oai_sets.";
    assert_eq!(library.number(&format!("{touched}add'")), 1);
    assert_eq!(library.number(&format!("{touched}refresh'")), 0);
}
