// SPDX-License-Identifier: GPL-3.0-or-later
//! The registry of additional patron fields through the real store
//! (docs/specs/circulation/patron-attributes.md, items 1 to 7).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_fields::{
    ExtraProblem, ExtraValue, FieldChange, FieldKind, FieldOption, PatronExtra, PatronFieldSpec,
    SensitiveFields,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronQuery,
    PatronRefusal, PatronUpdate, ReadingHistory,
};
use elzevir_domain::patron::{
    Enrolment, PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId,
};
use elzevir_domain::patron_field_format::{DateRange, TextFormat, TextLength};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    category: PatronCategoryId,
    patrons: [PatronId; 2],
}

fn submit(store: &ElzevirStore, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
    match store.submit(WriteCommand::Patrons(command)).unwrap().wait() {
        Ok(WriteOutput::Patrons(output)) => Ok(output),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
        other => panic!("unexpected {other:?}"),
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table: CodeTable::Branch,
                code: "B1".to_owned(),
                name: "Central".to_owned(),
            },
        ])))
        .unwrap()
        .wait()
        .unwrap();
    let branch = store.codes().unwrap().branches[0].id;
    let Ok(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Student".to_owned(),
            enrolment: Enrolment::Months(12),
        }),
    ) else {
        panic!("no category");
    };
    let patrons = ["0001", "0002"].map(|cardnumber| {
        let Ok(PatronOutput::Added(patron)) = submit(
            &store,
            PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Fictitious".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 5),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            })),
        ) else {
            panic!("no patron");
        };
        patron
    });
    Library {
        dir,
        store,
        category,
        patrons,
    }
}

fn spec(name: &str, kind: FieldKind) -> PatronFieldSpec {
    PatronFieldSpec {
        purpose: None,
        name: name.to_owned(),
        kind,
        repeatable: true,
        unique: false,
        required: false,
        categories: Vec::new(),
        opac_shown: false,
        searchable: true,
        printed_on_cards: false,
    }
}

fn labels(labels: &[&str]) -> FieldKind {
    FieldKind::List(
        labels
            .iter()
            .map(|label| FieldOption {
                id: None,
                label: (*label).to_owned(),
            })
            .collect(),
    )
}

fn create(library: &Library, spec: PatronFieldSpec) -> PatronFieldId {
    let Ok(PatronOutput::FieldChanged(Some(field))) = submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Create(spec))),
    ) else {
        panic!("no field");
    };
    field
}

fn update(
    library: &Library,
    field: PatronFieldId,
    spec: PatronFieldSpec,
) -> Result<PatronOutput, PatronRefusal> {
    submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Update {
            uncover: false,
            field,
            spec,
        })),
    )
}

/// The stored spec of `field`.
fn stored(library: &Library, field: PatronFieldId) -> PatronFieldSpec {
    let fields = library.store.fields().unwrap();
    fields
        .into_iter()
        .find(|line| line.id == field)
        .unwrap()
        .spec
}

/// Gives a patron a value directly, until the patron form writes them (part b).
fn hold(
    library: &Library,
    patron: PatronId,
    field: PatronFieldId,
    option: Option<i64>,
    text: Option<&str>,
) {
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO patron_field_values (patron_id, field_id, option_id, text)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![patron.0, field.0, option, text],
        )
        .unwrap();
}

fn option_ids(spec: &PatronFieldSpec) -> Vec<i64> {
    let FieldKind::List(options) = &spec.kind else {
        panic!("not a list");
    };
    options.iter().map(|option| option.id.unwrap().0).collect()
}

#[test]
fn a_list_field_keeps_its_options_in_order_and_renames_them_in_place() {
    let library = library();
    let field = create(&library, spec(" Shift ", labels(&["Morning", "Evening"])));
    let created = stored(&library, field);
    assert_eq!(created.name, "Shift");
    let ids = option_ids(&created);
    // Swap the labels and add one: the ids follow their option, not their label.
    let FieldKind::List(mut options) = created.kind.clone() else {
        panic!("not a list");
    };
    options.swap(0, 1);
    options[0].label = "Night".to_owned();
    options.push(FieldOption {
        id: None,
        label: "Afternoon".to_owned(),
    });
    update(
        &library,
        field,
        PatronFieldSpec {
            kind: FieldKind::List(options),
            ..created
        },
    )
    .unwrap();
    let FieldKind::List(after) = stored(&library, field).kind else {
        panic!("not a list");
    };
    let shown: Vec<_> = after
        .iter()
        .map(|option| (option.id.unwrap().0, option.label.as_str()))
        .collect();
    assert_eq!(shown[0], (ids[1], "Night"));
    assert_eq!(shown[1], (ids[0], "Morning"));
    assert_eq!(shown[2].1, "Afternoon");
    assert_eq!(shown.len(), 3);
}

