// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::catalog::{
    AgentId, AgentKind, InstanceId, NoteKind, SubjectId, SubjectKind, WorkId, WorkRelationKind,
};
use elzevir_domain::statement::{Description, EntityKind, Resource, Statement, Value};
use proptest::prelude::*;

use super::*;
use crate::catalog::{
    InstanceChange, NewContribution, NewNote, NewSubject, NewWorkRelation, NoteVisibility,
    WorkChange,
};
use crate::entity_image::{
    AgentImage, ContributionImage, EntityImage, InstanceImage, SubjectImage, WorkImage,
};

fn literal(text: &str) -> Value {
    Value::Literal {
        text: text.to_owned(),
        language: None,
    }
}

fn statement(property: &str, value: Value) -> Statement {
    Statement {
        property: property.to_owned(),
        value,
    }
}

fn labelled(class: &str, label: &str) -> Value {
    Value::Resource(Resource {
        class: class.to_owned(),
        label: Some(label.to_owned()),
        statements: Vec::new(),
    })
}

fn work() -> WorkImage {
    WorkImage {
        id: WorkId(7),
        row_version: 1,
        title: "Contos ficticios".to_owned(),
        nonsort: None,
        hub: None,
        classification: Some("869.3".to_owned()),
        classification_scheme: Some("ddc".to_owned()),
        summary: None,
        audience: None,
        languages: vec!["por".to_owned()],
        contributions: vec![contributor(3, "Inventada, Ana", true)],
        subjects: vec![topic(4, "Contos")],
        relations: vec![NewWorkRelation {
            kind: WorkRelationKind::TranslationOf,
            work: WorkId(2),
        }],
        description: Description {
            classes: vec!["Text".to_owned()],
            statements: vec![
                statement("genreForm", labelled("GenreForm", "Conto")),
                statement("title", labelled("VariantTitle", "Contos ficticios, 1")),
            ],
        },
        saved_lists: Vec::new(),
        reading_entries: Vec::new(),
    }
}

fn contributor(id: i64, heading: &str, primary: bool) -> ContributionImage {
    ContributionImage {
        agent: AgentImage {
            id: AgentId(id),
            kind: AgentKind::Person,
            heading: heading.to_owned(),
            name_parts: Vec::new(),
            identity: String::new(),
        },
        role: Some("aut".to_owned()),
        role_term: None,
        primary,
        identifiers: Vec::new(),
    }
}

fn topic(id: i64, heading: &str) -> SubjectImage {
    SubjectImage {
        id: SubjectId(id),
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identity: String::new(),
        uncontrolled: false,
        identifiers: Vec::new(),
    }
}

fn instance() -> InstanceImage {
    InstanceImage {
        id: InstanceId(9),
        row_version: 1,
        work: WorkId(7),
        title: "Contos ficticios".to_owned(),
        nonsort: None,
        edition: None,
        place: Some("Sao Paulo".to_owned()),
        publisher: Some("Ed. Atica".to_owned()),
        date: Some("1999".to_owned()),
        extent: Some("120 p.".to_owned()),
        series: None,
        opac_hidden: false,
        identifiers: Vec::new(),
        notes: vec![note("Doado em 1999", Some(NoteVisibility::Staff))],
        contributions: Vec::new(),
        places: Vec::new(),
        description: Description::default(),
        linking_entries_read: true,
        match_keys: Vec::new(),
        origins: vec!["file".to_owned()],
        identities: Vec::new(),
        source_rows: Vec::new(),
        source_record: None,
        original_record: None,
        covers: Vec::new(),
        cover_link: None,
        cover_lookup: None,
        cover_search: None,
        lists: Vec::new(),
        suggestions: Vec::new(),
        reading_entries: Vec::new(),
        online_titles: Vec::new(),
    }
}

fn note(text: &str, visibility: Option<NoteVisibility>) -> NewNote {
    NewNote {
        visibility,
        kind: NoteKind::General,
        text: text.to_owned(),
    }
}

fn person(heading: &str) -> PropertyValue {
    PropertyValue::Contribution(NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some("aut".to_owned()),
        role_term: None,
        primary: true,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    })
}

