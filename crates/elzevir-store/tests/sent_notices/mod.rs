// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron read leaves the notices that went out, and every line of the log, when the
//! patron asks to forget it, and only then (docs/specs/circulation/lgpd.md, items 35a, 39a
//! and 39b).

use elzevir_app::holds_to_pull::NotOnShelf;
use elzevir_app::loan_notes::LoanNoteCommand;
use elzevir_app::notice_center::ResendRefusal;
use elzevir_app::notices::NoticeId;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::due_notice::{DueNotice, DueNotices};

use super::*;

const WITH_MESSAGES: DueNotices = DueNotices {
    advance: None,
    due: None,
    renewal: None,
    hold: None,
    checkout: Some(DueNotice::email(false)),
    checkin: Some(DueNotice::email(false)),
    suggestion: None,
    serial: None,
    expiry: None,
    hold_reminder: None,
    request: None,
    recall: None,
};

impl Library {
    /// Gives the patron an e-mail address and a message at each loan and return.
    fn told(&self, patron: PatronId) {
        self.database()
            .execute(
                "UPDATE patrons SET email = 'reader@example.org' WHERE id = ?1",
                [patron.0],
            )
            .unwrap();
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices: WITH_MESSAGES,
                read: None,
            }),
        );
    }

    /// Every notice that waits goes out on the day `on`.
    fn deliver(&self, on: u8) {
        self.database()
            .execute(
                "UPDATE notices SET status = 'sent', sent_at = ?1 WHERE status = 'pending'",
                [day(on).to_string()],
            )
            .unwrap();
    }

    /// A notice of `kind` queued on `day_text` about Item 1.
    fn notice(&self, patron: PatronId, kind: &str, day_text: &str) -> i64 {
        let database = self.database();
        let level = if kind == "OVERDUE" { "1" } else { "NULL" };
        database
            .execute(
                &format!(
                    "INSERT INTO notices (patron_id, kind, level, branch_id, transport, to_address,
                                          status, day, created_at, sent_at)
                     VALUES (?1, ?2, {level}, 1, 'email', 'reader@example.org', 'sent', ?3,
                             ?3 || 'T10:00:00-03:00', ?3 || 'T10:00:00-03:00')"
                ),
                rusqlite::params![patron.0, kind, day_text],
            )
            .unwrap();
        let notice = database.last_insert_rowid();
        database
            .execute(
                "INSERT INTO notice_items (notice_id, item_id) VALUES (?1, 1)",
                [notice],
            )
            .unwrap();
        notice
    }

    /// The kind of each notice of `patron` that still names an Item, with its barcode.
    fn told_of(&self, patron: PatronId) -> Vec<String> {
        self.texts(&format!(
            "SELECT n.kind || ' ' || i.barcode FROM notices n
             JOIN notice_items x ON x.notice_id = n.id JOIN items i ON i.id = x.item_id
             WHERE n.patron_id = {} ORDER BY n.id",
            patron.0
        ))
    }

    fn texts(&self, sql: &str) -> Vec<String> {
        self.database()
            .prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// `patron` asks to forget the part of the history.
    fn forgets(&self, patron: PatronId, part: HistoryPart) {
        self.store.forget_history(patron, part).unwrap();
    }
}

#[test]
fn a_notice_keeps_its_item_until_the_patron_asks() {
    let library = library();
    let (ana, bruno) = (library.ana, library.bruno);
    for (patron, barcode) in [(ana, "0001"), (bruno, "0002")] {
        library.told(patron);
        library.lend(patron, barcode, 2);
        library.deliver(2);
        library.take_back(barcode, 4);
        library.deliver(4);
    }
    // Borrowed again: the notices of the loan before are of a loan that ended.
    library.lend(ana, "0001", 6);
    library.deliver(6);
    // No daily run takes anything, whether or not the patron keeps a history, nor with a
    // period set that all of it is older than.
    library.retain(date(2026, 3, 7), None);
    library.retain(date(2026, 12, 7), Some(30));
    assert_eq!(
        library.told_of(ana),
        ["CHECKOUT 0001", "CHECKIN 0001", "CHECKOUT 0001"]
    );
    assert_eq!(library.told_of(bruno), ["CHECKOUT 0002", "CHECKIN 0002"]);
    // The loan still open keeps its own, and the notices themselves stay.
    library.forgets(ana, HistoryPart::Loans);
    assert_eq!(library.told_of(ana), ["CHECKOUT 0001"]);
    library.forgets(bruno, HistoryPart::Holds);
    assert_eq!(library.told_of(bruno).len(), 2);
    library.forgets(bruno, HistoryPart::All);
    assert!(library.told_of(bruno).is_empty());
    assert_eq!(library.texts("SELECT kind FROM notices").len(), 5);
}

#[test]
fn what_is_owed_and_what_waits_keep_the_item_even_so() {
    let library = library();
    let ana = library.ana;
    library.told(ana);
    library.lend(ana, "0001", 1);
    library.notice(ana, "OVERDUE", "2026-03-05");
    library.notice(ana, "HOLD", "2026-02-05");
    library.deliver(5);
    library.take_back("0001", 20);
    library
        .database()
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                        item_id, created_at, updated_at)
             VALUES (?1, 'OVERDUE', 500, 500, 1, 1, '2026-03-20', '2026-03-20')",
            [ana.0],
        )
        .unwrap();
    // The text of the return is written when it goes, and the charge is still open.
    library.forgets(ana, HistoryPart::Loans);
    assert_eq!(
        library.told_of(ana),
        ["OVERDUE 0001", "HOLD 0001", "CHECKIN 0001"]
    );
    library
        .database()
        .execute("UPDATE account_lines SET outstanding = 0", [])
        .unwrap();
    library.deliver(21);
    library.forgets(ana, HistoryPart::All);
    assert!(library.told_of(ana).is_empty());
}