#[test]
fn names_are_unique_and_the_category_must_exist() {
    let library = library();
    create(&library, spec("School", FieldKind::TEXT));
    let taken = submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Create(spec(
            "School",
            FieldKind::DATE,
        )))),
    );
    assert_eq!(taken, Err(PatronRefusal::FieldNameTaken));
    let mut lost = spec("Grade", FieldKind::TEXT);
    lost.categories = vec![PatronCategoryId(999)];
    let refused = submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Create(lost))),
    );
    assert_eq!(refused, Err(PatronRefusal::UnknownCategory));
}

#[test]
fn held_values_guard_the_kind_the_options_and_the_delete() {
    let library = library();
    let field = create(&library, spec("Shift", labels(&["Morning", "Evening"])));
    let created = stored(&library, field);
    let ids = option_ids(&created);
    hold(&library, library.patrons[0], field, Some(ids[0]), None);
    assert_eq!(
        update(
            &library,
            field,
            PatronFieldSpec {
                kind: FieldKind::TEXT,
                ..created.clone()
            }
        ),
        Err(PatronRefusal::FieldKindInUse)
    );
    let FieldKind::List(options) = created.kind.clone() else {
        panic!("not a list");
    };
    // Removing the held option is refused; removing the other one is not.
    let without_held = FieldKind::List(options[1..].to_vec());
    assert_eq!(
        update(
            &library,
            field,
            PatronFieldSpec {
                kind: without_held,
                ..created.clone()
            }
        ),
        Err(PatronRefusal::FieldOptionInUse)
    );
    let without_free = FieldKind::List(options[..1].to_vec());
    update(
        &library,
        field,
        PatronFieldSpec {
            kind: without_free,
            ..created
        },
    )
    .unwrap();
    assert_eq!(
        submit(
            &library.store,
            PatronCommand::ChangeField(Box::new(FieldChange::Delete(field)))
        ),
        Err(PatronRefusal::FieldInUse)
    );
    assert_eq!(library.store.fields().unwrap()[0].patrons, 1);
}

#[test]
fn repeatable_and_unique_follow_the_values_held() {
    let library = library();
    let field = create(&library, spec("Locker", FieldKind::TEXT));
    let created = stored(&library, field);
    hold(&library, library.patrons[0], field, None, Some("12"));
    hold(&library, library.patrons[0], field, None, Some("13"));
    assert_eq!(
        update(
            &library,
            field,
            PatronFieldSpec {
                repeatable: false,
                ..created.clone()
            }
        ),
        Err(PatronRefusal::FieldHasRepeats)
    );
    hold(&library, library.patrons[1], field, None, Some("12"));
    assert_eq!(
        update(
            &library,
            field,
            PatronFieldSpec {
                unique: true,
                ..created.clone()
            }
        ),
        Err(PatronRefusal::FieldHasShared)
    );
    // The same patron holding a value twice is not a shared value.
    let other = create(&library, spec("Shelf", FieldKind::TEXT));
    hold(&library, library.patrons[0], other, None, Some("A"));
    update(
        &library,
        other,
        PatronFieldSpec {
            unique: true,
            ..stored(&library, other)
        },
    )
    .unwrap();
}

#[test]
fn a_field_keeps_its_category_from_being_deleted() {
    let library = library();
    let Ok(PatronOutput::CategoryChanged(Some(empty))) = submit(
        &library.store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Visitor".to_owned(),
            enrolment: Enrolment::Months(1),
        }),
    ) else {
        panic!("no category");
    };
    let mut limited = spec("Grade", FieldKind::TEXT);
    limited.categories = vec![empty];
    let field = create(&library, limited);
    assert_eq!(stored(&library, field).categories, [empty]);
    let delete = || {
        submit(
            &library.store,
            PatronCommand::ChangeCategory(CategoryChange::Delete(empty)),
        )
    };
    assert_eq!(delete(), Err(PatronRefusal::CategoryInUse));
    submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Delete(field))),
    )
    .unwrap();
    assert!(library.store.fields().unwrap().is_empty());
    delete().unwrap();
}

