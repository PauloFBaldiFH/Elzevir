// SPDX-License-Identifier: GPL-3.0-or-later
//! What the assistant prepares about the digital files of a record, over a real database
//! (docs/specs/interface/assistant.md, section 5.15).

use elzevir_app::assistant::{DepositDone, DepositShown, DepositSide, DepositStep};
use elzevir_app::catalog::{InstanceChange, InstanceUpdate};
use elzevir_app::editing::Edit;
use elzevir_app::repository::{
    DepositId, DeskEdit, FileAccess, FileDescription, FileId, FileRole, OperationId, Upload,
};

use super::*;

const DEPOSIT: DepositId = DepositId(7);
/// A name of a file, which may say who somebody is.
const LABEL: &str = "Tese de Iolanda Prado";

impl Library {
    /// Asks about "Varanda sem fim": whether it was refused, what the model reads and what
    /// the person would confirm.
    fn publication(&self) -> (bool, Value, Option<DepositShown>) {
        let mut references = References::default();
        references.of(InstanceId(1));
        let asked = json!({ "record": "r1" });
        let (refused, read, shown) = self.call(&mut references, Tool::PreparePublication, &asked);
        let shown = shown.map(|shown| match shown {
            Shown::Deposit(shown) => *shown,
            _ => panic!("no deposit for the screen"),
        });
        (refused, read, shown)
    }

    fn done(&self, shown: &DepositShown) -> DepositDone {
        let desk = files_desk(&self.store);
        let side = DepositSide {
            desk: &*desk,
            actor: operator(),
        };
        shown.carry_out(side, DEPOSIT).unwrap()
    }

    fn file(&self, id: u128, role: FileRole, access: FileAccess) {
        let file = FileDescription {
            id: FileId(id),
            label: format!("{LABEL} {id}"),
            role,
            access,
        };
        let desk = files_desk(&self.store);
        desk.change(operator(), DEPOSIT, DeskEdit::File(file))
            .unwrap();
    }

    fn content(&self, file: u128, expected: Option<u64>) {
        let upload = Upload {
            operation: OperationId(file * 100 + u128::from(expected.unwrap_or(0))),
            deposit: DEPOSIT,
            file: FileId(file),
            expected_current_seq: expected,
            display_name: "tese.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
        };
        let desk = files_desk(&self.store);
        desk.upload(operator(), upload, &mut "%PDF-1.7".as_bytes())
            .unwrap();
    }

    fn hidden(&self, hidden: bool) {
        let instance = InstanceId(1);
        let row_version = self.store.instance(instance).unwrap().unwrap().version;
        let update = InstanceUpdate {
            instance,
            row_version,
            changes: vec![InstanceChange::OpacHidden(hidden)],
        };
        submit(&self.store, Edit::Instance(update).into());
    }

    /// A started deposit with a main file that has content.
    fn with_main_file(&self) {
        let (_, _, shown) = self.publication();
        assert_eq!(self.done(&shown.unwrap()), DepositDone::Done);
        self.file(1, FileRole::Primary, FileAccess::Public);
        self.content(1, None);
    }
}

#[test]
fn a_deposit_starts_as_a_draft_and_goes_public_when_nothing_is_missing() {
    let library = library();
    let (refused, read, start) = library.publication();
    assert!(!refused);
    assert_eq!(
        (&read["deposit"], &read["screen"], &read["changed_so_far"]),
        (&json!("none"), &json!("s1"), &json!(0))
    );
    let start = start.expect("a deposit to start");
    assert_eq!(start.step, DepositStep::Start);
    assert_eq!(library.done(&start), DepositDone::Done);
    // Somebody started it meanwhile.
    assert_eq!(library.done(&start), DepositDone::Changed);

    let missing = |what: &str| {
        let (refused, read, shown) = library.publication();
        assert!(!refused && shown.is_none(), "{read}");
        assert_eq!(read["cannot_be_published_yet"], true);
        assert_eq!(read["screen"], "s1");
        assert!(read["missing"].to_string().contains(what), "{read}");
    };
    missing("a main file");
    library.file(1, FileRole::Primary, FileAccess::Public);
    missing("the content of the main file");
    library.content(1, None);
    library.hidden(true);
    missing("hidden");
    library.hidden(false);
    library.file(2, FileRole::Administrative, FileAccess::Staff);
    library.content(2, None);
    library.file(3, FileRole::Supplement, FileAccess::Public);

    let (_, read, publish) = library.publication();
    assert_eq!(
        (&read["files"], &read["files_anybody_may_open_then"]),
        (&json!(3), &json!(1))
    );
    assert!(!read.to_string().contains("Tese"), "{read}");
    let publish = publish.expect("a deposit to publish");
    let DepositStep::Publish { again, files, .. } = &publish.step else {
        panic!("a publication");
    };
    let shown: Vec<_> = files
        .iter()
        .map(|file| (file.role, file.public, file.version))
        .collect();
    assert!(!again);
    assert_eq!(
        shown,
        [
            (FileRole::Primary, true, Some(1)),
            (FileRole::Supplement, true, None),
            (FileRole::Administrative, false, Some(1)),
        ]
    );
    assert_eq!(library.done(&publish), DepositDone::Done);
    assert_eq!(library.done(&publish), DepositDone::Changed);
    let (refused, read, shown) = library.publication();
    assert!(!refused && shown.is_none());
    assert_eq!(read["deposit"], "published");

    // Withdrawn, it may go public again, and the card says that it was.
    let desk = files_desk(&library.store);
    desk.change(operator(), DEPOSIT, DeskEdit::Withdraw)
        .unwrap();
    let (_, read, shown) = library.publication();
    assert_eq!(read["deposit"], "withdrawn");
    let step = shown.unwrap().step;
    assert!(matches!(step, DepositStep::Publish { again: true, .. }));
}

#[test]
fn a_main_file_for_the_staff_only_cannot_go_public() {
    let library = library();
    let (_, _, start) = library.publication();
    library.done(&start.unwrap());
    library.file(1, FileRole::Primary, FileAccess::Staff);
    library.content(1, None);
    let (_, read, shown) = library.publication();
    assert!(shown.is_none());
    assert!(read["missing"].to_string().contains("only for the staff"));
}

#[test]
fn files_that_changed_after_they_were_shown_do_not_go_public() {
    let library = library();
    library.with_main_file();
    let changes: [&dyn Fn(); 3] = [
        &|| library.content(1, Some(1)),
        &|| library.file(4, FileRole::Supplement, FileAccess::Public),
        &|| library.hidden(true),
    ];
    for change in changes {
        let shown = library.publication().2.expect("a deposit to publish");
        change();
        assert_eq!(library.done(&shown), DepositDone::Changed);
    }
    library.hidden(false);
    assert_eq!(library.publication().1["deposit"], "draft");
}

#[test]
fn a_record_of_another_conversation_and_a_library_without_files_are_refused() {
    let mut library = library();
    library.refused(Tool::PreparePublication, &json!({ "record": "r1" }));
    library.keeps_files = false;
    let (refused, read, shown) = library.publication();
    assert!(refused && shown.is_none(), "{read}");
}
