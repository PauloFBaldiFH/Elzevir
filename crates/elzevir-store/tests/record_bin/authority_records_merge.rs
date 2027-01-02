// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two authorities that each have a record, undoing it, and deleting one that has a
//! record (docs/specs/catalog/authority-merge.md, items 70 to 78). Every name is fictional.

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair, TwoRecords};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::catalog::{CatalogCommand, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_store::CommandFailed;

use crate::authority_unmerge::{
    ANA, ANA_FULL, BIA, CAIO, EVERYTHING, OCEAN, SEA, SEAS, agent, library, subject,
};
use crate::library::{Answer, Library};

/// What the records say of each of them as a subject.
const ABOUT_ANA: i64 = 920;
const ABOUT_ANA_FULL: i64 = 921;
const ABOUT_BIA: i64 = 922;
const ABOUT_CAIO: i64 = 923;

/// What every record says, by its key, and what stands aside.
const RECORDS: &str = "
    SELECT group_concat(line, char(10)) FROM (
    SELECT 'key ' || id || ' ' || external_id || ' ' || projection || ' '
           || (subject_version = (SELECT row_version FROM subjects s WHERE s.id = subject_id))
           AS line FROM authority_nodes WHERE external_id = '1'
    UNION ALL SELECT 'variant ' || node_id || ' ' || position || ' ' || kind || ' ' || heading
           || ' ' || form FROM authority_variants
    UNION ALL SELECT 'source ' || node_id || ' ' || position || ' ' || citation
           FROM authority_sources
    UNION ALL SELECT 'note ' || node_id || ' ' || position || ' ' || kind || ' ' || text
           FROM authority_notes
    UNION ALL SELECT 'fact ' || node_id || ' ' || position || ' ' || kind || ' ' || text || ' '
           || coalesce(since, '-') FROM authority_facts
    UNION ALL SELECT 'from ' || node_id || ' ' || document || ' ' || mapping || ' ' || offset
           FROM authority_evidence
    UNION ALL SELECT 'relation ' || source || ' ' || position || ' ' || target || ' '
           || coalesce(form, '-') FROM authority_relations
    UNION ALL SELECT 'agent says ' || agent_id || ' ' || position || ' ' || kind || ' ' || text
           FROM agent_notes
    UNION ALL SELECT 'aside ' || external_id || ' ' || kept FROM authority_records_aside
    ORDER BY line)";

/// The two spellings of Ana each have a record; Bia's leads to the first, which leads to
/// Caio's, and a Work is about the first.
fn recorded() -> Library {
    let library = library();
    let two = library.full.other_work;
    library.write(&format!(
        "INSERT INTO subjects (id, kind, heading, subdivisions, row_version) VALUES
             ({ABOUT_ANA}, 2, 'Fictícia, Ana', '', 3),
             ({ABOUT_ANA_FULL}, 2, 'Fictícia, Ana, 1950-', '', 1),
             ({ABOUT_BIA}, 2, 'Imaginária, Bia', '', 1), ({ABOUT_CAIO}, 2, 'Inventado, Caio', '', 1);
         INSERT INTO work_subjects (work_id, position, subject_id) VALUES ({two}, 1, {ABOUT_ANA});
         INSERT INTO authority_nodes (id, origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version) VALUES
             (70, 'koha', 'EX', '1', {ABOUT_ANA}, {ANA}, '{{\"a\":1}}', 3, 4),
             (71, 'koha', 'EX', '2', {ABOUT_ANA_FULL}, {ANA_FULL}, '{{}}', 1, 2),
             (72, 'koha', 'EX', '3', {ABOUT_BIA}, {BIA}, '{{}}', 1, 1),
             (73, 'koha', 'EX', '4', {ABOUT_CAIO}, {CAIO}, '{{}}', 1, 1);
         -- The two halves of a record have the same search-only terms, and its identifiers.
         INSERT INTO subject_search_terms (subject_id, position, term)
             SELECT {ABOUT_ANA}, position, term FROM agent_search_terms WHERE agent_id = {ANA}
             UNION ALL SELECT {ABOUT_ANA_FULL}, position, term FROM agent_search_terms
                 WHERE agent_id = {ANA_FULL};
         DELETE FROM agent_own_identifiers;
         INSERT INTO authority_documents (sha256, original) VALUES ('d1', x'00');
         INSERT INTO authority_evidence VALUES (70, 'd1', 'm', 12, 90, 'utf-8', '[]');
         INSERT INTO authority_identifiers VALUES (70, 0, 1, 'https://example.org/id/record'),
             (71, 0, 1, 'https://example.org/id/full');
         INSERT INTO authority_variants VALUES (70, 0, 1, 'Ana, a Fictícia', 'f'),
             (71, 0, 1, 'Ana, a Fictícia', 'f');
         INSERT INTO authority_sources VALUES (70, 0, 'Dicionário de exemplo'),
             (71, 0, 'Dicionário de exemplo'), (70, 1, 'Enciclopédia de exemplo');
         INSERT INTO authority_notes VALUES (70, 0, 'biography', 'Escreveu sobre hortas.');
         INSERT INTO authority_facts VALUES (70, 0, 'occupation', 'Jardineira', '1990', NULL, NULL);
         INSERT INTO authority_relations VALUES (70, 0, 73, 'related', NULL),
             (70, 1, 71, 'related', NULL), (72, 0, 70, 'related', 'mestra');"
    ));
    library
}

fn whole(library: &Library) -> (String, String) {
    (library.line(EVERYTHING), library.line(RECORDS))
}

fn refused(answer: Answer) -> CatalogRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(why))) => Ok(why),
        other => Err(other),
    }
    .unwrap()
}