/// Saves `patron` with `extra` as its additional values.
fn save(
    library: &Library,
    patron: PatronId,
    extra: Vec<PatronExtra>,
) -> Result<PatronOutput, PatronRefusal> {
    let stored = library.store.patron(patron).unwrap().unwrap();
    submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: SensitiveFields::default(),
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                extra,
                ..stored.fields
            },
        })),
    )
}

fn value(field: PatronFieldId, value: ExtraValue) -> PatronExtra {
    PatronExtra { field, value }
}

fn text(field: PatronFieldId, text: &str) -> PatronExtra {
    value(field, ExtraValue::Text(text.to_owned()))
}

#[test]
fn values_are_saved_with_the_patron_and_shown_by_label() {
    let library = library();
    let shift = create(&library, spec("Shift", labels(&["Morning", "Evening"])));
    let evening = option_ids(&stored(&library, shift))[1];
    let born = create(&library, spec("Graduated", FieldKind::DATE));
    let patron = library.patrons[0];
    save(
        &library,
        patron,
        vec![
            value(shift, ExtraValue::Option(PatronFieldOptionId(evening))),
            value(born, ExtraValue::Date(date(2020, 12, 1))),
            text(born, " "),
        ],
    )
    .unwrap();
    let read = library.store.patron(patron).unwrap().unwrap();
    assert_eq!(read.fields.extra.len(), 2);
    let lines: Vec<_> = read
        .extra_lines
        .iter()
        .map(|line| (line.name.as_str(), line.value.as_str()))
        .collect();
    assert_eq!(lines, [("Graduated", "2020-12-01"), ("Shift", "Evening")]);
    // Saving with no values takes them all away.
    save(&library, patron, Vec::new()).unwrap();
    assert!(
        library
            .store
            .patron(patron)
            .unwrap()
            .unwrap()
            .extra_lines
            .is_empty()
    );
}

#[test]
fn each_rule_of_the_values_is_refused_by_field() {
    let library = library();
    let mut single = spec("Locker", FieldKind::TEXT);
    single.repeatable = false;
    single.unique = true;
    let locker = create(&library, single);
    let shift = create(&library, spec("Shift", labels(&["Morning"])));
    let other = create(&library, spec("Room", labels(&["A"])));
    let room_a = option_ids(&stored(&library, other))[0];
    let [ana, bia] = library.patrons;
    let refused = |field, problem| Err(PatronRefusal::BadExtra(field, problem));
    assert_eq!(
        save(&library, ana, vec![text(locker, "12"), text(locker, "13")]),
        refused(locker, ExtraProblem::Repeated)
    );
    assert_eq!(
        save(
            &library,
            ana,
            vec![value(
                shift,
                ExtraValue::Option(PatronFieldOptionId(room_a))
            )]
        ),
        refused(shift, ExtraProblem::Invalid)
    );
    assert_eq!(
        save(
            &library,
            ana,
            vec![value(locker, ExtraValue::Date(date(2026, 1, 1)))]
        ),
        refused(locker, ExtraProblem::Invalid)
    );
    assert_eq!(
        save(&library, ana, vec![text(locker, &"x".repeat(256))]),
        refused(locker, ExtraProblem::Invalid)
    );
    save(&library, ana, vec![text(locker, "12"), text(locker, "12")]).unwrap();
    assert_eq!(
        save(&library, bia, vec![text(locker, "12")]),
        refused(locker, ExtraProblem::Taken)
    );
    // The patron who holds it saves again without tripping over their own value.
    save(&library, ana, vec![text(locker, "12")]).unwrap();
    let many = (0..=20)
        .map(|n| text(shift_text(&library), &n.to_string()))
        .collect();
    assert_eq!(
        save(&library, bia, many),
        refused(shift_text(&library), ExtraProblem::Repeated)
    );
}

/// A repeatable text field, created once.
fn shift_text(library: &Library) -> PatronFieldId {
    let found = library
        .store
        .fields()
        .unwrap()
        .into_iter()
        .find(|line| line.spec.name == "Notes");
    found.map_or_else(
        || create(library, spec("Notes", FieldKind::TEXT)),
        |line| line.id,
    )
}

#[test]
fn a_required_field_of_the_category_asks_for_a_value() {
    let library = library();
    let mut required = spec("School", FieldKind::TEXT);
    required.required = true;
    required.categories = vec![library.category];
    let school = create(&library, required);
    assert_eq!(
        save(&library, library.patrons[0], Vec::new()),
        Err(PatronRefusal::BadExtra(school, ExtraProblem::Missing))
    );
    save(
        &library,
        library.patrons[0],
        vec![text(school, "Escola Fictícia")],
    )
    .unwrap();
}

