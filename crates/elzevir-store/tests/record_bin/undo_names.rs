// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last renaming of an authority (docs/specs/catalog/undo.md, section 4).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{AgentChange, AgentUpdate, CatalogCommand, SubjectUpdate, WorkChange};
use elzevir_app::history::HistoryReader;
use elzevir_app::undo::{LeftWhy, Saved, UndoRefusal};
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_domain::statement::{EntityKind, EntityRef};

use crate::library::Library;
use crate::undo::{contribution, refusal, topic};

/// An agent in many Works, and the subject of the same authority record.
const AGENT: i64 = 900;
const SUBJECT: i64 = 901;

fn library() -> Library {
    let library = Library::new();
    library.write(&format!(
        "INSERT INTO agents (id, kind, heading, name_parts)
         VALUES ({AGENT}, 1, 'Fictícia, Ana, 1950-', '3@15');
         INSERT INTO agent_variants (agent_id, position, heading)
         VALUES ({AGENT}, 0, 'Ficticia, A.');"
    ));
    library
}

/// Joins the agent to a subject of the same name, as an authority record does.
fn joined(library: &Library) {
    library.write(&format!(
        "INSERT INTO subjects (id, kind, heading, name_parts)
         VALUES ({SUBJECT}, 2, 'Fictícia, Ana, 1950-', '3@15');
         INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version)
         VALUES ('marc21', 'FICTIONAL', '1', {SUBJECT}, {AGENT}, '{{}}', 1, 1);"
    ));
}

impl Library {
    fn rename(&self, agent: i64, heading: &str) -> i64 {
        self.run(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
            agent: AgentId(agent),
            row_version: self.version("agents", agent),
            changes: vec![AgentChange::Heading(heading.to_owned())],
            works: None,
        })))
        .unwrap();
        self.last()
    }

    fn edit(&self, changes: Vec<AgentChange>) -> i64 {
        self.run(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
            agent: AgentId(AGENT),
            row_version: self.version("agents", AGENT),
            changes,
            works: None,
        })))
        .unwrap();
        self.last()
    }

    /// What `column` has in the rows of `table`, in order.
    fn listed(&self, table: &str, column: &str) -> String {
        self.connection()
            .query_row(
                &format!(
                    "SELECT coalesce(group_concat({column}, '; '), '')
                     FROM (SELECT {column} FROM {table} ORDER BY position)"
                ),
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// Heading, parts and variant forms of an authority, as the catalog has them.
    fn name(&self, class: &str, id: i64) -> String {
        self.connection()
            .query_row(
                &format!(
                    "SELECT heading || ' / ' || name_parts || ' / ' || coalesce(
                         (SELECT group_concat(heading, '; ') FROM
                             (SELECT heading FROM {class}_variants WHERE {class}_id = {id}
                              ORDER BY position)), '')
                     FROM {class}s WHERE id = {id}"
                ),
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn versions(&self) -> (i64, i64) {
        (
            self.number_of(&format!(
                "SELECT sum(row_version) FROM works WHERE id IN ({}, {})",
                self.full.work, self.full.other_work
            )),
            self.number_of(&format!(
                "SELECT sum(row_version) FROM instances WHERE id IN ({}, {})",
                self.full.instance, self.full.other
            )),
        )
    }
}

fn stays(authority: LinkedAuthority, why: LeftWhy) -> UndoRefusal {
    UndoRefusal::Authority { authority, why }
}

const THE_AGENT: LinkedAuthority = LinkedAuthority::Agent(AgentId(AGENT));

#[test]
fn a_renaming_goes_back_with_its_parts_and_every_record_that_names_the_agent() {
    let library = library();
    let full = library.full;
    library.write(&format!(
        "INSERT INTO contributions (work_id, position, agent_id, is_primary)
         VALUES ({}, 90, {AGENT}, 0), ({}, 90, {AGENT}, 0);",
        full.work, full.other_work
    ));
    let was = library.name("agent", AGENT);
    let save = library.rename(AGENT, "Imaginária, Bia");
    let renamed = library.name("agent", AGENT);
    assert_ne!(renamed, was);
    let (works, instances) = library.versions();
    let agent = library.version("agents", AGENT);

    let undone = library.undo(save);
    assert_eq!(undone.save, save);
    assert_eq!(undone.authority, Some(THE_AGENT));
    assert_eq!(undone.blocks, []);
    assert_eq!(library.name("agent", AGENT), was);
    // Each of the two Works and of their Instances has a new version and is indexed again.
    assert_eq!(library.versions(), (works + 2, instances + 2));
    assert_eq!(library.version("agents", AGENT), agent + 1);
    for instance in [full.instance, full.other] {
        assert!(library.queued(instance) > 0);
    }
    // Both are in the History of the authority.
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM audit_entities WHERE entity_kind = {} AND entity_id = {AGENT}
             AND audit_seq IN ({save}, {})",
            AuditEntity::Agent.number(),
            library.last()
        )),
        2
    );

    // Undoing is a renaming too: undoing it gives the correction back.
    let undoing = library.last();
    assert_eq!(library.undo(undoing).authority, Some(THE_AGENT));
    assert_eq!(library.name("agent", AGENT), renamed);
}

