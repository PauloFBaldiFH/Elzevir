// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a merge of authorities (docs/specs/catalog/authority-merge.md, items 55 to 63).
//! Every name is fictional.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::authority_linking::{HeadingLink, RecordLinking};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{
    AuthoritiesApart, AuthorityUnmergeRefusal, UndoAuthorityMerge,
};
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::history::HistoryReader;
use elzevir_domain::catalog::{AgentId, SubjectId, WorkId};
use elzevir_domain::statement::EntityKind;
use elzevir_store::CommandFailed;

use crate::block::delete;
use crate::library::{Answer, Library, at};

/// Two spellings of a person, a third, and one more.
pub(crate) const ANA: i64 = 900;
pub(crate) const ANA_FULL: i64 = 901;
pub(crate) const BIA: i64 = 902;
pub(crate) const CAIO: i64 = 903;
/// Two spellings of a topic and another.
pub(crate) const SEA: i64 = 910;
pub(crate) const SEAS: i64 = 911;
pub(crate) const OCEAN: i64 = 912;

pub(crate) const fn agent(id: i64) -> LinkedAuthority {
    LinkedAuthority::Agent(AgentId(id))
}

pub(crate) const fn subject(id: i64) -> LinkedAuthority {
    LinkedAuthority::Subject(SubjectId(id))
}

/// Everything a merge of authorities touches, but for the versions.
pub(crate) const EVERYTHING: &str = "
    SELECT group_concat(line, char(10)) FROM (
    SELECT 'agent ' || id || ' ' || kind || ' ' || heading || ' ' || identity || ' '
           || name_parts AS line FROM agents WHERE id >= 900
    UNION ALL SELECT 'subject ' || id || ' ' || kind || ' ' || heading || ' '
           || coalesce(thesaurus, '-') || ' ' || subdivisions || ' ' || uncontrolled || ' '
           || name_parts || ' ' || identity FROM subjects WHERE id >= 900
    UNION ALL SELECT 'variant ' || agent_id || ' ' || position || ' ' || heading
           FROM agent_variants
    UNION ALL SELECT 'form ' || subject_id || ' ' || position || ' ' || heading
           FROM subject_variants
    UNION ALL SELECT 'by ' || work_id || ' ' || position || ' ' || agent_id || ' '
           || coalesce(role, '-') || ' ' || coalesce(role_term, '-') || ' ' || is_primary
           FROM contributions
    UNION ALL SELECT 'by link ' || work_id || ' ' || contribution || ' ' || position || ' '
           || kind || ' ' || value FROM contribution_identifiers
    UNION ALL SELECT 'about ' || work_id || ' ' || position || ' ' || subject_id
           FROM work_subjects
    UNION ALL SELECT 'about link ' || work_id || ' ' || subject || ' ' || position || ' '
           || kind || ' ' || value FROM subject_identifiers
    UNION ALL SELECT 'record ' || id || ' ' || coalesce(agent_id, '-') || ' ' || subject_id
           FROM authority_nodes
    UNION ALL SELECT 'agent finds ' || agent_id || ' ' || position || ' ' || term
           FROM agent_search_terms
    UNION ALL SELECT 'subject finds ' || subject_id || ' ' || position || ' ' || term
           FROM subject_search_terms
    UNION ALL SELECT 'agent is ' || agent_id || ' ' || position || ' ' || kind || ' ' || value
           FROM agent_own_identifiers
    UNION ALL SELECT 'subject is ' || subject_id || ' ' || position || ' ' || kind || ' '
           || value FROM subject_own_identifiers
    UNION ALL SELECT 'record is ' || node_id || ' ' || position || ' ' || kind || ' ' || value
           FROM authority_identifiers
    UNION ALL SELECT 'record is not ' || node_id || ' ' || kind || ' ' || value
           FROM authority_withdrawn_identifiers
    UNION ALL SELECT 'leads ' || class || ' ' || removed || ' ' || kept FROM authority_merges
    UNION ALL SELECT 'apart ' || class || ' ' || low || ' ' || high FROM authority_distinct
    ORDER BY line)";

