// SPDX-License-Identifier: GPL-3.0-or-later
//! Reconcile a paged catalog import with the independent Koha cutover reader.
use super::*;
use elzevir_app::{
    catalog::CatalogCommand,
    codes::{CodeTable, NamedCode},
    commands::WriteCommand,
    import::{
        joint_catalog::MAX_RECORDS,
        koha_sql::{KohaCatalogRecord, read_database_catalog},
    },
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use std::{collections::BTreeSet, fs::File, io::BufReader, path::PathBuf};

pub(super) fn snapshot(data: &Path) -> (PathBuf, String) {
    use sha2::{Digest, Sha256};
    let path = unpack_koha_snapshot(data).unwrap();
    let mut sha = Sha256::new();
    std::io::copy(&mut File::open(&path).unwrap(), &mut sha).unwrap();
    let hash = format!("{:x}", sha.finalize());
    assert_eq!(
        hash,
        "6eda6caf001b81b022030f39296a9c5b1f590392a99a109068af81e48bbf67f1"
    );
    (path, hash)
}

pub(super) fn mapping() -> Value {
    json!({"page_size":MAX_RECORDS,
        "descriptions":{"table":"biblio_metadata","key":"biblionumber","xml":"metadata"},
        "items":{"table":"items","key":"itemnumber","parent":"biblionumber","barcode":"barcode","home":"homebranch","holding":"holdingbranch","policy":"itype"}
    })
}

fn inventory(path: &Path) -> Vec<KohaCatalogRecord> {
    let catalog = read_database_catalog(BufReader::new(File::open(path).unwrap())).unwrap();
    assert_eq!(catalog.unreadable.len(), 0);
    let records = catalog.koha_records();
    assert!(
        records
            .iter()
            .zip(catalog.biblionumbers())
            .all(|(r, n)| r.biblionumber.as_deref() == Some(n.to_string().as_str()))
    );
    records
}

fn registries(path: &Path, records: &[KohaCatalogRecord]) {
    let mut branches = BTreeSet::new();
    let mut policies = BTreeSet::new();
    for item in records.iter().flat_map(|r| &r.items) {
        branches.insert(item.home.clone().unwrap());
        branches.insert(item.holding.clone().unwrap());
        policies.insert(item.item_type.clone().unwrap());
    }
    let codes = [
        (CodeTable::Branch, branches),
        (CodeTable::ItemType, policies),
    ]
    .into_iter()
    .flat_map(|(table, codes)| {
        codes.into_iter().map(move |code| NamedCode {
            table,
            name: code.clone(),
            code,
        })
    })
    .collect();
    let store = ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(codes)))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

#[test]
#[ignore = "requires the pinned sanitized Koha snapshot and a disposable full catalog"]
fn full_catalog_cutover() {
    let root = tempfile::tempdir().unwrap();
    let (path, sha) = snapshot(root.path());
    rehearse(
        root.path(),
        &path,
        &sha,
        MAX_RECORDS,
        (18_919, 30_034, 24),
        (421, 3, 6),
    );
    reconcile_authorities(root.path(), &path, &sha, false);
}

#[test]
#[ignore = "requires the pinned sanitized Koha snapshot and a disposable full catalog"]
fn full_catalog_authorities_after_independent_import() {
    use elzevir_app::import::{
        ImportOptions,
        authority::{koha::koha_authorities, koha_headings::NotFollowed},
        import_koha_database,
    };
    let root = tempfile::tempdir().unwrap();
    let data = root.path();
    let (path, sha) = snapshot(data);
    let catalog = read_database_catalog(BufReader::new(File::open(&path).unwrap())).unwrap();
    assert!(catalog.unreadable.is_empty());
    // The switch has a separate, installation-specific interpretation of local references.
    let authorities = koha_authorities(&catalog.authorities, None);
    assert_eq!(authorities.units.len(), 1);
    let (local, records) = catalog.follow_headings(&authorities.headings());
    assert_eq!((local.linked, records, local.other_text), (1, 1, 0));
    assert_eq!(local.not_followed, [(NotFollowed::NoRecord, 21)].into());

    account(data);
    let db = data.join("elzevir.db");
    registries(&db, &catalog.koha_records());
    let store = ElzevirStore::open(&db, &StoreConfig::default(), ElzevirHandler).unwrap();
    let report = import_koha_database(
        catalog,
        &store,
        &ImportOptions {
            origin: Some("matrix".into()),
            ..ImportOptions::default()
        },
    )
    .unwrap();
    assert_eq!(
        (report.read, report.imported, report.items),
        (18_919, 18_919, 30_034)
    );
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    store.shutdown().unwrap();
    reconcile_authorities(data, &path, &sha, true);
}

