// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_works` and `catalog.merge_hubs`, and their undoing
//! (docs/specs/catalog/record-merge.md, section 7).

use elzevir_app::block_deletion::{BlockDeletion, BlockVersion, EmptiedAbove};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, StatementReader, WorkChange, WorkUpdate,
};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove};
use elzevir_app::record_merge::{
    Decision, HubMerge, MergeRefusal, Merged, Read, Side, Standing, UnmergeRefusal, WorkConflict,
    WorkMerge,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::undo::WorkPart;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement, Value};

use crate::library::{Library, at, plain_record};
use crate::merge_refusals::refusal;
use crate::merge_whole::both;
use crate::whole::{assert_same, strings};

impl Library {
    fn read_work(&self, work: i64) -> Read<WorkId> {
        Read {
            id: WorkId(work),
            version: self.number_of(&format!("SELECT row_version FROM works WHERE id = {work}")),
        }
    }

    fn read_hub(&self, hub: i64) -> Read<HubId> {
        Read {
            id: HubId(hub),
            version: self.number_of(&format!("SELECT row_version FROM hubs WHERE id = {hub}")),
        }
    }

    /// The merge of `absorbed` into `kept` as they are, keeping what the kept one says and
    /// deleting a Hub left empty.
    pub(crate) fn merging_works(&self, kept: i64, absorbed: i64) -> WorkMerge {
        WorkMerge {
            kept: self.read_work(kept),
            absorbed: self.read_work(absorbed),
            decisions: [
                WorkConflict::Title,
                WorkConflict::Hub,
                WorkConflict::Classification,
                WorkConflict::Summary,
                WorkConflict::Audience,
                WorkConflict::MainContribution,
            ]
            .map(|part| Decision {
                part,
                side: Side::Kept,
            })
            .to_vec(),
            emptied: Some(EmptiedAbove::Hub),
        }
    }

    pub(crate) fn merging_hubs(&self, kept: i64, absorbed: i64) -> HubMerge {
        HubMerge {
            kept: self.read_hub(kept),
            absorbed: self.read_hub(absorbed),
            title: Some(Side::Kept),
        }
    }

    pub(crate) fn merge_titles(&self, staff: StaffId, command: CatalogCommand) -> Merged {
        match self.run_as(staff, command) {
            Ok(CatalogOutput::Merged(merged)) => merged,
            other => panic!("expected the merge, got {other:?}"),
        }
    }

    fn work_of(&self, instance: i64) -> i64 {
        self.number_of(&format!(
            "SELECT work_id FROM instances WHERE id = {instance}"
        ))
    }

    /// The values `sql` returns, with the numbers of the full record in place of its names.
    fn found(&self, sql: &str) -> Vec<String> {
        strings(&self.connection(), &self.numbered(sql))
    }
}

/// The library with the two Works free of each other, and a third one, whose number is
/// returned, that names the full Work by a relation and by a statement.
pub(crate) fn library() -> (Library, i64) {
    let library = Library::new();
    let full = library.full;
    let work = at(EntityKind::Work, full.work);
    let other = at(EntityKind::Work, full.other_work);
    library.write("DELETE FROM work_relations;");
    let statements = library
        .store
        .statements(work)
        .unwrap()
        .into_iter()
        .filter(|statement| statement.value != Value::Entity(other))
        .collect();
    library.describe(work, statements);
    let third = library.imported(&plain_record("9665001", "Terceira", "FICT-T1"), "Terceira");
    let third = library.work_of(third);
    library.write(&format!(
        "INSERT INTO work_relations (work_id, position, kind, related_work_id)
             VALUES ({third}, 0, 1, {{other_work}}), ({third}, 1, 1, {{work}}),
                    ({third}, 2, 2, {{work}});
         INSERT INTO saved_list_families (list_id, head, added)
             VALUES (1, 'w{{other_work}}', 8), (2, 'w{third}', 9);"
    ));
    library.describe(
        at(EntityKind::Work, third),
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(work),
        }],
    );
    (library, third)
}