/// Ana, written two ways, writes and illustrates; both spellings are in the first Work in
/// the same role. The same for the sea among the subjects.
pub(crate) fn library() -> Library {
    let library = Library::new();
    let (one, two) = (library.full.work, library.full.other_work);
    library.write(&format!(
        "INSERT INTO agents (id, kind, heading, name_parts, row_version) VALUES
             ({ANA}, 1, 'Fictícia, Ana', '3@10', 4), ({ANA_FULL}, 1, 'Fictícia, Ana, 1950-', '', 2),
             ({BIA}, 1, 'Imaginária, Bia', '', 1), ({CAIO}, 1, 'Inventado, Caio', '', 1);
         INSERT INTO agent_variants (agent_id, position, heading) VALUES
             ({ANA}, 0, 'Ficticia, A.'), ({ANA}, 1, 'Ana Fictícia'),
             ({ANA_FULL}, 0, 'Ana Fictícia');
         INSERT INTO agent_search_terms (agent_id, position, term) VALUES
             ({ANA}, 0, 'Fictícia, Ana, 1950-'), ({ANA}, 1, 'Anna'),
             ({ANA_FULL}, 0, 'Fictícia, A.'), ({ANA_FULL}, 1, 'Aninha');
         INSERT INTO agent_own_identifiers (agent_id, position, kind, value) VALUES
             ({ANA}, 0, 1, 'https://example.org/id/ana'),
             ({ANA}, 1, 1, 'https://example.org/id/both'),
             ({ANA_FULL}, 0, 1, 'https://example.org/id/both'),
             ({ANA_FULL}, 1, 1, 'https://example.org/id/full');
         DELETE FROM contributions WHERE work_id IN ({one}, {two});
         INSERT INTO contributions (work_id, position, agent_id, role_term, is_primary) VALUES
             ({one}, 0, {ANA}, 'autora', 1), ({one}, 1, {CAIO}, 'autor', 0),
             ({one}, 2, {ANA_FULL}, 'autora', 0), ({one}, 3, {ANA}, 'ilustradora', 0),
             ({two}, 0, {ANA}, 'autora', 1);
         INSERT INTO contribution_identifiers (work_id, contribution, position, kind, value)
         VALUES ({one}, 0, 0, 1, 'https://example.org/ana'),
                ({one}, 2, 0, 1, 'https://example.org/ana-1950');
         INSERT INTO subjects (id, kind, heading, subdivisions, uncontrolled) VALUES
             ({SEA}, 1, 'Mar fictício', '', 1), ({SEAS}, 1, 'Mares fictícios', '', 0),
             ({OCEAN}, 1, 'Oceano fictício', '', 0);
         DELETE FROM work_subjects WHERE work_id IN ({one}, {two});
         INSERT INTO work_subjects (work_id, position, subject_id) VALUES
             ({one}, 0, {OCEAN}), ({one}, 1, {SEA}), ({one}, 2, {SEAS}), ({two}, 0, {SEA});
         INSERT INTO authority_distinct (class, low, high) VALUES ('agent', {ANA}, {BIA}),
             ('subject', {SEA}, {SEAS});"
    ));
    library
}

impl Library {
    pub(crate) fn everything(&self) -> String {
        self.line(EVERYTHING)
    }