fn reconcile_authorities(data: &Path, path: &Path, sha: &str, check_local: bool) {
    let db = Connection::open_with_flags(
        data.join("elzevir.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let contributions = count(
        "SELECT count(*) FROM (SELECT DISTINCT work_id, contribution FROM contribution_identifiers)",
    );
    let subjects =
        count("SELECT count(*) FROM (SELECT DISTINCT work_id, subject FROM subject_identifiers)");
    assert_eq!((contributions, subjects), (348, 73));
    let (id, _) = stage_catalog_file(data, path, sha.to_owned());
    let plan = data.join("authority.json");
    let mut binding = json!({"version":1,"reader":"mariadb_marcxml","source_sha256":sha,
        "mariadb":{"table":"auth_header","column":"marcxml"}});
    std::fs::write(&plan, binding.to_string()).unwrap();
    let register = |stamp: Option<&str>| {
        let mut cli = command(data, "register-selected");
        cli.args([&id, "1", "--authority-plan"]).arg(&plan);
        if let Some(approved) = stamp {
            cli.args(["--confirm", approved]);
        }
        let output = cli.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    for (create, unchanged) in [(1, 0), (0, 1)] {
        let review = register(None);
        let a = review.get("authorities").unwrap();
        assert_eq!(a["create"], create);
        assert_eq!(a["unchanged"], unchanged);
        assert_eq!(a["linked"], 0);
        assert_eq!(
            a["reconciliation"],
            json!({
                "linked_contributions":0, "linked_subjects":0,
                "pending_contributions":contributions, "pending_subjects":subjects
            })
        );
        assert_eq!(
            register(Some(review.get("stamp").unwrap().as_str().unwrap())),
            review
        );
        assert_eq!(count("SELECT count(*) FROM authority_nodes"), 1);
        assert_eq!(count("SELECT count(*) FROM authority_evidence"), 1);
        assert_eq!(
            count(
                "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id"
            ),
            0
        );
        assert_eq!(
            count(
                "SELECT count(*) FROM work_subjects s JOIN authority_nodes n ON n.subject_id=s.subject_id"
            ),
            0
        );
        assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    }
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT d.original FROM authority_documents d
         JOIN authority_evidence e ON d.sha256=e.document
         JOIN authority_nodes n ON n.id=e.node_id WHERE n.origin='matrix'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let (length, cell) = bytes.split_at(4);
    assert_eq!(length, u32::try_from(cell.len()).unwrap().to_be_bytes());
    assert_eq!(
        digest(cell),
        "c85fe4a37b40a249ca3844cb08c5a538e3a9b6091a9dc9e2280075574921dae7"
    );
    if check_local {
        binding
            .as_object_mut()
            .unwrap()
            .insert("local_references".into(), json!({"marc21_9":"authid"}));
        std::fs::write(&plan, binding.to_string()).unwrap();
        verify_local_authority_replay(&db, register, contributions, subjects);
    }
}

fn verify_local_authority_replay(
    db: &Connection,
    register: impl Fn(Option<&str>) -> Value,
    contributions: i64,
    subjects: i64,
) {
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    for linked in [1, 0] {
        let review = register(None);
        let a = review.get("authorities").unwrap();
        assert_eq!(a.get("linked"), Some(&json!(linked)));
        let stamp = review.get("stamp").and_then(Value::as_str).unwrap();
        assert_eq!(register(Some(stamp)), review);
        assert_eq!(count("SELECT count(*) FROM authority_nodes"), 1);
        assert_eq!(count("SELECT count(*) FROM authority_evidence"), 2);
        let agents = count(
            "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id",
        );
        let topics = count(
            "SELECT count(*) FROM work_subjects s JOIN authority_nodes n ON n.subject_id=s.subject_id",
        );
        assert_eq!(agents + topics, 1);
        assert_eq!(
            a.get("reconciliation").unwrap(),
            &json!({
                "linked_contributions":agents*linked,"linked_subjects":topics*linked,
                "pending_contributions":contributions,"pending_subjects":subjects,
                "local_references":{"linked":linked,"already_linked":1-linked,"missing":21}
            })
        );
        assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    }
}

const ITEMS: &str = "CREATE TABLE items (itemnumber int,biblionumber int,barcode text,homebranch text,holdingbranch text,itype text);";
const SHARED_XML: &str = r#"<record xmlns="http://www.loc.gov/MARC21/slim">
    <leader>00000nam a2200000 a 4500</leader>
    <controlfield tag="001">shared</controlfield>
    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Author</subfield><subfield code="0">unresolved</subfield></datafield>
    <datafield tag="245" ind1="0" ind2="0"><subfield code="a">Example</subfield></datafield></record>"#;

#[test]
fn catalog_cutover_reconciles_empty_families_and_replays_across_pages() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("snapshot.sql");
    let xml = SHARED_XML;
    let sql = format!(
        "CREATE TABLE biblio_metadata (biblionumber int, metadata text);
        {ITEMS}
        INSERT INTO items VALUES (3,2,NULL,'A','B','X'),(1,10,'001','B','A','Y'),(2,2,'002','A','A','Y');
        INSERT INTO biblio_metadata VALUES (2,'{xml}'),(10,'{}'),(1,'{}');",
        xml.replace("Example", "Other"),
        xml.replace("Example", "No copies")
    );
    std::fs::write(&path, &sql).unwrap();
    rehearse(
        root.path(),
        &path,
        &digest(sql.as_bytes()),
        2,
        (3, 3, 1),
        (3, 1, 3),
    );
}

fn cutover_mapping(size: usize) -> Value {
    let mut binding = mapping();
    for (section, option) in [
        ("items", "preserve_null_barcodes"),
        ("descriptions", "allow_shared_control_numbers"),
    ] {
        binding
            .get_mut(section)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert(option.to_owned(), json!(true));
    }
    *binding.get_mut("page_size").unwrap() = json!(size);
    binding
}

#[expect(
    clippy::print_stderr,
    reason = "publish only aggregate rehearsal evidence with --nocapture"
)]
fn rehearse(
    data: &Path,
    path: &Path,
    sha: &str,
    size: usize,
    expected: (usize, usize, usize),
    expected_claims: (u64, i64, i64),
) {
    let mut records = inventory(path);
    records.sort_by(|a, b| a.biblionumber.cmp(&b.biblionumber));
    let items = records.iter().flat_map(|r| &r.items);
    let missing = items.clone().filter(|item| item.barcode.is_none()).count();
    assert_eq!((records.len(), items.count(), missing), expected);
    account(data);
    let db = data.join("elzevir.db");
    registries(&db, &records);
    let binding = cutover_mapping(size);
    let plan = data.join("mapping.json");
    std::fs::write(&plan, json!({"mariadb":binding}).to_string()).unwrap();
    for replay in [false, true] {
        let batch = stage_catalog_file(data, path, sha.to_owned());
        let mut pending = 0;
        for (index, page) in records.chunks(size).enumerate() {
            let committed = index * size;
            let end = committed + page.len();
            let items = page.iter().flat_map(|r| &r.items);
            let absent = items.clone().filter(|i| i.barcode.is_none()).count();
            let review = register_catalog(data, &batch, &plan, None);
            assert!(
                review.status.success(),
                "review at {committed}: {}",
                String::from_utf8_lossy(&review.stderr)
            );
            let mut review: Value = serde_json::from_slice(&review.stdout).unwrap();
            let catalog = review.get("catalog").unwrap();
            assert_eq!(
                catalog["page"],
                json!({"committed":committed,"end":end,"total":records.len(),"source_without_barcode":missing})
            );
            assert_eq!(catalog["create"], if replay { 0 } else { page.len() });
            assert_eq!(
                catalog["previously_imported"],
                if replay { page.len() } else { 0 }
            );
            assert_eq!(catalog["items"], if replay { 0 } else { items.count() });
            assert_eq!(catalog["without_barcode"], absent);
            pending += catalog["pending_headings"].as_u64().unwrap();
            let result = register_catalog(
                data,
                &batch,
                &plan,
                Some(review.get("stamp").unwrap().as_str().unwrap()),
            );
            assert!(
                result.status.success(),
                "confirm at {committed}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            *review.pointer_mut("/catalog/page/committed").unwrap() = json!(end);
            assert_eq!(
                serde_json::from_slice::<Value>(&result.stdout).unwrap(),
                review
            );
            eprintln!(
                "replay={replay} committed={end} pending_headings={pending} shared_controls={}",
                review.pointer("/catalog/shared_control_numbers").unwrap()
            );
        }
        let result = register_catalog(data, &batch, &plan, None);
        assert!(result.status.success());
        let final_review: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(
            final_review.pointer("/catalog/page").unwrap(),
            &json!({"committed":records.len(),"end":records.len(),"total":records.len(),"source_without_barcode":missing})
        );
        let db =
            Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        reconcile(&db, &records, expected.1, missing, pending);
        let shared: (i64, i64) = db.query_row(
            "SELECT count(*),coalesce(sum(claims),0) FROM (
            SELECT count(*) claims FROM import_identities WHERE origin='matrix' AND system LIKE 'marc21.001%'
            GROUP BY system,external_id HAVING count(*)>1)",
            [], |r| Ok((r.get(0)?, r.get(1)?))
        ).unwrap();
        assert_eq!((pending, shared.0, shared.1), expected_claims);
    }
}

