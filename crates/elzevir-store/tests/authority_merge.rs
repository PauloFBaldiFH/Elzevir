// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_authorities` on the real store (docs/specs/catalog/authority-merge.md,
//! items 1 to 12 and edge cases 1, 2 and 4). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, NewContribution,
    NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::history::{Change, HistoryReader, Part, entry};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::suggestions::AuthoritySuggestions;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, InstanceId, SubjectId, SubjectKind, WorkId,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Limits, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(WriteCommand::Catalog(command)).unwrap().wait()
}

fn link(value: &str) -> AuthorityLink {
    AuthorityLink {
        kind: AuthorityLinkKind::RealWorldObject,
        value: value.to_owned(),
    }
}

fn person(heading: &str, role: &str, primary: bool, links: &[&str]) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some(role.to_owned()),
        role_term: None,
        primary,
        name_parts: Vec::new(),
        identifiers: links.iter().map(|value| link(value)).collect(),
        authority: None,
    }
}

fn topic(heading: &str, links: &[&str]) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: Some("lcsh".to_owned()),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: links.iter().map(|value| link(value)).collect(),
        authority: None,
    }
}

fn add(
    store: &ElzevirStore,
    title: &str,
    contributions: Vec<NewContribution>,
    subjects: Vec<NewSubject>,
) -> (WorkId, InstanceId) {
    let record = NewRecord {
        work_title: title.to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions,
        subjects,
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    match submit(store, CatalogCommand::AddRecord(Box::new(record))) {
        Ok(WriteOutput::Catalog(CatalogOutput::Record { work, instance, .. })) => (work, instance),
        other => panic!("{other:?}"),
    }
}

fn number(store: &ElzevirStore, sql: &str, id: i64) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [id], |row| row.get(0)))
        .unwrap()
}

fn texts(store: &ElzevirStore, sql: &str, id: i64) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(sql)?;
            statement.query_map([id], |row| row.get(0))?.collect()
        })
        .unwrap()
}

fn agent(store: &ElzevirStore, heading: &str) -> AgentId {
    AgentId(
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM agents WHERE heading = ?1",
                    [heading],
                    |row| row.get(0),
                )
            })
            .unwrap(),
    )
}

fn subject(store: &ElzevirStore, heading: &str) -> SubjectId {
    SubjectId(
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM subjects WHERE heading = ?1",
                    [heading],
                    |row| row.get(0),
                )
            })
            .unwrap(),
    )
}

/// The contributions of `work`, in order: heading, role and main-entry mark.
fn contributions(store: &ElzevirStore, work: WorkId) -> Vec<(String, String, bool)> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT a.heading, t.code, c.is_primary FROM contributions c
                 JOIN agents a ON a.id = c.agent_id JOIN terms t ON t.id = c.role
                 WHERE c.work_id = ?1 ORDER BY c.position",
            )?;
            statement
                .query_map([work.0], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect()
        })
        .unwrap()
}

fn subjects(store: &ElzevirStore, work: WorkId) -> Vec<String> {
    texts(
        store,
        "SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
         WHERE w.work_id = ?1 ORDER BY w.position",
        work.0,
    )
}

fn agent_version(store: &ElzevirStore, id: AgentId) -> i64 {
    number(store, "SELECT row_version FROM agents WHERE id = ?1", id.0)
}

fn subject_version(store: &ElzevirStore, id: SubjectId) -> i64 {
    number(
        store,
        "SELECT row_version FROM subjects WHERE id = ?1",
        id.0,
    )
}

fn agents(from: AgentId, into: AgentId, store: &ElzevirStore) -> AuthorityMerge {
    AuthorityMerge {
        pair: MergedPair::Agents { from, into },
        from_version: agent_version(store, from),
        into_version: agent_version(store, into),
    }
}

fn subjects_pair(from: SubjectId, into: SubjectId, store: &ElzevirStore) -> AuthorityMerge {
    AuthorityMerge {
        pair: MergedPair::Subjects { from, into },
        from_version: subject_version(store, from),
        into_version: subject_version(store, into),
    }
}

fn merge(
    store: &ElzevirStore,
    merge: AuthorityMerge,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    submit(store, CatalogCommand::MergeAuthorities(Box::new(merge)))
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

/// An independent authority record naming `subject` (and `agent`), written as the
/// authority import would (universal-import-v4.md): only the columns the merge reads.
fn give_record(dir: &tempfile::TempDir, external: &str, subject: i64, agent: Option<i64>) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    connection
        .execute(
            "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                          projection, subject_version, agent_version)
             VALUES ('marc21', 'FICTIONAL', ?1, ?2, ?3, '{}', 1, 1)",
            rusqlite::params![external, subject, agent],
        )
        .unwrap();
}

