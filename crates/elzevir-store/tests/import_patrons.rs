// SPDX-License-Identifier: GPL-3.0-or-later
//! Native registration, transaction revalidation and audit privacy.
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::patron::{Command, Plan, prepare},
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

#[test]
fn repeated_registration_is_idempotent_and_stale_confirmation_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let setup = rusqlite::Connection::open(&path).unwrap();
    setup.execute_batch("INSERT INTO branches(id,name) VALUES(1,'Library');
        INSERT INTO patron_categories(id,name,enrolment_months) VALUES(2,'Reader',12);
        INSERT INTO staff_accounts(id,login,password_hash) VALUES(7,'staff','disabled');
        INSERT INTO staff_permissions(staff_id,permission) VALUES(7,'patrons'),(7,'staff_interface');").unwrap();
    let plan = Plan::parse(br#"{"version":1,"source_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","agency":"legacy","delimiter":"comma","encoding":"utf8","branch":1,"category":2,"enrolled":"2026-01-02","columns":["external_id","cardnumber","surname"]}"#).unwrap();
    let rows = prepare(
        "a,b,c\n01,0002,PrivateSurname\n02,0003,Other\n".as_bytes(),
        &plan,
    )
    .unwrap();
    let command = |origin: &str, stamp: &str| {
        WriteCommand::ImportPatrons(Box::new(Command {
            mixed: false,
            origin: origin.into(),
            agency: plan.agency.clone(),
            stamp: stamp.into(),
            rows: rows.clone(),
        }))
    };
    let review = || {
        store
            .readers()
            .review_patrons(7, "library", &plan.agency, &rows)
            .unwrap()
    };
    let submit = |cmd| store.submit_as(7, cmd).unwrap().wait();
    let first = review();
    let mixed_command = || {
        let WriteCommand::ImportPatrons(mut cmd) = command("library", &first.stamp) else {
            unreachable!()
        };
        cmd.mixed = true;
        WriteCommand::ImportPatrons(cmd)
    };
    setup
        .execute_batch("INSERT INTO staff_permissions VALUES (7,'cataloguing'),(7,'circulation');")
        .unwrap();
    let approved_mixed = mixed_command();
    setup
        .execute(
            "DELETE FROM staff_permissions WHERE staff_id=7 AND permission='circulation'",
            [],
        )
        .unwrap();
    assert!(submit(approved_mixed).is_err());
    assert_eq!((first.create, first.unchanged), (2, 0));
    setup
        .execute(
            "UPDATE patron_categories SET enrolment_months=6,row_version=row_version+1 WHERE id=2",
            [],
        )
        .unwrap();
    assert!(submit(command("library", &first.stamp)).is_err());
    let count = |sql| setup.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM patrons"), 0);
    assert!(matches!(
        submit(command("library", &review().stamp)).unwrap(),
        WriteOutput::PatronsImported(_)
    ));
    assert_eq!((review().create, review().unchanged), (0, 2));
    assert!(submit(command("library", &review().stamp)).is_ok());
    assert_eq!(
        count("SELECT count(*) FROM patrons WHERE password_hash IS NULL AND reading_history=0"),
        2
    );
    assert!(
        store
            .readers()
            .review_patrons(7, "another", &plan.agency, &rows)
            .is_err()
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%PrivateSurname%' OR command LIKE '%0002%'"
        ),
        0
    );
    setup
        .execute(
            "DELETE FROM staff_permissions WHERE permission='patrons'",
            [],
        )
        .unwrap();
    assert!(submit(command("library", &first.stamp)).is_err());
}