    pub(crate) fn line(&self, sql: &str) -> String {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    pub(crate) fn join(&self, from: LinkedAuthority, into: LinkedAuthority) -> i64 {
        let (pair, table, from, into) = match (from, into) {
            (LinkedAuthority::Agent(from), LinkedAuthority::Agent(into)) => {
                Ok((MergedPair::Agents { from, into }, "agents", from.0, into.0))
            }
            (LinkedAuthority::Subject(from), LinkedAuthority::Subject(into)) => Ok((
                MergedPair::Subjects { from, into },
                "subjects",
                from.0,
                into.0,
            )),
            two_classes => Err(two_classes),
        }
        .unwrap();
        self.run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair,
            from_version: self.version(table, from),
            into_version: self.version(table, into),
        })))
        .unwrap();
        self.last()
    }

    pub(crate) fn part(&self, merge: i64, removed: LinkedAuthority) -> Answer {
        self.run(CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
            merge,
            removed,
        }))
    }

    pub(crate) fn parted(&self, merge: i64, removed: LinkedAuthority) -> AuthoritiesApart {
        match self.part(merge, removed).unwrap() {
            CatalogOutput::AuthoritiesApart(apart) => Ok(apart),
            other => Err(other),
        }
        .unwrap()
    }

    pub(crate) fn names(&self, work: i64) -> String {
        self.line(&format!(
            "SELECT group_concat(agent_id || ':' || coalesce(role_term, ''), ' ') FROM
                 (SELECT agent_id, role_term FROM contributions WHERE work_id = {work}
                  ORDER BY position)"
        ))
    }
}

pub(crate) fn why(answer: Answer) -> AuthorityUnmergeRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::AuthorityUnmerge(
            why,
        )))) => Ok(why),
        other => Err(other),
    }
    .unwrap()
}

#[test]
fn undoing_gives_back_all_the_merge_took_from_an_agent() {
    let library = library();
    let full = library.full;
    let was = library.everything();
    let merge = library.join(agent(ANA), agent(ANA_FULL));
    assert_ne!(library.everything(), was);
    let work = library.version("works", full.work);
    let kept = library.version("agents", ANA_FULL);

    let apart = library.parted(merge, agent(ANA));
    assert_eq!(apart.back, agent(ANA));
    assert_eq!(apart.kept, agent(ANA_FULL));
    assert_eq!(apart.works, [WorkId(full.work), WorkId(full.other_work)]);
    assert_eq!(apart.left, 0);
    assert_eq!(library.everything(), was);

    // Nobody saves over it with what was read before: every version is a new one.
    assert_eq!(library.version("agents", ANA), 5);
    assert_eq!(library.version("agents", ANA_FULL), kept + 1);
    assert_eq!(library.version("works", full.work), work + 1);
    assert!(library.queued(full.instance) > 0);
    // Undoing is in the History of both, and of each Work.
    let last = library.last();
    for (kind, id) in [
        (AuditEntity::Agent, ANA),
        (AuditEntity::Agent, ANA_FULL),
        (AuditEntity::Work, full.work),
        (AuditEntity::Work, full.other_work),
    ] {
        assert_eq!(
            library.number_of(&format!(
                "SELECT count(*) FROM audit_entities
                 WHERE entity_kind = {} AND entity_id = {id} AND audit_seq = {last}",
                kind.number()
            )),
            1
        );
    }
    // The batch ended with it, and nothing of the Works stays kept.
    assert_eq!(
        library.number_of("SELECT count(*) FROM operation_batches WHERE undone_at IS NULL"),
        0
    );
    assert_eq!(
        library.number_of("SELECT count(*) FROM authority_merge_works"),
        0
    );
    assert_eq!(
        why(library.part(merge, agent(ANA))),
        AuthorityUnmergeRefusal::Unknown
    );
    // It can be merged and undone again.
    let again = library.join(agent(ANA), agent(ANA_FULL));
    library.parted(again, agent(ANA));
    assert_eq!(library.everything(), was);
}

