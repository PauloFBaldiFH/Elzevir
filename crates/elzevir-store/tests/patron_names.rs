// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of the words staff find a patron by, through the real store
//! (docs/specs/circulation/patrons.md, item 52; evolution roadmap item W2-08), with
//! fictional patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_fields::{
    ExtraValue, FieldChange, FieldKind, FieldOption, PatronExtra, PatronFieldSpec,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronQuery,
    PatronUpdate, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronFieldId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: PatronCommand) -> PatronOutput {
    match store.submit(WriteCommand::Patrons(command)).unwrap().wait() {
        Ok(WriteOutput::Patrons(output)) => output,
        other => panic!("unexpected {other:?}"),
    }
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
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
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let PatronOutput::CategoryChanged(Some(category)) = submit(
            &store,
            PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            }),
        ) else {
            panic!("no category");
        };
        Self {
            dir,
            store,
            branch,
            category,
        }
    }

    fn fields(&self, cardnumber: &str, surname: &str, first_name: &str) -> PatronFields {
        PatronFields {
            preferred_name: None,
            second_email: None,
            cardnumber: cardnumber.to_owned(),
            surname: surname.to_owned(),
            first_name: Some(first_name.to_owned()),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 5),
            expires: None,
            staff_note: None,
            external_id: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn add(&self, fields: PatronFields) -> PatronId {
        let PatronOutput::Added(patron) = submit(&self.store, PatronCommand::Add(Box::new(fields)))
        else {
            panic!("no patron");
        };
        patron
    }

    fn change_field(&self, change: FieldChange) -> Option<PatronFieldId> {
        let PatronOutput::FieldChanged(field) =
            submit(&self.store, PatronCommand::ChangeField(Box::new(change)))
        else {
            panic!("no field");
        };
        field
    }

    /// What the index holds, after checking that it is what the patrons have now.
    fn index(&self) -> Vec<(i64, String, String)> {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let rows = |sql: &str| {
            connection
                .prepare(sql)
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
                .collect::<Result<Vec<(i64, String, String)>, _>>()
                .unwrap()
        };
        let held = rows("SELECT rowid, name, fields FROM patron_names ORDER BY rowid");
        assert_eq!(
            held,
            rows("SELECT patron_id, name, fields FROM patron_name_words ORDER BY patron_id")
        );
        // The words themselves, and not only the text kept beside them.
        connection
            .execute(
                "INSERT INTO patron_names (patron_names) VALUES ('integrity-check')",
                [],
            )
            .unwrap();
        held
    }

    fn found(&self, words: &str) -> Vec<i64> {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .prepare("SELECT rowid FROM patron_names WHERE patron_names MATCH ?1 ORDER BY rowid")
            .unwrap()
            .query_map([words], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn list(labels: &[(Option<elzevir_domain::patron::PatronFieldOptionId>, &str)]) -> FieldKind {
    FieldKind::List(
        labels
            .iter()
            .map(|(id, label)| FieldOption {
                id: *id,
                label: (*label).to_owned(),
            })
            .collect(),
    )
}

fn spec(kind: FieldKind, searchable: bool) -> PatronFieldSpec {
    PatronFieldSpec {
        purpose: None,
        name: "Turma".to_owned(),
        kind,
        repeatable: true,
        unique: false,
        required: false,
        categories: Vec::new(),
        opac_shown: false,
        searchable,
        printed_on_cards: false,
    }
}

#[test]
fn the_index_follows_every_change_of_a_name() {
    let library = Library::open();
    let joao = library.add(library.fields("0001", "Modelo", "João"));
    let joaquim = library.add(library.fields("0002", "Modêlo da Silva", "Joaquim"));
    assert_eq!(library.index().len(), 2);
    assert_eq!(library.found("modelo"), [joao.0, joaquim.0]);

    let stored = library.store.patron(joao).unwrap().unwrap();
    let mut fields = library.fields("0001", "Exemplo", "João");
    fields.expires = stored.fields.expires;
    submit(
        &library.store,
        PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            patron: joao,
            row_version: stored.row_version,
            fields,
        })),
    );
    library.index();
    assert_eq!(library.found("modelo"), [joaquim.0]);
    assert_eq!(library.found("exemplo"), [joao.0]);

    // A merged duplicate leaves the index with its record.
    submit(
        &library.store,
        PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: joao,
            cardnumber: "0002".to_owned(),
            today: date(2026, 12, 21),
        }),
    );
    assert_eq!(library.index().len(), 1);
    assert!(library.found("modelo").is_empty());
}