/// Another category, "Visitor".
fn visitors(library: &Library) -> PatronCategoryId {
    let Ok(PatronOutput::CategoryChanged(Some(visitor))) = submit(
        &library.store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Visitor".to_owned(),
            enrolment: Enrolment::Months(1),
        }),
    ) else {
        panic!("no category");
    };
    visitor
}

/// A patron who holds "Letters" in "Course", a text field that is then limited to visitors.
fn of_another_category(library: &Library) -> (PatronId, PatronFieldId, PatronCategoryId) {
    let course = create(library, spec("Course", FieldKind::TEXT));
    let patron = library.patrons[0];
    save(library, patron, vec![text(course, "Letters")]).unwrap();
    let visitor = visitors(library);
    let limited = PatronFieldSpec {
        categories: vec![visitor],
        ..spec("Course", FieldKind::TEXT)
    };
    update(library, course, limited).unwrap();
    (patron, course, visitor)
}

/// The values the record shows, each with the category it is for when that is another.
fn shown(library: &Library, patron: PatronId) -> Vec<(String, Option<String>)> {
    let lines = library.store.patron(patron).unwrap().unwrap().extra_lines;
    lines
        .into_iter()
        .map(|line| (line.value, line.other_category))
        .collect()
}

fn kept(value: &str) -> Vec<(String, Option<String>)> {
    vec![(value.to_owned(), Some("Visitor".to_owned()))]
}

#[test]
fn a_patron_does_not_get_a_field_of_another_category() {
    let library = library();
    let visitor = visitors(&library);
    let mut limited = spec("Grade", FieldKind::TEXT);
    limited.categories = vec![visitor];
    let grade = create(&library, limited);
    save(&library, library.patrons[0], vec![text(grade, "5")]).unwrap();
    assert!(shown(&library, library.patrons[0]).is_empty());
}

#[test]
fn an_edit_keeps_the_value_of_a_field_of_another_category() {
    // Finding LEIT-1 of the cataloguing study, inverted: only the phone changes.
    let library = library();
    let (patron, course, visitor) = of_another_category(&library);
    let locker = create(&library, spec("Locker", FieldKind::TEXT));
    save(&library, patron, vec![text(locker, "7")]).unwrap();
    assert_eq!(
        shown(&library, patron),
        [kept("Letters"), vec![("7".to_owned(), None)]].concat()
    );
    // A field that applies is still emptied, and the kept one stays.
    save(&library, patron, Vec::new()).unwrap();
    assert_eq!(shown(&library, patron), kept("Letters"));
    // Who holds a value may have it corrected, under the rules of the field.
    save(&library, patron, vec![text(course, "History")]).unwrap();
    assert_eq!(shown(&library, patron), kept("History"));
    let long = "x".repeat(256);
    assert_eq!(
        save(&library, patron, vec![text(course, &long)]),
        Err(PatronRefusal::BadExtra(course, ExtraProblem::Invalid))
    );
    // The category the field is for makes it count again.
    let stored = library.store.patron(patron).unwrap().unwrap();
    submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: SensitiveFields::default(),
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                category: visitor,
                ..stored.fields
            },
        })),
    )
    .unwrap();
    assert_eq!(shown(&library, patron), [("History".to_owned(), None)]);
}

/// What Koha did on the oracle with each case (`tools/koha-parity/other_category_fields.pl`).
const KOHA: &str = include_str!("data/koha-other-category-fields-oracle.tsv");

/// The values Koha was left with in `case`, as `FIELD=value` in the order of the names.
fn in_koha(case: &str) -> &'static str {
    let mut lines = KOHA.lines().filter_map(|line| line.split_once('\t'));
    lines.find(|(name, _)| *name == case).unwrap().1
}

