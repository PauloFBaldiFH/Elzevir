// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles without a record in the public search (section 12).

use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};

use elzevir_app::online_collection::title_search::LooseTitleDocuments as _;
use elzevir_app::online_collection::titles::TitleId;
use elzevir_app::search::{Effect, EffectLog as _};

use elzevir_domain::statement::{EntityKind, EntityRef};

use super::*;

impl Library {
    /// How many times `what` has the index built again.
    fn rounds(&self, what: impl FnOnce(&Self)) -> usize {
        let before = self.store.after(0, 100_000).unwrap().len();
        what(self);
        let all = self.store.after(0, 100_000).unwrap();
        all.iter()
            .skip(before)
            .filter(|logged| logged.effect == Effect::ReindexLooseTitles)
            .count()
    }

    fn delete_the_record(&self) {
        let block = EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        };
        let preview = self.store.deletion_preview(block).unwrap().unwrap();
        let deletion = BlockDeletion {
            block,
            read: preview.read,
            with_items: false,
            emptied: (!preview.emptied.is_empty()).then_some(EmptiedAbove::Stay),
        };
        let command = CatalogCommand::DeleteBlock(deletion);
        let done = self.store.submit(WriteCommand::Catalog(command)).unwrap();
        done.wait().unwrap();
    }

    fn indexed(&self) -> Vec<(i64, String, String)> {
        let all = self.store.loose_title_documents().unwrap();
        all.into_iter()
            .map(|one| (one.id.0, one.name, one.others.trim().to_owned()))
            .collect()
    }
}

#[test]
fn only_a_package_that_says_so_gives_its_titles_without_a_record() {
    let library = Library::new();
    library.record("1", "Botânica", "1234-5679");
    let rows = "Botânica\t1234-5679\t\t\t\thttps://revistas.example/b\t1\n\
                Zoologia\t\t2434-561X\t\t\thttps://revistas.example/z\t2\n";
    let load = |library: &Library| {
        let list = library.read("lista.txt", rows);
        library.apply(list, TODAY, false).unwrap();
        library.look();
    };
    assert_eq!(library.rounds(load), 0);
    assert!(library.indexed().is_empty());

    let show = |library: &Library| {
        library
            .change_package(|details| details.shows_loose = true)
            .unwrap();
    };
    assert_eq!(library.rounds(show), 1);
    let kept = library.store.package(library.package).unwrap().unwrap();
    assert!(kept.details.shows_loose);
    let zoology = (2, "Zoologia".to_owned(), "2434561X".to_owned());
    assert_eq!(library.indexed(), std::slice::from_ref(&zoology));

    // What the index found a moment ago is asked again when it is shown.
    let shown = |ids: &[i64]| {
        let ids: Vec<TitleId> = ids.iter().copied().map(TitleId).collect();
        let held = library.store.loose_titles(&ids).unwrap();
        held.into_iter().map(|one| one.id.0).collect::<Vec<_>>()
    };
    assert_eq!(shown(&[2, 1, 99]), [2]);

    // The next file is a round at its end and another when its ties are looked for; the
    // record deleted is one more.
    assert_eq!(library.rounds(load), 2);
    assert_eq!(library.rounds(Library::delete_the_record), 1);
    let botany = (1, "Botânica".to_owned(), "12345679".to_owned());
    assert_eq!(library.indexed(), [botany, zoology]);
    assert_eq!(shown(&[2, 1]), [2, 1]);

    library
        .change_package(|details| details.in_use = false)
        .unwrap();
    assert!(library.indexed().is_empty());
}