#[test]
fn undoing_gives_back_a_subject_with_its_kind_of_term_and_its_record() {
    let library = library();
    library.write(&format!(
        "UPDATE subjects SET subdivisions = '1,3', uncontrolled = 0, heading = 'Mar -- Séc. XX -- Brasil',
                             thesaurus = (SELECT min(id) FROM terms) WHERE id = {SEA};
         INSERT INTO authority_nodes (origin, agency, external_id, subject_id, projection,
                                      subject_version)
         VALUES ('marc21', 'FICTIONAL', '1', {SEA}, '{{}}', 1);
         INSERT INTO authority_identifiers (node_id, position, kind, value)
         SELECT id, 0, 1, 'https://example.org/id/sea' FROM authority_nodes;
         INSERT INTO authority_withdrawn_identifiers (node_id, kind, value)
         SELECT id, 1, 'https://example.org/id/seas' FROM authority_nodes;
         INSERT INTO subject_own_identifiers (subject_id, position, kind, value) VALUES
             ({SEAS}, 0, 1, 'https://example.org/id/seas'),
             ({SEAS}, 1, 1, 'https://example.org/id/tide');
         INSERT INTO subject_search_terms (subject_id, position, term) VALUES
             ({SEA}, 0, 'Maré'), ({SEAS}, 0, 'Marés');"
    ));
    let was = library.everything();
    let merge = library.join(subject(SEA), subject(SEAS));
    let apart = library.parted(merge, subject(SEA));
    assert_eq!((apart.works.len(), apart.left), (2, 0));
    assert_eq!(library.everything(), was);
    assert_eq!(
        library.number_of("SELECT subject_version FROM authority_nodes"),
        library.version("subjects", SEA)
    );
}

#[test]
fn a_work_edited_since_keeps_the_edit_and_one_that_no_longer_names_it_stays() {
    let library = library();
    let (one, two) = (library.full.work, library.full.other_work);
    let merge = library.join(agent(ANA), agent(ANA_FULL));
    assert_eq!(
        library.names(one),
        format!("{ANA_FULL}:autora {CAIO}:autor {ANA_FULL}:ilustradora")
    );
    library.write(&format!(
        "DELETE FROM contributions WHERE work_id = {one} AND position = 1;
         INSERT INTO contributions (work_id, position, agent_id, role_term, is_primary)
         VALUES ({one}, 9, {BIA}, 'tradutora', 0);
         UPDATE contributions SET agent_id = {BIA} WHERE work_id = {two};"
    ));
    let apart = library.parted(merge, agent(ANA));
    assert_eq!(apart.works, [WorkId(one)]);
    assert_eq!(apart.left, 1);
    assert_eq!(
        library.names(one),
        format!("{ANA_FULL}:autora {ANA}:autora {ANA}:ilustradora {BIA}:tradutora")
    );
    assert_eq!(library.names(two), format!("{BIA}:autora"));
}

#[test]
fn what_happened_to_the_kept_one_since_stays() {
    let library = library();
    let merge = library.join(agent(ANA), agent(ANA_FULL));
    library.write(&format!(
        "UPDATE agents SET heading = 'Fictícia, Ana, 1950-2020' WHERE id = {ANA_FULL};
         INSERT INTO agent_variants (agent_id, position, heading)
         VALUES ({ANA_FULL}, 7, 'Fictícia, Ana, 1950-');
         DELETE FROM agent_search_terms WHERE agent_id = {ANA_FULL} AND term = 'Aninha';
         INSERT INTO agent_search_terms (agent_id, position, term)
         VALUES ({ANA_FULL}, 7, 'Aninhas');
         INSERT INTO agent_own_identifiers (agent_id, position, kind, value)
         VALUES ({ANA_FULL}, 7, 1, 'https://example.org/id/since');"
    ));
    library.parted(merge, agent(ANA));
    let of_full = |table: &str, column: &str| {
        library.line(&format!(
            "SELECT group_concat(line, '; ') FROM (SELECT {column} AS line FROM {table}
             WHERE agent_id = {ANA_FULL} ORDER BY position)"
        ))
    };
    assert_eq!(
        of_full("agent_search_terms", "term"),
        "Fictícia, A.; Aninhas"
    );
    assert_eq!(
        of_full("agent_own_identifiers", "value"),
        "https://example.org/id/both; https://example.org/id/full; https://example.org/id/since"
    );
    assert_eq!(
        library.line(&format!(
            "SELECT group_concat(heading, '; ') FROM (SELECT heading FROM agent_variants
             WHERE agent_id = {ANA_FULL} ORDER BY position)"
        )),
        "Ana Fictícia; Fictícia, Ana, 1950-"
    );
}

