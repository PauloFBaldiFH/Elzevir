// SPDX-License-Identifier: GPL-3.0-or-later
//! What another system writes by the staff API, through the running server
//! (docs/specs/operations/staff-api.md, items 11 to 15, 21 and 22): the test is the other
//! system, with an account that reaches one branch. Everybody is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration helpers fail the test on error, and a missing JSON key reads as null"
)]

mod common;
#[path = "../../elzevir-web/tests/contract/mod.rs"]
#[expect(dead_code, reason = "only the check against a schema is used here")]
mod contract;
#[expect(dead_code, reason = "the readings have more to ask")]
mod other_system;
mod running_server;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_fields::{FieldChange, FieldKind, PatronFieldSpec};
use elzevir_app::patron_template::PatronTemplateChange;
use elzevir_app::patrons::{CategoryChange, PatronCommand, PatronOutput};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_domain::patron_field_format::{TextFormat, TextLength};
use elzevir_domain::patron_form::{FieldDemand, FormField};
use elzevir_domain::patron_template::{PatronTemplate, TemplateEntry, TemplatePart, TemplateRow};
use elzevir_store::ElzevirStore;
use other_system::{Library, submit};
use running_server::header;
use serde_json::{Value, json};

const PATRONS: &str = "/api/v1/staff/patrons";
const PATRON: &str = "/api/v1/staff/patrons/{id}";
const ENROLMENT: &str = "/api/v1/staff/patrons/{id}/enrolment";

fn library() -> Library {
    Library::new(&[Permission::SeePatrons, Permission::EditPatrons])
}

fn person(library: &Library, card: &str) -> Value {
    json!({
        "card": card, "surname": "Teixeira", "first_name": "Ambrosina",
        "external_id": format!("ACAD-{card}"), "date_of_birth": "2001-02-03",
        "branch_id": library.branch.0, "category": "Estudante",
        "contacts": {"email": "ambrosina@example.org", "mobile_number": "(71) 98888-7777"},
    })
}

/// Registers `person` with the key `key`.
#[track_caller]
fn registers(library: &Library, key: &str, person: &Value, status: u16) -> Value {
    let head = format!("Idempotency-Key: {key}\r\n");
    let sent = person.to_string();
    library.asks_with(&head, "POST", (PATRONS, PATRONS), &sent, status)
}

#[track_caller]
fn changes(library: &Library, patron: i64, tag: &str, sent: &Value, status: u16) -> Value {
    let head = format!("If-Match: {tag}\r\n");
    let path = format!("{PATRONS}/{patron}");
    library.asks_with(&head, "PATCH", (PATRON, &path), &sent.to_string(), status)
}

#[track_caller]
fn tag(library: &Library, patron: i64) -> String {
    let path = format!("{PATRONS}/{patron}");
    let answer = library.answers(&library.bearer, "GET", &path, "");
    header(&answer, "etag").unwrap().to_owned()
}

fn how_many(library: &Library, sql: &str) -> i64 {
    let count = library.database().query_row(sql, [], |row| row.get(0));
    count.unwrap()
}

#[test]
fn a_system_registers_once_however_many_times_it_asks() {
    let mut library = library();
    let new = person(&library, "N1");
    let made = registers(&library, "first", &new, 201);
    assert_eq!(made["card"], "N1");
    assert!(made["expires"].is_string());
    let id = made["patron"].as_i64().unwrap();
    assert_eq!(registers(&library, "first", &new, 201), made);
    // Also after the server stops and starts again.
    library.starts_again();
    assert_eq!(registers(&library, "first", &new, 201), made);
    let count = "SELECT count(*) FROM patrons WHERE surname = 'Teixeira'";
    assert_eq!(how_many(&library, count), 1);
    // The History has one line, by the account of the system.
    let lines = "SELECT count(*) FROM audit_log WHERE kind = 'patrons.add' AND actor IS NOT NULL";
    assert_eq!(how_many(&library, lines), 1);
    let named = "SELECT count(*) FROM audit_log WHERE command LIKE '%\"Once\"%'";
    assert_eq!(how_many(&library, named), 0);

    // The key of one request is not of another.
    let other = person(&library, "N2");
    let refused = registers(&library, "first", &other, 409);
    assert_eq!(refused["reason"], "idempotency_key_reused");
    let sent = new.to_string();
    let without = library.asks_with("", "POST", (PATRONS, PATRONS), &sent, 400);
    assert_eq!(without["error"], "idempotency_key");

    let path = format!("{PATRONS}/{id}");
    let record = library.asks_with("", "GET", (PATRON, &path), "", 200);
    assert_eq!(record["contacts"]["email"], "ambrosina@example.org");
    assert_eq!(record["contacts"]["mobile_number"], "+5571988887777");
    assert_eq!(record["category"], "Estudante");
}

