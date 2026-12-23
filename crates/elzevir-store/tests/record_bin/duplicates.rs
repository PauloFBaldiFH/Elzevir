// SPDX-License-Identifier: GPL-3.0-or-later
//! Possible duplicates (docs/specs/catalog/record-merge.md, section 11): what shares a number
//! is one group, what was told apart is not, and both follow a merge, a deletion and what
//! undoes them.

use elzevir_app::block_deletion::EmptiedAbove;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use elzevir_app::record_bin::RestoredItems;
use elzevir_app::record_duplicates::{Apart, DuplicateRecordReader, TellApart};
use elzevir_app::record_merge::MergeRefusal;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::EntityKind;
use elzevir_store::CommandFailed;

use crate::library::{Library, at, isbn_record};
use crate::merge_refusals::refusal;

/// One ISBN, written as ISBN-13 and as ISBN-10, and another.
const ISBN: &str = "978-85-7326-000-7";
const SHORT: &str = "85-7326-000-9";
const OTHER: &str = "978-85-01-00000-2";

impl Library {
    /// The groups, by the numbers of their Instances.
    fn duplicates(&self) -> Vec<Vec<i64>> {
        self.store
            .duplicate_records()
            .unwrap()
            .into_iter()
            .map(|group| group.members.iter().map(|row| row.instance.0).collect())
            .collect()
    }

    fn tell(&self, staff: StaffId, one: i64, others: &[i64]) {
        let told = from(one, others);
        assert!(matches!(
            self.run_as(staff, CatalogCommand::TellApart(told)),
            Ok(CatalogOutput::ToldApart)
        ));
    }

    /// The pairs told apart: what stands for each, by number.
    fn apart(&self) -> Vec<[i64; 2]> {
        let (rows, total) = self.store.told_apart(1).unwrap();
        assert_eq!(rows.len(), total);
        rows.into_iter()
            .map(|row| row.titles.map(|(instance, _)| instance.0))
            .collect()
    }
}

fn from(one: i64, others: &[i64]) -> TellApart {
    TellApart::From {
        one: InstanceId(one),
        others: others.iter().copied().map(InstanceId).collect(),
    }
}

/// Three records with one number between them, and the library.
fn three() -> (Library, StaffId, [i64; 3]) {
    let library = Library::new();
    let staff = library.merger();
    let ids = [
        ("9670001", "Farol", ISBN),
        ("9670002", "Farol, outra vez", SHORT),
        ("9670003", "Farol, volume 2", ISBN),
    ]
    .map(|(number, title, isbn)| {
        library.imported(&isbn_record(number, title, &[isbn], None), title)
    });
    (library, staff, ids)
}

#[test]
fn what_shares_a_number_is_one_group() {
    let library = Library::new();
    assert_eq!(library.duplicates(), Vec::<Vec<i64>>::new());
    let one = library.imported(&isbn_record("9670001", "Farol", &[ISBN], None), "Farol");
    let two = library.imported(
        &isbn_record("9670002", "Farol, outra vez", &[SHORT, OTHER], None),
        "Farol, outra vez",
    );
    let three = library.imported(&isbn_record("9670003", "Cais", &[OTHER], None), "Cais");
    library.imported(
        &isbn_record("9670004", "Sozinho", &["978-85-359-0277-8"], None),
        "Sozinho",
    );
    // A chapter carries the ISBN of its book.
    library.imported(
        &isbn_record("9670005", "Capítulo", &[ISBN], Some("(XX-Ficticia)9670001")),
        "Capítulo",
    );
    library.imported(
        &isbn_record(
            "9670006",
            "Capítulo 2",
            &[ISBN],
            Some("(XX-Ficticia)9670001"),
        ),
        "Capítulo 2",
    );
    assert_eq!(library.duplicates(), [[one, two, three]]);

    let groups = library.store.duplicate_records().unwrap();
    let group = groups.first().unwrap();
    let keys: Vec<&str> = group.keys.iter().map(|key| key.key.as_str()).collect();
    assert_eq!(keys, ["9788501000002", "9788573260007"]);
    let first = group.members.first().unwrap();
    assert_eq!(first.title, "Farol");
    assert_eq!(first.date.as_deref(), Some("1999"));
    assert_eq!(first.publisher.as_deref(), Some("Editora Fictícia"));
    assert_eq!(first.items, 0);

    // The one with an Item comes first.
    let item = library.full.plain;
    library.write(&format!(
        "UPDATE items SET instance_id = {three} WHERE id = {item};"
    ));
    library.imported(&isbn_record("9670007", "Mais um", &[], None), "Mais um");
    assert_eq!(library.duplicates(), [[three, one, two]]);
}