#[test]
fn values_of_another_category_follow_koha() {
    let library = library();
    let visitor = visitors(&library);
    let mut limited = spec("FICTCOURSE", FieldKind::TEXT);
    limited.categories = vec![library.category];
    let course = create(&library, limited.clone());
    let locker = create(&library, spec("FICTLOCKER", FieldKind::TEXT));
    let [patron, other] = library.patrons;
    let both = || vec![text(course, "Letras"), text(locker, "7")];
    let saved = |patron: PatronId, category, phone: Option<&str>, extra| {
        let stored = library.store.patron(patron).unwrap().unwrap();
        let fields = PatronFields {
            category,
            phone: phone.map(str::to_owned),
            extra,
            ..stored.fields
        };
        let update = PatronUpdate {
            sensitive: SensitiveFields::default(),
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields,
        };
        submit(&library.store, PatronCommand::Update(Box::new(update))).unwrap();
        let lines = library.store.patron(patron).unwrap().unwrap().extra_lines;
        let lines = lines
            .iter()
            .map(|line| format!("{}={}", line.name, line.value));
        lines.collect::<Vec<_>>().join(", ")
    };
    let pupil = library.category;
    let phone = Some("4433221100");
    for (case, category, phone) in [
        ("enrolled in the category", pupil, None),
        ("moved to another category", visitor, None),
        ("then only the phone changed", visitor, phone),
        ("then back to the category", pupil, phone),
    ] {
        assert_eq!(
            saved(patron, category, phone, both()),
            in_koha(case),
            "{case}"
        );
    }
    limited.required = true;
    update(&library, course, limited).unwrap();
    let case = "mandatory in the other category only";
    let only_locker = || vec![text(locker, "7")];
    assert_eq!(saved(other, visitor, phone, only_locker()), in_koha(case));

    // Two differences: Koha deletes what a caller leaves out, and gives the field to whoever
    // asks. Its form does neither, since it posts the hidden fields as they are.
    let case = "the value left out of what is posted";
    assert_eq!(in_koha(case), "FICTLOCKER=7");
    let kept = saved(patron, visitor, phone, only_locker());
    assert_eq!(kept, "FICTCOURSE=Letras, FICTLOCKER=7");
    let case = "a patron of another category who had none";
    assert_eq!(in_koha(case), "FICTCOURSE=Letras");
    assert_eq!(saved(other, visitor, phone, both()), "FICTLOCKER=7");
}

#[test]
fn only_erasing_takes_the_value_of_another_category_away() {
    let library = library();
    let (patron, course, _) = of_another_category(&library);
    let stored = library.store.patron(patron).unwrap().unwrap();
    submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: SensitiveFields::default(),
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase: vec![course],
            fields: stored.fields,
        })),
    )
    .unwrap();
    assert!(shown(&library, patron).is_empty());
}

#[test]
fn a_kept_value_leaves_with_the_patron_and_in_their_copy() {
    let library = library();
    let (patron, _, _) = of_another_category(&library);
    save(&library, patron, Vec::new()).unwrap();
    let export = library.store.export(patron).unwrap().unwrap();
    assert_eq!(
        export["additional_fields"],
        serde_json::json!([{"field": "Course", "value": "Letters", "purpose": null}])
    );
    submit(&library.store, PatronCommand::Anonymize(patron)).unwrap();
    assert_eq!(library.store.fields().unwrap()[0].patrons, 0);
}

#[test]
fn the_search_finds_searchable_values_only() {
    let library = library();
    let shift = create(&library, spec("Shift", labels(&["Evening"])));
    let evening = option_ids(&stored(&library, shift))[0];
    let mut hidden = spec("Secret", FieldKind::TEXT);
    hidden.searchable = false;
    let secret = create(&library, hidden);
    let locker = create(&library, spec("Locker", FieldKind::TEXT));
    save(
        &library,
        library.patrons[0],
        vec![
            value(shift, ExtraValue::Option(PatronFieldOptionId(evening))),
            text(secret, "Hidden word"),
            text(locker, "7"),
        ],
    )
    .unwrap();
    let found = |typed: &str| {
        library
            .store
            .search(
                elzevir_app::staff::StaffId(0),
                &PatronQuery::parse(typed).unwrap(),
            )
            .unwrap()
            .into_iter()
            .map(|row| row.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(found("EVEN"), [library.patrons[0]]);
    assert_eq!(found("7"), [library.patrons[0]]);
    assert!(found("Hidden").is_empty());
}

#[test]
fn the_export_carries_the_values_and_anonymizing_deletes_them() {
    let library = library();
    let locker = create(&library, spec("Locker", FieldKind::TEXT));
    let patron = library.patrons[0];
    save(&library, patron, vec![text(locker, "12")]).unwrap();
    let export = library.store.export(patron).unwrap().unwrap();
    assert_eq!(
        export["additional_fields"],
        serde_json::json!([{"field": "Locker", "value": "12", "purpose": null}])
    );
    submit(&library.store, PatronCommand::Anonymize(patron)).unwrap();
    assert_eq!(library.store.fields().unwrap()[0].patrons, 0);
}

#[test]
fn a_second_save_from_an_old_form_is_stale() {
    let library = library();
    let locker = create(&library, spec("Locker", FieldKind::TEXT));
    let patron = library.patrons[0];
    let read = library.store.patron(patron).unwrap().unwrap();
    save(&library, patron, vec![text(locker, "12")]).unwrap();
    let late = submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: SensitiveFields::default(),
            patron,
            row_version: read.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields: PatronFields {
                extra: vec![text(locker, "13")],
                ..read.fields
            },
        })),
    );
    assert_eq!(late, Err(PatronRefusal::Stale));
    let lines = library.store.patron(patron).unwrap().unwrap().extra_lines;
    assert_eq!(lines[0].value, "12");
}

