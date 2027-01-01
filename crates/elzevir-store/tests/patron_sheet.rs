// SPDX-License-Identifier: GPL-3.0-or-later
//! A Koha patron spreadsheet through the real store
//! (docs/specs/circulation/patron-sheet.md, items 1 to 14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::plan;
use elzevir_app::patron_fields::{FieldChange, FieldKind};
use elzevir_app::patron_sheet::{
    ExpiryUpdate, GuarantorLeft, LineOutcome, LineRefusal, Matchpoint, SheetImport, SheetOptions,
    SheetReport, read,
};
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronField, PatronOutput};
use elzevir_domain::mobile_number::NumberDefaults;
use elzevir_domain::patron_field_format::{TextFormat, TextLength};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");
const ATTRIBUTES: &str = include_str!("../../elzevir-app/tests/data/koha-attributes.sql");

const SHEET: &str = "cardnumber,surname,firstname,branchcode,categorycode,dateofbirth,email,patron_attributes,guarantor_id,guarantor_relationship,debarred,sort1
A0001,Silva,Ana,CTR,ADU,,novo@example.org,,,,,
N0001,Novo,Um,CTR,Adulto,02/03/2010,,TURNO:N,1,,2099-01-01,x
N0002,Novo,Dois,XXX,ADU,,,,,,,
N0003,,Tres,CTR,ADU,,,,,,,
N0004,Novo,Quatro,CTR,ADU,,sem-arroba,,,,,
A0002,Outro,Cinco,CTR,ADU,,,,,,,
N0006,Novo,Seis,CTR,ADU,,,SUMIU:x,,,,
N0001,Novo,Repetido,CTR,ADU,,,,,,,
";

fn run(store: &ElzevirStore, command: PatronCommand) -> PatronOutput {
    match store
        .submit(WriteCommand::Patrons(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Patrons(output) => output,
        other => panic!("unexpected output {other:?}"),
    }
}

/// A store with Koha's branches, categories, patrons and attribute types migrated.
fn migrated() -> (tempfile::TempDir, ElzevirStore) {
    migrated_with(None)
}

/// The card numbers whose password the staff set (patron-account.md, item 84).
fn staff_set(dir: &tempfile::TempDir) -> Option<String> {
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT group_concat(cardnumber) FROM patrons WHERE password_set_by_staff = 1",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

/// A password of the spreadsheet is the staff's, for a new patron and for one overwritten.
#[test]
fn a_password_of_the_spreadsheet_is_one_the_staff_set() {
    let (dir, store) = migrated();
    let sheet = "cardnumber,surname,branchcode,categorycode,password\n\
                 A0001,Silva,NRT,ADU,segredo-novo\n\
                 A0002,Escola,CTR,ADU,\n\
                 N0009,Nova,CTR,ADU,segredo-novo\n";
    let mut kept = options();
    kept.overwrite = true;
    import(&store, sheet, kept.clone(), true);
    assert_eq!(staff_set(&dir).as_deref(), Some("N0009"));
    kept.overwrite_passwords = true;
    import(&store, sheet, kept, true);
    assert_eq!(staff_set(&dir).as_deref(), Some("A0001,N0009"));
}

/// A new patron of the spreadsheet pays the enrolment fee, and one it moves to another
/// category the fee of the change (docs/specs/circulation/enrolment-fee.md, items 4 and 6).
#[test]
fn the_spreadsheet_charges_the_enrolment_fees() {
    let (dir, store) = migrated();
    let database = Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO circulation_rules (category_id, kind, value)
             SELECT id, 'enrolment_fee', '5' FROM patron_categories WHERE name = 'Estudante'",
        )
        .unwrap();
    let sheet = "cardnumber,surname,branchcode,categorycode\n\
                 A0001,Silva,NRT,EST\n\
                 N0009,Nova,CTR,EST\n\
                 N0010,Outra,CTR,ADU\n";
    let mut asked = options();
    asked.overwrite = true;
    import(&store, sheet, asked.clone(), false);
    let lines = || -> String {
        database
            .query_row(
                "SELECT coalesce(group_concat(p.cardnumber || ' ' || l.debit_type || ' '
                                              || l.amount, ', ' ORDER BY l.id), '')
                 FROM account_lines l JOIN patrons p ON p.id = l.patron_id",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(lines(), "", "the check of a spreadsheet writes nothing");
    import(&store, sheet, asked, true);
    assert_eq!(lines(), "A0001 ACCOUNT_RENEW 500, N0009 ACCOUNT 500");
}

/// The same, with the external identifiers from the attribute type `external_id`.
fn migrated_with(external_id: Option<&str>) -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let dump = format!("{PATRONS}\n{ATTRIBUTES}");
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    let mut plan = plan(dump.as_bytes(), date(2026, 11, 27), &zone).unwrap();
    if let Some(code) = external_id {
        plan.choose_external_id(code).unwrap();
    }
    for batch in plan.batches() {
        run(&store, PatronCommand::MigrateKoha(Box::new(batch)));
    }
    for batch in plan.attribute_batches() {
        run(
            &store,
            PatronCommand::MigrateKohaAttributes(Box::new(batch)),
        );
    }
    (dir, store)
}

