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
    // Each record keeps its agent and its subject projection.
    assert_eq!(unused.with_records, 4);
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
