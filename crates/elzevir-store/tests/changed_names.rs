// SPDX-License-Identifier: GPL-3.0-or-later
//! A corrected name on the other side of the authority, and the old form that comes back
//! (docs/specs/catalog/authorities.md, items 46a and 46b). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_duplicates::GroupReason;
use elzevir_app::authority_impact::ImpactScope;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogCommand, CatalogRefusal, SubjectUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const OLD: &str = "Prado, L.";
const NEW: &str = "Prado, Livia, 1940-";

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// Imports a book of `title` with the other `fields`.
fn import(store: &ElzevirStore, title: &str, fields: Vec<Field>) {
    let mut all = vec![field(*b"245", *b"00", &[(b'a', title)])];
    all.extend(fields);
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: all,
    };
    let mut file = Vec::new();
    record.write_iso2709(&mut file).unwrap();
    let options = ImportOptions {
        origin: Some("ficticia".to_owned()),
        ..ImportOptions::default()
    };
    let report = import_marc21(file.as_slice(), store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

fn by(name: &str) -> Vec<Field> {
    vec![field(*b"100", *b"1 ", &[(b'a', name)])]
}

fn rows(store: &ElzevirStore, sql: &str) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            c.prepare(sql)?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()
        })
        .unwrap()
}

fn agents(store: &ElzevirStore) -> Vec<String> {
    rows(store, "SELECT heading FROM agents ORDER BY id")
}

fn subjects(store: &ElzevirStore) -> Vec<String> {
    rows(store, "SELECT heading FROM subjects ORDER BY id")
}

fn id(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

fn correct_agent(
    store: &ElzevirStore,
    agent: i64,
    heading: &str,
    same_name: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let version = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT row_version FROM agents WHERE id = ?1",
                [agent],
                |row| row.get(0),
            )
        })
        .unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateAgent(
            Box::new(AgentUpdate {
                agent: AgentId(agent),
                row_version: version,
                works: None,
                changes: vec![
                    AgentChange::Heading(heading.to_owned()),
                    AgentChange::SameName(same_name),
                ],
            }),
        )))
        .unwrap()
        .wait()
        .map(drop)
}

/// The books of the name: one by her, one about her, one about her work, and one about
/// somebody whose name begins the same.
fn library(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = open(dir);
    import(&store, "Contos", by(OLD));
    for (title, subdivision) in [("Uma vida", None), ("Leituras", Some("Critica"))] {
        let mut subfields = vec![(b'a', OLD)];
        subfields.extend(subdivision.map(|text| (b'x', text)));
        import(&store, title, vec![field(*b"600", *b"14", &subfields)]);
    }
    import(
        &store,
        "Outra",
        vec![field(*b"600", *b"14", &[(b'a', "Prado, L. M.")])],
    );
    store
}

#[test]
fn correcting_an_author_reaches_the_same_name_as_subject_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let agent = id(&store, "SELECT id FROM agents");
    let impact = |scope| {
        store
            .impact(LinkedAuthority::Agent(AgentId(agent)), scope)
            .unwrap()
            .unwrap()
    };
    let read = impact(ImpactScope::Correction);
    assert_eq!((read.works, read.same_name), (1, 2));
    assert_eq!(impact(ImpactScope::Merge).same_name, 0);
    let versions = "SELECT sum(row_version) FROM works";
    let before = id(&store, versions);

    correct_agent(&store, agent, NEW, true).unwrap();
    assert_eq!(agents(&store), [NEW]);
    assert_eq!(
        subjects(&store),
        [
            NEW.to_owned(),
            format!("{NEW} -- Critica"),
            "Prado, L. M.".to_owned()
        ]
    );
    // The three books are read again, and the fourth is not.
    assert_eq!(id(&store, versions), before + 3);
    // The old forms stay searchable on both sides.
    assert_eq!(rows(&store, "SELECT heading FROM agent_variants"), [OLD]);
    assert_eq!(
        rows(&store, "SELECT heading FROM subject_variants ORDER BY 1"),
        [OLD.to_owned(), format!("{OLD} -- Critica")]
    );
    assert_eq!(impact(ImpactScope::Correction).same_name, 2);
}