fn last_change(store: &ElzevirStore, work: WorkId) -> Change {
    let history = store
        .history(
            EntityRef {
                entity: EntityKind::Work,
                id: work.0,
            },
            10,
        )
        .unwrap();
    entry(history.first().unwrap().clone()).change
}

#[test]
fn links_move_in_place_and_the_removed_heading_becomes_a_variant() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (first, first_instance) = add(
        &store,
        "Contos da vila de exemplo",
        vec![
            person("Ribeyro, Lia", "aut", true, &[]),
            person("Fontes, Caio", "ill", false, &[]),
        ],
        vec![topic("Contos", &[])],
    );
    let (_, second_instance) = add(
        &store,
        "Guia da vila",
        vec![
            person("Ribeiro, Lia, 1950-", "aut", true, &[]),
            person("Fontes, Caio", "ill", false, &[]),
        ],
        Vec::new(),
    );
    let (removed, kept) = (
        agent(&store, "Ribeyro, Lia"),
        agent(&store, "Ribeiro, Lia, 1950-"),
    );
    let kept_before = agent_version(&store, kept);
    let first_before = store.instance(first_instance).unwrap().unwrap().version;
    let second_before = store.instance(second_instance).unwrap().unwrap().version;

    let output = merge(&store, agents(removed, kept, &store)).unwrap();

    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::AuthoritiesMerged {
            kept: LinkedAuthority::Agent(kept),
            entry: number(&store, "SELECT max(seq) FROM audit_log WHERE seq > ?1", 0),
            removed: LinkedAuthority::Agent(removed),
            works: vec![first],
        })
    );
    assert_eq!(
        contributions(&store, first),
        [
            ("Ribeiro, Lia, 1950-".to_owned(), "aut".to_owned(), true),
            ("Fontes, Caio".to_owned(), "ill".to_owned(), false),
        ]
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM agents WHERE id = ?1",
            removed.0
        ),
        0,
        "the removed authority is deleted (item 7)"
    );
    assert_eq!(
        texts(
            &store,
            "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
            kept.0
        ),
        ["Ribeyro, Lia"]
    );
    assert_eq!(
        number(
            &store,
            "SELECT kept FROM authority_merges WHERE class = 'agent' AND removed = ?1",
            removed.0
        ),
        kept.0
    );
    // Versions (item 8): the kept authority, and the Instances of both Works.
    assert_eq!(agent_version(&store, kept), kept_before + 1);
    let first_view = store.instance(first_instance).unwrap().unwrap();
    assert!(first_view.version > first_before);
    assert!(store.instance(second_instance).unwrap().unwrap().version > second_before);
    assert_eq!(first_view.contributor_variants, ["Ribeyro, Lia"]);
    // Suggestions find the kept authority by its variant (item 9).
    let suggested = store.agents("Ribey", 10).unwrap();
    assert_eq!(suggested.len(), 1);
    assert_eq!(suggested[0].id, kept);
    assert_eq!(suggested[0].works, 2);
    // History (item 11).
    assert_eq!(
        last_change(&store, first),
        Change::Edited(vec![Part::Field("Contributions".to_owned())])
    );
    // A screen that read the old versions cannot merge again (item 12).
    assert!(matches!(
        refusal(merge(
            &store,
            AuthorityMerge {
                pair: MergedPair::Agents {
                    from: agent(&store, "Fontes, Caio"),
                    into: kept,
                },
                from_version: 1,
                into_version: kept_before,
            }
        )),
        CatalogRefusal::Stale { .. }
    ));
}

