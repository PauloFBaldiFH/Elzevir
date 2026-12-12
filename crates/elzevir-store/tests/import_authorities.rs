// SPDX-License-Identifier: GPL-3.0-or-later
//! Authority provenance, native identities and reciprocal links in one real store.
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::authority::{self, Plan},
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
const XML: &[u8] = include_bytes!("data/import-v4/authorities.xml");

#[test]
fn a_private_authority_document_creates_native_homonyms_and_reciprocal_references_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts(id,login,password_hash) VALUES(2,'person','disabled');
        INSERT INTO staff_permissions VALUES(2,'cataloguing'),(2,'staff_interface');",
    )
    .unwrap();
    let plan = Plan::parse(
        format!(
            r#"{{"version":1,"source_sha256":"{}","reader":"marcxml"}}"#,
            authority::digest(XML)
        )
        .as_bytes(),
    )
    .unwrap();
    let batch = authority::document(XML.to_vec(), plan).unwrap();
    let review = || {
        store
            .readers()
            .review_authorities(2, "installation", &batch)
            .unwrap()
    };
    let confirm = || {
        let cmd = authority::Command {
            origin: "installation".into(),
            document: batch.clone(),
            stamp: review().stamp,
        };
        store
            .submit_as(2, WriteCommand::ImportAuthorities(Box::new(cmd)))
            .unwrap()
            .wait()
            .unwrap()
    };
    assert_eq!(review().create, 2);
    assert!(matches!(confirm(), WriteOutput::AuthoritiesImported(_)));
    assert_eq!(review().unchanged, 2);
    confirm();
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM agents"), 2);
    assert_eq!(count("SELECT count(*) FROM authority_variants"), 1);
    assert_eq!(
        count("SELECT count(*) FROM authority_relations WHERE source <> target"),
        2
    );
    assert_eq!(count("SELECT count(*) FROM works"), 0);
    assert_eq!(
        db.query_row("SELECT original FROM authority_documents", [], |r| r
            .get::<_, Vec<u8>>(0))
            .unwrap(),
        XML
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%Nome de teste%' OR command LIKE '%Fonte sintética%'"
        ),
        0
    );
}

#[test]
fn qualified_occurrences_reconcile_before_and_after_with_their_roles_and_origins() {
    use elzevir_app::import::{ImportOptions, import_marcxml};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts(id,login,password_hash) VALUES(2,'person','disabled');
        INSERT INTO staff_permissions VALUES(2,'cataloguing'),(2,'staff_interface');",
    )
    .unwrap();
    let plan = Plan::parse(
        format!(
            r#"{{"version":1,"source_sha256":"{}","reader":"marcxml"}}"#,
            authority::digest(XML)
        )
        .as_bytes(),
    )
    .unwrap();
    let document = authority::document(XML.to_vec(), plan).unwrap();
    let input = |origin: &str, control: &str| {
        let xml = format!(
            r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader>
            <datafield tag="245" ind1="0" ind2="0"><subfield code="a">A title</subfield></datafield>
            <datafield tag="700" ind1="1" ind2=" "><subfield code="a">Local form</subfield><subfield code="0">{control}</subfield><subfield code="4">ill</subfield></datafield>
            <datafield tag="600" ind1="1" ind2="0"><subfield code="a">Local form</subfield><subfield code="0">{control}</subfield></datafield>
            <datafield tag="650" ind1=" " ind2="0"><subfield code="a">Other</subfield><subfield code="0">(example)unknown</subfield><subfield code="1">https://example.invalid/other</subfield></datafield>
            </record>"#
        );
        import_marcxml(
            xml.as_bytes(),
            &store,
            &ImportOptions {
                origin: Some(origin.into()),
                ..ImportOptions::default()
            },
        )
        .unwrap();
    };
    let review = || {
        store
            .readers()
            .review_authorities(2, "installation", &document)
            .unwrap()
    };
    let submit = |stamp: String| {
        store
            .submit_as(
                2,
                WriteCommand::ImportAuthorities(Box::new(authority::Command {
                    origin: "installation".into(),
                    document: document.clone(),
                    stamp,
                })),
            )
            .unwrap()
            .wait()
    };
    let first = review();
    input("institution-b", "(example)A1");
    assert_eq!(first, review());
    input("installation", "(example)missing");
    let pending = review();
    assert_eq!(pending.linked, 0);
    assert!(submit(first.stamp).is_err());
    input("installation", "(example)A1");
    let current = review();
    assert_eq!(current.linked, 2);
    let counts = |r: elzevir_app::import::independent::Review| {
        let a = r.reconciliation.unwrap();
        (
            a.linked_contributions,
            a.linked_subjects,
            a.pending_contributions,
            a.pending_subjects,
        )
    };
    assert_eq!(counts(current.clone()), (1, 1, 1, 3));
    assert!(submit(pending.stamp).is_err());
    assert!(submit(current.stamp).is_ok());
    assert_eq!(counts(review()), (0, 0, 1, 3));
    input("installation", "(example)A2");
    assert_eq!(counts(review()), (0, 0, 1, 4));
    let subjects:i64=db.query_row("SELECT count(*) FROM work_subjects c JOIN authority_nodes n ON n.subject_id=c.subject_id",[],|r|r.get(0)).unwrap();
    assert_eq!(subjects, 2);
    let linked:i64=db.query_row("SELECT count(*) FROM contributions c JOIN terms t ON t.id=c.role JOIN authority_nodes n ON n.agent_id=c.agent_id WHERE t.code='ill'",[],|r|r.get(0)).unwrap();
    assert_eq!(linked, 2);
    assert_eq!(review().linked, 0);
    assert_eq!(review().unchanged, 2);
    assert_eq!(
        db.query_row("SELECT count(*) FROM contributions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        4
    );

    // A native merge can keep the imported heading and move a record onto it.
    merge_record_into_imported_agent(&store, &db).unwrap();
    assert_eq!(counts(review()), (0, 0, 0, 4));
}