#[test]
fn two_told_apart_leave_the_list_until_that_is_taken_back() {
    let (library, staff, [one, two, three]) = three();
    assert_eq!(library.duplicates(), [[one, two, three]]);
    library.tell(staff, three, &[one, two]);
    assert_eq!(library.duplicates(), [[one, two]]);
    assert_eq!(library.apart(), [[one, three], [two, three]]);
    // Twice changes nothing, and no record got a new version.
    library.tell(staff, one, &[three]);
    assert_eq!(library.apart().len(), 2);
    assert_eq!(
        library.number_of("SELECT max(row_version) FROM instances WHERE id > 2"),
        1
    );
    let named = format!(
        "SELECT count(DISTINCT entity_id) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
         WHERE l.kind = 'catalog.tell_records_apart' AND e.entity_kind = 3
           AND e.entity_id IN ({one}, {two}, {three})"
    );
    assert_eq!(library.number_of(&named), 3);

    let pair = Apart::new(InstanceId(three), InstanceId(two)).unwrap();
    library
        .run_as(staff, CatalogCommand::TellApart(TellApart::Join(pair)))
        .unwrap();
    assert_eq!(library.duplicates(), [[one, two, three]]);
    assert_eq!(library.apart(), [[one, three]]);
}

#[test]
fn what_was_said_follows_a_merge_and_waits_for_the_bin() {
    let (library, staff, [one, two, three]) = three();
    library.tell(staff, three, &[two]);
    // One goes into another, and what was said of it holds for the one that stayed.
    let merged = library.merge(staff, library.merging(one, two));
    assert_eq!(library.duplicates(), Vec::<Vec<i64>>::new());
    assert_eq!(library.apart(), [[one, three]]);
    library.unmerge(staff, merged.batch);
    assert_eq!(library.duplicates(), [[one, two, three]]);
    assert_eq!(library.apart(), [[two, three]]);
    // The two of a pair merged: nothing is apart.
    let merged = library.merge(staff, library.merging(three, two));
    assert_eq!(library.apart(), Vec::<[i64; 2]>::new());
    assert_eq!(library.duplicates(), [[one, three]]);
    library.unmerge(staff, merged.batch);

    // In the bin it is in no list; back, it is as it was.
    let block = at(EntityKind::Instance, three);
    crate::block::deleted(crate::block::delete(
        &library,
        block,
        Some(EmptiedAbove::Hub),
    ));
    assert_eq!(library.duplicates(), [[one, two]]);
    assert_eq!(library.apart(), Vec::<[i64; 2]>::new());
    library.restore_with(block, RestoredItems::SameDeletion);
    assert_eq!(library.duplicates(), [[one, two, three]]);
    assert_eq!(library.apart(), [[two, three]]);
}

#[test]
fn what_cannot_be_told_apart_says_why() {
    let (library, staff, [one, two, _]) = three();
    let told = |one, others: &[i64]| CatalogCommand::TellApart(from(one, others));
    assert_eq!(
        refusal(library.run_as(staff, told(one, &[two, one]))),
        CatalogRefusal::Merge(MergeRefusal::Same)
    );
    assert_eq!(
        refusal(library.run_as(staff, told(one, &[two, 99_999]))),
        CatalogRefusal::UnknownInstance(InstanceId(99_999))
    );
    let many: Vec<i64> = (1..=65).collect();
    assert_eq!(
        refusal(library.run_as(staff, told(one, &many))),
        CatalogRefusal::Merge(MergeRefusal::TooManyApart { limit: 64 })
    );
    let nobody = library.account("cataloga", &[Permission::Cataloguing]);
    assert!(matches!(
        library.run_as(nobody, told(one, &[two])),
        Err(CommandFailed::Rejected(_))
    ));
    assert_eq!(library.number_of("SELECT count(*) FROM records_apart"), 0);
}
