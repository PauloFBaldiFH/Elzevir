// SPDX-License-Identifier: GPL-3.0-or-later
//! A proposed patron recipe picks the patron member and its key, and takes
//! patron targets from the header thesaurus and the CPF and e-mail
//! detectors (spec `import-recipe.md`, "Writing patrons", point 13). Every
//! patron here is fictional.

use elzevir_app::import::{
    recipe::{
        Engine, Reader, RecipeError, Status,
        convert::Staged,
        patrons::{Choice, Document},
        propose::PrimaryCandidate,
        propose_patrons::{Evidence, PatronProposalError, Proposed, propose_patrons},
    },
    thesaurus,
};

/// The target of a column nobody decided yet.
const PENDING: &str = "pending";

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn staged<'a>(digest: &'a str, table: &'a Table) -> Staged<'a> {
    Staged {
        sha256: digest,
        reader: Reader::Csv,
        header: table.first().map_or(&[], Vec::as_slice),
    }
}

/// Opens member `n` of `tables`, header first.
fn opener(
    tables: &[Table],
) -> impl FnMut(usize) -> Result<std::vec::IntoIter<Result<Vec<String>, ()>>, ()> + '_ {
    |n| {
        tables
            .get(n - 1)
            .map(|t| t.iter().cloned().map(Ok).collect::<Vec<_>>().into_iter())
            .ok_or(())
    }
}

/// Fictional readers: a key, a second card column, names, CPFs and e-mail
/// addresses under headers the thesaurus does not know, and a wholly blank row.
const READERS: &str = "Matrícula,Cartão,Nome completo,Documento,Contato,tipo\n\
001,C-100,Lima Ficticia,111.444.777-35,lima@exemplo.invalid,A\n\
002,C-101,Souza Inventada,123.456.789-09,souza@exemplo.invalid,A\n\
,,,,,\n\
003,C-102,Prado Exemplo,987.654.321-00,,I\n";

#[test]
fn a_patron_set_gets_a_version_4_draft_with_its_key_and_proposed_targets() {
    let tables = [table(READERS)];
    let proposal = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap();
    let recipe = &proposal.recipe;
    assert_eq!(recipe.version, 4);
    assert_eq!(recipe.engine, Engine::current());
    assert_eq!(recipe.engine.thesaurus, thesaurus::VERSION);
    assert_eq!(recipe.status(), Status::Draft);
    let patrons = &recipe.mapping.patrons;
    assert_eq!(patrons.member, 1);
    assert_eq!(recipe.source.members[0].primary_key, Some(vec![1]));
    // Every column filled and unique on every row with data is offered.
    let offered: Vec<_> = proposal
        .primary_candidates
        .iter()
        .map(|c| (c.member, c.columns.clone()))
        .collect();
    assert_eq!(
        offered,
        [(1, vec![1]), (1, vec![2]), (1, vec![3]), (1, vec![4])]
    );
    let targets: Vec<_> = patrons.columns.iter().map(|d| d.target.as_str()).collect();
    // "Cartão" also names the card number, which "Matrícula" took first.
    assert_eq!(
        targets,
        ["cardnumber", PENDING, "surname", "cpf", "email", PENDING]
    );
    assert_eq!(
        proposal.proposed,
        [
            Proposed {
                position: 1,
                target: "cardnumber",
                evidence: Evidence::Header
            },
            Proposed {
                position: 3,
                target: "surname",
                evidence: Evidence::Header
            },
            Proposed {
                position: 4,
                target: "cpf",
                evidence: Evidence::Cpf
            },
            Proposed {
                position: 5,
                target: "email",
                evidence: Evidence::Email
            },
        ]
    );
    assert!(matches!(patrons.branch, Choice::Pending(_)));
    assert!(matches!(patrons.category, Choice::Pending(_)));
    assert_eq!(patrons.agency, None);
    assert_eq!(patrons.enrolled, None);
    // The draft is a recipe the parser takes back as it is.
    let bytes = recipe.canonical().unwrap();
    let Document::Patrons(parsed) = Document::parse(&bytes).unwrap() else {
        panic!("a patron draft parses as a patron recipe");
    };
    assert_eq!(&parsed, recipe);
}