#[test]
fn the_index_follows_the_searchable_fields() {
    let library = Library::open();
    let field = library
        .change_field(FieldChange::Create(spec(
            list(&[(None, "Açaí"), (None, "Beta")]),
            true,
        )))
        .unwrap();
    let options = || -> Vec<_> {
        let line = library.store.fields().unwrap().pop().unwrap();
        let FieldKind::List(options) = line.spec.kind else {
            panic!("not a list");
        };
        options
            .into_iter()
            .map(|option| option.id.unwrap())
            .collect()
    };
    let ids = options();
    let (first, second) = (*ids.first().unwrap(), *ids.last().unwrap());
    let mut fields = library.fields("0001", "Modelo", "Ana");
    fields.extra = vec![PatronExtra {
        field,
        value: ExtraValue::Option(first),
    }];
    let ana = library.add(fields);
    library.add(library.fields("0002", "Modelo", "Bia"));
    library.index();
    assert_eq!(library.found("acai"), [ana.0]);

    // A renamed option, and then a field staff no longer search by, and search by again.
    let renamed = list(&[(Some(first), "Turma C"), (Some(second), "Beta")]);
    for (searchable, matches) in [(true, 1), (false, 0), (true, 1)] {
        library.change_field(FieldChange::Update {
            uncover: false,
            field,
            spec: spec(renamed.clone(), searchable),
        });
        library.index();
        assert!(library.found("acai").is_empty());
        assert_eq!(library.found("turma").len(), matches, "{searchable}");
    }
}

#[test]
fn an_anonymized_patron_leaves_no_word_in_the_database() {
    let library = Library::open();
    let gone = library.add(library.fields("0001", "Quintanilha", "Zebedeu"));
    library.add(library.fields("0002", "Quintal", "Zeferino"));
    submit(&library.store, PatronCommand::Anonymize(gone));
    assert_eq!(library.index().len(), 1);
    assert!(library.found("quintanilha").is_empty());
    // Not even in the pages of the index, where a removed entry would wait for a merge.
    let connection = Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let blocks: Vec<Vec<u8>> = connection
        .prepare("SELECT block FROM patron_names_data")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for word in ["quintan", "zebedeu"] {
        assert!(
            !blocks.iter().any(|block| block
                .windows(word.len())
                .any(|part| part == word.as_bytes())),
            "{word}"
        );
    }
}

#[test]
fn a_database_from_before_the_index_has_its_patrons_indexed_when_it_opens() {
    let mut library = Library::open();
    let ana = library.add(library.fields("0001", "Modelo", "Ana"));
    let gone = library.add(library.fields("0002", "Modelo", "Bia"));
    submit(&library.store, PatronCommand::Anonymize(gone));
    let connection = Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    library.store.shutdown().unwrap();
    let rewind = include_str!("data/rewind_import.sql");
    // Back to before the index, whatever number its migration has and what came after it.
    let end = rewind.find("DROP TABLE IF EXISTS patron_names;").unwrap();
    let undone = rewind.get(..end).unwrap();
    let version: i64 = undone
        .rsplit("-- Undo migration ")
        .next()
        .and_then(|header| header.split(' ').next())
        .unwrap()
        .parse()
        .unwrap();
    connection.execute_batch(undone).unwrap();
    connection.execute_batch("DROP TABLE patron_names").unwrap();
    connection
        .pragma_update(None, "user_version", version - 1)
        .unwrap();
    drop(connection);
    library.store = open(&library.dir);
    assert_eq!(
        library.index(),
        [(ana.0, "Modelo Ana".to_owned(), String::new())]
    );
}

#[test]
fn a_name_is_found_by_the_beginning_of_its_words_whatever_the_accents() {
    let library = Library::open();
    // Two near namesakes: the desk must see both to choose (item 52).
    library.add(library.fields("1", "Modelo", "João Pedro"));
    library.add(library.fields("2", "Modelo da Silva", "Joao"));
    library.add(library.fields("3", "Araújo", "Conceição"));
    library.add(library.fields("4", "O'Neill-Sá", "Íris"));
    let found = |typed: &str| -> Vec<String> {
        let page = library
            .store
            .search_page(
                elzevir_app::staff::StaffId(0),
                &PatronQuery::parse(typed).unwrap(),
                0,
            )
            .unwrap();
        assert_eq!(page.total, page.rows.len() as u64);
        page.rows.into_iter().map(|row| row.cardnumber).collect()
    };
    for typed in [
        "joão modelo",
        "joao modelo",
        "MODELO JOÃO",
        "mod jo",
        "Modelo, João",
    ] {
        assert_eq!(found(typed), ["1", "2"], "{typed}");
    }
    assert_eq!(found("joão silva"), ["2"]);
    assert_eq!(found("pedro modelo"), ["1"]);
    assert_eq!(found("ARAUJO conceicao"), ["3"]);
    assert_eq!(found("araújo"), ["3"]);
    assert_eq!(found("o'neill"), ["4"]);
    assert_eq!(found("neill-sa iris"), ["4"]);
    // Every word counts: one that nobody has leaves nobody.
    assert!(found("joão ausente").is_empty());
    // No word begins so: the text inside a word still finds.
    assert_eq!(found("odelo"), ["1", "2"]);
}