#[test]
fn a_correction_nobody_extended_leaves_the_other_side_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let agent = id(&store, "SELECT id FROM agents");
    correct_agent(&store, agent, NEW, false).unwrap();
    assert_eq!(subjects(&store)[0], OLD);
}

#[test]
fn correcting_a_subject_reaches_its_subdivisions_and_the_author() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    // The one with a subdivision: only the name changes, and it changes everywhere.
    let subject = id(
        &store,
        "SELECT id FROM subjects WHERE heading LIKE '%Critica'",
    );
    let correct = |heading: String| {
        let version = id(
            &store,
            "SELECT row_version FROM subjects WHERE heading LIKE '%Critica%'",
        );
        store
            .submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
                Box::new(SubjectUpdate {
                    subject: SubjectId(subject),
                    row_version: version,
                    works: None,
                    changes: vec![AgentChange::Heading(heading), AgentChange::SameName(true)],
                }),
            )))
            .unwrap()
            .wait()
            .unwrap();
    };
    correct(format!("{NEW} -- Critica"));
    assert_eq!(agents(&store), [NEW]);
    assert_eq!(subjects(&store)[0], NEW);
    // A change of the subdivision only is no change of the name.
    correct(format!("{NEW} -- Critica e interpretacao"));
    assert_eq!(agents(&store), [NEW]);
    assert_eq!(
        rows(&store, "SELECT heading FROM agent_variants"),
        [OLD],
        "the name was corrected once"
    );
}

#[test]
fn another_subject_of_the_new_name_stops_the_whole_correction() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    import(
        &store,
        "Biografia",
        vec![field(*b"600", *b"14", &[(b'a', NEW)])],
    );
    let agent = id(&store, "SELECT id FROM agents");
    let refused = correct_agent(&store, agent, NEW, true).unwrap_err();
    assert!(
        matches!(
            refused,
            CommandFailed::Rejected(WriteRefusal::Catalog(
                CatalogRefusal::SubjectHeadingTaken { .. }
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(agents(&store), [OLD]);
}

#[test]
fn an_old_form_that_comes_back_is_the_authority_that_had_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let agent = id(&store, "SELECT id FROM agents");
    correct_agent(&store, agent, NEW, true).unwrap();
    import(&store, "Mais contos", by(OLD));
    import(
        &store,
        "Outra vida",
        vec![field(*b"600", *b"14", &[(b'a', OLD)])],
    );
    assert_eq!(agents(&store), [NEW]);
    assert_eq!(subjects(&store).len(), 3);
    // An organization of the same words is another authority.
    import(&store, "Atas", vec![field(*b"110", *b"2 ", &[(b'a', OLD)])]);
    assert_eq!(agents(&store), [NEW, OLD]);
}

#[test]
fn an_old_form_of_two_or_in_use_names_nobody_and_shows_among_the_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    import(&store, "Contos", by(OLD));
    import(&store, "Cartas", by("Prado, Lucas"));
    let first = id(&store, "SELECT min(id) FROM agents");
    correct_agent(&store, first, NEW, false).unwrap();
    // The second one was once written the same way.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO agent_variants (agent_id, position, heading)
             SELECT max(id), 0, ?1 FROM agents",
            [OLD],
        )
        .unwrap();
    import(&store, "Poemas", by(OLD));
    assert_eq!(agents(&store), [NEW, "Prado, Lucas", OLD]);
    // Now it is a name in use, whoever else has it as an old form.
    import(&store, "Ensaios", by(OLD));
    assert_eq!(agents(&store).len(), 3);
    let groups = store.duplicate_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].members.len(), 3);
    assert_eq!(
        groups[0].reasons,
        [GroupReason::VariantForm(OLD.to_owned())]
    );
}