#[test]
fn a_work_goes_into_another_and_comes_back_row_by_row() {
    let (mut library, third) = library();
    let staff = library.merger();
    let full = library.full;
    library
        .connection()
        .execute(
            "INSERT INTO hold_requests (work_id, placed_on) VALUES (?1, '2026-12-01')",
            [full.work],
        )
        .unwrap();
    let before = both(&mut library);

    let merge = library.merging_works(full.other_work, full.work);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    assert_eq!(
        library.number_of("SELECT work_id FROM hold_requests"),
        full.other_work
    );
    assert_eq!(merged.kept, at(EntityKind::Work, full.other_work));
    assert_eq!(merged.above, Some(at(EntityKind::Hub, full.hub)));
    assert_eq!(merged.moved, [at(EntityKind::Instance, full.instance)]);
    assert_eq!(merged.emptied, [], "the kept Work is in the Hub now");
    assert_eq!(library.work_of(full.instance), full.other_work);

    assert_eq!(
        library.found("SELECT title || ' ' || summary FROM works WHERE id = {other_work}"),
        ["Registro vizinho Um resumo."],
        "only the other had a summary"
    );
    for (table, named, id) in [
        ("contributions", "$.entity.work.contributions", "$.agent.id"),
        ("work_subjects", "$.entity.work.subjects", "$.id"),
    ] {
        let column = if table == "contributions" {
            "agent_id"
        } else {
            "subject_id"
        };
        let taken = library.found(&format!(
            "SELECT 'x' FROM deleted_works, json_each(image, '{named}')
             WHERE json_extract(value, '{id}') IN
                   (SELECT {column} FROM {table} WHERE work_id = {{other_work}})"
        ));
        assert_eq!(taken.len(), before[0][table].len(), "{table}");
        assert!(!taken.is_empty());
    }
    assert_eq!(
        library.number_of(&library.numbered(
            "SELECT count(*) FROM contributions WHERE work_id = {other_work} AND is_primary"
        )),
        1
    );

    // What named it names the one that stayed, once.
    assert_eq!(
        library.found(&format!(
            "SELECT kind || ' ' || related_work_id FROM work_relations WHERE work_id = {third}
             ORDER BY position"
        )),
        ["1", "2"].map(|kind| format!("{kind} {}", full.other_work))
    );
    assert_eq!(
        library.number_of(&library.numbered(
            "SELECT count(*) FROM statements WHERE entity_kind = 2 AND entity_id = {work}"
        )),
        0
    );
    assert_eq!(
        library.found("SELECT list_id || ' ' || head FROM saved_list_families ORDER BY 1"),
        [
            format!("1 h{}", full.hub),
            format!("2 h{}", full.hub),
            format!("2 w{third}")
        ]
    );
    // Its History, that of the other, of the Instance that moved and of who named it.
    for (kind, id) in [
        (2, full.other_work),
        (2, full.work),
        (1, full.hub),
        (3, full.instance),
        (2, third),
    ] {
        assert_eq!(
            library.number_of(&format!(
                "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE l.kind = 'catalog.merge_works' AND e.entity_kind = {kind}
                   AND e.entity_id = {id}"
            )),
            1,
            "{kind} {id}"
        );
    }

    let undone = library.unmerge(staff, merged.batch);
    assert_eq!(undone.unfit, []);
    assert_eq!(undone.moved, [at(EntityKind::Instance, full.instance)]);
    let after = both(&mut library);
    for (after, before) in after.iter().zip(&before) {
        assert_same(after, before);
    }
}

/// Puts the neighbour's Work in a Hub of its own, "Outro conjunto", number 71.
pub(crate) fn another_hub(library: &Library) {
    library.write(
        "INSERT INTO hubs (id, title, sort_key, title_key)
             VALUES (71, 'Outro conjunto', 'outro conjunto', 'outro conjunto');
         UPDATE works SET hub_id = 71 WHERE id = {other_work};
         INSERT INTO saved_lists (id, name) VALUES (3, 'Do outro conjunto');
         INSERT INTO saved_list_families (list_id, head, added) VALUES (3, 'h71', 1);",
    );
}

#[test]
fn a_hub_left_empty_needs_an_answer_and_goes_with_the_work() {
    let (library, _) = library();
    let staff = library.merger();
    let full = library.full;
    another_hub(&library);
    let hub = at(EntityKind::Hub, 71);
    let mut merge = library.merging_works(full.work, full.other_work);
    merge.emptied = None;
    let answer = library.run_as(staff, CatalogCommand::MergeWorks(merge.clone()));
    assert_eq!(
        refusal(answer),
        CatalogRefusal::Merge(MergeRefusal::Emptied(hub))
    );

    merge.emptied = Some(EmptiedAbove::Hub);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    assert_eq!(merged.emptied, [hub]);
    let lists = "SELECT list_id || ' ' || head FROM saved_list_families WHERE list_id = 3";
    assert_eq!(library.found(lists), [format!("3 h{}", full.hub)]);

    let undone = library.unmerge(staff, merged.batch);
    assert_eq!(undone.restored, [hub]);
    assert_eq!(library.found(lists), ["3 h71"]);
    assert_eq!(
        library.number_of(&library.numbered("SELECT hub_id FROM works WHERE id = {other_work}")),
        71
    );
}

