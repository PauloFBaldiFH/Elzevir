// SPDX-License-Identifier: GPL-3.0-or-later
//! Authority provenance, native identities and reciprocal links in one real store.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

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

/// The file of the two records, with `variant` where the first names its variant form.
fn two_records(variant: &str) -> authority::Document {
    let xml = String::from_utf8(XML.to_vec())
        .unwrap()
        .replace("Variante de teste", variant)
        .into_bytes();
    let plan = Plan::parse(
        format!(
            r#"{{"version":1,"source_sha256":"{}","reader":"marcxml"}}"#,
            authority::digest(&xml)
        )
        .as_bytes(),
    )
    .unwrap();
    authority::document(xml, plan).unwrap()
}

/// docs/specs/catalog/authority-merge.md, item 73.
#[test]
fn a_record_set_aside_by_a_merge_goes_on_naming_the_one_kept() {
    use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
    use elzevir_app::catalog::CatalogCommand;
    use elzevir_domain::catalog::AgentId;
    let dir = tempfile::tempdir().unwrap();
    let (store, db) = local_catalog(dir.path()).unwrap();
    let document = two_records("Variante de teste");
    let review = |document: &authority::Document| {
        store
            .readers()
            .review_authorities(2, "installation", document)
    };
    let confirm = || {
        store
            .submit_as(
                2,
                WriteCommand::ImportAuthorities(Box::new(authority::Command {
                    origin: "installation".into(),
                    document: document.clone(),
                    stamp: review(&document).unwrap().stamp,
                })),
            )
            .unwrap()
            .wait()
            .unwrap();
    };
    confirm();
    let agent = |number: &str| {
        db.query_row(
            "SELECT n.agent_id, a.row_version FROM authority_record_keys k
             JOIN authority_nodes n ON n.id = k.node JOIN agents a ON a.id = n.agent_id
             WHERE k.external_id = ?1",
            [number],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .unwrap()
    };
    let ((from, from_version), (into, into_version)) = (agent("A1"), agent("A2"));
    store
        .submit_as(
            2,
            WriteCommand::Catalog(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
                pair: MergedPair::Agents {
                    from: AgentId(from),
                    into: AgentId(into),
                },
                from_version,
                into_version,
            }))),
        )
        .unwrap()
        .wait()
        .unwrap();

    // The same file again changes nothing.
    let again = review(&document).unwrap();
    assert_eq!((again.create, again.unchanged), (0, 2));
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let evidence = count("SELECT count(*) FROM authority_evidence");
    confirm();
    assert_eq!(count("SELECT count(*) FROM authority_evidence"), evidence);
    assert_eq!(count("SELECT count(*) FROM authority_nodes"), 1);
    assert_eq!(count("SELECT count(*) FROM agents"), 1);
    assert_eq!(count("SELECT count(*) FROM authority_relations"), 0);

    // Changed since, it has to be reconciled, as any other.
    let changed = review(&two_records("Outra variante de teste"));
    assert!(changed.unwrap_err().contains("record 1: changed authority"));

    // And a title that names it by its number is by the one kept.
    import_authority_named(&store, "(example)A1");
    assert_eq!(
        db.query_row("SELECT agent_id FROM contributions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        into
    );
}

