// SPDX-License-Identifier: GPL-3.0-or-later
//! The spine labels a batch leaves to replace (docs/specs/catalog/call-number.md, section 46;
//! CN-18).

use elzevir_app::spine_labels::{
    LabelNews, LabelQuery, LabelStanding, LabelsTold, SpineLabelPage, TellLabels,
};
use elzevir_domain::catalog::BranchId;

use super::*;

impl Library {
    fn change(&self, item: i64, number: &str) -> BatchId {
        let batch = self.open(1);
        let done = self.apply(batch, vec![self.reviewed(item, number)], true);
        assert_eq!(items(&done.unwrap()), [item]);
        batch
    }

    fn tell(&self, items: &[(i64, Option<&str>)], news: LabelNews) -> LabelsTold {
        let items = items
            .iter()
            .map(|(item, number)| (ItemId(*item), number.map(str::to_owned)));
        let command = TellLabels {
            items: items.collect(),
            news,
            at: at(5),
        };
        let store = self.store.as_ref().unwrap();
        match store.apply(CLERK, Edit::TellLabels(command)) {
            Ok(CatalogOutput::LabelsTold(done)) => done,
            other => panic!("telling labels answered {other:?}"),
        }
    }

    fn read(&self, standing: LabelStanding, branch: Option<i64>) -> SpineLabelPage {
        let asked = LabelQuery {
            standing,
            branch: branch.map(BranchId),
            batch: None,
            page: 1,
        };
        self.store.as_ref().unwrap().spine_labels(&asked).unwrap()
    }

    /// `item: on the book > now` of the labels that stand so.
    fn labels(&self, standing: LabelStanding) -> Vec<String> {
        let show = |number: &Option<String>| number.clone().unwrap_or_else(|| "-".to_owned());
        let page = self.read(standing, None);
        let labels = page.labels.iter();
        labels
            .map(|l| format!("{}: {} > {}", l.item.0, show(&l.on_book), show(&l.number)))
            .collect()
    }
}

/// A sheet that jams changes nothing: the label waits until a person says it is on the book,
/// and no step of it writes a call number again.
#[test]
fn a_label_waits_until_a_person_says_the_new_one_is_on_the_book() {
    use LabelStanding::{Replaced, Waiting};
    let library = Library::with(3);
    assert!(library.labels(Waiting).is_empty());
    let batch = library.change(2, "340 A");
    assert_eq!(library.labels(Waiting), ["2: old 2 > 340 A"]);
    let version = "SELECT row_version FROM items WHERE id = 2";
    let written = library.count(version);

    let told = library.tell(&[(2, Some("old 2"))], LabelNews::OnTheBook);
    assert_eq!(told.other, [ItemId(2)], "the label seen has another number");
    let told = library.tell(&[(2, Some("340 A")), (3, None)], LabelNews::OnTheBook);
    assert_eq!(told.changed, [(ItemId(2), InstanceId(2))]);
    assert_eq!(told.other, [ItemId(3)], "nothing changed its number");
    let again = library.tell(&[(2, Some("340 A"))], LabelNews::OnTheBook);
    assert_eq!((again.right, again.changed.len()), (1, 0));
    assert!(library.labels(Waiting).is_empty());
    let page = library.read(Replaced, None);
    assert_eq!(page.labels[0].told, Some((at(5), Some("bia".to_owned()))));

    // It was not on the book after all.
    library.tell(&[(2, Some("340 A"))], LabelNews::Waits);
    assert_eq!(library.labels(Waiting), ["2: old 2 > 340 A"]);
    assert_eq!(library.count(version), written, "no label writes a number");
    assert_eq!(library.number(2).as_deref(), Some("340 A"));

    // Undone after the new label is on the book, it needs the old one again.
    library.tell(&[(2, Some("340 A"))], LabelNews::OnTheBook);
    library.undo(batch).unwrap();
    assert_eq!(library.labels(Waiting), ["2: 340 A > old 2"]);
}

/// The queue knows the label the book has, whatever happens to the number before a print.
#[test]
fn changes_before_a_print_need_one_label_and_a_number_that_comes_back_needs_none() {
    use LabelStanding::{CameBack, SetAside, Waiting};
    let library = Library::with(3);
    let first = library.change(2, "340 A");
    library.tell(&[(2, Some("340 A"))], LabelNews::SetAside);
    assert_eq!(library.labels(SetAside), ["2: old 2 > 340 A"]);
    assert_eq!(library.read(Waiting, None).counts, [0, 1, 0, 0]);

    let second = library.change(2, "340 B");
    assert_eq!(library.labels(Waiting), ["2: old 2 > 340 B"]);
    library.undo(second).unwrap();
    assert_eq!(library.labels(Waiting), ["2: old 2 > 340 A"]);
    library.undo(first).unwrap();
    assert!(library.labels(Waiting).is_empty());
    assert_eq!(library.labels(CameBack), ["2: old 2 > old 2"]);

    // An Item that had no number has no label, and one deleted is not in the queue.
    let fourth = library.change(4, "340 C");
    assert_eq!(library.labels(Waiting), ["4: - > 340 C"]);
    library.tell(&[(4, Some("340 C"))], LabelNews::OnTheBook);
    library.undo(fourth).unwrap();
    assert_eq!(library.labels(Waiting), ["4: 340 C > -"]);
    assert_eq!(
        library
            .tell(&[(4, None)], LabelNews::OnTheBook)
            .changed
            .len(),
        1
    );
    library.change(3, "340 D");
    library.write("DELETE FROM items WHERE id = 3");
    assert!(library.labels(Waiting).is_empty());
}

#[test]
fn the_queue_follows_the_shelf_of_each_branch() {
    use LabelStanding::Waiting;
    let library = Library::with(3);
    library.write(
        "UPDATE items SET call_number = 'z' WHERE id = 1;
         UPDATE items SET home_branch = 2 WHERE id = 3;",
    );
    let first = library.change(1, "340 A");
    library.change(2, "340 B");
    library.change(3, "340 C");
    assert_eq!(
        library.labels(Waiting),
        ["3: old 3 > 340 C", "2: old 2 > 340 B", "1: z > 340 A"]
    );
    let page = library.read(Waiting, Some(1));
    assert_eq!((page.labels.len(), page.counts), (2, [2, 0, 0, 0]));
    let names: Vec<&str> = page.branches.iter().map(|b| b.1.as_str()).collect();
    assert_eq!(names, ["Bairro", "Centro"]);
    let asked = |batch, page| {
        let asked = LabelQuery {
            standing: Waiting,
            branch: None,
            batch,
            page,
        };
        let store = library.store.as_ref().unwrap();
        store.spine_labels(&asked).unwrap().labels.len()
    };
    assert_eq!(asked(Some(first), 1), 1);
    assert_eq!(asked(None, 2), 0);
}

/// A library that applied batches before the queue existed has their labels in it.
#[test]
fn the_labels_of_earlier_batches_enter_the_queue_with_the_migration() {
    let library = Library::with(3);
    let undone = library.change(3, "340 X");
    library.undo(undone).unwrap();
    library.change(2, "340 A");
    library.change(2, "340 B");
    library.write("DROP TABLE spine_labels");
    let migration = include_str!("../../src/spine_labels.sql");
    library.write(migration);
    library.write(migration);
    assert_eq!(library.labels(LabelStanding::Waiting), ["2: old 2 > 340 B"]);
}