#[test]
fn the_subject_of_the_same_record_goes_back_too_from_either_side() {
    let library = library();
    joined(&library);
    library.write(&format!(
        "INSERT INTO work_subjects (work_id, position, subject_id)
         VALUES ({}, 90, {SUBJECT});",
        library.full.other_work
    ));
    let was = (
        library.name("agent", AGENT),
        library.name("subject", SUBJECT),
    );
    let read = || {
        (
            library.name("agent", AGENT),
            library.name("subject", SUBJECT),
        )
    };

    let save = library.rename(AGENT, "Imaginária, Bia");
    let version = library.version("instances", library.full.other);
    library.undo(save);
    assert_eq!(read(), was);
    assert_eq!(
        library.version("instances", library.full.other),
        version + 1,
        "the record names only the subject"
    );

    library
        .run(CatalogCommand::UpdateSubject(Box::new(SubjectUpdate {
            subject: SubjectId(SUBJECT),
            row_version: library.version("subjects", SUBJECT),
            changes: vec![AgentChange::Heading("Imaginária, Bia".to_owned())],
            works: None,
        })))
        .unwrap();
    let save = library.last();
    assert_eq!(
        library.undo(save).authority,
        Some(LinkedAuthority::Subject(SubjectId(SUBJECT)))
    );
    assert_eq!(read(), was);
}

#[test]
fn a_subject_that_joined_the_record_since_follows_the_heading() {
    let library = library();
    let save = library.rename(AGENT, "Fictícia, Ana, 1950-2020");
    joined(&library);
    library.write(&format!(
        "UPDATE subjects SET heading = 'Fictícia, Ana, 1950-2020' WHERE id = {SUBJECT};
         INSERT INTO subject_variants (subject_id, position, heading)
         VALUES ({SUBJECT}, 0, 'Do registro');"
    ));
    library.undo(save);
    assert_eq!(
        library.name("subject", SUBJECT),
        "Fictícia, Ana, 1950- / 3@15 / Do registro"
    );
}

#[test]
fn a_heading_changed_since_taken_or_merged_away_does_not_go_back() {
    let library = library();
    let first = library.rename(AGENT, "Imaginária, Bia");
    let second = library.rename(AGENT, "Imaginária, Beatriz");
    let now = library.name("agent", AGENT);
    assert_eq!(
        refusal(library.try_undo(first)),
        stays(THE_AGENT, LeftWhy::Changed(Some(second)))
    );
    // Someone else is now called what the agent was.
    library.write("INSERT INTO agents (id, kind, heading) VALUES (950, 1, 'Imaginária, Bia');");
    assert_eq!(
        refusal(library.try_undo(second)),
        stays(
            THE_AGENT,
            LeftWhy::HeadingTaken {
                heading: "Imaginária, Bia".to_owned(),
                other: LinkedAuthority::Agent(AgentId(950)),
            }
        )
    );
    assert_eq!(library.name("agent", AGENT), now, "refusals wrote nothing");

    library
        .run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents {
                from: AgentId(AGENT),
                into: AgentId(950),
            },
            from_version: library.version("agents", AGENT),
            into_version: library.version("agents", 950),
        })))
        .unwrap();
    assert_eq!(
        refusal(library.try_undo(second)),
        stays(THE_AGENT, LeftWhy::Gone)
    );
    assert_eq!(library.number_of("SELECT count(*) FROM last_renamings"), 0);
}

#[test]
fn a_form_that_a_merge_gave_since_stays() {
    let library = library();
    let save = library.rename(AGENT, "Imaginária, Bia");
    library.write("INSERT INTO agents (id, kind, heading) VALUES (950, 1, 'Outra forma');");
    library
        .run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents {
                from: AgentId(950),
                into: AgentId(AGENT),
            },
            from_version: library.version("agents", 950),
            into_version: library.version("agents", AGENT),
        })))
        .unwrap();
    library.undo(save);
    let name = library.name("agent", AGENT);
    assert!(
        name.starts_with("Fictícia, Ana, 1950- / 3@15 / ") && name.contains("Outra forma"),
        "{name}"
    );
    assert!(!name.contains("Bia"), "{name}");
}

#[test]
fn a_renaming_that_changes_nothing_has_nothing_to_undo() {
    let library = library();
    let same = library.rename(AGENT, "Fictícia, Ana, 1950-");
    assert_eq!(
        refusal(library.try_undo(same)),
        UndoRefusal::NothingKept(same)
    );
}