fn merge_record_into_imported_agent(
    store: &ElzevirStore,
    db: &rusqlite::Connection,
) -> Result<(), Box<dyn std::error::Error>> {
    use elzevir_app::{
        authority_merge::{AuthorityMerge, MergedPair},
        catalog::CatalogCommand,
    };
    use elzevir_domain::catalog::AgentId;
    let id = |sql| db.query_row(sql, [], |row| row.get(0).map(AgentId));
    let from = id("SELECT agent_id FROM authority_nodes WHERE external_id='A1'")?;
    let into = id(
        "SELECT c.agent_id FROM contributions c JOIN contribution_identifiers i
        ON c.work_id=i.work_id AND c.position=i.contribution WHERE i.value='(example)missing'",
    )?;
    let merge = AuthorityMerge {
        pair: MergedPair::Agents { from, into },
        from_version: 1,
        into_version: 1,
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::MergeAuthorities(
            Box::new(merge),
        )))?
        .wait()?;
    Ok(())
}

#[test]
fn mixed_dump_authority_review_and_writer_recheck_full_source_permissions() {
    let dump = include_bytes!("data/import-v4/native-mixed.sql");
    let plan = serde_json::json!({"version":1,"reader":"copy_marcxml","source_sha256":authority::digest(dump),
        "copy":{"table":"headings","column":"payload"}});
    let document = authority::document(
        dump.to_vec(),
        Plan::parse(plan.to_string().as_bytes()).unwrap(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts(id,login,password_hash) VALUES(2,'operator','disabled');
        INSERT INTO staff_permissions VALUES(2,'cataloguing'),(2,'staff_interface');",
    )
    .unwrap();
    let review = || {
        store
            .readers()
            .review_authorities(2, "installation", &document)
    };
    assert!(review().is_err());
    db.execute_batch("INSERT INTO staff_permissions VALUES(2,'patrons'),(2,'circulation');")
        .unwrap();
    let stamp = review().unwrap().stamp;
    db.execute_batch("DELETE FROM staff_permissions WHERE staff_id=2 AND permission='patrons'")
        .unwrap();
    let cmd = authority::Command {
        origin: "installation".into(),
        document,
        stamp,
    };
    assert!(
        store
            .submit_as(2, WriteCommand::ImportAuthorities(Box::new(cmd)))
            .unwrap()
            .wait()
            .is_err()
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM authority_documents", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