// Removing one expected entry per joined row catches substitutions and
// duplicate claims without printing private identifiers or source values.
#[expect(
    clippy::manual_assert_eq,
    reason = "do not include private identifiers or source values in failure output"
)]
fn reconcile(
    db: &Connection,
    records: &[KohaCatalogRecord],
    total: usize,
    missing: usize,
    pending: u64,
) {
    use std::collections::BTreeMap;
    let count =
        |sql| usize::try_from(db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap()).unwrap();
    assert_eq!(count("SELECT count(*) FROM instances"), records.len());
    assert_eq!(count("SELECT count(*) FROM works"), records.len());
    assert_eq!(count("SELECT count(*) FROM items"), total);
    assert_eq!(
        count("SELECT count(*) FROM items WHERE barcode IS NULL"),
        missing
    );
    assert_eq!(
        count("SELECT count(DISTINCT work_id) FROM instances"),
        records.len()
    );
    assert_eq!(count("SELECT count(*) FROM authority_nodes"), 0);
    // No authority document was selected. Count each identified occurrence once.
    assert_eq!(
        count("SELECT count(*) FROM contribution_identifiers WHERE position=0")
            + count("SELECT count(*) FROM subject_identifiers WHERE position=0"),
        usize::try_from(pending).unwrap()
    );
    assert_eq!(count("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );

    let mut instances = BTreeMap::new();
    let mut descriptions = BTreeMap::new();
    let mut items = BTreeMap::new();
    for record in records {
        let id = record.biblionumber.as_deref().unwrap();
        assert!(
            descriptions
                .insert(id, record.original_sha256.as_deref().unwrap())
                .is_none()
        );
        for item in &record.items {
            assert!(
                items
                    .insert(item.itemnumber.as_deref().unwrap(), (id, item))
                    .is_none()
            );
        }
    }
    let mut query = db
        .prepare(
            "SELECT k.external_id,o.original,i.id FROM import_identities k
        JOIN instances i ON i.id=k.instance_id JOIN works w ON w.id=i.work_id
        JOIN original_records o ON o.instance_id=i.id AND o.origin=k.origin
        WHERE k.origin='matrix' AND k.entity='instance' AND k.system='relational.description'",
        )
        .unwrap();
    let mut rows = query.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let id = row.get::<_, String>(0).unwrap();
        let xml = row.get::<_, Vec<u8>>(1).unwrap();
        assert!(descriptions.remove(id.as_str()) == Some(digest(&xml).as_str()));
        assert!(
            instances
                .insert(row.get::<_, i64>(2).unwrap(), id)
                .is_none()
        );
    }
    assert_eq!(descriptions.len(), 0);
    let mut query = db
        .prepare(
            "SELECT k.external_id,i.instance_id,i.barcode,h.code,b.code,p.code
        FROM item_origins k JOIN items i ON i.id=k.item_id
        JOIN koha_codes h ON h.kind=1 AND h.local_id=i.home_branch
        JOIN koha_codes b ON b.kind=1 AND b.local_id=i.holding_branch
        JOIN koha_codes p ON p.kind=4 AND p.local_id=i.policy_id
        WHERE k.origin='matrix' AND k.system='relational.item'",
        )
        .unwrap();
    let mut rows = query.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let key = row.get::<_, String>(0).unwrap();
        let (parent, item) = items.remove(key.as_str()).unwrap();
        let instance = row.get::<_, i64>(1).unwrap();
        assert!(instances.get(&instance).is_some_and(|id| id == parent));
        for (index, expected) in [&item.barcode, &item.home, &item.holding, &item.item_type]
            .into_iter()
            .enumerate()
        {
            assert!(row.get::<_, Option<String>>(index + 2).unwrap() == *expected);
        }
    }
    assert_eq!(items.len(), 0);
}