#[test]
fn the_opac_account_shows_only_the_fields_marked_for_it() {
    use elzevir_app::patron_account::PatronAccounts;
    let library = library();
    let mut shown = spec("Shift", FieldKind::TEXT);
    shown.opac_shown = true;
    let shift = create(&library, shown);
    let note = create(&library, spec("Staff only", FieldKind::TEXT));
    let patron = library.patrons[0];
    save(
        &library,
        patron,
        vec![text(shift, "Evening"), text(note, "Internal")],
    )
    .unwrap();
    let account = library.store.account(patron).unwrap().unwrap();
    let lines: Vec<_> = account
        .extra_lines
        .iter()
        .map(|line| (line.name.as_str(), line.value.as_str()))
        .collect();
    assert_eq!(lines, [("Shift", "Evening")]);
}

#[test]
fn printed_on_cards_is_kept_and_starts_off() {
    let library = library();
    let field = create(&library, spec("Turma", FieldKind::TEXT));
    assert!(!stored(&library, field).printed_on_cards);
    let printed = PatronFieldSpec {
        printed_on_cards: true,
        ..spec("Turma", FieldKind::TEXT)
    };
    update(&library, field, printed).unwrap();
    assert!(stored(&library, field).printed_on_cards);
    // With no design printing it, it may be turned off and the field deleted.
    update(&library, field, spec("Turma", FieldKind::TEXT)).unwrap();
    assert!(!stored(&library, field).printed_on_cards);
    submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(FieldChange::Delete(field))),
    )
    .unwrap();
}

/// Item 1: a field is for each of the categories marked, asked of all of them and of no
/// other.
#[test]
fn a_field_for_two_categories_is_asked_of_both() {
    let library = library();
    let visitors = visitors(&library);
    let staff = match submit(
        &library.store,
        PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Staff".to_owned(),
            enrolment: Enrolment::Months(12),
        }),
    ) {
        Ok(PatronOutput::CategoryChanged(Some(category))) => category,
        other => panic!("unexpected {other:?}"),
    };
    let mut department = spec("Department", FieldKind::TEXT);
    department.required = true;
    department.categories = vec![staff, library.category, staff];
    let field = create(&library, department);
    let mut both = vec![library.category, staff];
    both.sort_unstable();
    assert_eq!(stored(&library, field).categories, both);

    let moved = |category| {
        let patron = library.patrons[0];
        let stored = library.store.patron(patron).unwrap().unwrap();
        let fields = PatronFields {
            category,
            ..stored.fields
        };
        submit(
            &library.store,
            PatronCommand::Update(Box::new(PatronUpdate {
                sensitive: SensitiveFields::default(),
                patron,
                row_version: stored.row_version,
                category_notices: false,
                checked_on: None,
                erase: Vec::new(),
                fields,
            })),
        )
    };
    for category in [library.category, staff] {
        let missing = PatronRefusal::BadExtra(field, ExtraProblem::Missing);
        assert_eq!(moved(category), Err(missing));
    }
    moved(visitors).unwrap();
}

/// A field of sensitive data, "Needs", and the same spec as it was before the mark.
fn sensitive(library: &Library) -> (PatronFieldId, PatronFieldSpec) {
    let open = spec("Needs", FieldKind::TEXT);
    let marked = PatronFieldSpec {
        purpose: Some("To keep the ground floor free".to_owned()),
        ..open.clone()
    };
    (create(library, marked), open)
}

/// Saves `patron` with `extra`, by who was shown the fields of `shown`.
fn save_shown(
    library: &Library,
    patron: PatronId,
    extra: Vec<PatronExtra>,
    (shown, erase): (Vec<PatronFieldId>, Vec<PatronFieldId>),
) -> Result<PatronOutput, PatronRefusal> {
    let stored = library.store.patron(patron).unwrap().unwrap();
    submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: SensitiveFields {
                shown,
                ..SensitiveFields::default()
            },
            patron,
            row_version: stored.row_version,
            category_notices: false,
            checked_on: None,
            erase,
            fields: PatronFields {
                extra,
                ..stored.fields
            },
        })),
    )
}