#[test]
fn a_work_naming_both_keeps_one_contribution_per_role_with_both_marks() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    // Edge case 1: the removed agent is the main entry, the kept one an added entry, in
    // the same role. Edge case 2: another role of the removed agent stays.
    let (work, _) = add(
        &store,
        "Cartas de exemplo",
        vec![
            person(
                "Ribeyro, Lia",
                "aut",
                true,
                &["http://example.org/fictional/1"],
            ),
            person("Fontes, Caio", "edt", false, &[]),
            person(
                "Ribeiro, Lia, 1950-",
                "aut",
                false,
                &["http://example.org/fictional/2"],
            ),
            // The same agent: its identity is its heading and its links.
            person(
                "Ribeyro, Lia",
                "ill",
                false,
                &["http://example.org/fictional/1"],
            ),
        ],
        Vec::new(),
    );
    let (removed, kept) = (
        agent(&store, "Ribeyro, Lia"),
        agent(&store, "Ribeiro, Lia, 1950-"),
    );
    let pair = MergedPair::Agents {
        from: removed,
        into: kept,
    };
    assert_eq!(
        store.named_by_both(pair).unwrap(),
        1,
        "the dialog's count (item 14)"
    );

    merge(&store, agents(removed, kept, &store)).unwrap();

    assert_eq!(
        contributions(&store, work),
        [
            ("Ribeiro, Lia, 1950-".to_owned(), "aut".to_owned(), true),
            ("Fontes, Caio".to_owned(), "edt".to_owned(), false),
            ("Ribeiro, Lia, 1950-".to_owned(), "ill".to_owned(), false),
        ]
    );
    // The contribution that stayed holds the identifiers of both (item 4).
    assert_eq!(
        texts(
            &store,
            "SELECT i.value FROM contribution_identifiers i
             JOIN contributions c ON c.work_id = i.work_id AND c.position = i.contribution
             JOIN terms t ON t.id = c.role
             WHERE i.work_id = ?1 AND t.code = 'aut' ORDER BY i.position",
            work.0
        ),
        [
            "http://example.org/fictional/1",
            "http://example.org/fictional/2"
        ]
    );
}

#[test]
fn subjects_merge_with_their_identifiers_and_chain_their_redirects() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, instance) = add(
        &store,
        "Manual de hortas",
        Vec::new(),
        vec![
            topic("Hortas", &["http://example.org/fictional/h"]),
            topic("Jardins", &[]),
            topic("Horticultura", &[]),
        ],
    );
    let (hortas, horticultura) = (subject(&store, "Hortas"), subject(&store, "Horticultura"));

    merge(&store, subjects_pair(hortas, horticultura, &store)).unwrap();

    // The entry with the lower position stays, now naming the kept subject.
    assert_eq!(subjects(&store, work), ["Horticultura", "Jardins"]);
    assert_eq!(
        texts(
            &store,
            "SELECT value FROM subject_identifiers WHERE work_id = ?1",
            work.0
        ),
        ["http://example.org/fictional/h"]
    );

    // Edge case 4: Horticultura into Cultivo; both redirects lead to Cultivo.
    let (other, _) = add(
        &store,
        "Cultivo em casa",
        Vec::new(),
        vec![topic("Cultivo", &[])],
    );
    let cultivo = subject(&store, "Cultivo");
    merge(&store, subjects_pair(horticultura, cultivo, &store)).unwrap();

    assert_eq!(subjects(&store, work), ["Cultivo", "Jardins"]);
    assert_eq!(subjects(&store, other), ["Cultivo"]);
    assert_eq!(
        texts(
            &store,
            "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
            cultivo.0
        ),
        ["Horticultura", "Hortas"]
    );
    for removed in [hortas, horticultura] {
        assert_eq!(
            number(
                &store,
                "SELECT kept FROM authority_merges WHERE class = 'subject' AND removed = ?1",
                removed.0
            ),
            cultivo.0
        );
    }
    for removed in [hortas, horticultura] {
        assert_eq!(
            store
                .merged_into(LinkedAuthority::Subject(removed))
                .unwrap(),
            Some(LinkedAuthority::Subject(cultivo))
        );
    }
    assert_eq!(
        store
            .merged_into(LinkedAuthority::Subject(cultivo))
            .unwrap(),
        None
    );
    let view = store.instance(instance).unwrap().unwrap();
    assert_eq!(view.subject_variants, ["Horticultura", "Hortas"]);
    let suggested = store.subjects("hortas", 10).unwrap();
    assert_eq!(suggested.len(), 1);
    assert_eq!(suggested[0].id, cultivo);
}