#[test]
fn a_work_saved_before_a_renaming_and_the_renaming_go_back_apart() {
    let library = library();
    let work = library.full.work;
    let people = library.edit_work(vec![
        WorkChange::Contributions(vec![contribution("Imaginária, Bia")]),
        WorkChange::Subjects(vec![topic("Vilas")]),
    ]);
    let agent = library.number_of("SELECT id FROM agents WHERE heading = 'Imaginária, Bia'");
    let renaming = library.rename(agent, "Imaginária, Beatriz");
    library.undo(renaming);
    assert!(
        library
            .name("agent", agent)
            .starts_with("Imaginária, Bia /")
    );
    library.undo(people);
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM contributions WHERE work_id = {work} AND agent_id = {agent}"
        )),
        0
    );
}

fn terms(terms: &[&str]) -> AgentChange {
    AgentChange::SearchTerms(terms.iter().map(|term| (*term).to_owned()).collect())
}

fn identifiers(values: &[&str]) -> AgentChange {
    AgentChange::Identifiers(values.iter().map(|value| (*value).to_owned()).collect())
}

#[test]
fn one_save_goes_back_whole_with_its_search_terms_and_identifiers() {
    let library = library();
    library.edit(vec![
        terms(&["Bia fictícia", "Apelido"]),
        identifiers(&["(FICTIONAL)1"]),
    ]);
    let read = || {
        (
            library.name("agent", AGENT),
            library.listed("agent_search_terms", "term"),
            library.listed("agent_own_identifiers", "value"),
        )
    };
    let was = read();
    assert_eq!(was.1, "Bia fictícia; Apelido");
    // The new heading is no longer a term.
    let save = library.edit(vec![
        AgentChange::Heading("Bia Fictícia".to_owned()),
        identifiers(&["(FICTIONAL)2"]),
    ]);
    let saved = read();
    assert_eq!(
        (saved.1.as_str(), saved.2.as_str()),
        ("Apelido", "(FICTIONAL)2")
    );
    library.undo(save);
    assert_eq!(read(), was);
    library.undo(library.last());
    assert_eq!(read(), saved, "undoing is a save too");
}

#[test]
fn a_save_of_terms_or_identifiers_alone_goes_back_and_is_a_change_since() {
    let library = library();
    let renaming = library.rename(AGENT, "Imaginária, Bia");
    let save = library.edit(vec![terms(&["Apelido"]), identifiers(&["(FICTIONAL)1"])]);
    assert_eq!(
        refusal(library.try_undo(renaming)),
        stays(THE_AGENT, LeftWhy::Changed(Some(save)))
    );
    library.undo(save);
    assert_eq!(library.listed("agent_search_terms", "term"), "");
    assert_eq!(library.listed("agent_own_identifiers", "value"), "");
    assert!(
        library
            .name("agent", AGENT)
            .starts_with("Imaginária, Bia /")
    );
}

#[test]
fn the_identifiers_of_the_record_go_back_and_the_export_says_them_again() {
    let library = library();
    joined(&library);
    library.edit(vec![terms(&["Apelido"]), identifiers(&["(FICTIONAL)2"])]);
    let save = library.edit(vec![terms(&[]), identifiers(&[])]);
    assert_eq!(library.listed("authority_identifiers", "value"), "");
    let withdrawn = "SELECT count(*) FROM authority_withdrawn_identifiers";
    assert_eq!(library.number_of(withdrawn), 1);
    library.undo(save);
    assert_eq!(
        library.listed("authority_identifiers", "value"),
        "(FICTIONAL)2"
    );
    assert_eq!(library.number_of(withdrawn), 0);
    for class in ["agent", "subject"] {
        assert_eq!(
            library.listed(&format!("{class}_search_terms"), "term"),
            "Apelido"
        );
    }
}

/// What a screen offers to undo (item 24): the last save of what was written, whoever else
/// it belongs to, and what of it is still there to go back.
#[test]
fn the_last_save_of_a_block_or_an_authority_is_read_with_its_names() {
    let library = library();
    let agent = Saved::Authority(LinkedAuthority::Agent(AgentId(AGENT)));
    let work = Saved::Block(EntityRef {
        entity: EntityKind::Work,
        id: library.full.work,
    });
    assert_eq!(library.store.last_save(&[agent]).unwrap(), None);

    let edited = library.edit_work(vec![WorkChange::Title("Outro título".to_owned())]);
    let renamed = library.rename(AGENT, "Fictícia, Bia");
    assert_eq!(library.store.last_save(&[work]).unwrap(), Some(edited));
    let newest = library.store.last_save(&[agent, work]).unwrap();
    assert_eq!(newest, Some(renamed), "the newest of the two");

    let kept = |save| library.store.save(save).unwrap().map(|found| found.kept);
    assert_eq!(kept(edited), Some(vec![(work, "Outro título".to_owned())]));
    assert_eq!(
        kept(renamed),
        Some(vec![(agent, "Fictícia, Bia".to_owned())])
    );

    // Undone, its entry is still read, with nothing left to go back; and none that never was.
    library.undo(edited);
    assert_eq!(kept(edited), Some(Vec::new()));
    assert_eq!(kept(library.last() + 1), None);
}
