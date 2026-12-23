// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_instances` and `catalog.undo_merge` (docs/specs/catalog/record-merge.md):
//! the commands, and what a merge leaves in the bin, the hosts and the History.

use elzevir_app::block_deletion::EmptiedAbove;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::host_view::ShownHost;
use elzevir_app::linking::LinkReader;
use elzevir_app::opac::{Missing, missing};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::record_bin::{PurgeDeletion, RestoreRefusal, RestoredItems};
use elzevir_app::record_merge::{
    Decision, InstanceMerge, Merged, ReadInstance, Side, Standing, UndoMerge, UnmergeRefusal,
    Unmerged,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::undo::InstancePart;
use elzevir_domain::catalog::{BatchId, InstanceId};
use elzevir_domain::statement::EntityKind;

use crate::library::{Answer, Library, at, following_record, part_record, plain_record};
use crate::merge_refusals::refusal;

impl Library {
    /// Who merges in these tests.
    pub(crate) fn merger(&self) -> StaffId {
        self.account("funde", &[Permission::MergeRecords])
    }

    pub(crate) fn read(&self, instance: i64) -> ReadInstance {
        ReadInstance {
            id: InstanceId(instance),
            version: self.number_of(&format!(
                "SELECT row_version FROM instances WHERE id = {instance}"
            )),
        }
    }

    /// The merge of `absorbed` into `kept` as they are, keeping what the kept one says and
    /// deleting the blocks left empty.
    pub(crate) fn merging(&self, kept: i64, absorbed: i64) -> InstanceMerge {
        InstanceMerge {
            kept: self.read(kept),
            absorbed: self.read(absorbed),
            decisions: [
                InstancePart::Title,
                InstancePart::Edition,
                InstancePart::Place,
                InstancePart::Publisher,
                InstancePart::Date,
                InstancePart::Extent,
                InstancePart::Series,
                InstancePart::OpacHidden,
            ]
            .map(|part| Decision {
                part,
                side: Side::Kept,
            })
            .to_vec(),
            emptied: Some(EmptiedAbove::Hub),
        }
    }

    pub(crate) fn merge(&self, staff: StaffId, merge: InstanceMerge) -> Merged {
        match self.run_as(staff, CatalogCommand::MergeInstances(merge)) {
            Ok(CatalogOutput::Merged(merged)) => merged,
            other => panic!("expected the merge, got {other:?}"),
        }
    }

    pub(crate) fn try_unmerge(&self, staff: StaffId, batch: BatchId) -> Answer {
        self.run_as(staff, CatalogCommand::UndoMerge(UndoMerge { batch }))
    }

    pub(crate) fn unmerge(&self, staff: StaffId, batch: BatchId) -> Unmerged {
        match self.try_unmerge(staff, batch) {
            Ok(CatalogOutput::Unmerged(unmerged)) => unmerged,
            other => panic!("expected the undoing, got {other:?}"),
        }
    }

    /// The number of the record titled `title`, imported now from `record`.
    pub(crate) fn imported(&self, record: &[u8], title: &str) -> i64 {
        self.import(record);
        self.number_of(&format!(
            "SELECT max(id) FROM instances WHERE title = '{title}'"
        ))
    }
}

fn unmerge_refusal(answer: Answer) -> UnmergeRefusal {
    match refusal(answer) {
        CatalogRefusal::Unmerge(refusal) => refusal,
        other => panic!("expected a refusal of the undoing, got {other:?}"),
    }
}

#[test]
fn the_answers_decide_and_the_rest_adds_up() {
    let library = Library::new();
    let staff = library.merger();
    let full = library.full;
    let mut merge = library.merging(full.other, full.instance);
    for decision in &mut merge.decisions {
        if decision.part == InstancePart::Title {
            decision.side = Side::Absorbed;
        }
    }
    let merged = library.merge(staff, merge);
    assert_eq!(merged.kept, at(EntityKind::Instance, full.other));
    assert_eq!(merged.moved.len(), 2);
    assert_eq!(
        merged.emptied,
        [
            at(EntityKind::Work, full.work),
            at(EntityKind::Hub, full.hub)
        ]
    );
    let one = library
        .store
        .instance(InstanceId(full.other))
        .unwrap()
        .unwrap();
    assert_eq!(one.title, "O registro inteiro");
    assert_eq!(
        library.number_of(&format!(
            "SELECT edition = '2. ed.' FROM instances WHERE id = {}",
            full.other
        )),
        1
    );
    assert!(!one.opac_hidden, "the kept one was shown, and it decided");
    assert!(
        library
            .store
            .instance(InstanceId(full.instance))
            .unwrap()
            .is_none()
    );
    // Its History, that of the other and that of each Item that changed record.
    for (kind, id) in [
        (3, full.other),
        (3, full.instance),
        (2, full.work),
        (4, full.item),
        (4, full.plain),
    ] {
        assert_eq!(
            library.number_of(&format!(
                "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE l.kind = 'catalog.merge_instances' AND e.entity_kind = {kind}
                   AND e.entity_id = {id}"
            )),
            1,
            "{kind} {id}"
        );
    }
}

#[test]
fn what_a_merge_put_in_the_bin_comes_back_only_by_undoing_it() {
    let library = Library::new();
    let staff = library.merger();
    let full = library.full;
    // One Item was in the bin before the merge.
    library.delete(&[full.plain]);
    let merged = library.merge(staff, library.merging(full.other, full.instance));
    let into = RestoreRefusal::Merged {
        into: at(EntityKind::Instance, full.other),
        batch: merged.batch,
    };
    let seq = library.number_of("SELECT max(audit_seq) FROM record_merges");
    for answer in [
        library.try_restore(
            at(EntityKind::Instance, full.instance),
            RestoredItems::SameDeletion,
        ),
        library.try_restore(at(EntityKind::Work, full.work), RestoredItems::None),
        library.try_restore_deletion(seq, true),
    ] {
        assert_eq!(refusal(answer), CatalogRefusal::Restore(into.clone()));
    }
    // That Item comes back to the record that stayed.
    let restored = library.restore(at(EntityKind::Item, full.plain));
    assert_eq!(restored.records, [InstanceId(full.other)]);
    assert_eq!(
        library.number_of(&format!(
            "SELECT instance_id FROM items WHERE id = {}",
            full.plain
        )),
        full.other
    );
}

/// The bin keeps whether the public saw the record, by its flag or by a rule that hid every
/// copy (record-bin.md, item 58): a merge takes the copies first, and must not forget it.
#[test]
fn a_record_whose_copies_a_rule_hid_goes_to_the_bin_as_hidden() {
    let library = Library::new();
    let staff = library.merger();
    let kept = library.full.other;
    let gone = library.imported(&plain_record("77", "Livro sumido", "S-1"), "Livro sumido");
    let bin = format!("SELECT was_hidden FROM deleted_instances WHERE id = {gone}");
    library.write(&format!(
        "UPDATE items SET lost = 1 WHERE instance_id = {gone};"
    ));
    let shown = library.merge(staff, library.merging(kept, gone));
    assert_eq!(library.number_of(&bin), 0);
    library.unmerge(staff, shown.batch);

    library.write("INSERT INTO opac_item_rules (criterion) VALUES ('lost');");
    library.merge(staff, library.merging(kept, gone));
    assert_eq!(library.number_of(&bin), 1);
    assert_eq!(
        library.number_of("SELECT count(*) FROM opac_record_changes"),
        0
    );
}

/// Where the old number leads (record-merge.md, items 39 and 40) depends on who asks, when
/// a rule hides the record that stayed: only the exempt categories see it.
#[test]
fn the_old_number_leads_to_a_record_a_rule_hides_only_for_who_sees_it() {
    let library = Library::new();
    let staff = library.merger();
    let kept = library.full.other;
    let gone = library.imported(&plain_record("77", "Livro sumido", "S-1"), "Livro sumido");
    library.merge(staff, library.merging(kept, gone));
    let answer = |sight| missing(&library.store, InstanceId(gone), sight).unwrap();
    let there = Missing::Merged(InstanceId(kept));
    assert_eq!(answer(OpacSight::Public), there);

    library.write(&format!(
        "UPDATE items SET lost = 1 WHERE instance_id = {kept};
         INSERT INTO opac_item_rules (criterion) VALUES ('lost');"
    ));
    assert_eq!(answer(OpacSight::Public), Missing::Unknown);
    assert_eq!(answer(OpacSight::Exempt), there);

    library.write(&format!(
        "UPDATE instances SET opac_hidden = 1 WHERE id = {kept};"
    ));
    assert_eq!(answer(OpacSight::Exempt), Missing::Unknown);
}

#[test]
fn a_merge_is_undone_once_and_not_after_its_record_went_for_good() {
    let library = Library::new();
    let staff = library.merger();
    let purger = library.account("purga", &[Permission::PurgeBin]);
    let full = library.full;
    assert_eq!(
        unmerge_refusal(library.try_unmerge(staff, BatchId(1))),
        UnmergeRefusal::Unknown(BatchId(1))
    );
    let first = library.merge(staff, library.merging(full.other, full.instance));
    let undone = library.unmerge(staff, first.batch);
    assert_eq!(undone.unfit, []);
    assert_eq!(
        undone.restored,
        first.emptied.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!(
        unmerge_refusal(library.try_unmerge(staff, first.batch)),
        UnmergeRefusal::Undone(first.batch)
    );

    let second = library.merge(staff, library.merging(full.other, full.instance));
    let deletion = library.number_of("SELECT max(audit_seq) FROM record_merges");
    library
        .run_as(
            purger,
            CatalogCommand::PurgeDeletion(PurgeDeletion { deletion }),
        )
        .unwrap();
    assert_eq!(
        unmerge_refusal(library.try_unmerge(staff, second.batch)),
        UnmergeRefusal::Purged(second.batch)
    );
    // The number still leads to the record that stayed.
    assert_eq!(
        library.number_of(&format!(
            "SELECT kept_id FROM record_merges WHERE absorbed_id = {} AND active = 1",
            full.instance
        )),
        full.other
    );
}

#[test]
fn entries_that_name_the_absorbed_record_lead_to_the_one_that_stayed() {
    let library = Library::new();
    let staff = library.merger();
    let host = |number: &str, title: &str, barcode: &str| {
        library.imported(&plain_record(number, title, barcode), title)
    };
    let first = host("9661001", "Revista A", "FICT-A1");
    let second = host("9661002", "Revista B", "FICT-B1");
    let third = host("9661003", "Revista C", "FICT-C1");
    let part = |number: &str, title: &str| {
        library.imported(&part_record(number, title, "(XX-Ficticia)9661001"), title)
    };
    let article = part("9661010", "Artigo");
    let hosts = |of: i64| {
        library.number_of(&format!(
            "SELECT coalesce(max(host_id), 0) FROM instance_hosts WHERE part_id = {of}"
        ))
    };
    assert_eq!(hosts(article), first);
    let version = library.read(article).version;

    let one = library.merge(staff, library.merging(second, first));
    assert_eq!(hosts(article), second);
    assert!(library.read(article).version > version);
    let two = library.merge(staff, library.merging(third, second));
    assert_eq!(hosts(article), third, "through both");
    // An entry written now that names the first number too.
    let later = part("9661011", "Outro artigo");
    assert_eq!(hosts(later), third);

    assert_eq!(
        unmerge_refusal(library.try_unmerge(staff, one.batch)),
        UnmergeRefusal::Kept(vec![Standing::KeptAbsorbed(two.batch)])
    );
    library.unmerge(staff, two.batch);
    assert_eq!((hosts(article), hosts(later)), (second, second));
    library.unmerge(staff, one.batch);
    assert_eq!((hosts(article), hosts(later)), (first, first));
}

/// The titles before and after a record in its line of titles.
fn chain(library: &Library, instance: i64) -> Vec<String> {
    let steps = library.store.chain_of(InstanceId(instance)).unwrap();
    steps
        .iter()
        .map(|step| match &step.other {
            ShownHost::Linked(linked) => linked.title.clone(),
            ShownHost::Described(described) => {
                format!("({})", described.title.clone().unwrap_or_default())
            }
        })
        .collect()
}

#[test]
fn links_that_name_the_absorbed_record_are_read_on_both_sides_of_the_one_that_stayed() {
    let library = Library::new();
    let staff = library.merger();
    let first = library.imported(
        &plain_record("9661001", "Revista A", "FICT-A1"),
        "Revista A",
    );
    let second = library.imported(
        &plain_record("9661002", "Revista B", "FICT-B1"),
        "Revista B",
    );
    let next = library.imported(
        &following_record("9661020", "Jornal", "Revista A", "(XX-Ficticia)9661001"),
        "Jornal",
    );
    assert_eq!(chain(&library, first), ["Revista A", "Jornal"]);

    let merged = library.merge(staff, library.merging(second, first));
    assert_eq!(chain(&library, next), ["Revista B", "Jornal"]);
    assert_eq!(chain(&library, second), ["Revista B", "Jornal"]);

    library.unmerge(staff, merged.batch);
    assert_eq!(chain(&library, next), ["Revista A", "Jornal"]);
    assert_eq!(chain(&library, first), ["Revista A", "Jornal"]);
    assert_eq!(chain(&library, second), Vec::<String>::new());
}
