// SPDX-License-Identifier: GPL-3.0-or-later
//! A rehearsal reads each member once and reports rows and key violations
//! without repairing them (spec `import-recipe.md`, Checking a recipe).
use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, Mapping, Member, Reader, Recipe, Source, Status,
    VERSION,
    rehearse::{RehearsalError, rehearse, rehearse_with},
};

const DIGESTS: [&str; 2] = [
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
];

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn member(digest: &str, header: &[&str]) -> Member {
    Member {
        sha256: digest.to_owned(),
        reader: Reader::Csv,
        columns: header
            .iter()
            .enumerate()
            .map(|(index, text)| Column {
                position: index + 1,
                header: (*text).to_owned(),
                null: Vec::new(),
                separator: None,
                trim: false,
                clean: None,
            })
            .collect(),
        primary_key: None,
        foreign_keys: None,
    }
}

fn recipe(members: Vec<Member>, targets: &[&str]) -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION,
        engine: Engine::current(),
        source: Source { members },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: targets
                .iter()
                .enumerate()
                .map(|(index, target)| Decision {
                    position: index + 1,
                    target: (*target).to_owned(),
                })
                .collect(),
            items: None,
            links: None,
            patrons: None,
        },
    }
}

fn run(
    recipe: &Recipe,
    tables: &[Table],
) -> Result<elzevir_app::import::recipe::rehearse::Rehearsal, RehearsalError> {
    rehearse(recipe, |n| {
        tables
            .get(n - 1)
            .map(|t| t.iter().cloned().map(Ok::<_, ()>))
            .ok_or(())
    })
}

#[test]
fn complete_recipe_counts_valid_invalid_and_blank_rows() {
    let rows = table("id,titulo\n1,Dom Casmurro\n2,\n,\n3,Iracema");
    let mut members = vec![member(DIGESTS[0], &["id", "titulo"])];
    members[0].columns[1].null = vec!["s/n".to_owned()];
    let plan = recipe(members, &["preserve", "Work.title"]);
    let report = run(&plan, &[rows]).unwrap();
    assert_eq!(report.status, Status::Complete);
    assert_eq!(report.valid, 2);
    assert_eq!(report.invalid, 1);
    assert_eq!(report.first_invalid, Some(3));
    assert_eq!(report.blank, 1);
    assert!(!report.offerable());
    assert_eq!(report.recipe_sha256, plan.recipe_sha256().unwrap());
    let json = serde_json::to_string(&report).unwrap();
    for value in ["Dom Casmurro", "Iracema"] {
        assert!(!json.contains(value));
    }

    let clean = table("id,titulo\n1,Dom Casmurro\n2,s/n\n3,Iracema");
    let report = run(&plan, &[clean]).unwrap();
    assert_eq!(report.invalid, 1, "a null token leaves the title missing");
}

#[test]
fn a_clean_complete_recipe_can_be_offered() {
    let rows = table("id,titulo\n1,Dom Casmurro\n2,Iracema");
    let mut members = vec![member(DIGESTS[0], &["id", "titulo"])];
    members[0].primary_key = Some(vec![1]);
    let report = run(&recipe(members, &["preserve", "Work.title"]), &[rows]).unwrap();
    assert_eq!((report.valid, report.invalid, report.blank), (2, 0, 0));
    assert!(report.offerable());
}

#[test]
fn a_draft_counts_blank_rows_and_checks_nothing() {
    let rows = table("id,titulo\n1,Dom Casmurro\n|,\n3,");
    let mut members = vec![member(DIGESTS[0], &["id", "titulo"])];
    members[0].columns[0].separator = Some('|');
    let report = run(&recipe(members, &["pending", "Work.title"]), &[rows]).unwrap();
    assert_eq!(report.status, Status::Draft);
    assert_eq!((report.valid, report.invalid, report.blank), (0, 0, 1));
    assert!(!report.offerable());
}

#[test]
fn duplicate_blank_and_unresolved_keys_are_reported_not_repaired() {
    let parent = table("id,titulo\n1,A\n2,B\n2,C\n,D");
    let child = table("livro\n1\n2\n9\n");
    let mut members = vec![
        member(DIGESTS[0], &["id", "titulo"]),
        member(DIGESTS[1], &["livro"]),
    ];
    members[0].primary_key = Some(vec![1]);
    members[1].foreign_keys = Some(vec![ForeignKey {
        columns: vec![1],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    }]);
    let child = {
        let mut rows = child;
        rows.push(vec![String::new()]);
        rows
    };
    let report = run(
        &recipe(members, &["preserve", "Work.title"]),
        &[parent, child],
    )
    .unwrap();
    assert_eq!(report.keys.len(), 1);
    assert_eq!((report.keys[0].blank, report.keys[0].duplicate), (1, 1));
    assert_eq!(report.references.len(), 1);
    let reference = &report.references[0];
    assert_eq!((reference.member, reference.index), (2, 1));
    assert_eq!((reference.blank, reference.unresolved), (1, 1));
    assert_eq!(report.valid, 4);
    assert!(!report.offerable());
}