#[test]
fn the_export_writes_the_kept_heading() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (_, instance) = add(
        &store,
        "Contos da vila de exemplo",
        vec![person("Ribeyro, Lia", "aut", true, &[])],
        vec![topic("Hortas", &[])],
    );
    add(
        &store,
        "Guia da vila",
        vec![person("Ribeiro, Lia, 1950-", "aut", true, &[])],
        vec![topic("Horticultura", &[])],
    );
    merge(
        &store,
        agents(
            agent(&store, "Ribeyro, Lia"),
            agent(&store, "Ribeiro, Lia, 1950-"),
            &store,
        ),
    )
    .unwrap();
    merge(
        &store,
        subjects_pair(
            subject(&store, "Hortas"),
            subject(&store, "Horticultura"),
            &store,
        ),
    )
    .unwrap();

    let marc = export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&marc);
    assert!(text.contains("Ribeiro, Lia, 1950-"), "{text}");
    assert!(text.contains("Horticultura"), "{text}");
    // Variant forms are not part of a bibliographic record (item 10).
    assert!(!text.contains("Ribeyro"), "{text}");
    assert!(!text.contains("Hortas"), "{text}");
}

#[test]
fn an_independent_record_moves_and_two_records_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(
        &store,
        "Manual de hortas",
        Vec::new(),
        vec![
            topic("Hortas", &[]),
            topic("Horticultura", &[]),
            topic("Cultivo", &[]),
        ],
    );
    let (hortas, horticultura, cultivo) = (
        subject(&store, "Hortas"),
        subject(&store, "Horticultura"),
        subject(&store, "Cultivo"),
    );
    give_record(&dir, "fic-1", hortas.0, None);
    give_record(&dir, "fic-2", cultivo.0, None);

    merge(&store, subjects_pair(hortas, horticultura, &store)).unwrap();
    assert_eq!(
        number(
            &store,
            "SELECT subject_version FROM authority_nodes WHERE subject_id = ?1",
            horticultura.0
        ),
        subject_version(&store, horticultura),
        "the record moved to the kept subject, at its new version (item 6)"
    );

    assert_eq!(
        refusal(merge(&store, subjects_pair(horticultura, cultivo, &store))),
        CatalogRefusal::MergeBothHaveRecords
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM subjects WHERE id = ?1",
            horticultura.0
        ),
        1,
        "a refusal writes nothing"
    );
}

#[test]
fn refusals_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(
        &store,
        "Atas da reunião de exemplo",
        vec![
            person("Ribeyro, Lia", "aut", true, &[]),
            NewContribution {
                kind: AgentKind::Organization,
                ..person("Associação Exemplo", "isb", false, &[])
            },
        ],
        Vec::new(),
    );
    let lia = agent(&store, "Ribeyro, Lia");
    let association = agent(&store, "Associação Exemplo");
    let before = contributions(&store, work);

    assert_eq!(
        refusal(merge(&store, agents(lia, lia, &store))),
        CatalogRefusal::MergeIntoItself
    );
    assert_eq!(
        refusal(merge(&store, agents(lia, association, &store))),
        CatalogRefusal::MergeKindDiffers
    );
    assert_eq!(
        refusal(merge(
            &store,
            AuthorityMerge {
                pair: MergedPair::Agents {
                    from: AgentId(i64::MAX),
                    into: lia,
                },
                from_version: 1,
                into_version: 1,
            }
        )),
        CatalogRefusal::UnknownAgent(AgentId(i64::MAX))
    );
    assert_eq!(
        refusal(merge(
            &store,
            AuthorityMerge {
                pair: MergedPair::Agents {
                    from: lia,
                    into: association,
                },
                from_version: agent_version(&store, lia) + 1,
                into_version: agent_version(&store, association),
            }
        )),
        CatalogRefusal::Stale {
            read: agent_version(&store, lia) + 1,
            current: agent_version(&store, lia),
        }
    );
    assert_eq!(contributions(&store, work), before);
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM agent_variants WHERE agent_id = ?1",
            association.0
        ),
        0
    );
}

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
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

#[test]
fn an_imported_record_exports_the_kept_heading_in_its_field_and_the_rest_as_received() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let mut file = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            data(
                *b"100",
                *b"1 ",
                &[(b'a', "Ribeyro, Lia."), (b'e', "autor.")],
            ),
            data(*b"245", *b"10", &[(b'a', "Contos da vila de exemplo")]),
            data(*b"500", *b"  ", &[(b'a', "Nota de exemplo.")]),
        ],
    }
    .write_iso2709(&mut file)
    .unwrap();
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    add(
        &store,
        "Guia da vila",
        vec![person("Ribeiro, Lia, 1950-", "aut", true, &[])],
        Vec::new(),
    );
    let instance = InstanceId(number(&store, "SELECT min(id) FROM instances WHERE ?1", 1));
    merge(
        &store,
        agents(
            agent(&store, "Ribeyro, Lia"),
            agent(&store, "Ribeiro, Lia, 1950-"),
            &store,
        ),
    )
    .unwrap();

    let marc = export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&marc);
    assert!(text.contains("Ribeiro, Lia, 1950-"), "{text}");
    assert!(!text.contains("Ribeyro"), "{text}");
    assert!(text.contains("Nota de exemplo."), "{text}");
}