#[test]
fn the_kept_work_takes_the_other_hub_when_the_person_says_so() {
    let (library, _) = library();
    let staff = library.merger();
    let full = library.full;
    another_hub(&library);
    let mut merge = library.merging_works(full.work, full.other_work);
    for decision in &mut merge.decisions {
        decision.side = Side::Absorbed;
    }
    // Its own Hub is the one left empty, and stays.
    merge.emptied = Some(EmptiedAbove::Stay);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    assert_eq!(merged.emptied, []);
    let kept = "SELECT hub_id || ' ' || title FROM works WHERE id = {work}";
    assert_eq!(library.found(kept), ["71 Registro vizinho"]);
    library.unmerge(staff, merged.batch);
    assert_eq!(
        library.found(kept),
        [format!("{} O registro inteiro", full.hub)]
    );
}

#[test]
fn a_merge_of_works_that_cannot_be_is_refused() {
    // The full Work relates to its neighbour, in either direction of the merge.
    let related = Library::new();
    let staff = related.merger();
    let full = related.full;
    for (kept, absorbed) in [(full.work, full.other_work), (full.other_work, full.work)] {
        let merge = related.merging_works(kept, absorbed);
        let answer = related.run_as(staff, CatalogCommand::MergeWorks(merge));
        assert_eq!(
            refusal(answer),
            CatalogRefusal::Merge(MergeRefusal::Related)
        );
    }

    let (library, _) = library();
    let staff = library.merger();
    another_hub(&library);
    let merging = || library.merging_works(full.work, full.other_work);
    let refused = |merge| refusal(library.run_as(staff, CatalogCommand::MergeWorks(merge)));
    let mut same = merging();
    same.absorbed = same.kept;
    assert_eq!(refused(same), CatalogRefusal::Merge(MergeRefusal::Same));
    let mut gone = merging();
    gone.absorbed.id = WorkId(9_999);
    assert_eq!(refused(gone), CatalogRefusal::UnknownWork(WorkId(9_999)));
    let mut stale = merging();
    stale.kept.version -= 1;
    assert!(matches!(refused(stale), CatalogRefusal::Stale { .. }));
    let mut undecided = merging();
    undecided.decisions.clear();
    let CatalogRefusal::Merge(MergeRefusal::UndecidedWork(parts)) = refused(undecided) else {
        panic!("expected the conflicts")
    };
    assert_eq!(parts[..2], [WorkConflict::Title, WorkConflict::Hub]);
    let cataloguer = library.account("so-cataloga", &[Permission::Cataloguing]);
    let answer = library.run_as(cataloguer, CatalogCommand::MergeWorks(merging()));
    assert!(answer.is_err());
    assert_eq!(
        library.number_of("SELECT count(*) FROM operation_batches"),
        0
    );
}

#[test]
fn what_changed_since_stands_in_the_way_of_undoing_a_merge_of_works() {
    let (library, third) = library();
    let staff = library.merger();
    let full = library.full;
    let merge = library.merging_works(full.other_work, full.work);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    // A part the merge did not touch may change; one it gave may not.
    for change in [
        WorkChange::Title("Título novo".to_owned()),
        WorkChange::Summary(Some("Outro resumo.".to_owned())),
    ] {
        let read = library.read_work(full.other_work);
        library
            .run(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
                work: read.id,
                row_version: read.version,
                changes: vec![change],
            })))
            .unwrap();
    }
    library
        .run(CatalogCommand::MoveInstance(InstanceMove {
            instance: InstanceId(full.instance),
            version: library.read(full.instance).version,
            to: WorkId(third),
            emptied: EmptiedWork::Keep,
        }))
        .unwrap();
    library.write(&format!(
        "DELETE FROM work_relations WHERE work_id = {third};"
    ));
    assert_eq!(
        refusal(library.try_unmerge(staff, merged.batch)),
        CatalogRefusal::Unmerge(UnmergeRefusal::Kept(vec![
            Standing::WorkChanged(vec![WorkPart::Summary]),
            Standing::Elsewhere(at(EntityKind::Instance, full.instance)),
            Standing::Named(at(EntityKind::Work, third)),
        ]))
    );
}

#[test]
fn a_hub_goes_into_another_and_comes_back_row_by_row() {
    let (mut library, third) = library();
    let staff = library.merger();
    let full = library.full;
    another_hub(&library);
    library.describe(
        at(EntityKind::Hub, 71),
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Iri("https://example.org/outro".to_owned()),
        }],
    );
    library.describe(
        at(EntityKind::Work, third),
        vec![Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(at(EntityKind::Hub, 71)),
        }],
    );
    let before = both(&mut library);
    let versions = library.read(full.other).version;

    let mut undecided = library.merging_hubs(full.hub, 71);
    undecided.title = None;
    let answer = library.run_as(staff, CatalogCommand::MergeHubs(undecided));
    assert_eq!(
        refusal(answer),
        CatalogRefusal::Merge(MergeRefusal::UndecidedHub)
    );
    let merge = library.merging_hubs(full.hub, 71);
    let merged = library.merge_titles(staff, CatalogCommand::MergeHubs(merge));
    assert_eq!(merged.moved, [at(EntityKind::Work, full.other_work)]);
    assert_eq!(merged.named, [at(EntityKind::Work, third)]);
    assert!(
        library.read(full.other).version > versions,
        "the OPAC shows the Hub that stayed"
    );
    assert_eq!(
        library.found("SELECT title FROM hubs"),
        ["O hub inteiro"],
        "one Hub"
    );
    assert_eq!(
        library.found("SELECT head FROM saved_list_families WHERE list_id = 3"),
        [format!("h{}", full.hub)]
    );

    library.unmerge(staff, merged.batch);
    let after = both(&mut library);
    for (after, before) in after.iter().zip(&before) {
        assert_same(after, before);
    }
}

