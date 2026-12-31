// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes patrons write about their loans, through the real store
//! (docs/specs/circulation/loan-notes.md; evolution item W2-26).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationRefusal};
use elzevir_app::loan_notes::{
    LoanNote, LoanNoteRefusal, LoanNotes, MAX_NOTE, MOST_MARKED, NoteRead, NotesAsk, NotesPage,
    PAGE,
};
use elzevir_app::notices::LoanNoteAbout;
use elzevir_app::pending::CirculationPending;
use elzevir_app::staff::StaffId;
use elzevir_app::trail::TrailReader;
use elzevir_domain::catalog::ItemId;

use super::*;

const TORN: &str = "Page 12 is torn.";
const NEW: NotesAsk = NotesAsk {
    all: false,
    branch: None,
    page: 1,
};
const ALL: NotesAsk = NotesAsk { all: true, ..NEW };

/// A library that takes notes, with Ana, whose loan of `0001` began at the annex.
fn noted() -> (Library, PatronId) {
    let library = library();
    library.turn_on(&["patron_loan_notes"]);
    library.branch_email(library.annex, Some("anexo@example.org"));
    let ana = library.patron("1", ANA, DueNotices::default());
    library.item("0001");
    library.lend("0001", ana, "2026-12-01");
    (library, ana)
}

impl Library {
    fn id_of(&self, barcode: &str) -> ItemId {
        self.sql()
            .query_row("SELECT id FROM items WHERE barcode = ?1", [barcode], |r| {
                r.get(0).map(ItemId)
            })
            .unwrap()
    }

    fn note(
        &self,
        patron: PatronId,
        barcode: &str,
        text: &str,
        day: &str,
    ) -> Result<bool, LoanNoteRefusal> {
        let written = self
            .store
            .write_note(patron, self.id_of(barcode), text, at(day));
        written.map_err(refusal)
    }

    fn listed(&self, ask: NotesAsk) -> NotesPage {
        self.store.staff_notes(ask).unwrap()
    }

    /// Marks every note of the list as asked.
    fn see(&self, ask: NotesAsk, seen: bool) -> usize {
        let read = marks(&self.listed(ask));
        self.store.mark_notes(StaffId(1), read, seen).unwrap()
    }

    fn unseen(&self, branch: Option<BranchId>) -> u64 {
        let work = self
            .store
            .circulation_work(StaffId(0), &at(DAY), branch)
            .unwrap();
        work.loan_notes
    }
}

