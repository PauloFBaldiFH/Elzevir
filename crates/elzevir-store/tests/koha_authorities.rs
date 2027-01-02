// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's standalone authorities written by the switch, on the real store
//! (docs/specs/catalog/authority-merge.md, items 36 to 43). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::authority::koha::{
    KohaAuthorities, KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_app::import::authority::koha_headings::NotFollowed;
use elzevir_app::import::koha_sql::read_database_catalog;
use elzevir_app::import::{ImportOptions, import_koha_database};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const ORIGIN: &str = "koha-dump";

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn record(authid: u64, fields: &str) -> KohaAuthorityRow {
    KohaAuthorityRow {
        authid,
        xml: Some(
            format!(
                "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
                 <controlfield tag=\"001\">{authid}</controlfield>{fields}</record>"
            )
            .into_bytes(),
        ),
    }
}

fn field(tag: &str, subfields: &[(char, &str)]) -> String {
    let subfields = subfields
        .iter()
        .fold(String::new(), |mut text, (code, value)| {
            use std::fmt::Write as _;
            write!(text, "<subfield code=\"{code}\">{value}</subfield>").unwrap();
            text
        });
    format!("<datafield tag=\"{tag}\" ind1=\"1\" ind2=\" \">{subfields}</datafield>")
}

fn plan() -> KohaAuthorities {
    let rows = [
        record(
            4,
            &[
                field("100", &[('a', "Nogueira, Iara")]),
                field("400", &[('a', "Nogueira, I.")]),
                field("500", &[('a', "Prado, Tomé"), ('9', "9")]),
                field("670", &[('a', "Diário fictício, 2020")]),
            ]
            .concat(),
        ),
        record(9, &field("100", &[('a', "Prado, Tomé")])),
    ];
    koha_authorities(&rows, Some("XX-Lib"))
}

fn submit(
    store: &ElzevirStore,
    batch: KohaAuthorityBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::MigrateKohaAuthorities(Box::new(batch)))
        .unwrap()
        .wait()
}

fn count(dir: &tempfile::TempDir, sql: &str) -> i64 {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn records_are_written_as_the_authority_import_writes_them_then_their_links() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = plan();
    let records = KohaAuthorityBatch::Records {
        origin: ORIGIN.into(),
        units: plan.units.clone(),
    };
    assert!(matches!(
        submit(&store, records),
        Ok(WriteOutput::KohaAuthoritiesMigrated(2))
    ));
    let links = KohaAuthorityBatch::SeeAlso {
        origin: ORIGIN.into(),
        links: plan.see_also.clone(),
    };
    assert!(matches!(
        submit(&store, links),
        Ok(WriteOutput::KohaAuthoritiesMigrated(1))
    ));

    assert_eq!(
        count(
            &dir,
            "SELECT count(*) FROM authority_nodes WHERE origin='koha-dump' AND agency='XX-Lib' \
             AND external_id IN ('4','9') AND agent_id IS NOT NULL"
        ),
        2
    );
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_variants"), 1);
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_sources"), 1);
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_evidence"), 2);
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_documents"), 2);
    assert_eq!(
        count(
            &dir,
            "SELECT count(*) FROM authority_relations r JOIN authority_nodes s ON s.id=r.source \
             JOIN authority_nodes t ON t.id=r.target WHERE s.external_id='4' AND t.external_id='9' \
             AND r.position=4"
        ),
        1
    );
    // The records are the library's authority file: the agent waits for its headings
    // and is not offered for deletion (item 45).
    let unused = store.unused().unwrap();
    assert!(unused.rows.is_empty());
    // Two records, and what each says of a name as an agent and as a subject counts once.
    assert!(unused.recorded.len() <= 2, "{:?}", unused.recorded);
    // And suggestions find them by their variant forms.
    assert_eq!(
        count(
            &dir,
            "SELECT count(*) FROM agents WHERE heading='Nogueira, Iara' AND identity LIKE '[\"authority\",\"koha-dump\",%'"
        ),
        1
    );
}

#[test]
fn a_record_written_twice_or_a_link_to_a_missing_record_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let plan = plan();
    let first = KohaAuthorityBatch::Records {
        origin: ORIGIN.into(),
        units: plan.units[..1].to_vec(),
    };
    // The link names record 9, not written yet.
    let early = KohaAuthorityBatch::SeeAlso {
        origin: ORIGIN.into(),
        links: plan.see_also.clone(),
    };
    submit(&store, first.clone()).unwrap();
    for batch in [first, early] {
        assert!(matches!(
            submit(&store, batch),
            Err(CommandFailed::Rejected(WriteRefusal::AuthorityImport))
        ));
    }
    let both = KohaAuthorityBatch::Records {
        origin: ORIGIN.into(),
        units: [&plan.units[1], &plan.units[0]].map(Clone::clone).to_vec(),
    };
    assert!(submit(&store, both).is_err());
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_nodes"), 1);
    assert_eq!(count(&dir, "SELECT count(*) FROM agents"), 1);
    assert_eq!(count(&dir, "SELECT count(*) FROM authority_relations"), 0);
}