#[test]
fn a_notice_without_its_item_is_not_sent_again() {
    let library = library();
    let notice = library.notice(library.ana, "CHECKIN", "2026-03-01");
    library.forgets(library.ana, HistoryPart::Loans);
    let again = library
        .store
        .submit(WriteCommand::Circulation(
            CirculationCommand::ResendNotice {
                notice: NoticeId(notice),
            },
        ))
        .unwrap()
        .wait();
    assert!(
        format!("{again:?}").contains(&format!("{:?}", ResendRefusal::Forgotten)),
        "{again:?}"
    );
}

/// A library that takes notes about loans, passes an expired hold on, and lets the desk say
/// that an Item is not on the shelf.
fn library_with_every_command() -> Library {
    let library = library();
    for (choice, value) in [
        (ChoiceKey::PatronLoanNotes, true),
        (ChoiceKey::ExpireWaitingHolds, true),
        (ChoiceKey::PassExpiredHoldOn, true),
        (ChoiceKey::ExpireHoldsOnClosedDays, true),
    ] {
        submit(
            &library.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
                values: vec![(Choice(choice), ChoiceValue::Boolean(value))],
            }),
        );
    }
    library
        .database()
        .execute(
            "UPDATE circulation_settings SET can_mark_holds_to_pull_as_lost = 'allow'",
            [],
        )
        .unwrap();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("holds_pickup_period".to_owned(), Some("3".to_owned()))],
        })),
    );
    library
}

/// AUT-4 of the audit of 2026-12: each of these commands kept the patron beside the Item for
/// good, whatever the patron asked. A loan of a terminal kept them in its own text.
#[test]
fn no_command_of_a_loan_or_hold_keeps_a_patron_who_asked() {
    let library = library_with_every_command();
    let ana = library.ana;
    // A hold of Bruno's that expires and passes the Item on to Ana, who borrows it at a
    // terminal, writes a note about it, takes it back, and returns the Item.
    let first = library.hold(library.bruno, "0001", 2);
    library.hold(ana, "0001", 2);
    library.circulate(CirculationCommand::SetHoldAside(HoldAside {
        hold: first,
        barcode: "0001".to_owned(),
        desk: DESK,
        branch_desk: None,
        at: day(2),
    }));
    library.circulate(CirculationCommand::ExpireHolds { at: day(20) });
    library.circulate(CirculationCommand::CheckoutAtTerminal(CheckoutRequest {
        patron: ana,
        barcode: "0001".to_owned(),
        desk: DESK,
        on_site: false,
        confirmed: true,
        exception: None,
        later_in_list: false,
        chosen_due: None,
        keep_loan_period: false,
        automatic_renewal: false,
        at: day(20),
    }));
    for note in [Some("A page is torn".to_owned()), None] {
        library.circulate(CirculationCommand::LoanNote(LoanNoteCommand::Write {
            patron: ana,
            item: ItemId(1),
            note,
            at: day(20),
        }));
    }
    // A hold on the other Item, which is not on the shelf.
    let missing = library.hold(ana, "0002", 20);
    library.circulate(CirculationCommand::NotOnShelf(NotOnShelf {
        item: ItemId(2),
        hold: missing,
        reason: "Not found".to_owned(),
        at: day(20),
    }));
    let kinds = library.kinds(ana);
    for kind in [
        "circ.expire_holds",
        "circ.checkout",
        "circ.write_loan_note",
        "circ.remove_loan_note",
        "circ.not_on_shelf",
    ] {
        assert!(kinds.iter().any(|said| said == kind), "{kind}: {kinds:?}");
    }
    let of_circulation = || {
        let kinds = library.kinds(ana);
        let said = kinds.into_iter().filter(|kind| kind.starts_with("circ."));
        said.collect::<Vec<_>>()
    };
    // The loan is open: its lines stay when she asks, and those of the holds go.
    library.forgets(ana, HistoryPart::All);
    assert_eq!(
        of_circulation(),
        [
            "circ.checkout",
            "circ.write_loan_note",
            "circ.remove_loan_note"
        ]
    );
    library.take_back("0001", 21);
    // The daily run takes the checkout off her History, as it always has, and leaves the rest.
    library.retain(date(2026, 3, 22), None);
    assert_eq!(
        of_circulation(),
        ["circ.write_loan_note", "circ.remove_loan_note"]
    );
    assert_eq!(library.lines_with(ana).len(), 3, "the terminal's text too");
    library.forgets(ana, HistoryPart::Loans);
    assert!(of_circulation().is_empty(), "{:?}", of_circulation());
    assert!(
        library.lines_with(ana).is_empty(),
        "{:#?}",
        library.lines_with(ana)
    );
}

impl Library {
    /// The lines of circulation whose text names `patron`.
    fn lines_with(&self, patron: PatronId) -> Vec<String> {
        self.texts("SELECT kind || ' ' || command FROM audit_log WHERE kind LIKE 'circ.%'")
            .into_iter()
            .filter(|line| {
                let (_, command) = line.split_once(' ').unwrap();
                names(&serde_json::from_str(command).unwrap(), patron.0)
            })
            .collect()
    }
}

/// Whether a logged command names the patron, under any key that says so.
fn names(value: &serde_json::Value, patron: i64) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, value)| {
            (key.ends_with("patron") && value.as_i64() == Some(patron)) || names(value, patron)
        }),
        serde_json::Value::Array(values) => values.iter().any(|value| names(value, patron)),
        _ => false,
    }
}