/// A heading field as the proof compares it: tag, heading (`$a` and `$d`, final `.` or `,`
/// left out) and relator term (`$e`, final `.` left out).
type Heading = (String, String, String);

fn heading(tag: &str, subfields: &[(char, String)]) -> Heading {
    let part = |codes: &[char]| {
        subfields
            .iter()
            .filter(|(code, _)| codes.contains(code))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .trim_end_matches(['.', ','])
            .to_owned()
    };
    (tag.to_owned(), part(&['a', 'd']), part(&['e']))
}

/// Koha's result (task 9.4a3, `tools/authority-merge-recorder`), one list per record.
fn koha_after_merge() -> Vec<Vec<(Heading, String)>> {
    let mut records: Vec<Vec<(Heading, String)>> = vec![Vec::new(); 5];
    for line in include_str!("data/koha-authority-merge.tsv").lines() {
        let columns: Vec<&str> = line.split('\t').collect();
        let [position, tag, subfields, link] = columns.as_slice() else {
            panic!("{line}");
        };
        let subfields: Vec<(char, String)> = subfields
            .split('|')
            .map(|pair| {
                let (code, value) = pair.split_once('=').unwrap();
                (code.chars().next().unwrap(), value.to_owned())
            })
            .collect();
        let index = position.parse::<usize>().unwrap() - 1;
        records
            .get_mut(index)
            .unwrap()
            .push((heading(tag, &subfields), (*link).to_owned()));
    }
    records
}

/// Koha keeps both fields where a record named both authorities; Elzevir keeps one link
/// per role, or per subject, at the first position (item 4, a difference by design).
fn one_link_each(fields: &[(Heading, String)]) -> Vec<Heading> {
    let mut kept: Vec<Heading> = Vec::new();
    for ((tag, name, role), _) in fields {
        let subject = tag.starts_with('6');
        let twin = kept.iter().any(|(other_tag, other_name, other_role)| {
            other_name == name
                && other_tag.starts_with('6') == subject
                && (subject || other_role == role)
        });
        if !twin {
            kept.push((tag.clone(), name.clone(), role.clone()));
        }
    }
    kept
}

#[test]
fn the_records_name_what_koha_s_merge_leaves_them_one_link_each() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let file: &[u8] = include_bytes!("data/authority-merge-fictional.mrc");
    let report = import_marc21(file, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 5);
    merge(
        &store,
        agents(
            agent(&store, "Ribeyro, Lia"),
            agent(&store, "Ribeiro, Lia, 1950-"),
            &store,
        ),
    )
    .unwrap();
    merge(
        &store,
        subjects_pair(
            subject(&store, "Hortas"),
            subject(&store, "Horticultura"),
            &store,
        ),
    )
    .unwrap();

    let koha = koha_after_merge();
    // Koha links no field to an authority it removed.
    assert!(koha.iter().flatten().all(|(_, link)| link != "removed"));
    let first = number(&store, "SELECT min(id) FROM instances WHERE ?1", 1);
    for (offset, expected) in koha.iter().enumerate() {
        let instance = InstanceId(first + i64::try_from(offset).unwrap());
        let marc = export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
            .unwrap()
            .unwrap();
        let record = elzevir_marc::RecordRef::parse(&marc, &Limits::default()).unwrap();
        let mut found: Vec<Heading> = Vec::new();
        for tag in ["100", "650", "700"] {
            let bytes: [u8; 3] = tag.as_bytes().try_into().unwrap();
            for field in record.fields_with_tag(Tag::new(bytes)) {
                let subfields: Vec<(char, String)> = field
                    .subfields()
                    .map(|(code, value)| {
                        (char::from(code), String::from_utf8(value.to_vec()).unwrap())
                    })
                    .collect();
                found.push(heading(tag, &subfields));
            }
        }
        let mut wanted = one_link_each(expected);
        wanted.sort();
        found.sort();
        assert_eq!(found, wanted, "record {}", offset + 1);
    }
}