#[test]
fn what_is_typed_is_never_read_as_a_command_of_the_index() {
    let library = Library::open();
    library.add(library.fields("1", "Near \"Or\" Not", "Ana"));
    let found = |typed: &str| {
        library
            .store
            .search(
                elzevir_app::staff::StaffId(0),
                &PatronQuery::parse(typed).unwrap(),
            )
            .unwrap()
            .len()
    };
    assert_eq!(found("near or"), 1);
    assert_eq!(found("\"or\" ana"), 1);
    assert_eq!(found("NOT"), 1);
    for typed in [
        "\"",
        "\"\"\"",
        "*",
        "a*b",
        "name:ana",
        "-ana",
        "^ana",
        "(ana",
        "NEAR(",
        "ana\0near",
        "%",
        "%%",
        "--",
        "a",
        "'",
    ] {
        found(typed);
    }
    assert_eq!(found("ana\0near"), 1);
    assert_eq!(found("--"), 0);
    assert_eq!(found("%%"), 0);
    // A text of any length is answered.
    assert_eq!(found(&"near ".repeat(20_000)), 1);
    assert_eq!(found(&"z".repeat(100_000)), 0);
}

#[test]
fn a_common_name_shows_every_patron_in_pages_with_the_total() {
    let library = Library::open();
    for number in 1..=61 {
        library.add(library.fields(
            &format!("C{number:02}"),
            "Conceição",
            &format!("N {number:02}"),
        ));
    }
    let query = PatronQuery::parse("conceicao").unwrap();
    let page = |offset| {
        let page = library
            .store
            .search_page(elzevir_app::staff::StaffId(0), &query, offset)
            .unwrap();
        let first = page.rows.first().map(|row| row.cardnumber.clone());
        (page.total, page.rows.len(), first)
    };
    assert_eq!(page(0), (61, 50, Some("C01".to_owned())));
    assert_eq!(page(50), (61, 11, Some("C51".to_owned())));
    assert_eq!(page(100), (61, 0, None));
}

/// Patrons are suggested by the beginnings of their names alone, in order, up to the limit
/// (bar-suggestions.md, item 17).
#[test]
fn the_suggestions_come_from_the_names_alone() {
    let library = Library::open();
    let field = library
        .change_field(FieldChange::Create(spec(FieldKind::TEXT, true)))
        .unwrap();
    let mut other = library.fields("0003", "Outra", "Pessoa");
    other.extra = vec![PatronExtra {
        field,
        value: ExtraValue::Text("Modelar".to_owned()),
    }];
    library.add(other);
    let mut called = library.fields("0002", "Modêlo", "Joana");
    called.preferred_name = Some("Íris".to_owned());
    library.add(called);
    library.add(library.fields("0001", "Modelo", "João"));
    let suggested = |text: &str, limit: usize| -> Vec<(String, Option<String>)> {
        let found = library
            .store
            .suggest(elzevir_app::staff::StaffId(0), text, limit)
            .unwrap();
        found
            .into_iter()
            .map(|patron| (patron.cardnumber, patron.first_name))
            .collect()
    };
    let (joao, iris) = (
        ("0001".to_owned(), Some("João".to_owned())),
        ("0002".to_owned(), Some("Íris".to_owned())),
    );
    // "Modêlo" and "Modelo" are one surname, so the first name decides
    // (docs/specs/interface/names.md, item 1).
    assert_eq!(suggested("mode", 10), [iris.clone(), joao.clone()]);
    assert_eq!(suggested("mode", 1), std::slice::from_ref(&iris));
    assert_eq!(suggested("jo mod", 10).len(), 2);
    assert_eq!(suggested("iris", 10), [iris]);
    // The middle of a word, a card number, and the language of the index find nobody.
    for text in [
        "odelo",
        "0001",
        "",
        "  ",
        "\u{0}",
        "fields : mode",
        "mode OR outra",
        "\"",
        "*)",
    ] {
        assert!(suggested(text, 10).is_empty(), "{text}");
    }
    let only = library
        .store
        .suggest(elzevir_app::staff::StaffId(0), "mode", 10)
        .unwrap();
    assert_eq!(only[0].category_name, "Adulto");
    assert_eq!(only[0].branch_name, None);
    library
        .store
        .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Anexo".to_owned(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let two = library
        .store
        .suggest(elzevir_app::staff::StaffId(0), "mode", 10)
        .unwrap();
    assert_eq!(two[0].branch_name.as_deref(), Some("Central"));
}
