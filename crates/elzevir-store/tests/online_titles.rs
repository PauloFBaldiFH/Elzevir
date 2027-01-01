// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of titles of a package through the writer, from the file to the catalog
//! (docs/specs/acquisitions/electronic-resources.md, section 7), with invented names.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_app::online_collection::packages::{
    PackageCommand, PackageDetails, PackageId, PackageRefusal,
};
use elzevir_app::online_collection::titles::{
    FileEnd, ListId, ListState, PackageTitle, SLICE, Tie, TitleCommand, TitleFilter, TitleQuery,
    TitlesDone, TitlesRefusal, keyed, read_file,
};
use elzevir_app::online_collection::{
    OnlineCollection, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::kbart::ProblemKind;
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

#[path = "online_titles/access.rs"]
mod access;
#[path = "online_titles/costs.rs"]
mod costs;
#[path = "online_titles/loose.rs"]
mod loose;
#[path = "online_titles/usage.rs"]
mod usage;

const TODAY: Date = date(2027, 3, 10);
const HEAD: &str = "publication_title\tprint_identifier\tonline_identifier\t\
                    date_first_issue_online\tdate_last_issue_online\ttitle_url\ttitle_id\n";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    staff: StaffId,
    package: PackageId,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: "pacotes".to_owned(),
                password_hash: String::new(),
                permissions: Permission::ALL.iter().copied().collect(),
            }))
            .unwrap()
            .wait();
        let Ok(WriteOutput::StaffCreated(staff)) = created else {
            panic!("expected an account, got {created:?}")
        };
        let module = Module::ElectronicResources;
        let kept = store.modules().unwrap();
        let state = kept.iter().find(|state| state.module == module).unwrap();
        let row_version = state.row_version;
        let on = ModuleCommand::Switch {
            module,
            on: true,
            row_version,
        };
        store.change_module(staff, on).unwrap();
        let details = PackageDetails {
            name: "Periódicos Fictícios".to_owned(),
            in_use: true,
            ..PackageDetails::default()
        };
        let command = OnlineCommand::Package(PackageCommand::Add(details));
        let Ok(OnlineOutput::Package(package)) = store.change_online(staff, command) else {
            panic!("expected a package")
        };
        Self {
            dir,
            store,
            staff,
            package,
        }
    }

    fn send(&self, command: TitleCommand) -> Result<TitlesDone, TitlesRefusal> {
        let done = self
            .store
            .change_online(self.staff, OnlineCommand::Titles(command));
        match done {
            Ok(OnlineOutput::Titles(done)) => Ok(done),
            Err(OnlineError::Refused(OnlineRefusal::Titles(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn begin(&self, file: &str) -> Result<ListId, TitlesRefusal> {
        self.send(TitleCommand::Begin {
            package: self.package,
            file: file.to_owned(),
            total: 0,
            on: TODAY,
        })
        .map(|done| done.list.unwrap())
    }

    /// Reads the file with these rows to its end.
    fn read(&self, file: &str, rows: &str) -> ListId {
        let read = read_file(format!("{HEAD}{rows}").as_bytes()).unwrap();
        let list = self.begin(file).unwrap();
        let rows = keyed(read.titles);
        let slices: Vec<_> = rows.chunks(SLICE).collect();
        for (at, slice) in slices.iter().enumerate() {
            let end = (at + 1 == slices.len()).then(|| FileEnd::of(read.problems.clone()));
            let rows = slice.to_vec();
            self.send(TitleCommand::Read { list, rows, end }).unwrap();
        }
        list
    }

    fn apply(&self, list: ListId, on: Date, many_leave: bool) -> Result<usize, TitlesRefusal> {
        let command = TitleCommand::Apply {
            list,
            on,
            many_leave,
        };
        let mut slices = 1;
        while !self.send(command.clone())?.is_finished {
            slices += 1;
        }
        Ok(slices)
    }

    fn look(&self) {
        let mut after = None;
        loop {
            let package = self.package;
            let done = self
                .send(TitleCommand::LookAgain { package, after })
                .unwrap();
            if done.is_finished {
                break;
            }
            after = done.next;
        }
    }

    fn titles(&self, show: TitleFilter, words: &str) -> Vec<PackageTitle> {
        let query = TitleQuery {
            words: words.to_owned(),
            show,
            offset: 0,
        };
        let page = self.store.package_titles(self.package, &query).unwrap();
        assert!(page.titles.len() <= 50);
        page.titles
    }

    fn names(&self, show: TitleFilter, words: &str) -> Vec<String> {
        let titles = self.titles(show, words);
        titles.into_iter().map(|one| one.title.title).collect()
    }

    fn last(&self) -> (ListState, [u64; 5]) {
        let list = self.store.last_title_list(self.package).unwrap().unwrap();
        let numbers = [list.total, list.new, list.changed, list.same, list.gone];
        (list.state, numbers)
    }

    /// A serial of the catalog with this ISSN.
    fn record(&self, number: &str, title: &str, issn: &str) {
        let data = |tag: &[u8; 3], value: &str| Field::Data {
            tag: Tag::new(*tag),
            indicators: *b"  ",
            subfields: vec![Subfield {
                code: b'a',
                value: value.as_bytes().to_vec(),
            }],
        };
        let mut out = Vec::new();
        Record {
            leader: *b"00000nas a2200000 a 4500",
            fields: vec![
                Field::Control {
                    tag: Tag::new(*b"001"),
                    value: number.as_bytes().to_vec(),
                },
                data(b"022", issn),
                data(b"245", title),
            ],
        }
        .write_iso2709(&mut out)
        .unwrap();
        let report = import_marc21(out.as_slice(), &self.store, &ImportOptions::default()).unwrap();
        assert_eq!(report.imported, 1);
    }
}

#[test]
fn a_file_changes_nothing_until_it_is_used_and_the_next_one_is_compared_with_it() {
    let library = Library::new();
    let first = library.read(
        "janeiro.txt",
        "Revista Alfa\t\t2345-6789\t1998\t\thttps://a.example\tA\n\
         Revista Beta\t1234-5679\t\t2000\t\t\t\n\
         Revista Gama\t\t\t\t\tftp://g.example\t\n",
    );
    assert_eq!(library.last(), (ListState::Waiting, [3, 3, 0, 0, 0]));
    assert!(library.titles(TitleFilter::There, "").is_empty());
    let list = library.store.last_title_list(library.package).unwrap();
    let list = list.unwrap();
    assert_eq!(list.problem_count, 1);
    assert_eq!(list.problems[0].kind, ProblemKind::Address);
    assert_eq!(library.store.title_list_sample(&list).unwrap().new.len(), 3);
    library.apply(first, TODAY, false).unwrap();
    assert_eq!(
        library.names(TitleFilter::There, ""),
        ["Revista Alfa", "Revista Beta", "Revista Gama"]
    );
    assert_eq!(library.names(TitleFilter::There, "GAMA revista").len(), 1);
    assert_eq!(library.names(TitleFilter::There, "2345-6789").len(), 1);

    // One changed its name and address by the number of the vendor, one is the same by its
    // printed number, one left, and one is new.
    let second = library.read(
        "fevereiro.txt",
        "Alfa: revista\t\t2345-6789\t1998\t\thttps://b.example\tA\n\
         Revista Beta\t1234-5679\t\t2000\t\t\t\n\
         Revista Delta\t\t\t\t\t\t\n",
    );
    assert_eq!(library.last(), (ListState::Waiting, [3, 1, 1, 1, 1]));
    let refusal = library.apply(second, TODAY, false).unwrap_err();
    assert_eq!(refusal, TitlesRefusal::ManyLeave { gone: 1, of: 3 });
    assert_eq!(library.names(TitleFilter::There, "gama").len(), 1);
    library.apply(second, TODAY, true).unwrap();
    assert_eq!(library.last().0, ListState::Done);
    assert_eq!(
        library.names(TitleFilter::There, ""),
        ["Alfa: revista", "Revista Beta", "Revista Delta"]
    );
    let left = library.titles(TitleFilter::Left, "");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].left_on, Some(TODAY));

    // What comes back has no day any more, and is the same title.
    let third = library.read(
        "marco.txt",
        "Alfa: revista\t\t2345-6789\t1998\t\thttps://b.example\tA\n\
         Revista Beta\t1234-5679\t\t2000\t\t\t\n\
         Revista Gama\t\t\t\t\t\t\n\
         Revista Delta\t\t\t\t\t\t\n",
    );
    assert_eq!(library.last(), (ListState::Waiting, [4, 0, 1, 3, 0]));
    library.apply(third, TODAY, false).unwrap();
    let back = library.titles(TitleFilter::There, "gama");
    assert_eq!((back[0].id, back[0].left_on), (left[0].id, None));

    // A package with a list stays.
    let package = library.store.package(library.package).unwrap().unwrap();
    let delete = OnlineCommand::Package(PackageCommand::Delete {
        id: library.package,
        row_version: package.row_version,
    });
    assert_eq!(
        library.store.change_online(library.staff, delete),
        Err(OnlineRefusal::from(PackageRefusal::HasTitles(4)).into())
    );
}

#[test]
fn a_long_file_enters_in_slices_and_one_midway_is_neither_replaced_nor_discarded() {
    use std::fmt::Write as _;
    let library = Library::new();
    let mut rows = String::new();
    for number in 0..120 {
        writeln!(rows, "Título {number:03}\t\t\t\t\t\tN{number}").unwrap();
    }
    // One nobody used gives its place to the next.
    let forgotten = library.read("errado.txt", "Outro\t\t\t\t\t\t\n");
    let list = library.read("certo.txt", &rows);
    let use_it = |list| TitleCommand::Apply {
        list,
        on: TODAY,
        many_leave: false,
    };
    assert_eq!(
        library.send(use_it(forgotten)),
        Err(TitlesRefusal::UnknownList)
    );
    assert!(!library.send(use_it(list)).unwrap().is_finished);
    assert!(!library.send(use_it(list)).unwrap().is_finished);
    assert_eq!(library.titles(TitleFilter::There, "").len(), 50);
    assert_eq!(
        library.begin("outro.txt"),
        Err(TitlesRefusal::AnotherMidway(list))
    );
    assert_eq!(
        library.send(TitleCommand::Discard { list }),
        Err(TitlesRefusal::NotNow(ListState::Entering))
    );
    library.apply(list, TODAY, false).unwrap();
    let counts = library.store.title_counts(library.package).unwrap();
    assert_eq!((counts.there, counts.left), (120, 0));

    let next = library.read("vazio.txt", "Título 000\t\t\t\t\t\tN0\n");
    library.send(TitleCommand::Discard { list: next }).unwrap();
    assert_eq!(
        library
            .store
            .last_title_list(library.package)
            .unwrap()
            .unwrap()
            .id,
        list
    );
}

#[test]
fn titles_are_tied_by_number_and_what_was_said_by_hand_stays() {
    let library = Library::new();
    library.record("1", "Revista Alfa (catálogo)", "2345-6789");
    library.record("2", "Revista Beta (catálogo)", "1234-5679");
    let rows = "Revista Alfa\t1234-5679\t2345-6789\t\t\t\tA\n\
                Revista Beta\t1234-5679\t9999-9994\t\t\t\tB\n\
                Revista Gama\t\t3333-3333\t\t\t\tC\n";
    let list = library.read("lista.txt", rows);
    library.apply(list, TODAY, false).unwrap();
    library.look();
    let tied = |words: &str| {
        let title = library.titles(TitleFilter::There, words).remove(0);
        (title.tie, title.instance.map(|(_, name)| name))
    };
    // The online number first, and the printed one when nothing has it.
    assert_eq!(
        tied("alfa"),
        (Tie::Found, Some("Revista Alfa (catálogo)".to_owned()))
    );
    assert_eq!(
        tied("beta"),
        (Tie::Found, Some("Revista Beta (catálogo)".to_owned()))
    );
    assert_eq!(tied("gama"), (Tie::Missing, None));
    let gama = library.titles(TitleFilter::Untied, "").remove(0);

    // Two records with its number are a doubt, with both to choose from.
    library.record("3", "Gama, um", "3333-3333");
    library.record("4", "Gama, dois", "3333-3333");
    library.look();
    assert_eq!(tied("gama"), (Tie::Doubt, None));
    let offered = library.store.title_candidates(gama.id).unwrap();
    assert_eq!(offered.len(), 2);
    let tie = |instance| TitleCommand::Tie {
        title: gama.id,
        instance,
    };
    assert_eq!(
        library.send(tie(Some(InstanceId(999)))),
        Err(TitlesRefusal::UnknownInstance)
    );
    library.send(tie(Some(offered[1].0))).unwrap();
    assert_eq!(tied("gama").0, Tie::Chosen);

    // Another number in the next file: what was found is looked for again, and what was
    // chosen stays.
    let list = library.read(
        "seguinte.txt",
        "Revista Alfa\t\t8888-8888\t\t\t\tA\n\
         Revista Beta\t1234-5679\t9999-9994\t\t\t\tB\n\
         Revista Gama\t\t7777-7777\t\t\t\tC\n",
    );
    library.apply(list, TODAY, false).unwrap();
    library.look();
    assert_eq!(tied("alfa"), (Tie::Missing, None));
    assert_eq!(tied("beta").0, Tie::Found);
    assert_eq!(tied("gama").0, Tie::Chosen);

    // One said to have no record is not looked for again.
    library.send(tie(None)).unwrap();
    library.record("5", "Gama, três", "7777-7777");
    library.look();
    assert_eq!(tied("gama"), (Tie::NoRecord, None));
}