fn refusal(error: CirculationDeskError) -> LoanNoteRefusal {
    match error {
        CirculationDeskError::Refused(CirculationRefusal::LoanNote(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

/// What the form posts for the notes of a page.
fn marks(page: &NotesPage) -> Vec<NoteRead> {
    page.notes
        .iter()
        .map(|line| NoteRead {
            loan: line.loan,
            at: line.note.at,
        })
        .collect()
}

fn texts(page: &NotesPage) -> Vec<&str> {
    page.notes
        .iter()
        .map(|line| line.note.text.as_str())
        .collect()
}

/// Items 1 to 3 and 11: only while the library takes notes, only on one's own loan of an
/// Item that left the building, and never over the limit.
#[test]
fn a_note_is_written_changed_and_removed_on_ones_own_loan() {
    let (library, ana) = noted();
    let bia = library.patron("2", None, DueNotices::default());
    library.item("0002");
    assert_eq!(
        library.note(ana, "0001", &format!(" {TORN}\r\n"), DAY),
        Ok(true)
    );
    let own = library.store.of_patron(ana).unwrap();
    assert_eq!(
        own,
        [(
            library.id_of("0001"),
            LoanNote {
                text: TORN.to_owned(),
                at: at(DAY).timestamp(),
            }
        )]
    );
    let loan = library
        .store
        .noted_loan(ana, library.id_of("0001"))
        .unwrap()
        .unwrap();
    assert_eq!(
        (loan.title.as_str(), loan.barcode.as_str()),
        ("Dom Casmurro", "0001")
    );
    assert_eq!(loan.note.unwrap().text, TORN);

    // Someone else's loan, and an Item nobody has.
    for (patron, barcode) in [(bia, "0001"), (ana, "0002")] {
        assert_eq!(
            library.note(patron, barcode, TORN, DAY),
            Err(LoanNoteRefusal::NotTheirLoan)
        );
        let read = library.store.noted_loan(patron, library.id_of(barcode));
        assert_eq!(read.unwrap(), None);
    }
    let long = "é".repeat(MAX_NOTE + 1);
    assert_eq!(
        library.note(ana, "0001", &long, DAY),
        Err(LoanNoteRefusal::TooLong { written: 501 })
    );
    assert_eq!(
        library.note(ana, "0001", &"é".repeat(MAX_NOTE), "2026-12-03"),
        Ok(true)
    );
    assert_eq!(library.note(ana, "0001", " \n", "2026-12-03"), Ok(false));
    assert!(library.store.of_patron(ana).unwrap().is_empty());
    assert_eq!(library.note(ana, "0001", "", "2026-12-03"), Ok(false));

    // Used inside the library, it never left the building.
    library
        .sql()
        .execute("UPDATE loans SET on_site = 1", [])
        .unwrap();
    assert_eq!(
        library.note(ana, "0001", TORN, DAY),
        Err(LoanNoteRefusal::NotTheirLoan)
    );
    library
        .sql()
        .execute("UPDATE loans SET on_site = 0", [])
        .unwrap();
    assert_eq!(library.note(ana, "0001", TORN, DAY), Ok(true));

    // Turned off: nothing more is written, and the staff still read what was.
    library
        .sql()
        .execute("UPDATE circulation_settings SET patron_loan_notes = 0", [])
        .unwrap();
    assert!(!library.store.taken().unwrap());
    assert_eq!(
        library.note(ana, "0001", "Other", DAY),
        Err(LoanNoteRefusal::Off)
    );
    let read = library.store.noted_loan(ana, library.id_of("0001"));
    assert_eq!(read.unwrap(), None);
    assert_eq!(texts(&library.listed(NEW)), [TORN]);
}

/// Items 4 to 6 and edge case 5: the list and its count say the same, a mark names the text
/// that was read, and a changed note waits again.
#[test]
fn the_staff_read_the_oldest_first_and_mark_what_they_read() {
    let (library, ana) = noted();
    library.item("0002");
    library.lend("0002", ana, "2026-12-01");
    library
        .sql()
        .execute(
            "UPDATE loans SET branch_id = ?1 WHERE item_id = ?2",
            [library.central.0, library.id_of("0002").0],
        )
        .unwrap();
    library
        .note(ana, "0002", "Disc missing", "2026-12-03")
        .unwrap();
    library.note(ana, "0001", TORN, DAY).unwrap();
    let page = library.listed(NEW);
    assert_eq!(texts(&page), [TORN, "Disc missing"]);
    let first = page.notes.first().unwrap();
    assert_eq!(first.patron, Some((ana, "Ana Silva".to_owned())));
    assert_eq!(first.branch, "Anexo");
    // The list calls the patron by the preferred name (patrons.md, item 68).
    let named = library
        .sql()
        .execute("UPDATE patrons SET preferred_name = 'Nina'", [])
        .unwrap();
    assert_eq!(named, 1);
    let called = library.listed(NEW).notes.first().unwrap().patron.clone();
    assert_eq!(called, Some((ana, "Nina Silva".to_owned())));
    let annex = NotesAsk {
        branch: Some(library.annex),
        ..NEW
    };
    assert_eq!(texts(&library.listed(annex)), [TORN]);
    assert_eq!(library.unseen(None), 2);
    assert_eq!(library.unseen(Some(library.annex)), 1);

    // The patron changes the text after the staff opened the list.
    let read = marks(&page);
    library
        .note(ana, "0001", "Pages 12 and 14 are torn.", "2026-12-04")
        .unwrap();
    assert_eq!(library.store.mark_notes(StaffId(1), read, true).unwrap(), 1);
    assert_eq!(texts(&library.listed(NEW)), ["Pages 12 and 14 are torn."]);
    assert_eq!(library.see(NEW, true), 1);
    assert_eq!(library.unseen(None), 0);
    assert_eq!(library.listed(NEW).total, 0);
    assert_eq!(library.listed(ALL).total, 2);
    assert_eq!(library.see(ALL, true), 0, "they are already seen");

    // The same text again changes nothing; another one waits to be seen.
    library
        .note(ana, "0002", "Disc missing", "2026-12-05")
        .unwrap();
    assert_eq!(library.unseen(None), 0);
    library
        .note(ana, "0002", "Disc found", "2026-12-05")
        .unwrap();
    assert_eq!(texts(&library.listed(NEW)), ["Disc found"]);
    assert_eq!(library.see(ALL, false), 1);
    assert_eq!(library.unseen(None), 2);

    let none = library.store.mark_notes(StaffId(1), Vec::new(), true);
    assert_eq!(refusal(none.unwrap_err()), LoanNoteRefusal::NoneChosen);
    let one = marks(&library.listed(NEW)).remove(0);
    let many = library
        .store
        .mark_notes(StaffId(1), vec![one; MOST_MARKED + 1], true);
    assert_eq!(refusal(many.unwrap_err()), LoanNoteRefusal::TooMany);
}

/// Item 4: fifty a page, and a page past the last reads as the last.
#[test]
fn the_list_goes_by_pages() {
    let (library, _) = noted();
    let mut db = library.sql();
    let all = db.transaction().unwrap();
    for loan in 0..=PAGE {
        all.execute(
            "INSERT INTO loan_notes (loan_id, item_id, branch_id, note, noted_at)
             VALUES (?1 + 1000, (SELECT id FROM items), ?2, 'Note ' || ?1, ?1)",
            rusqlite::params![i64::try_from(loan).unwrap(), library.annex.0],
        )
        .unwrap();
    }
    all.commit().unwrap();
    let first = library.listed(NEW);
    assert_eq!(
        (first.notes.len(), first.total, first.page),
        (PAGE, PAGE + 1, 1)
    );
    let last = library.listed(NotesAsk { page: 9, ..NEW });
    assert_eq!((texts(&last), last.page), (vec!["Note 50"], 2));
}

/// Items 7 and 8, and edge case 2: the check-in tells the note; one nobody has seen stays on
/// the list without the patron, and goes once it is seen.
#[test]
fn an_unseen_note_outlives_the_return_and_a_seen_one_does_not() {
    let (library, ana) = noted();
    let give_back = |day: &str| {
        let request = CheckinRequest {
            barcode: "0001".to_owned(),
            desk: library.annex,
            at: at(day),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        };
        match library.circulate(CirculationCommand::Checkin(request)) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done.note,
            other => panic!("{other:?}"),
        }
    };
    library.note(ana, "0001", TORN, DAY).unwrap();
    let told = give_back("2026-12-05").unwrap();
    assert_eq!((told.text.as_str(), told.at), (TORN, at(DAY).timestamp()));
    let left = library.listed(NEW);
    assert_eq!(texts(&left), [TORN]);
    assert_eq!(left.notes[0].patron, None);

    // Lent again, the new loan has no note, and the list keeps the one before.
    library.lend("0001", ana, "2026-12-06");
    assert!(library.store.of_patron(ana).unwrap().is_empty());
    library
        .note(ana, "0001", "Cover loose", "2026-12-07")
        .unwrap();
    let both = library.listed(NEW);
    assert_eq!(texts(&both), [TORN, "Cover loose"]);
    assert_eq!(both.notes[1].patron.as_ref().unwrap().0, ana);
    assert_eq!(library.see(NEW, true), 2);
    assert_eq!(texts(&library.listed(ALL)), ["Cover loose"]);

    // Seen while on loan, it is still told at the check-in, and goes with the loan.
    assert_eq!(give_back("2026-12-08").unwrap().text, "Cover loose");
    assert_eq!(library.listed(ALL).total, 0);
    library.lend("0001", ana, "2026-12-09");
    assert_eq!(give_back("2026-12-10"), None);
}

/// Item 9: one message to the branch of the loan until it goes, with the note as it stands.
#[test]
fn the_branch_gets_the_note_by_email() {
    let (library, ana) = noted();
    let about = |note: &str| {
        NoticeAbout::LoanNote(LoanNoteAbout {
            title: "Dom Casmurro".to_owned(),
            barcode: "0001".to_owned(),
            note: note.to_owned(),
        })
    };
    library.note(ana, "0001", TORN, DAY).unwrap();
    library.note(ana, "0001", "Two pages torn.", DAY).unwrap();
    let told = library.emails();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].to.as_deref(), Some("anexo@example.org"));
    assert_eq!(told[0].library, "Anexo");
    assert_eq!(
        told[0].reply_to.as_deref(),
        ANA,
        "the answer goes to the patron"
    );
    assert_eq!(told[0].about, about("Two pages torn."));
    // Without the first address the answer goes to the second (patrons.md, item 75).
    library
        .sql()
        .execute(
            "UPDATE patrons SET email = NULL, second_email = 'ana@work.example'",
            [],
        )
        .unwrap();
    assert_eq!(
        library.emails()[0].reply_to.as_deref(),
        Some("ana@work.example")
    );
    library.note(ana, "0001", "", DAY).unwrap();
    assert!(library.emails().is_empty(), "removed before it went");

    // One that failed keeps the note, to go again; one that went forgets it.
    library.note(ana, "0001", TORN, DAY).unwrap();
    let notice = library.emails()[0].id;
    let marked = library.mark(
        notice,
        NoticeOutcome::NotDelivered(NoticeFailure::BadAddress),
    );
    assert!(matches!(
        marked,
        WriteOutput::Circulation(CirculationOutput::NoticeMarked { undelivered: None })
    ));
    let resend = || library.circulate(CirculationCommand::ResendNotice { notice });
    resend().unwrap();
    assert_eq!(library.emails()[0].about, about(TORN));
    library.mark(notice, NoticeOutcome::Sent);
    let kept: i64 = library
        .sql()
        .query_row("SELECT count(*) FROM notice_loan_notes", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, 0);
    assert!(
        matches!(&resend(), Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal)))
            if *refusal == ResendRefusal::Forgotten.into())
    );
    // A text changed after the message went asks for another.
    library.note(ana, "0001", "Three pages torn.", DAY).unwrap();
    assert_eq!(library.emails()[0].about, about("Three pages torn."));
    library.mark(library.emails()[0].id, NoticeOutcome::Sent);

    // A branch without an address gets none; the list has the note.
    library.branch_email(library.annex, Some(" "));
    library.note(ana, "0001", TORN, DAY).unwrap();
    assert!(library.emails().is_empty());
    assert_eq!(texts(&library.listed(NEW)), [TORN]);
}