fn subject(heading: &str) -> PropertyValue {
    PropertyValue::Subject(NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    })
}

fn text(value: &str) -> PropertyValue {
    PropertyValue::Text(value.to_owned())
}

fn replace(find: &str, with: &str, whole: bool) -> Action {
    Action::ReplaceText {
        find: find.to_owned(),
        with: with.to_owned(),
        whole,
    }
}

fn change(entity: EntityKind, property: &str, action: Action) -> RecordChange {
    RecordChange::Property {
        property: BatchProperty::new(entity, property).unwrap(),
        action: Box::new(action),
    }
    .checked()
    .unwrap()
}

fn refused(entity: EntityKind, property: &str, action: Action) -> ChangeRefusal {
    RecordChange::Property {
        property: BatchProperty::new(entity, property).unwrap(),
        action: Box::new(action),
    }
    .checked()
    .unwrap_err()
}

fn on_work(property: &str, action: Action) -> Decision {
    change(EntityKind::Work, property, action).decide(&EntityImage::Work(Box::new(work())))
}

fn on_instance(property: &str, action: Action) -> Decision {
    change(EntityKind::Instance, property, action)
        .decide(&EntityImage::Instance(Box::new(instance())))
}

fn work_changes(decision: Decision) -> Vec<WorkChange> {
    match decision {
        Decision::Changes(BlockChanges::Work(changes)) => changes,
        other => panic!("no change of a Work: {other:?}"),
    }
}

fn instance_changes(decision: Decision) -> Vec<InstanceChange> {
    match decision {
        Decision::Changes(BlockChanges::Instance(changes)) => changes,
        other => panic!("no change of an Instance: {other:?}"),
    }
}

#[test]
fn only_what_two_records_may_share_is_offered() {
    let names = |entity| -> Vec<&str> {
        offered(entity)
            .into_iter()
            .map(BatchProperty::name)
            .collect()
    };
    let (work, instance) = (names(EntityKind::Work), names(EntityKind::Instance));
    for name in ["type", "subject", "contribution", "genreForm", "partOf"] {
        assert!(work.contains(&name), "{name}");
    }
    for name in [
        "type",
        "note",
        "provisionActivity.agent",
        "provisionActivity",
        "carrier",
    ] {
        assert!(instance.contains(&name), "{name}");
    }
    for name in [
        "identifiedBy",
        "coverArt",
        "relation",
        "instanceOf",
        "hasItem",
    ] {
        assert!(!instance.contains(&name), "{name}");
        assert!(BatchProperty::new(EntityKind::Instance, name).is_err());
    }
    assert!(offered(EntityKind::Hub).is_empty());
    assert!(offered(EntityKind::Item).is_empty());
}

#[test]
fn a_change_is_read_back_as_it_was_kept_and_an_unknown_property_is_refused() {
    let kept = change(EntityKind::Work, "subject", Action::Add(subject("Contos")));
    let json = serde_json::to_string(&kept).unwrap();
    assert_eq!(serde_json::from_str::<RecordChange>(&json).unwrap(), kept);
    let other = json.replace("\"property\":\"subject\"", "\"property\":\"identifiedBy\"");
    assert_ne!(other, json);
    assert!(serde_json::from_str::<RecordChange>(&other).is_err());
}

#[test]
fn the_text_of_a_property_is_replaced_where_it_appears_or_where_it_is_the_whole() {
    assert_eq!(
        instance_changes(on_instance(
            "provisionActivity.agent",
            replace("Atica", "Ática", false)
        )),
        [InstanceChange::Publisher(Some("Ed. Ática".to_owned()))]
    );
    assert_eq!(
        on_instance("provisionActivity.agent", replace("Atica", "Ática", true)),
        Decision::AlreadyRight
    );
    assert_eq!(
        on_instance("provisionActivity.agent", replace("atica", "Ática", false)),
        Decision::AlreadyRight,
        "capital letters count"
    );
    assert_eq!(
        instance_changes(on_instance(
            "provisionActivity.agent",
            replace("Ed. Atica", "", true)
        )),
        [InstanceChange::Publisher(None)],
        "a value left empty is removed"
    );
}