#[test]
fn two_requests_at_once_with_one_key_register_one_person() {
    let library = library();
    let new = person(&library, "N1");
    let answers: Vec<Value> = std::thread::scope(|scope| {
        let ask = || registers(&library, "both", &new, 201);
        let asked: Vec<_> = (0..4).map(|_| scope.spawn(ask)).collect();
        asked.into_iter().map(|one| one.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|answer| answer == &answers[0]));
    let count = "SELECT count(*) FROM patrons WHERE surname = 'Teixeira'";
    assert_eq!(how_many(&library, count), 1);
}

#[test]
fn a_registration_is_refused_as_at_the_desk_and_says_where() {
    let library = library();
    let refused = |changes: Value, reason: &str, field: Option<&str>| {
        let mut sent = person(&library, "N1");
        for (name, value) in changes.as_object().unwrap() {
            sent[name] = value.clone();
        }
        let answer = registers(&library, "again", &sent, 409);
        assert_eq!(answer["reason"], reason, "{sent}");
        assert_eq!(answer["field"].as_str(), field, "{sent}");
    };
    refused(json!({"card": "Z1"}), "taken", Some("card"));
    refused(
        json!({"external_id": "ACAD-Z1"}),
        "taken",
        Some("external_id"),
    );
    refused(json!({"surname": " "}), "invalid", Some("surname"));
    refused(json!({"id_number": "123"}), "invalid", Some("id_number"));
    refused(json!({"category": "Nobody"}), "unknown", Some("category"));
    refused(
        json!({"branch_id": library.branch.0 + 1}),
        "out_of_reach",
        Some("branch"),
    );
    let shelf = json!({"fields": [{"name": "Shelf", "value": "1"}]});
    refused(shelf, "unknown_field", Some("Shelf"));
    for wrong in [
        json!({"card": "N1", "surname": "Teixeira", "password": "secret"}),
        json!({"card": "N1", "branch": "A", "branch_id": 1}),
        json!([]),
    ] {
        registers(&library, "again", &wrong, 400);
    }
    // A refused request wrote nothing, so its key still registers.
    registers(&library, "again", &person(&library, "N1"), 201);

    // Somebody alike is on file.
    let alike = json!({
        "card": "N3", "surname": "Quintanilha", "first_name": "Zebedeu",
        "date_of_birth": "1999-04-03", "branch_id": library.branch.0, "category": "Estudante",
    });
    let answer = registers(&library, "alike", &alike, 409);
    assert_eq!(answer["reason"], "possible_duplicate");
    assert_eq!(answer["patrons"], json!([library.near.0]));
    let mut anyway = alike;
    anyway["accept_duplicate"] = json!({"reason": "They are cousins"});
    registers(&library, "alike", &anyway, 201);
    let kept = "SELECT count(*) FROM audit_log
                WHERE kind = 'patrons.add_alike' AND command LIKE '%They are cousins%'";
    assert_eq!(how_many(&library, kept), 1);
}

#[test]
fn a_change_touches_only_what_was_sent_and_only_the_record_that_was_read() {
    let library = library();
    let near = library.near.0;
    let first = tag(&library, near);
    let sent = json!({"contacts": {"email": "new@example.org", "address": null}});
    changes(&library, near, &first, &sent, 200);
    let row: (String, Option<String>, String, String, String) = library
        .database()
        .query_row(
            "SELECT email, address, staff_note, cpf, date_of_birth FROM patrons WHERE id = ?1",
            [near],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap();
    let expected = (
        "new@example.org".to_owned(),
        None,
        "a note of the staff".to_owned(),
        "52998224725".to_owned(),
        "1999-04-03".to_owned(),
    );
    assert_eq!(row, expected);

    // Over the record as it was before, nothing is written.
    let name = json!({"surname": "Outra"});
    let old = changes(&library, near, &first, &name, 412);
    assert_eq!(old["error"], "changed");
    let path = format!("{PATRONS}/{near}");
    let sent = name.to_string();
    library.asks_with("", "PATCH", (PATRON, &path), &sent, 428);
    let same = "SELECT count(*) FROM patrons WHERE surname = 'Outra'";
    assert_eq!(how_many(&library, same), 0);

    // One of another branch is absent, and a patron is not sent there.
    changes(&library, library.far.0, "\"1\"", &name, 404);
    let away = json!({"branch_id": library.branch.0 + 1});
    let refused = changes(&library, near, &tag(&library, near), &away, 409);
    assert_eq!(refused["reason"], "out_of_reach");
}

/// The category "Docente", whose form requires the phone and has no address, and the field
/// "Course", which only the patrons of `student` have.
fn another_form(store: &ElzevirStore, student: PatronCategoryId) {
    let sent = |command| match submit(store, WriteCommand::Patrons(command)) {
        WriteOutput::Patrons(output) => output,
        other => panic!("unexpected {other:?}"),
    };
    let course = PatronFieldSpec {
        name: "Course".to_owned(),
        kind: FieldKind::TEXT,
        repeatable: false,
        unique: false,
        required: false,
        categories: vec![student],
        opac_shown: false,
        searchable: false,
        printed_on_cards: false,
        purpose: None,
    };
    sent(PatronCommand::ChangeField(Box::new(FieldChange::Create(
        course,
    ))));
    let teacher = CategoryChange::Create {
        name: "Docente".to_owned(),
        enrolment: Enrolment::Months(12),
    };
    let PatronOutput::CategoryChanged(Some(teacher)) = sent(PatronCommand::ChangeCategory(teacher))
    else {
        panic!("no category");
    };
    let row = |field, demand| TemplateRow {
        demand: Some(demand),
        ..TemplateRow::new(TemplateEntry::Own(field))
    };
    let rows = vec![
        row(FormField::Phone, FieldDemand::Required),
        row(FormField::Address, FieldDemand::LeftOut),
    ];
    let part = TemplatePart {
        name: "Contact".to_owned(),
        rows,
    };
    let save = PatronTemplateChange::Save {
        category: Some(teacher),
        template: PatronTemplate {
            sections: vec![part],
        },
        row_version: 0,
    };
    sent(PatronCommand::ChangeTemplate(Box::new(save)));
}

/// Item 21c: nobody is there to answer, so what the form of the new category leaves out is
/// kept, and the other system empties it when it says so.
#[test]
fn a_change_of_category_keeps_what_the_form_of_the_new_one_leaves_out() {
    let mut library = library();
    let (near, student) = (library.near.0, library.category);
    library.while_stopped(|store| another_form(store, student));
    let course = json!({"fields": [{"name": "Course", "value": "History"}]});
    changes(&library, near, &tag(&library, near), &course, 200);

    let moved = json!({"category": "Docente"});
    let refused = changes(&library, near, &tag(&library, near), &moved, 409);
    assert_eq!(
        (&refused["reason"], &refused["field"]),
        (&json!("required"), &json!("contacts.phone"))
    );

    let moved = json!({"category": "Docente", "contacts": {"phone": "3333-5555"}});
    changes(&library, near, &tag(&library, near), &moved, 200);
    let teachers = "SELECT count(*) FROM patrons p JOIN patron_categories c ON c.id = p.category_id
                    WHERE c.name = 'Docente'";
    assert_eq!(how_many(&library, teachers), 1);
    let held = |sql: &str| how_many(&library, &format!("{sql} = {near}"));
    let address = "SELECT count(address) FROM patrons WHERE id";
    let course = "SELECT count(*) FROM patron_field_values WHERE patron_id";
    assert_eq!((held(address), held(course)), (1, 1));

    let gone = json!({
        "contacts": {"address": null}, "fields": [{"name": "Course", "value": null}],
    });
    changes(&library, near, &tag(&library, near), &gone, 200);
    assert_eq!((held(address), held(course)), (0, 0));
}

/// Item 21b: a value that the field does not accept has a reason of its own, and the record
/// stays as it was.
#[test]
fn a_value_outside_the_format_of_its_field_says_so() {
    let mut library = library();
    let near = library.near.0;
    library.while_stopped(|store| {
        let number = PatronFieldSpec {
            name: "Student number".to_owned(),
            kind: FieldKind::Text(TextFormat::Digits(TextLength::ANY)),
            repeatable: false,
            unique: false,
            required: false,
            categories: Vec::new(),
            opac_shown: false,
            searchable: false,
            printed_on_cards: false,
            purpose: None,
        };
        let create = PatronCommand::ChangeField(Box::new(FieldChange::Create(number)));
        submit(store, WriteCommand::Patrons(create));
    });
    let sent = |value: &str| json!({"fields": [{"name": "Student number", "value": value}]});
    let refused = changes(&library, near, &tag(&library, near), &sent("12-A"), 409);
    assert_eq!(
        (&refused["reason"], &refused["field"]),
        (&json!("format"), &json!("Student number"))
    );
    let held = "SELECT count(*) FROM patron_field_values";
    assert_eq!(how_many(&library, held), 0);

    changes(&library, near, &tag(&library, near), &sent("1204"), 200);
    assert_eq!(how_many(&library, held), 1);
}

/// Items 20 and 21b: what is sensitive goes in once, and the API neither gives it back nor
/// writes over it, and another change leaves it there.
#[test]
fn what_is_sensitive_is_neither_given_nor_changed() {
    let mut library = library();
    let near = library.near.0;
    library.while_stopped(|store| {
        let health = PatronFieldSpec {
            name: "Accessibility".to_owned(),
            kind: FieldKind::TEXT,
            repeatable: false,
            unique: false,
            required: false,
            categories: Vec::new(),
            opac_shown: false,
            searchable: false,
            printed_on_cards: false,
            purpose: Some("To prepare the room".to_owned()),
        };
        let create = PatronCommand::ChangeField(Box::new(FieldChange::Create(health)));
        submit(store, WriteCommand::Patrons(create));
    });
    let sent = |value: Value| json!({"fields": [{"name": "Accessibility", "value": value}]});
    let covered = json!([{"name": "Accessibility", "value": null, "covered": true}]);
    let given = sent(json!("Large print"));
    changes(&library, near, &tag(&library, near), &given, 200);
    let path = format!("{PATRONS}/{near}");
    let fields = || library.asks("GET", (PATRON, &path), "", 200)["fields"].take();
    assert_eq!(fields(), covered);

    for value in [json!("Braille"), Value::Null] {
        let refused = changes(&library, near, &tag(&library, near), &sent(value), 409);
        assert_eq!(
            (&refused["reason"], &refused["field"]),
            (&json!("covered"), &json!("Accessibility"))
        );
    }
    let other = json!({"preferred_name": "Nova"});
    changes(&library, near, &tag(&library, near), &other, 200);
    assert_eq!(fields(), covered);
    let held = "SELECT count(*) FROM patron_field_values WHERE text = 'Large print'";
    assert_eq!(how_many(&library, held), 1);
}

#[test]
fn an_enrolment_ends_on_a_day_or_is_renewed_once() {
    let library = library();
    let path = format!("{PATRONS}/{}/enrolment", library.near.0);
    let enrols = |key: &str, sent: &str, status| {
        let head = format!("Idempotency-Key: {key}\r\n");
        library.asks_with(&head, "POST", (ENROLMENT, &path), sent, status)
    };
    let ended = enrols("left", r#"{"until": "2026-06-30"}"#, 200);
    assert_eq!(ended["expires"], "2026-06-30");
    let back = enrols("back", "{}", 200);
    assert_ne!(back["expires"], "2026-06-30");
    assert_eq!(enrols("back", "{}", 200), back);
    // The first answer, though the enrolment was renewed since.
    assert_eq!(enrols("left", r#"{"until": "2026-06-30"}"#, 200), ended);
    enrols("day", r#"{"until": "soon"}"#, 400);
    // Nothing is deleted.
    assert_eq!(how_many(&library, "SELECT count(*) FROM loans"), 1);

    let path = format!("{PATRONS}/{}/enrolment", library.far.0);
    let head = "Idempotency-Key: far\r\n";
    library.asks_with(head, "POST", (ENROLMENT, &path), "{}", 404);
}