fn delete(library: &Library, authority: LinkedAuthority, records: bool) -> Answer {
    let (table, id) = match authority {
        LinkedAuthority::Agent(id) => ("agents", id.0),
        LinkedAuthority::Subject(id) => ("subjects", id.0),
    };
    library.run(CatalogCommand::DeleteAuthorities(Box::new(
        AuthorityDeletion {
            authorities: vec![DeletedAuthority {
                authority,
                version: library.version(table, id),
                heading: "shown".to_owned(),
            }],
            with_records: records,
        },
    )))
}

#[test]
fn both_halves_merge_and_the_record_set_aside_goes_on_naming_the_kept_one() {
    let library = recorded();
    library.join(agent(ANA), agent(ANA_FULL));
    // The Work about Ana is about the kept one, though only the agents were named.
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM work_subjects WHERE subject_id = {ABOUT_ANA_FULL}"
        )),
        1
    );
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM agents WHERE id = {ANA}
             UNION ALL SELECT count(*) FROM subjects WHERE id = {ABOUT_ANA}"
        )),
        0
    );
    // Its key, and the relation of Bia's record to it, lead to the record kept.
    assert_eq!(
        library.number_of(
            "SELECT node FROM authority_record_keys WHERE external_id = '1' AND aside = 1"
        ),
        71
    );
    let relations = library.line(
        "SELECT group_concat(source || '>' || target || coalesce(form, ''), ' ') FROM
             (SELECT * FROM authority_relations ORDER BY source, position)",
    );
    // The one between the two is gone: an authority is not related to itself.
    assert_eq!(relations, "71>73 72>71mestra");
    // What it said is said of the kept one, once.
    let page = library
        .store
        .authority_page(agent(ANA_FULL))
        .unwrap()
        .unwrap();
    let said = format!("{page:?}");
    assert_eq!(said.matches("Escreveu sobre hortas.").count(), 1, "{said}");
    assert_eq!(said.matches("Enciclopédia de exemplo").count(), 1, "{said}");
    assert_eq!(said.matches("Jardineira").count(), 1, "{said}");
}

#[test]
fn undoing_from_either_half_gives_both_whole() {
    let library = recorded();
    let was = whole(&library);
    for removed in [agent(ANA), subject(ABOUT_ANA)] {
        let merge = library.join(agent(ANA), agent(ANA_FULL));
        assert_ne!(whole(&library), was);
        library.parted(merge, removed);
        assert_eq!(whole(&library), was);
    }
    // And when the subjects were the ones merged.
    let merge = library.join(subject(ABOUT_ANA), subject(ABOUT_ANA_FULL));
    library.parted(merge, agent(ANA));
    assert_eq!(whole(&library), was);
}

#[test]
fn a_later_merge_takes_along_what_stood_aside_and_gives_it_back() {
    let library = recorded();
    let was = whole(&library);
    let first = library.join(agent(ANA), agent(ANA_FULL));
    let between = whole(&library);
    let second = library.join(agent(ANA_FULL), agent(BIA));
    assert_eq!(
        library
            .number_of("SELECT count(*) FROM authority_record_keys WHERE node = 72 AND aside = 1"),
        2
    );
    library.parted(second, agent(ANA_FULL));
    assert_eq!(whole(&library), between);
    library.parted(first, agent(ANA));
    assert_eq!(whole(&library), was);
}

#[test]
fn the_dialog_says_what_the_merge_does_to_two_records() {
    let library = recorded();
    let agents = |from, into| MergedPair::Agents {
        from: AgentId(from),
        into: AgentId(into),
    };
    assert_eq!(
        library.store.two_records(agents(ANA, ANA_FULL)).unwrap(),
        Some(TwoRecords {
            other_works: 1,
            same_class: true,
        })
    );
    let subjects = MergedPair::Subjects {
        from: SubjectId(SEA),
        into: SubjectId(SEAS),
    };
    assert_eq!(library.store.two_records(subjects).unwrap(), None);
}