/// Items 12 and 14: the log says who and which Item, never the text; the copy of the data
/// has the notes of the present loans; and anonymizing takes those of the ended ones.
#[test]
fn a_note_is_personal_and_goes_with_the_patron() {
    let (library, ana) = noted();
    library
        .sql()
        .execute("UPDATE patrons SET reading_history = 1", [])
        .unwrap();
    library.note(ana, "0001", TORN, DAY).unwrap();
    library.note(ana, "0001", "", DAY).unwrap();
    library.note(ana, "0001", TORN, DAY).unwrap();
    let logged: Vec<String> = library
        .sql()
        .prepare("SELECT command FROM audit_log WHERE kind LIKE 'circ.%loan_note%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(logged.len(), 3);
    assert!(
        logged.iter().all(|line| !line.contains("torn")),
        "{logged:?}"
    );

    // Both histories tell it, and the Item's also that the staff read it.
    library.see(NEW, true);
    let last = |entity, id| {
        let page = library.store.trail(entity, id, 0, 5).unwrap();
        page.entries.first().unwrap().kind.clone()
    };
    let item = library.id_of("0001");
    assert_eq!(last(AuditEntity::Patron, ana.0), "circ.write_loan_note");
    assert_eq!(last(AuditEntity::Item, item.0), "circ.mark_loan_notes");
    library.see(ALL, false);

    let export = library.store.export(ana).unwrap().unwrap();
    let text = serde_json::to_string(&export).unwrap();
    assert!(text.contains("loan_notes") && text.contains(TORN), "{text}");

    library.take_back("0001", library.annex, "2026-12-05");
    assert_eq!(library.listed(NEW).total, 1);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(ana)),
    )
    .unwrap();
    assert_eq!(library.listed(ALL).total, 0);
    assert!(library.emails().is_empty(), "the waiting message goes too");
}