#[test]
fn a_text_inside_a_described_resource_is_replaced_too() {
    assert_eq!(
        work_changes(on_work("genreForm", replace("Conto", "Contos", true))),
        [WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: vec![statement("genreForm", labelled("GenreForm", "Contos"))],
        }]
    );
    assert_eq!(
        work_changes(on_work("genreForm", replace("Conto", " ", true))),
        [WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: Vec::new(),
        }],
        "a resource emptied goes"
    );
}

#[test]
fn a_title_changes_only_its_text_with_the_other_titles_and_is_never_left_empty() {
    assert_eq!(
        work_changes(on_work("title", replace("ficticios", "fictícios", false))),
        [
            WorkChange::Title("Contos fictícios".to_owned()),
            WorkChange::Statements {
                property: "title".to_owned(),
                statements: vec![statement(
                    "title",
                    labelled("VariantTitle", "Contos fictícios, 1")
                )],
            }
        ]
    );
    assert_eq!(
        on_work("title", replace("Contos ficticios", "", false)),
        Decision::LeftOut(Obstacle::NoTitle)
    );
    assert_eq!(
        refused(EntityKind::Work, "title", Action::Add(text("Outro"))),
        ChangeRefusal::TitleText
    );
    assert_eq!(
        refused(EntityKind::Work, "title", Action::Set(Vec::new())),
        ChangeRefusal::TitleText
    );
}

#[test]
fn a_value_is_added_once_and_fills_a_property_of_one_value_only_when_empty() {
    let added = work_changes(on_work("subject", Action::Add(subject("Fábulas"))));
    let [WorkChange::Subjects(subjects)] = added.as_slice() else {
        panic!("{added:?}");
    };
    let headings: Vec<&str> = subjects.iter().map(|s| s.heading.as_str()).collect();
    assert_eq!(headings, ["Contos", "Fábulas"]);
    assert_eq!(
        subjects.first().and_then(|s| s.authority),
        Some(SubjectId(4)),
        "the ones that stay keep their link"
    );
    assert_eq!(
        on_work("subject", Action::Add(subject("Contos"))),
        Decision::AlreadyRight
    );
    assert_eq!(
        work_changes(on_work("summary", Action::Add(text(" Resumo ")))),
        [WorkChange::Summary(Some("Resumo".to_owned()))]
    );
    assert_eq!(
        on_instance("provisionActivity.place", Action::Add(text("São Paulo"))),
        Decision::LeftOut(Obstacle::HasAnother)
    );
}

#[test]
fn a_value_is_removed_or_swapped_in_its_place() {
    let removed = work_changes(on_work("subject", Action::Remove(subject("Contos"))));
    assert_eq!(removed, [WorkChange::Subjects(Vec::new())]);
    assert_eq!(
        on_work("subject", Action::Remove(subject("Fábulas"))),
        Decision::AlreadyRight
    );
    let swap = Action::Swap {
        from: person("Inventada, Ana"),
        to: match person("Inventada, Anna") {
            PropertyValue::Contribution(mut to) => {
                to.primary = false;
                PropertyValue::Contribution(to)
            }
            other => other,
        },
    };
    let swapped = work_changes(on_work("contribution", swap));
    let [WorkChange::Contributions(contributions)] = swapped.as_slice() else {
        panic!("{swapped:?}");
    };
    assert_eq!(contributions.len(), 1);
    assert!(
        contributions
            .iter()
            .all(|c| c.primary && c.heading == "Inventada, Anna")
    );
    let noted = instance_changes(on_instance(
        "note",
        Action::Swap {
            from: PropertyValue::Note(note("Doado em 1999", None)),
            to: PropertyValue::Note(note("Doação de 1999", None)),
        },
    ));
    assert_eq!(
        noted,
        [InstanceChange::Notes(vec![note(
            "Doação de 1999",
            Some(NoteVisibility::Staff)
        )])],
        "it keeps who sees it"
    );
}