fn options() -> SheetOptions {
    SheetOptions {
        matchpoint: Matchpoint::Cardnumber,
        overwrite: false,
        overwrite_passwords: false,
        preserve: Vec::new(),
        preserve_fields: false,
        expiry: ExpiryUpdate::Kept,
    }
}

fn import(store: &ElzevirStore, sheet: &str, options: SheetOptions, confirm: bool) -> SheetReport {
    let mut read = read(
        sheet.as_bytes(),
        &BTreeMap::new(),
        &NumberDefaults::default(),
    )
    .unwrap();
    for line in &mut read.lines {
        // A stand-in for Argon2id, as the importer hashes each password before the write.
        line.hash_password(|typed| Ok::<_, ()>(format!("$hash${}", typed.len())))
            .unwrap();
    }
    let at = date(2026, 12, 5)
        .at(10, 0, 0, 0)
        .to_zoned(TimeZone::get("America/Sao_Paulo").unwrap())
        .unwrap();
    let PatronOutput::SheetImported(report) = run(
        store,
        PatronCommand::ImportSheet(Box::new(SheetImport {
            options,
            lines: read.lines,
            refused: read.refused,
            at,
            confirm,
        })),
    ) else {
        panic!("not a sheet import");
    };
    report
}

fn cards(dir: &tempfile::TempDir) -> Vec<String> {
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .prepare("SELECT cardnumber FROM patrons ORDER BY cardnumber")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn a_preview_writes_nothing_and_a_confirm_writes_the_same() {
    let (dir, store) = migrated();
    let before = cards(&dir);
    let preview = import(&store, SHEET, options(), false);
    assert!(!preview.written);
    assert_eq!(preview.totals(), (1, 0, 3, 4));
    let refused = |why| LineOutcome::Refused(why);
    assert_eq!(
        preview.lines,
        [
            (2, LineOutcome::AlreadyThere),
            (3, LineOutcome::Imported),
            (4, refused(LineRefusal::Branch)),
            (5, refused(LineRefusal::Surname)),
            (6, refused(LineRefusal::Field(PatronField::Email))),
            (7, LineOutcome::AlreadyThere),
            (8, refused(LineRefusal::AttributeType)),
            (9, LineOutcome::AlreadyThere),
        ]
    );
    // The adult category has no guarantors.
    assert_eq!(preview.guarantors_left, [(3, GuarantorLeft::Refused)]);
    assert_eq!(preview.restrictions, 1);
    assert_eq!(cards(&dir), before);

    let done = import(&store, SHEET, options(), true);
    assert!(done.written);
    assert_eq!((done.lines.clone(), done.restrictions), (preview.lines, 1));
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (birth, expires, restriction): (String, String, String) = connection
        .query_row(
            "SELECT p.date_of_birth, p.expires, r.expires || ' ' || r.origin FROM patrons p
             JOIN patron_restrictions r ON r.patron_id = p.id WHERE p.cardnumber = 'N0001'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (birth.as_str(), expires.as_str(), restriction.as_str()),
        ("2010-03-02", "2027-12-05", "2099-01-01 \"spreadsheet\"")
    );
    let turno: String = connection
        .query_row(
            "SELECT o.label FROM patron_field_values v
             JOIN patron_field_options o ON o.id = v.option_id
             JOIN patrons p ON p.id = v.patron_id WHERE p.cardnumber = 'N0001'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(turno, "Noite");
    // Only the patron the import wrote has it in their History, and only once: the preview,
    // the refused lines and the patrons left as they were have nothing to tell (item 14a).
    assert_eq!(remembered(&connection), ["N0001"]);
}

/// The cards of the patrons whose History tells of an import, one for each import.
fn remembered(connection: &Connection) -> Vec<String> {
    connection
        .prepare(
            "SELECT p.cardnumber FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             JOIN patrons p ON p.id = e.entity_id
             WHERE l.kind = 'patrons.import_sheet' AND e.entity_kind = ?1 ORDER BY 1",
        )
        .unwrap()
        .query_map([AuditEntity::Patron.number()], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn an_overwrite_replaces_the_file_s_columns_and_keeps_the_preserved() {
    let (dir, store) = migrated();
    let sheet = "cardnumber,surname,firstname,email,branchcode,categorycode,password\n\
                 A0001,Silva,Ana Paula,outra@example.org,NRT,ADU,segredo-novo\n\
                 A0002,Escola,,,CTR,ADU,\n";
    let mut kept = options();
    kept.overwrite = true;
    kept.preserve = vec!["email".to_owned()];
    kept.expiry = ExpiryUpdate::FromEnrolment;
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let enrolled = |connection: &Connection| -> String {
        connection
            .query_row(
                "SELECT enrolled FROM patrons WHERE cardnumber = 'A0001'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    let before = enrolled(&connection);
    let report = import(&store, sheet, kept, true);
    assert_eq!(report.totals(), (0, 2, 0, 0));
    let row: (String, Option<String>, String, Option<String>) = connection
        .query_row(
            "SELECT p.first_name, p.email, b.name, p.password_hash FROM patrons p
             JOIN branches b ON b.id = p.branch_id WHERE p.cardnumber = 'A0001'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(row.0, "Ana Paula");
    assert_eq!(row.1.as_deref(), Some("ana@example.org"), "preserved");
    assert_eq!(row.2, "Ramal Norte");
    // Without `--overwrite-passwords` the Koha hash the switch brought stays.
    assert!(row.3.unwrap_or_default().starts_with("$2a$"));
    assert_eq!(cards(&dir).len(), 3, "no patron added");
    // Koha counts the expiry from the line's enrolment, or today, and keeps the patron's.
    let expires: String = connection
        .query_row(
            "SELECT expires FROM patrons WHERE cardnumber = 'A0001'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        (expires.as_str(), enrolled(&connection)),
        ("2027-12-05", before)
    );
}

/// Item 7: the fields the file brings take the place of those of the patron's category; the
/// value of a field of another category stays.
#[test]
fn overwriting_keeps_the_value_of_a_field_of_another_category() {
    let (dir, store) = migrated();
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let held = || -> String {
        connection
            .query_row(
                "SELECT group_concat(name || '=' || value, ', ') FROM (
                     SELECT f.name, coalesce(o.label, v.text) AS value FROM patron_field_values v
                     JOIN patron_fields f ON f.id = v.field_id
                     JOIN patrons p ON p.id = v.patron_id
                     LEFT JOIN patron_field_options o ON o.id = v.option_id
                     WHERE p.cardnumber = 'A0001' ORDER BY f.name)",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    connection
        .execute_batch(
            "UPDATE patrons SET category_id = (SELECT id FROM patron_categories WHERE id <> (
                 SELECT c.category_id FROM patron_field_categories c
                     JOIN patron_fields f ON f.id = c.field_id WHERE f.name = 'Escola') LIMIT 1)
             WHERE cardnumber = 'A0001'",
        )
        .unwrap();
    assert_eq!(held(), "Escola=Escola A, Formatura=2019-12-01, Turno=Manhã");
    let sheet = "cardnumber,surname,branchcode,categorycode,patron_attributes\n\
                 A0001,Silva,CTR,ADU,TURNO:N\n";
    let mut overwrite = options();
    overwrite.overwrite = true;
    let report = import(&store, sheet, overwrite, true);
    assert_eq!(report.lines, [(2, LineOutcome::Overwritten)]);
    assert_eq!(held(), "Escola=Escola A, Turno=Noite");
}

/// Item 5: only the line with a value outside the format of its field is refused
/// ([patron attributes](patron-attributes.md), item 22).
#[test]
fn a_value_outside_the_format_refuses_only_its_line() {
    let (_dir, store) = migrated();
    let mut line = store
        .fields()
        .unwrap()
        .into_iter()
        .find(|line| line.spec.name == "Escola")
        .unwrap();
    line.spec.kind = FieldKind::Text(TextFormat::Digits(TextLength::ANY));
    line.spec.categories = Vec::new();
    run(
        &store,
        PatronCommand::ChangeField(Box::new(FieldChange::Update {
            field: line.id,
            spec: line.spec,
            uncover: false,
        })),
    );
    let sheet = "cardnumber,surname,branchcode,categorycode,patron_attributes\n\
                 N1,Lima,CTR,ADU,ESCOLA:B2\n\
                 N2,Melo,CTR,ADU,ESCOLA:12\n";
    let report = import(&store, sheet, options(), true);
    assert_eq!(
        report.lines,
        [
            (2, LineOutcome::Refused(LineRefusal::AttributeValue)),
            (3, LineOutcome::Imported)
        ]
    );
}

#[test]
fn a_unique_field_matches_and_a_card_held_by_another_is_refused() {
    let (_dir, store) = migrated();
    let sheet = "cardnumber,surname,branchcode,categorycode,patron_attributes\n\
                 A0002,Escola,CTR,ADU,\n\
                 Z9,Ninguem,CTR,ADU,\n";
    let mut by_field = options();
    by_field.matchpoint = Matchpoint::Field("ESCOLA".to_owned());
    let report = import(&store, sheet, by_field, false);
    // No line names the field: each is new, and the first card is another patron's.
    assert_eq!(
        report.lines,
        [
            (2, LineOutcome::Refused(LineRefusal::Cardnumber)),
            (3, LineOutcome::Imported)
        ]
    );
}

/// Items 2 and 6: the Elzevir's own columns, and the external identifier as match point, by
/// its column or by the Koha type it came from.
#[test]
fn the_external_identifier_comes_from_the_file_and_matches() {
    let (dir, store) = migrated_with(Some("ESCOLA"));
    let sheet = "cardnumber,surname,branchcode,categorycode,external_id,cpf,patron_attributes\n\
                 N1,Souza,CTR,ADU,MAT-1,529.982.247-25,\n\
                 N2,Prado,CTR,ADU,,,ESCOLA:MAT-2\n\
                 N3,Matos,CTR,ADU,MAT-1,,\n\
                 N4,Teles,CTR,ADU,,111.111.111-11,\n";
    let report = import(&store, sheet, options(), true);
    let refused = |field| LineOutcome::Refused(LineRefusal::Field(field));
    assert_eq!(
        report.lines,
        [
            (2, LineOutcome::Imported),
            (3, LineOutcome::Imported),
            (4, refused(PatronField::ExternalId)),
            (5, refused(PatronField::Cpf)),
        ]
    );
    let kept = |card: &str| -> (Option<String>, Option<String>) {
        Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT external_id, cpf FROM patrons WHERE cardnumber = ?1",
                [card],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(kept("N1"), (text("MAT-1"), text("52998224725")));
    assert_eq!(kept("N2"), (text("MAT-2"), None));

    // The next year's roll: new cards for the same numbers.
    for (point, card, number) in [("external_id", "M1", "MAT-1"), ("ESCOLA", "M2", "MAT-2")] {
        let mut by_number = options();
        by_number.matchpoint = Matchpoint::Field(point.to_owned());
        by_number.overwrite = true;
        let sheet = format!(
            "cardnumber,surname,branchcode,categorycode,external_id\n{card},Novo,CTR,ADU,{number}\n"
        );
        let report = import(&store, &sheet, by_number, true);
        assert_eq!(report.lines, [(2, LineOutcome::Overwritten)]);
        assert_eq!(kept(card).0, text(number));
    }
}

/// docs/specs/circulation/patrons.md, item 75: `emailpro` is the second address, and does not
/// stand in for the first.
#[test]
fn the_second_address_comes_from_the_file() {
    let (dir, store) = migrated();
    let sheet = "cardnumber,surname,email,emailpro,branchcode,categorycode\n\
                 N1,Souza,a@home.example,a@work.example,CTR,ADU\n\
                 N2,Prado,,b@work.example,CTR,ADU\n\
                 N3,Matos,c@home.example,work,CTR,ADU\n";
    let report = import(&store, sheet, options(), true);
    let refused = report
        .lines
        .iter()
        .filter(|(_, line)| *line != LineOutcome::Imported)
        .count();
    assert_eq!(refused, 1, "the second address of the third is no address");
    let kept: Vec<(Option<String>, Option<String>)> =
        Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .prepare(
                "SELECT email, second_email FROM patrons WHERE cardnumber LIKE 'N_'
                 ORDER BY cardnumber",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(
        kept,
        [
            (text("a@home.example"), text("a@work.example")),
            (None, text("b@work.example")),
        ]
    );
}

/// docs/specs/circulation/patrons.md, item 73: Koha's column, blank for none.
#[test]
fn the_preferred_name_comes_from_the_file() {
    let (dir, store) = migrated();
    let sheet = "cardnumber,surname,firstname,preferred_name,branchcode,categorycode\n\
                 N1,Souza,José,Bia,CTR,ADU\n\
                 N2,Prado,Ana,Ana,CTR,ADU\n\
                 N3,Matos,Rui,,CTR,ADU\n";
    let report = import(&store, sheet, options(), true);
    assert!(
        report
            .lines
            .iter()
            .all(|(_, line)| *line == LineOutcome::Imported)
    );
    let names: Vec<Option<String>> = Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .prepare(
            "SELECT preferred_name FROM patrons WHERE cardnumber LIKE 'N_' ORDER BY cardnumber",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(names, [Some("Bia".to_owned()), None, None]);
}