#[test]
fn a_chain_is_undone_from_its_end() {
    let library = library();
    let was = library.everything();
    let first = library.join(agent(ANA), agent(ANA_FULL));
    let between = library.everything();
    let second = library.join(agent(ANA_FULL), agent(CAIO));
    assert_eq!(
        why(library.part(first, agent(ANA))),
        AuthorityUnmergeRefusal::KeptMerged("Inventado, Caio".to_owned())
    );
    library.parted(second, agent(ANA_FULL));
    assert_eq!(library.everything(), between, "Ana leads to her full name");
    library.parted(first, agent(ANA));
    assert_eq!(library.everything(), was);
}

#[test]
fn a_later_merge_that_joined_links_of_the_same_work_is_undone_first() {
    let library = library();
    let was = library.everything();
    let first = library.join(subject(SEA), subject(OCEAN));
    let second = library.join(subject(SEAS), subject(OCEAN));
    assert_eq!(
        why(library.part(first, subject(SEA))),
        AuthorityUnmergeRefusal::Later("Mares fictícios".to_owned())
    );
    library.parted(second, subject(SEAS));
    library.parted(first, subject(SEA));
    assert_eq!(library.everything(), was);

    // Two that share no link go back in any order, and a form both brought stays with the
    // one still merged.
    library.write(&format!(
        "INSERT INTO agent_variants (agent_id, position, heading) VALUES ({BIA}, 0, 'Ficticia, A.');
         INSERT INTO agent_search_terms (agent_id, position, term) VALUES ({BIA}, 0, 'Anna');"
    ));
    let was = library.everything();
    let first = library.join(agent(BIA), agent(CAIO));
    let second = library.join(agent(ANA), agent(CAIO));
    library.parted(first, agent(BIA));
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM agent_variants WHERE agent_id = {CAIO}
             AND heading = 'Ficticia, A.'"
        )),
        1
    );
    let finds = format!(
        "SELECT count(*) FROM agent_search_terms WHERE agent_id = {CAIO} AND term = 'Anna'"
    );
    assert_eq!(library.number_of(&finds), 1);
    // What the first had brought goes with the second.
    library.parted(second, agent(ANA));
    assert_eq!(library.everything(), was);
}

#[test]
fn a_heading_taken_since_and_a_kept_one_deleted_stand_in_the_way() {
    let library = library();
    let merge = library.join(agent(ANA), agent(ANA_FULL));
    library.write("INSERT INTO agents (id, kind, heading) VALUES (950, 1, 'Fictícia, Ana');");
    let now = library.everything();
    assert_eq!(
        why(library.part(merge, agent(ANA))),
        AuthorityUnmergeRefusal::HeadingTaken {
            heading: "Fictícia, Ana".to_owned(),
            other: agent(950),
        }
    );
    assert_eq!(library.everything(), now, "a refusal writes nothing");

    // The one it went into went into another, and that one was deleted.
    library.join(agent(ANA_FULL), agent(BIA));
    library.write(&format!(
        "DELETE FROM contributions WHERE agent_id = {BIA};"
    ));
    library
        .run(CatalogCommand::DeleteAuthorities(Box::new(
            AuthorityDeletion {
                authorities: vec![DeletedAuthority {
                    authority: agent(BIA),
                    version: library.version("agents", BIA),
                    heading: "Imaginária, Bia".to_owned(),
                }],
                with_records: false,
            },
        )))
        .unwrap();
    assert_eq!(
        why(library.part(merge, agent(ANA))),
        AuthorityUnmergeRefusal::Unknown
    );
    assert_eq!(
        library.number_of("SELECT count(*) FROM authority_merge_works"),
        0
    );
}