#[test]
fn swapping_for_a_value_the_record_already_has_leaves_it_once() {
    let mut image = work();
    image.subjects.push(topic(5, "Fábulas"));
    let decision = change(
        EntityKind::Work,
        "subject",
        Action::Swap {
            from: subject("Contos"),
            to: subject("Fábulas"),
        },
    )
    .decide(&EntityImage::Work(Box::new(image)));
    let changes = work_changes(decision);
    let [WorkChange::Subjects(subjects)] = changes.as_slice() else {
        panic!("{changes:?}");
    };
    assert_eq!(subjects.len(), 1);
}

#[test]
fn an_added_contributor_is_not_a_second_main_entry() {
    let changes = work_changes(on_work("contribution", Action::Add(person("Outro, Autor"))));
    let [WorkChange::Contributions(contributions)] = changes.as_slice() else {
        panic!("{changes:?}");
    };
    let primary: Vec<bool> = contributions.iter().map(|c| c.primary).collect();
    assert_eq!(primary, [true, false]);
}

#[test]
fn setting_replaces_everything_and_nothing_clears() {
    assert_eq!(
        work_changes(on_work("language", Action::Set(Vec::new()))),
        [WorkChange::Languages(Vec::new())]
    );
    assert_eq!(
        on_work("subject", Action::Set(vec![subject("Contos")])),
        Decision::AlreadyRight
    );
    assert_eq!(
        refused(
            EntityKind::Work,
            "summary",
            Action::Set(vec![text("um"), text("dois")])
        ),
        ChangeRefusal::OneValue
    );
}

#[test]
fn a_relation_changes_alone_and_never_to_the_work_itself() {
    assert_eq!(
        work_changes(on_work(
            "partOf",
            Action::Add(PropertyValue::Work(WorkId(30)))
        )),
        [WorkChange::Relations(vec![
            NewWorkRelation {
                kind: WorkRelationKind::TranslationOf,
                work: WorkId(2),
            },
            NewWorkRelation {
                kind: WorkRelationKind::PartOf,
                work: WorkId(30),
            }
        ])]
    );
    assert_eq!(
        on_work("partOf", Action::Add(PropertyValue::Work(WorkId(7)))),
        Decision::LeftOut(Obstacle::Itself)
    );
}

#[test]
fn a_change_that_no_record_could_take_is_refused_before_the_batch() {
    use ChangeRefusal::{Empty, Field, NoChange, NoText, Statement as Described, WrongValue};
    let work = EntityKind::Work;
    assert_eq!(refused(work, "subject", Action::Add(text("x"))), WrongValue);
    assert_eq!(refused(work, "summary", Action::Add(text(" "))), Empty);
    assert_eq!(refused(work, "subject", Action::Add(subject(" "))), Empty);
    assert_eq!(refused(work, "summary", replace(" ", "x", false)), Empty);
    assert_eq!(refused(work, "summary", replace("x", "x", false)), NoChange);
    assert_eq!(refused(work, "subject", replace("a", "b", false)), NoText);
    assert_eq!(
        refused(work, "contribution", replace("a", "b", false)),
        NoText
    );
    let code = PropertyValue::Language("português".to_owned());
    assert_eq!(
        refused(work, "language", Action::Add(code)),
        Field("edit-error-language-code")
    );
    let class = PropertyValue::Class("Print".to_owned());
    assert!(matches!(
        refused(work, "type", Action::Add(class)),
        Described(_)
    ));
    let value = PropertyValue::Statement(literal("texto"));
    assert!(matches!(
        refused(work, "genreForm", Action::Add(value)),
        Described(_)
    ));
    let long = "x".repeat(MAX_TEXT + 1);
    assert_eq!(
        refused(work, "summary", replace(&long, "", false)),
        ChangeRefusal::TooLong
    );
}

#[test]
fn a_result_that_breaks_the_description_leaves_the_record_out() {
    let mut image = work();
    image.description.statements = vec![statement(
        "genreForm",
        Value::Iri("https://example.org/conto".to_owned()),
    )];
    let decision = change(
        EntityKind::Work,
        "genreForm",
        replace("https://", "", false),
    )
    .decide(&EntityImage::Work(Box::new(image)));
    assert_eq!(decision, Decision::LeftOut(Obstacle::DoesNotFit));
}