#[test]
fn what_is_sensitive_is_covered_and_no_save_loses_it() {
    let library = library();
    let patron = library.patrons[0];
    let (needs, _) = sensitive(&library);
    // Who may not see it fills in an empty field, and it is covered from then on.
    save(&library, patron, vec![text(needs, "Wheelchair")]).unwrap();
    let held = || library.store.sensitive_values(patron).unwrap();
    let record = || library.store.patron(patron).unwrap().unwrap();
    assert_eq!(held(), [text(needs, "Wheelchair")]);
    let read = record();
    assert_eq!(read.fields.extra, []);
    assert_eq!(read.covered, [needs]);
    assert!(read.extra_lines[0].covered && read.extra_lines[0].value.is_empty());

    // Nothing that saves without seeing it changes it: no value, another value, or erasing.
    save(&library, patron, Vec::new()).unwrap();
    save(&library, patron, vec![text(needs, "Nothing")]).unwrap();
    save_shown(&library, patron, Vec::new(), (Vec::new(), vec![needs])).unwrap();
    assert_eq!(held(), [text(needs, "Wheelchair")]);

    // Who was shown it changes it, and erases it with the box empty.
    let seen = || (vec![needs], Vec::new());
    save_shown(&library, patron, vec![text(needs, "Cane")], seen()).unwrap();
    assert_eq!(held(), [text(needs, "Cane")]);
    save_shown(&library, patron, Vec::new(), seen()).unwrap();
    assert_eq!(held(), []);
    assert_eq!(record().covered, []);
}

#[test]
fn a_required_field_that_is_covered_has_its_value() {
    let library = library();
    let patron = library.patrons[0];
    let (needs, open) = sensitive(&library);
    save(&library, patron, vec![text(needs, "Cane")]).unwrap();
    let required = PatronFieldSpec {
        required: true,
        ..stored(&library, needs)
    };
    update(&library, needs, required).unwrap();
    save(&library, patron, Vec::new()).unwrap();
    let missing = Err(PatronRefusal::BadExtra(needs, ExtraProblem::Missing));
    let other = library.patrons[1];
    assert_eq!(save(&library, other, Vec::new()), missing);
    assert!(!open.required);
}

#[test]
fn what_is_sensitive_goes_out_only_in_the_copy_of_the_patron() {
    use elzevir_app::patron_account::PatronAccounts;
    let library = library();
    let patron = library.patrons[0];
    let marked = PatronFieldSpec {
        opac_shown: true,
        printed_on_cards: true,
        purpose: None,
        ..spec("Needs", FieldKind::TEXT)
    };
    let needs = create(&library, marked.clone());
    save(&library, patron, vec![text(needs, "Wheelchair")]).unwrap();
    let found = || {
        let query = PatronQuery::parse("Wheelchair").unwrap();
        let staff = elzevir_app::staff::StaffId(0);
        library.store.search(staff, &query).unwrap().len()
    };
    let on_portal = || {
        let account = library.store.account(patron).unwrap().unwrap();
        account.extra_lines.len()
    };
    assert_eq!((found(), on_portal()), (1, 1));

    // The mark covers what is there at once, and takes it out of the search and the portal.
    let marked = PatronFieldSpec {
        purpose: Some(" To book a ramp ".to_owned()),
        ..marked
    };
    update(&library, needs, marked).unwrap();
    let kept = stored(&library, needs);
    assert_eq!(kept.purpose.as_deref(), Some("To book a ramp"));
    assert!(!kept.searchable && !kept.opac_shown && !kept.printed_on_cards);
    assert_eq!((found(), on_portal()), (0, 0));

    let export = library.store.export(patron).unwrap().unwrap();
    assert_eq!(
        export["additional_fields"],
        serde_json::json!([
            {"field": "Needs", "value": "Wheelchair", "purpose": "To book a ramp"}
        ])
    );
    submit(&library.store, PatronCommand::Anonymize(patron)).unwrap();
    assert_eq!(library.store.sensitive_values(patron).unwrap(), []);
}