#[test]
fn an_authority_whose_number_was_given_to_another_comes_back_with_a_new_one() {
    let library = library();
    let first = library.join(agent(ANA), agent(ANA_FULL));
    let second = library.join(agent(ANA_FULL), agent(CAIO));
    library.write(&format!(
        "INSERT INTO agents (id, kind, heading) VALUES ({ANA_FULL}, 1, 'Outra, Pessoa');"
    ));
    let apart = library.parted(second, agent(ANA_FULL));
    let back = match apart.back {
        LinkedAuthority::Agent(AgentId(back)) => Some(back),
        LinkedAuthority::Subject(_) => None,
    }
    .unwrap();
    assert_ne!(back, ANA_FULL);
    assert_eq!(
        library.names(library.full.other_work),
        format!("{back}:autora")
    );
    assert_eq!(
        library.number_of(&format!(
            "SELECT kept FROM authority_merges WHERE class = 'agent' AND removed = {ANA}"
        )),
        back
    );
    // The earlier merge follows the new number.
    assert_eq!(library.parted(first, agent(ANA)).kept, agent(back));
    assert_eq!(
        library.names(library.full.other_work),
        format!("{ANA}:autora")
    );
}

#[test]
fn each_heading_of_a_linking_comes_back_by_itself() {
    let library = library();
    library.write(&format!(
        "INSERT INTO subjects (id, kind, heading) VALUES (920, 2, 'Fictícia, Ana, 1950-');
         INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version)
         VALUES ('marc21', 'FICTIONAL', '1', 920, {ANA_FULL}, '{{}}', 1, 1);
         DELETE FROM agent_own_identifiers WHERE agent_id = {ANA_FULL};
         INSERT INTO authority_identifiers (node_id, position, kind, value)
         SELECT id, 0, 1, 'https://example.org/id/full' FROM authority_nodes;
         INSERT INTO authority_withdrawn_identifiers (node_id, kind, value)
         SELECT id, 1, 'https://example.org/id/both' FROM authority_nodes;
         DELETE FROM agent_search_terms WHERE agent_id = {ANA_FULL};
         INSERT INTO agent_search_terms (agent_id, position, term)
         VALUES ({ANA_FULL}, 0, 'Aninha');
         INSERT INTO subject_search_terms (subject_id, position, term) VALUES (920, 0, 'Aninha');"
    ));
    let was = library.everything();
    let version = library.version("agents", ANA_FULL);
    library
        .run(CatalogCommand::LinkToRecords(Box::new(RecordLinking {
            links: [ANA, BIA]
                .map(|from| HeadingLink {
                    from: agent(from),
                    from_version: library.version("agents", from),
                    into: agent(ANA_FULL),
                    into_version: version,
                })
                .to_vec(),
        })))
        .unwrap();
    let linking = library.last();
    let merges = library
        .store
        .authority_merges(agent(ANA_FULL))
        .unwrap()
        .into_iter()
        .map(|merge| (merge.merge, merge.removed.1, merge.works))
        .collect::<Vec<_>>();
    assert_eq!(
        merges,
        [
            (linking, "Imaginária, Bia".to_owned(), 0),
            (linking, "Fictícia, Ana".to_owned(), 2),
        ]
    );
    let undone = || {
        library.number_of(
            "SELECT count(*) FROM operation_batches WHERE undone_at IS NOT NULL AND asked = 2",
        )
    };
    library.parted(linking, agent(ANA));
    assert_eq!(undone(), 0, "one of the two still stands");
    library.parted(linking, agent(BIA));
    assert_eq!(undone(), 1);
    // The mark between the two went with the first merge of them and came back.
    assert_eq!(library.everything(), was);
    assert_eq!(library.store.authority_merges(agent(ANA_FULL)).unwrap(), []);
}

#[test]
fn a_work_deleted_before_the_merge_and_restored_after_it_was_undone_names_who_it_did() {
    let library = library();
    let work = at(EntityKind::Work, 930);
    library.write(&format!(
        "INSERT INTO works (id, title) VALUES (930, 'Obra de prova');
         INSERT INTO contributions (work_id, position, agent_id, role_term, is_primary)
         VALUES (930, 0, {ANA}, 'autora', 1);"
    ));
    delete(&library, work, None).unwrap();
    let merge = library.join(agent(ANA), agent(ANA_FULL));
    library.parted(merge, agent(ANA));
    let restored = library.restore(work);
    assert_eq!(restored.unfit, []);
    assert_eq!(library.names(work.id), format!("{ANA}:autora"));
}