#[test]
fn shared_controls_require_consent_and_never_override_relational_keys() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path();
    account(data);
    let plan = data.join("mapping.json");
    let mut binding = mapping();
    binding.as_object_mut().unwrap().remove("page_size");
    let write = |b: &Value| std::fs::write(&plan, json!({"mariadb":b}).to_string()).unwrap();
    write(&binding);
    let sql = format!(
        "{ITEMS} INSERT INTO biblio_metadata (biblionumber,metadata) VALUES ('a','{SHARED_XML}'),('b','{}');",
        SHARED_XML.replace("Example", "Other")
    );
    let batch = stage_relational_catalog(data, &sql);
    let run = |stamp: Option<&str>| register_catalog(data, &batch, &plan, stamp);
    let denied = run(None);
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("duplicate bibliographic source identity")
    );
    binding["descriptions"]["allow_shared_control_numbers"] = json!(true);
    write(&binding);
    let review = run(None);
    assert!(review.status.success(), "{review:?}");
    let review: Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["catalog"]["shared_control_numbers"], 1);
    assert_eq!(review["catalog"]["create"], 2);
    assert!(
        run(Some(review.get("stamp").unwrap().as_str().unwrap()))
            .status
            .success()
    );
    let db = Connection::open(data.join("elzevir.db")).unwrap();
    assert_eq!(db.query_row("SELECT count(DISTINCT instance_id) FROM import_identities WHERE origin='matrix' AND system='marc21.001' AND external_id='shared'",[],|r| r.get::<_,i64>(0)).unwrap(),2);
    for changed in [sql.replace("Other", "Changed"), sql.replace("'b'", "'a'")] {
        assert!(
            !register_catalog(data, &stage_relational_catalog(data, &changed), &plan, None)
                .status
                .success()
        );
    }
}

#[test]
fn shared_controls_refuse_an_existing_marc_only_claim() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path();
    account(data);
    let (id, sha) = stage_relational_catalog(data, SHARED_XML);
    let mut direct = command(data, "register-selected");
    direct.args([&id, "1", "--catalog-sha256", &sha]);
    let review = direct.output().unwrap();
    assert!(review.status.success(), "{review:?}");
    let review: Value = serde_json::from_slice(&review.stdout).unwrap();
    assert!(
        direct
            .args(["--confirm", review["stamp"].as_str().unwrap()])
            .output()
            .unwrap()
            .status
            .success()
    );
    let sql = format!(
        "{ITEMS} INSERT INTO biblio_metadata (biblionumber,metadata) VALUES ('a','{SHARED_XML}');"
    );
    let plan = data.join("mapping.json");
    let mut binding = mapping();
    binding["descriptions"]["allow_shared_control_numbers"] = json!(true);
    std::fs::write(&plan, json!({"mariadb":binding}).to_string()).unwrap();
    let denied = register_catalog(data, &stage_relational_catalog(data, &sql), &plan, None);
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("claimed without a relational key"),
        "{denied:?}"
    );
}