fn delete(library: &Library, block: EntityRef, version: i64) {
    library
        .run(CatalogCommand::DeleteBlock(BlockDeletion {
            block,
            read: vec![BlockVersion { block, version }],
            with_items: false,
            emptied: None,
        }))
        .unwrap();
}

#[test]
fn what_comes_back_from_the_bin_follows_the_work_and_the_hub_that_stayed() {
    let (library, _) = library();
    let staff = library.merger();
    let full = library.full;
    another_hub(&library);
    // A second Instance of the full Work, in the bin before the merges.
    library
        .write("INSERT INTO instances (id, work_id, title) VALUES (900, {work}, 'Outra edição');");
    let instance = at(EntityKind::Instance, 900);
    delete(&library, instance, library.read(900).version);
    let mut merge = library.merging_works(full.other_work, full.work);
    merge.emptied = Some(EmptiedAbove::Stay);
    let merged = library.merge_titles(staff, CatalogCommand::MergeWorks(merge));
    library.restore(instance);
    assert_eq!(library.work_of(900), full.other_work);
    // It is with the Work that stayed, and stays there when the merge is undone.
    library.unmerge(staff, merged.batch);
    assert_eq!(library.work_of(900), full.other_work);

    // A Work of a Hub that went into another since.
    library.write("INSERT INTO works (id, title, hub_id) VALUES (901, 'Outra obra', 71);");
    let work = at(EntityKind::Work, 901);
    delete(&library, work, library.read_work(901).version);
    let merge = library.merging_hubs(full.hub, 71);
    library.merge_titles(staff, CatalogCommand::MergeHubs(merge));
    library.restore(work);
    assert_eq!(
        library.number_of("SELECT hub_id FROM works WHERE id = 901"),
        full.hub
    );
}

/// The columns that name a Work or a Hub, and what a merge does with them.
const NAMING: &[(&str, &str)] = &[
    ("works.hub_id", "moves"),
    ("instances.work_id", "moves"),
    ("course_entries.work_id", "moves"),
    ("work_relations.related_work_id", "moves"),
    ("work_relations.work_id", "its own: the union"),
    ("contributions.work_id", "its own: the union"),
    ("contribution_identifiers.work_id", "its own: the union"),
    ("work_languages.work_id", "its own: the union"),
    ("work_subjects.work_id", "its own: the union"),
    ("subject_identifiers.work_id", "its own: the union"),
    ("work_link_keys.owner_id", "indexes the statements"),
    (
        "lone_work_changes.work_id",
        "Works a command touched, emptied when it ends",
    ),
    (
        "deleted_instances.work_id",
        "the bin: it comes back to the one that stayed",
    ),
    (
        "capture_confirmations.work_id",
        "history, which keeps the number",
    ),
    (
        "hold_requests.work_id",
        "`merge_works`, and `circ.follow_requests` after it",
    ),
    (
        "authority_merge_works.work_id",
        "what a merge of authorities changed in it; one that went stays as it is (authority-merge.md, item 58)",
    ),
];

#[test]
fn every_column_that_names_a_work_or_a_hub_says_what_a_merge_does() {
    let library = Library::new();
    let found = strings(
        &library.connection(),
        "SELECT t.name || '.' || c.name FROM sqlite_schema t, pragma_table_info(t.name) c
         WHERE t.type = 'table' AND (
             c.name GLOB '*work_id' OR c.name GLOB '*hub_id'
             OR EXISTS (SELECT 1 FROM pragma_foreign_key_list(t.name) f
                        WHERE f.\"table\" IN ('works', 'hubs') AND f.\"from\" = c.name))",
    );
    let mut declared: Vec<&str> = NAMING.iter().map(|(column, _)| *column).collect();
    declared.sort_unstable();
    let mut found: Vec<&str> = found.iter().map(String::as_str).collect();
    found.sort_unstable();
    assert_eq!(
        found, declared,
        "move it in `record_merge/titles.rs`, or say here why it stays"
    );
}