#[test]
fn the_first_member_with_a_key_is_the_patron_member() {
    let tables = [
        table("tipo,descricao\nA,Adulto\nA,Adulto\n"),
        table("codigo,nome\nX1,Lima Ficticia\nX2,Souza Inventada\n"),
    ];
    let staged = [staged(A, &tables[0]), staged(B, &tables[1])];
    let proposal = propose_patrons(&staged, opener(&tables)).unwrap();
    let recipe = &proposal.recipe;
    assert_eq!(recipe.mapping.patrons.member, 2);
    assert_eq!(recipe.source.members.len(), 2);
    assert_eq!(recipe.source.members[0].primary_key, None);
    assert_eq!(recipe.source.members[1].primary_key, Some(vec![1]));
    let targets: Vec<_> = recipe
        .mapping
        .patrons
        .columns
        .iter()
        .map(|d| d.target.as_str())
        .collect();
    assert_eq!(targets, [PENDING, "surname"]);
}

#[test]
fn a_repeat_or_a_blank_in_a_row_with_data_rules_a_column_out() {
    let tables = [table("id,nome,nota\n1,Lima,x\n2,Souza,\n1,Prado,y\n")];
    let proposal = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap();
    assert_eq!(
        proposal.primary_candidates,
        [PrimaryCandidate {
            member: 1,
            columns: vec![2]
        }]
    );
    assert_eq!(proposal.recipe.source.members[0].primary_key, Some(vec![2]));
}

#[test]
fn a_set_without_a_key_is_refused() {
    let tables = [table("id,nota\n1,x\n1,\n")];
    let error = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap_err();
    assert!(matches!(error, PatronProposalError::NoKey), "{error:?}");
}

#[test]
fn a_changed_header_or_a_ragged_row_is_refused() {
    let tables = [table("id,nome\n1,Lima\n")];
    let other = table("id,name\n");
    let error = propose_patrons(&[staged(A, &other)], opener(&tables)).unwrap_err();
    assert!(
        matches!(error, PatronProposalError::Header { member: 1 }),
        "{error:?}"
    );
    let tables = [table("id,nome\n1,Lima\n2\n")];
    let error = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap_err();
    assert!(
        matches!(error, PatronProposalError::Table { member: 1, row: 3 }),
        "{error:?}"
    );
}

#[test]
fn half_of_the_cells_is_not_enough_for_a_detector() {
    let tables = [table(
        "id,doc,contato\n1,111.444.777-35,lima@exemplo.invalid\n2,x,y\n",
    )];
    let proposal = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap();
    let targets: Vec<_> = proposal
        .recipe
        .mapping
        .patrons
        .columns
        .iter()
        .map(|d| d.target.as_str())
        .collect();
    assert_eq!(targets, [PENDING, PENDING, PENDING]);
    assert!(proposal.proposed.is_empty());
}

#[test]
fn another_offered_key_can_be_kept() {
    let tables = [table(READERS)];
    let mut proposal = propose_patrons(&[staged(A, &tables[0])], opener(&tables)).unwrap();
    let card = PrimaryCandidate {
        member: 1,
        columns: vec![2],
    };
    proposal.keep_primary(&card).unwrap();
    assert_eq!(proposal.recipe.source.members[0].primary_key, Some(vec![2]));
    let unoffered = PrimaryCandidate {
        member: 1,
        columns: vec![6],
    };
    assert!(matches!(
        proposal.keep_primary(&unoffered),
        Err(RecipeError::Key { member: 1, .. })
    ));
    assert_eq!(proposal.recipe.source.members[0].primary_key, Some(vec![2]));
}