#[test]
fn a_name_and_a_title_do_not_merge() {
    let library = recorded();
    library.write(
        "INSERT INTO subjects (id, kind, heading, subdivisions) VALUES
             (930, 2, 'Fictícia, Ana. Hortas', '');
         INSERT INTO authority_nodes (id, origin, agency, external_id, subject_id, projection,
                                      subject_version) VALUES (80, 'koha', 'EX', '9', 930, '{}', 1);",
    );
    let was = whole(&library);
    let answer = library.run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
        pair: MergedPair::Subjects {
            from: SubjectId(930),
            into: SubjectId(ABOUT_ANA),
        },
        from_version: 1,
        into_version: 3,
    })));
    assert_eq!(refused(answer), CatalogRefusal::MergeKindDiffers);
    assert_eq!(whole(&library), was, "a refusal writes nothing");
}

#[test]
fn one_that_nothing_names_goes_with_its_record_and_what_stood_aside() {
    let library = recorded();
    library.write(&format!(
        "DELETE FROM contributions WHERE agent_id IN ({ANA}, {ANA_FULL});
         DELETE FROM contribution_identifiers;
         DELETE FROM work_subjects WHERE subject_id = {ABOUT_ANA};"
    ));
    library.join(agent(ANA), agent(ANA_FULL));
    let headings = |library: &Library| -> Vec<LinkedAuthority> {
        let found = library.store.unused().unwrap();
        found.recorded.iter().map(|row| row.authority).collect()
    };
    // Bia's record leads to hers, and Bia's own is named by nothing.
    assert_eq!(headings(&library), vec![agent(BIA)]);
    assert!(matches!(
        refused(delete(&library, agent(ANA_FULL), true)),
        CatalogRefusal::AuthorityHasRelations(_)
    ));
    assert!(matches!(
        refused(delete(&library, agent(BIA), false)),
        CatalogRefusal::AuthorityHasRecord(_)
    ));
    assert!(matches!(
        refused(delete(&library, agent(CAIO), true)),
        CatalogRefusal::AuthorityInUse(_)
    ));
    delete(&library, agent(BIA), true).unwrap();
    assert_eq!(headings(&library), vec![agent(ANA_FULL)]);
    delete(&library, agent(ANA_FULL), true).unwrap();
    assert_eq!(
        library.line("SELECT group_concat(external_id) FROM authority_record_keys"),
        "4"
    );
    assert_eq!(
        library.line(
            "SELECT group_concat(id) FROM (SELECT id FROM agents WHERE id >= 900
             UNION ALL SELECT id FROM subjects WHERE id >= 900 ORDER BY id)"
        ),
        format!("{CAIO},{SEA},{SEAS},{OCEAN},{ABOUT_CAIO}")
    );
    // What came from the file stays, to import it again.
    assert_eq!(
        library.number_of("SELECT count(*) FROM authority_documents"),
        1
    );
}

/// The value Koha's recording has for `record` and `what` at `stage`.
fn koha(stage: &str, record: &str, what: &str) -> Vec<String> {
    include_str!("../data/koha-authority-records-merge.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut cells = line.split('\t');
            (cells.next() == Some(stage) && cells.next() == Some(record)).then_some(())?;
            cells.next()?.starts_with(what).then_some(())?;
            cells.next().map(ToOwned::to_owned)
        })
        .collect()
}

/// Oracle O12: Koha's titles name the record kept in every field, as here. What only the
/// other record said, and the records that led to it, are lost there and kept here (item 72
/// and 73).
#[test]
fn the_titles_are_as_koha_s_and_nothing_of_the_record_set_aside_is_lost() {
    for tag in ["100", "600"] {
        assert!(koha("before", "T1", tag)[0].ends_with("|9=A"));
        assert!(koha("after", "T1", tag)[0].ends_with("|9=B"));
    }
    assert_eq!(koha("after", "B", "678"), Vec::<String>::new());
    assert_eq!(koha("after", "lookup", "GetAuthority(A)"), ["nothing"]);
    assert_eq!(koha("after", "lookup", "C 500 $9 names"), ["A"]);
    assert_eq!(koha("after", "lookup", "C 500 $9 target exists"), ["no"]);

    let library = recorded();
    library.join(agent(ANA), agent(ANA_FULL));
    let two = library.full.other_work;
    assert!(library.names(two).starts_with(&format!("{ANA_FULL}:")));
    let about = format!(
        "SELECT count(*) FROM work_subjects WHERE work_id = {two} AND subject_id = {ABOUT_ANA_FULL}"
    );
    assert_eq!(library.number_of(&about), 1);
    for kept in [
        "SELECT count(*) FROM agent_notes WHERE text = 'Escreveu sobre hortas.'",
        "SELECT count(*) FROM authority_record_keys WHERE external_id = '1' AND node = 71",
        "SELECT count(*) FROM authority_relations WHERE source = 72 AND target = 71",
    ] {
        assert_eq!(library.number_of(kept), 1, "{kept}");
    }
}