#[test]
fn hiding_from_the_public_is_a_change_of_instances() {
    let hide = RecordChange::ShownToPublic(false);
    assert_eq!(hide.entity(), EntityKind::Instance);
    let shown = EntityImage::Instance(Box::new(instance()));
    assert_eq!(
        instance_changes(hide.decide(&shown)),
        [InstanceChange::OpacHidden(true)]
    );
    assert_eq!(
        RecordChange::ShownToPublic(true).decide(&shown),
        Decision::AlreadyRight
    );
}

#[test]
fn what_is_kept_is_the_property_alone_and_reads_back_with_the_same_values() {
    let block = EntityImage::Work(Box::new(work()));
    for name in [
        "title",
        "subject",
        "language",
        "genreForm",
        "translationOf",
        "type",
    ] {
        let property = BatchProperty::new(EntityKind::Work, name).unwrap();
        let kept = only(
            &RecordChange::Property {
                property,
                action: Box::new(Action::Set(Vec::new())),
            },
            block.clone(),
        );
        assert_eq!(values(property, &kept), values(property, &block), "{name}");
        assert!(!values(property, &kept).is_empty(), "{name}");
        for other in offered(EntityKind::Work) {
            if other != property && !other.is_title() {
                assert!(values(other, &kept).is_empty(), "{name} kept {other:?}");
            }
        }
    }
    let kept = only(
        &RecordChange::ShownToPublic(true),
        EntityImage::Instance(Box::new(instance())),
    );
    let EntityImage::Instance(kept) = kept else {
        panic!("another kind");
    };
    assert_eq!(
        (kept.publisher, kept.notes.len(), kept.origins.len()),
        (None, 0, 0)
    );
}

#[test]
fn an_obstacle_has_one_name_where_it_is_kept_and_in_json() {
    for obstacle in Obstacle::ALL {
        assert_eq!(
            serde_json::to_value(obstacle).unwrap(),
            serde_json::Value::from(obstacle.name())
        );
    }
}

proptest! {
    /// Whatever is replaced, a text without it stays as it was, and one with it no longer
    /// says it unless the new text does.
    #[test]
    fn replacing_leaves_no_other_text_changed(extent in "[a-c ]{1,12}", find in "[a-c]{1,3}", with in "[d-f]{0,3}") {
        let mut image = instance();
        image.extent = Some(extent.clone());
        prop_assume!(find != with);
        let decision = change(EntityKind::Instance, "extent", replace(&find, &with, false))
            .decide(&EntityImage::Instance(Box::new(image)));
        match decision {
            Decision::AlreadyRight => prop_assert!(!extent.contains(&find)),
            Decision::Changes(BlockChanges::Instance(changes)) => {
                prop_assert!(extent.contains(&find));
                let [InstanceChange::Extent(after)] = changes.as_slice() else {
                    return Err(TestCaseError::fail("another change"));
                };
                prop_assert!(after.as_deref().is_none_or(|text| !text.trim().is_empty()));
            }
            other => return Err(TestCaseError::fail(format!("{other:?}"))),
        }
    }
}

#[test]
fn every_property_with_a_field_of_its_own_names_the_change_of_the_form() {
    for entity in [EntityKind::Work, EntityKind::Instance] {
        for property in offered(entity) {
            assert_eq!(
                form_change(property).is_some(),
                property.field().is_some(),
                "{property:?}"
            );
        }
    }
}

#[test]
fn what_is_typed_in_the_form_is_read_as_values_of_the_property_alone() {
    let series = BatchProperty::new(EntityKind::Instance, "seriesStatement").unwrap();
    let typed = vec![
        InstanceChange::Series(Some("Bom livro".to_owned())),
        InstanceChange::Edition(Some("2. ed.".to_owned())),
    ];
    assert_eq!(of_instance(series, typed), [text("Bom livro")]);

    let genre = BatchProperty::new(EntityKind::Work, "genreForm").unwrap();
    let typed = vec![
        WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: vec![statement("genreForm", labelled("GenreForm", "Teses"))],
        },
        WorkChange::Summary(Some("Outro".to_owned())),
    ];
    assert_eq!(
        of_work(genre, typed),
        [PropertyValue::Statement(labelled("GenreForm", "Teses"))]
    );
}