#[test]
fn a_member_can_reference_its_own_key_with_trimmed_values() {
    let rows = table("id,pai,titulo\n1,,A\n2, 1 ,B\n3,7,C");
    let mut members = vec![member(DIGESTS[0], &["id", "pai", "titulo"])];
    members[0].columns[1].trim = true;
    members[0].primary_key = Some(vec![1]);
    members[0].foreign_keys = Some(vec![ForeignKey {
        columns: vec![2],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    }]);
    let report = run(
        &recipe(members, &["preserve", "preserve", "Work.title"]),
        &[rows],
    )
    .unwrap();
    assert_eq!(
        (report.references[0].blank, report.references[0].unresolved),
        (1, 1)
    );
    assert_eq!((report.keys[0].blank, report.keys[0].duplicate), (0, 0));
}

#[test]
fn another_header_a_ragged_row_or_too_many_keys_stop_the_rehearsal() {
    let mut members = vec![member(DIGESTS[0], &["id", "titulo"])];
    members[0].primary_key = Some(vec![1]);
    let plan = recipe(members, &["preserve", "Work.title"]);
    assert!(matches!(
        run(&plan, &[table("id,title\n1,A")]),
        Err(RehearsalError::Header { member: 1 })
    ));
    assert!(matches!(
        run(&plan, &[table("id,titulo\n1,A\n2")]),
        Err(RehearsalError::Table { member: 1, row: 3 })
    ));
    let rows = table("id,titulo\n1,A\n2,B\n3,C");
    let small = rehearse_with(
        &plan,
        |_| Ok::<_, ()>(rows.iter().cloned().map(Ok::<_, ()>)),
        2,
    );
    assert!(matches!(small, Err(RehearsalError::Budget)));
    assert!(matches!(
        run(&plan, &[]),
        Err(RehearsalError::Table { member: 1, row: 1 })
    ));
}

#[test]
fn a_preserved_column_of_personal_data_is_named_and_blocks_the_recipe() {
    // Fictional contacts; 529.982.247-25 is a CPF with valid check digits.
    let rows = table(
        "contato,titulo,cpf,notas\n\
         ana@example.org,Dom Casmurro,529.982.247-25,(11) 98765-4321\n\
         s/n,Iracema,52998224725,primeira edição\n\
         bia@example.org,O Guarani,,\n\
         ,Senhora,111.111.111-11,+55 21 3456-7890",
    );
    let mut members = vec![member(DIGESTS[0], &["contato", "titulo", "cpf", "notas"])];
    members[0].columns[0].null = vec!["s/n".to_owned()];
    let plan = recipe(members, &["preserve", "Work.title", "preserve", "preserve"]);
    let report = run(&plan, &[rows]).unwrap();
    // contato: 2 of 2 non-blank cells (the null token is blank); cpf: 2 of 3;
    // notas: 2 of 3, all phones. Each is past half.
    let named: Vec<(usize, &str)> = report
        .personal
        .iter()
        .map(|column| (column.position, column.header.as_str()))
        .collect();
    assert_eq!(named, [(1, "contato"), (3, "cpf"), (4, "notas")]);
    assert_eq!((report.valid, report.invalid), (4, 0));
    assert!(!report.offerable());
    let json = serde_json::to_string(&report).unwrap();
    for value in ["ana@example.org", "529.982.247-25", "98765-4321"] {
        assert!(!json.contains(value), "{value}");
    }
}

/// Changing a refused column to `ignore` makes the recipe offerable again
/// (import-recipe.md, Keeping preserved cells and lineage, point 6).
#[test]
fn an_ignored_column_of_personal_data_is_not_read_as_kept() {
    let rows = || {
        table(
            "contato,titulo\n\
             ana@example.org,Dom Casmurro\n\
             bia@example.org,Iracema",
        )
    };
    let members = || vec![member(DIGESTS[0], &["contato", "titulo"])];
    let kept = run(&recipe(members(), &["preserve", "Work.title"]), &[rows()]).unwrap();
    assert!(!kept.offerable());
    let ignored = run(&recipe(members(), &["ignore", "Work.title"]), &[rows()]).unwrap();
    assert!(ignored.personal.is_empty(), "{:?}", ignored.personal);
    assert_eq!((ignored.valid, ignored.invalid), (2, 0));
    assert!(ignored.offerable());
}

#[test]
fn identifiers_and_half_personal_columns_are_kept() {
    // Valid ISBN-13, ISBN-10 and ISSN written with a phone's leading +.
    let rows = table(
        "isbn,titulo,contato\n\
         +9780306406157,Dom Casmurro,ana@example.org\n\
         +0306406152,Iracema,sem contato\n\
         (0378) 5955,O Guarani,\n\
         +978-85-359-0277-8,Senhora,",
    );
    let plan = recipe(
        vec![member(DIGESTS[0], &["isbn", "titulo", "contato"])],
        &["preserve", "Work.title", "preserve"],
    );
    let report = run(&plan, &[rows]).unwrap();
    assert!(report.personal.is_empty(), "{:?}", report.personal);
    assert!(report.offerable());
}