fn import_authority_named(store: &ElzevirStore, control: &str) {
    use elzevir_app::import::{ImportOptions, import_marcxml};
    let xml = format!(
        r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader>
        <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Another form</subfield><subfield code="0">{control}</subfield></datafield>
        <datafield tag="245" ind1="0" ind2="0"><subfield code="a">A title</subfield></datafield>
        </record>"#
    );
    let options = ImportOptions {
        origin: Some("installation".into()),
        ..ImportOptions::default()
    };
    import_marcxml(xml.as_bytes(), store, &options).unwrap();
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
    db.execute_batch("INSERT INTO staff_permissions VALUES(2,'edit_patrons'),(2,'operate_desk');")
        .unwrap();
    let stamp = review().unwrap().stamp;
    db.execute_batch(
        "DELETE FROM staff_permissions WHERE staff_id=2 AND permission='edit_patrons'",
    )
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

const LOCAL_AUTHORITY: &[u8] = br#"INSERT INTO names (payload, local_id) VALUES ('<record xmlns="http://www.loc.gov/MARC21/slim">
      <leader>00000nz  a2200000n  4500</leader><controlfield tag="001">A</controlfield><controlfield tag="003">agency</controlfield>
      <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Authorized</subfield></datafield></record>','007');"#;
fn local_document(sql: &[u8]) -> Result<authority::Document, String> {
    let plan = serde_json::json!({"version":1,"reader":"mariadb_marcxml","source_sha256":authority::digest(sql),
        "mariadb":{"table":"names","column":"payload"}, "local_references":{"marc21_9":"local_id"}});
    authority::document(sql.to_vec(), Plan::parse(plan.to_string().as_bytes())?)
}

#[test]
fn local_keys_are_framed_and_unique_across_statements() {
    let document = local_document(LOCAL_AUTHORITY).unwrap();
    assert!(document.original().ends_with(b"\x00\x00\x00\x03007"));
    let duplicate = [LOCAL_AUTHORITY, LOCAL_AUTHORITY].concat();
    let error = local_document(&duplicate).unwrap_err();
    assert!(error.contains("duplicate local authority key"));
    assert!(!error.contains("007"));
}

#[test]
fn explicit_local_keys_reconcile_work_positions_only_in_the_selected_origin() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db) = local_catalog(dir.path()).unwrap();
    let document = local_document(LOCAL_AUTHORITY).unwrap();
    let review = || store.readers().review_authorities(2, "first", &document);
    let submit = |stamp| {
        store
            .submit_as(
                2,
                WriteCommand::ImportAuthorities(Box::new(authority::Command {
                    origin: "first".into(),
                    document: document.clone(),
                    stamp,
                })),
            )
            .unwrap()
            .wait()
    };
    let before = review().unwrap();
    import_local(&store, "second", "").unwrap();
    assert_eq!(before, review().unwrap());
    import_local(&store, "first", "").unwrap();
    let current = review().unwrap();
    assert_eq!(
        current.reconciliation.unwrap().local_references.unwrap(),
        elzevir_app::import::independent::LocalReferenceReview {
            linked: 2,
            already_linked: 0,
            missing: 1
        }
    );
    assert_eq!(current.linked, 2);
    assert!(submit(before.stamp).is_err());
    submit(current.stamp).unwrap();
    let replay = review().unwrap();
    assert_eq!(replay.linked, 0);
    assert_eq!(
        replay
            .reconciliation
            .unwrap()
            .local_references
            .unwrap()
            .already_linked,
        2
    );
    submit(replay.stamp).unwrap();
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        count(
            "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id JOIN terms t ON t.id=c.role WHERE t.code='ill' AND c.position=1"
        ),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM work_subjects s JOIN authority_nodes n ON n.subject_id=s.subject_id WHERE s.position=2"
        ),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id"
        ),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM subject_identifiers WHERE value='(agency)A'"),
        2
    );
    assert_eq!(count("SELECT count(*) FROM contribution_identifiers"), 0);
}

fn local_catalog(
    dir: &std::path::Path,
) -> Result<(ElzevirStore, rusqlite::Connection), Box<dyn std::error::Error>> {
    let path = dir.join("db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)?;
    let db = rusqlite::Connection::open(path)?;
    db.execute_batch(
        "INSERT INTO staff_accounts(id,login,password_hash) VALUES(2,'person','disabled');
         INSERT INTO staff_permissions VALUES(2,'cataloguing'),(2,'staff_interface'),(2,'edit_patrons'),(2,'operate_desk');"
    )?;
    Ok((store, db))
}

fn import_local(
    store: &ElzevirStore,
    origin: &str,
    extra: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use elzevir_app::import::{ImportOptions, import_marcxml};
    let xml = format!(
        r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader>
        <datafield tag="245" ind1="0" ind2="0"><subfield code="a">Title</subfield></datafield>
        <datafield tag="700" ind1="1" ind2=" "><subfield code="a">Shared</subfield><subfield code="9">007</subfield><subfield code="4">ill</subfield>{extra}</datafield>
        <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Shared</subfield><subfield code="9">7</subfield></datafield>
        <datafield tag="653" ind1=" " ind2=" "><subfield code="a">One</subfield><subfield code="a">Two</subfield></datafield>
        <datafield tag="600" ind1="1" ind2="0"><subfield code="a">Shared</subfield><subfield code="9">007</subfield><subfield code="0">(agency)A</subfield></datafield>
        </record>"#
    );
    let options = ImportOptions {
        origin: Some(origin.into()),
        ..Default::default()
    };
    assert_eq!(import_marcxml(xml.as_bytes(), store, &options)?.imported, 1);
    Ok(())
}

#[test]
fn local_reconciliation_refuses_conflicts_ambiguity_and_edits() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db) = local_catalog(dir.path()).unwrap();
    let document = local_document(LOCAL_AUTHORITY).unwrap();
    import_local(&store, "second", "").unwrap();
    for (origin, extra, reason) in [
        (
            "repeated",
            r#"<subfield code="9">007</subfield>"#,
            "repeated",
        ),
        (
            "name-title",
            r#"<subfield code="t">Title</subfield>"#,
            "incompatible local contribution",
        ),
        (
            "conflict",
            r#"<subfield code="0">(agency)B</subfield>"#,
            "conflicting typed",
        ),
    ] {
        import_local(&store, origin, extra).unwrap();
        let problem = store
            .readers()
            .review_authorities(2, origin, &document)
            .unwrap_err();
        assert!(problem.contains(reason));
        assert!(!problem.contains("007"));
    }
    db.execute("UPDATE works SET row_version=row_version+1 WHERE id IN (SELECT i.work_id FROM instances i JOIN original_records o ON i.id=o.instance_id WHERE o.origin='second')",[]).unwrap();
    assert!(
        store
            .readers()
            .review_authorities(2, "second", &document)
            .is_err()
    );
}