/// What the switch does with one heading field Koha links by `$9`, in the order of the
/// recording (authority-merge.md, items 39 and 40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Linked,
    Not(NotFollowed),
}

/// The recording of `tools/authority-merge-recorder/record_switch.pl`: fictional authority
/// records and records as Koha stored them, and what Koha finds for each `$9`.
const ORACLE_SQL: &[u8] = include_bytes!("data/koha-authorities-switch.sql");
const ORACLE_TSV: &str = include_str!("data/koha-authorities-switch.tsv");

/// The headings of a record's Work that the switch linked to an authority record, sorted.
fn linked_headings(dir: &tempfile::TempDir, work: i64) -> Vec<String> {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT a.heading FROM contributions c JOIN agents a ON a.id=c.agent_id \
             JOIN authority_nodes n ON n.agent_id=a.id WHERE c.work_id=?1 \
             UNION ALL SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id=w.subject_id \
             JOIN authority_nodes n ON n.subject_id=s.id WHERE w.work_id=?1 ORDER BY 1",
        )
        .unwrap();
    statement
        .query_map([work], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn the_switch_links_what_koha_links_by_9_except_the_documented_differences() {
    use NotFollowed::{NameTitle, NoRecord, OtherKind, Subdivisions};
    use Verdict::{Linked, Not};
    let verdicts = [
        Linked,
        Linked,
        // Written "Valente, A." in the record: it shows the authority's heading (item 41).
        Linked,
        Not(Subdivisions),
        Linked,
        // A family heading pointing at a person.
        Not(OtherKind),
        Not(NoRecord),
        Not(NoRecord),
        Not(NameTitle),
        Linked,
        // A topic heading pointing at a person.
        Not(OtherKind),
    ];
    let lines: Vec<Vec<&str>> = ORACLE_TSV
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), verdicts.len());

    let mut catalog = read_database_catalog(ORACLE_SQL).unwrap();
    let rows = std::mem::take(&mut catalog.authorities);
    assert_eq!((rows.len(), catalog.len()), (5, 4));
    let plan = koha_authorities(&rows, None);
    assert_eq!(plan.units.len(), 5, "{:?}", plan.left);
    assert!(plan.left.is_empty());
    // "Hortas comunitárias" sees "Agricultura urbana"; its `550` to a missing record stays.
    assert_eq!((plan.see_also.len(), plan.see_also_left), (1, 1));
    assert!(
        plan.units
            .iter()
            .all(|unit| unit.key.as_ref().unwrap().agency == "XX-Ficticia")
    );

    let headings = plan.headings();
    let (followed, linked_records) = catalog.follow_headings(&headings);
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for batch in [
        KohaAuthorityBatch::Records {
            origin: ORIGIN.into(),
            units: plan.units.clone(),
        },
        KohaAuthorityBatch::SeeAlso {
            origin: ORIGIN.into(),
            links: plan.see_also.clone(),
        },
    ] {
        submit(&store, batch).unwrap();
    }
    let options = ImportOptions {
        origin: Some(ORIGIN.into()),
        koha_headings: Some(std::sync::Arc::new(headings)),
        ..ImportOptions::default()
    };
    let report = import_koha_database(catalog, &store, &options).unwrap();
    assert_eq!(report.failures.len(), 0, "{:?}", report.failures);

    let mut expected = std::collections::BTreeMap::<i64, Vec<String>>::new();
    let mut reasons = std::collections::BTreeMap::new();
    for (line, verdict) in lines.iter().zip(verdicts) {
        let [position, _tag, _link, found] = line.as_slice() else {
            panic!("{line:?}");
        };
        // Koha finds an authority for every `$9` but another system's identifier and a
        // missing number; the switch does not follow those either.
        assert_eq!(*found == "none", verdict == Not(NoRecord), "{line:?}");
        match verdict {
            Linked => {
                let (_, heading) = found.split_once(' ').unwrap();
                expected
                    .entry(position.parse().unwrap())
                    .or_default()
                    .push(heading.into());
            }
            Not(why) => *reasons.entry(why).or_insert(0) += 1,
        }
    }
    for (position, headings) in &mut expected {
        headings.sort();
        // Works are numbered in the order of the records.
        assert_eq!(
            &linked_headings(&dir, *position),
            headings,
            "record {position}"
        );
    }
    assert!(linked_headings(&dir, 3).is_empty());
    assert_eq!(followed.linked, 5);
    assert_eq!(followed.other_text, 1);
    assert_eq!(followed.not_followed, reasons);
    assert_eq!(linked_records, 3);
}