#[test]
fn the_mark_says_what_for_and_leaves_only_with_a_confirmation() {
    let library = library();
    let (needs, open) = sensitive(&library);
    let silent = PatronFieldSpec {
        purpose: Some("  ".to_owned()),
        ..open.clone()
    };
    let refused = update(&library, needs, silent);
    assert_eq!(refused, Err(PatronRefusal::BadFieldPurpose));
    let refused = update(&library, needs, open.clone());
    assert_eq!(refused, Err(PatronRefusal::FieldStaysSensitive));
    assert!(stored(&library, needs).sensitive());
    let confirmed = FieldChange::Update {
        field: needs,
        spec: open.clone(),
        uncover: true,
    };
    submit(
        &library.store,
        PatronCommand::ChangeField(Box::new(confirmed)),
    )
    .unwrap();
    assert_eq!(stored(&library, needs), open);
}

/// A single text of `format`, unique.
fn formatted(name: &str, format: TextFormat) -> PatronFieldSpec {
    PatronFieldSpec {
        repeatable: false,
        unique: true,
        ..spec(name, FieldKind::Text(format))
    }
}

/// The values of `patron`, as the record shows them.
fn held(library: &Library, patron: PatronId) -> Vec<String> {
    let read = library.store.patron(patron).unwrap().unwrap();
    read.extra_lines
        .into_iter()
        .map(|line| line.value)
        .collect()
}

#[test]
fn a_new_value_has_to_fit_and_an_old_one_stays() {
    let library = library();
    let [ana, bia] = library.patrons;
    let badge = create(&library, formatted("Badge", TextFormat::default()));
    let until = create(&library, spec("Until", FieldKind::DATE));
    let old = || {
        vec![
            text(badge, "A-7"),
            value(until, ExtraValue::Date(date(2019, 5, 1))),
        ]
    };
    save(&library, ana, old()).unwrap();
    assert!(library.store.values_outside_format().unwrap().is_empty());

    // The format changes no record, and the registry says who is outside.
    let digits = TextFormat::Digits(TextLength::new(3, 5).unwrap());
    let since = DateRange::new(Some(date(2026, 1, 1)), None).unwrap();
    update(&library, badge, formatted("Badge", digits)).unwrap();
    update(&library, until, spec("Until", FieldKind::Date(since))).unwrap();
    assert_eq!(
        stored(&library, badge).kind,
        FieldKind::Text(digits),
        "the store keeps the format"
    );
    assert_eq!(stored(&library, until).kind, FieldKind::Date(since));
    assert_eq!(held(&library, ana), ["A-7", "2019-05-01"]);
    let mut outside = library.store.values_outside_format().unwrap();
    outside.sort_by_key(|(field, _)| field.0);
    assert_eq!(outside, [(badge, 1), (until, 1)]);

    // Untouched, they stop nobody; changed, or new to another patron, they have to fit.
    save(&library, ana, old()).unwrap();
    assert_eq!(held(&library, ana), ["A-7", "2019-05-01"]);
    let refused = |field| Err(PatronRefusal::BadExtra(field, ExtraProblem::Format));
    assert_eq!(
        save(&library, ana, vec![text(badge, "A-8")]),
        refused(badge)
    );
    assert_eq!(save(&library, bia, vec![text(badge, "12")]), refused(badge));
    let day = |day| vec![value(until, ExtraValue::Date(day))];
    assert_eq!(save(&library, bia, day(date(2019, 5, 1))), refused(until));
    assert_eq!(held(&library, ana), ["A-7", "2019-05-01"]);
    save(&library, bia, day(date(2026, 1, 1))).unwrap();

    save(&library, ana, vec![text(badge, " 00123 ")]).unwrap();
    assert_eq!(held(&library, ana), ["00123"]);
    assert!(library.store.values_outside_format().unwrap().is_empty());
}

#[test]
fn a_cpf_typed_in_two_ways_is_one_value() {
    let library = library();
    let [ana, bia] = library.patrons;
    let cpf = create(
        &library,
        formatted("ID number of the guardian", TextFormat::Cpf),
    );
    save(&library, ana, vec![text(cpf, "52998224725")]).unwrap();
    let kept = library.store.patron(ana).unwrap().unwrap().fields.extra;
    assert_eq!(kept, [text(cpf, "529.982.247-25")]);
    for typed in ["529.982.247-25", "52998224725"] {
        assert_eq!(
            save(&library, bia, vec![text(cpf, typed)]),
            Err(PatronRefusal::BadExtra(cpf, ExtraProblem::Taken)),
            "{typed}"
        );
    }
    assert_eq!(
        save(&library, bia, vec![text(cpf, "52998224724")]),
        Err(PatronRefusal::BadExtra(cpf, ExtraProblem::Format)),
        "the check digits"
    );
}
