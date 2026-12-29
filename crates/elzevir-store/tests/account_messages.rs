// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about a patron's account, through the real store
//! (docs/specs/circulation/account-messages.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::account_messages::{AccountMessage, AccountMessages, PaymentAbout, PaymentLine};
use elzevir_app::accounts::{AccountLineId, AtTerminal, PaymentRequest};
use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::circulation_settings::{ChoiceKey, CirculationSettingsStore};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::notices::{NoticeAbout, NoticeId, NoticeOutcome, NoticeQueue, PendingNotice};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::account::{DebitType, PaymentKind};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

const ANA: Option<&str> = Some("ana@example.org");

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn at() -> Zoned {
    "2026-12-21T22:30:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    category: PatronCategoryId,
}

/// A library with two branches, whose choices are those of a new one.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (code, name) in [("B1", "Central"), ("B2", "Anexo")] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let (central, annex) = (branch("Central"), branch("Anexo"));
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    Library {
        dir,
        store,
        central,
        annex,
        category,
    }
}

impl Library {
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// Sets the choice of the library.
    fn choose(&self, choice: ChoiceKey, on: bool) {
        let column = match choice {
            ChoiceKey::WelcomeEmail => "welcome_email",
            ChoiceKey::PasswordChangeEmail => "password_change_email",
            ChoiceKey::PaymentReceiptEmail => "payment_receipt_email",
            _ => panic!("not a choice of these messages"),
        };
        let changed = self
            .sql()
            .execute(
                &format!("UPDATE circulation_settings SET {column} = ?1"),
                [on],
            )
            .unwrap();
        assert_eq!(changed, 1);
    }

    fn patron(&self, card: &str, email: Option<&str>) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                preferred_name: None,
                second_email: None,
                external_id: None,
                cardnumber: card.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: email.map(str::to_owned),
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        patron
    }

    fn tell(&self, patron: PatronId, message: AccountMessage) -> bool {
        self.store.queue(patron, message, &at()).unwrap()
    }

    /// A debit of `amount`, for no Item.
    fn owes(&self, patron: PatronId, code: &str, amount: i64) -> AccountLineId {
        let sql = self.sql();
        sql.execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                        created_at, updated_at)
             VALUES (?1, ?2, ?3, ?3, ?4, '2026-12-01', '2026-12-01')",
            rusqlite::params![patron.0, code, amount, self.central.0],
        )
        .unwrap();
        AccountLineId(sql.last_insert_rowid())
    }

    /// Records `amount` at the annex's desk, for the debits `lines`.
    fn pay(&self, patron: PatronId, kind: PaymentKind, amount: i64, lines: &[AccountLineId]) {
        let done = self.try_to_pay(patron, kind, amount, lines);
        assert!(
            matches!(
                done,
                Ok(WriteOutput::Circulation(CirculationOutput::Paid(_)))
            ),
            "{done:?}"
        );
    }

    fn try_to_pay(
        &self,
        patron: PatronId,
        kind: PaymentKind,
        amount: i64,
        lines: &[AccountLineId],
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
                send: None,
                method: None,
                patron,
                kind,
                amount: Money(amount),
                lines: lines.to_vec(),
                desk: self.annex,
                at: at(),
                register: None,
                terminal: None,
            })),
        )
    }

    fn pending(&self) -> Vec<PendingNotice> {
        self.store.pending_emails(10).unwrap()
    }

    fn notices(&self) -> i64 {
        self.sql()
            .query_row("SELECT count(*) FROM notices", [], |row| row.get(0))
            .unwrap()
    }
}

/// Items 1 to 4 and edge case 1: a new library warns of a password and sends no welcome
/// until it chooses to; each comes from the patron's home branch, dated in its time zone.
#[test]
fn the_library_chooses_which_messages_go() {
    let library = library();
    let ana = library.patron("1", ANA);
    assert_eq!(
        library.notices(),
        0,
        "adding a patron queues nothing by itself"
    );
    assert!(!library.tell(ana, AccountMessage::Welcome));
    assert!(library.tell(ana, AccountMessage::PasswordChange));
    library.choose(ChoiceKey::WelcomeEmail, true);
    library.choose(ChoiceKey::PasswordChangeEmail, false);
    assert!(library.tell(ana, AccountMessage::Welcome));
    assert!(!library.tell(ana, AccountMessage::PasswordChange));
    let told: Vec<_> = library
        .pending()
        .into_iter()
        .map(|notice| (notice.about, notice.to, notice.library))
        .collect();
    let to = ANA.map(str::to_owned);
    assert_eq!(
        told,
        [
            (
                NoticeAbout::PasswordChange,
                to.clone(),
                "Central".to_owned()
            ),
            (
                NoticeAbout::Welcome("1".to_owned()),
                to,
                "Central".to_owned()
            ),
        ]
    );
    let day: String = library
        .sql()
        .query_row("SELECT DISTINCT day FROM notices", [], |row| row.get(0))
        .unwrap();
    assert_eq!(day, "2026-12-21");
}

/// Item 2: without an address there is no notice, no paper and no failure; nor for a patron
/// who is no longer there.
#[test]
fn a_patron_without_an_address_gets_nothing() {
    let library = library();
    for choice in [ChoiceKey::WelcomeEmail, ChoiceKey::PaymentReceiptEmail] {
        library.choose(choice, true);
    }
    let bia = library.patron("2", None);
    library.owes(bia, "OVERDUE", 300);
    for message in [AccountMessage::Welcome, AccountMessage::PasswordChange] {
        assert!(!library.tell(bia, message));
        assert!(!library.tell(PatronId(999), message));
    }
    library.pay(bia, PaymentKind::Payment, 300, &[]);
    let gone = library.patron("3", ANA);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(gone)),
    )
    .unwrap();
    assert!(!library.tell(gone, AccountMessage::PasswordChange));
    assert_eq!(library.notices(), 0);
}

/// Item 5 and edge cases 2 to 4: one receipt from the desk's branch, with the debits the
/// credit went to and what was left of each then, whatever happens later.
#[test]
fn a_receipt_says_what_the_payment_did_at_that_moment() {
    let library = library();
    let ana = library.patron("1", ANA);
    let fine = library.owes(ana, "OVERDUE", 300);
    let card = library.owes(ana, "NEW_CARD", 1_000);
    library.pay(ana, PaymentKind::Payment, 100, &[fine]);
    assert_eq!(library.notices(), 0, "a new library sends no receipt");

    library.choose(ChoiceKey::PaymentReceiptEmail, true);
    assert!(
        library
            .try_to_pay(ana, PaymentKind::Payment, 9_999, &[fine])
            .is_err()
    );
    assert_eq!(library.notices(), 0, "a refused payment has no receipt");
    // More than the line ticked: the rest goes to the other debit.
    library.pay(ana, PaymentKind::Payment, 700, &[fine, card]);
    library.pay(ana, PaymentKind::Writeoff, 500, &[card]);
    let line = |debit, paid, remaining| PaymentLine {
        debit,
        title: None,
        paid: Money(paid),
        remaining: Money(remaining),
    };
    let receipts = [
        PaymentAbout {
            kind: PaymentKind::Payment,
            amount: Money(700),
            lines: vec![
                line(DebitType::Overdue, 200, 0),
                line(DebitType::NewCard, 500, 500),
            ],
        },
        PaymentAbout {
            kind: PaymentKind::Writeoff,
            amount: Money(500),
            lines: vec![line(DebitType::NewCard, 500, 0)],
        },
    ]
    .map(NoticeAbout::Payment);
    let pending = library.pending();
    assert!(pending.iter().all(|notice| notice.library == "Anexo"));
    let ids: Vec<NoticeId> = pending.iter().map(|notice| notice.id).collect();
    let told: Vec<_> = pending.into_iter().map(|notice| notice.about).collect();
    assert_eq!(told, receipts);

    // Sent, and sent again by the staff: it says the same.
    for notice in ids {
        for command in [
            CirculationCommand::MarkNotice {
                notice,
                outcome: NoticeOutcome::Sent,
                at: at(),
            },
            CirculationCommand::ResendNotice { notice },
        ] {
            submit(&library.store, WriteCommand::Circulation(command)).unwrap();
        }
    }
    let again: Vec<_> = library.pending().into_iter().map(|n| n.about).collect();
    assert_eq!(again, receipts);
}

/// Edge case 4: a terminal takes more than the charge named owes, and the receipt lists every
/// charge the money went to (finding DIN-13 of the audit of rules).
#[test]
fn a_receipt_lists_every_charge_a_terminal_payment_went_to() {
    let library = library();
    library.choose(ChoiceKey::PaymentReceiptEmail, true);
    let ana = library.patron("1", ANA);
    let named = library.owes(ana, "MANUAL", 300);
    library.owes(ana, "NEW_CARD", 250);
    library.owes(ana, "OVERDUE", 100);
    let paid = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
            send: None,
            method: None,
            patron: ana,
            kind: PaymentKind::Payment,
            amount: Money(600),
            lines: vec![named],
            desk: library.annex,
            at: at(),
            register: None,
            terminal: Some(AtTerminal {
                paid_by: "02".to_owned(),
                keeps_excess: true,
            }),
        })),
    );
    assert!(paid.is_ok(), "{paid:?}");
    let line = |debit, paid, remaining| PaymentLine {
        debit,
        title: None,
        paid: Money(paid),
        remaining: Money(remaining),
    };
    let told: Vec<_> = library.pending().into_iter().map(|n| n.about).collect();
    assert_eq!(
        told,
        [NoticeAbout::Payment(PaymentAbout {
            kind: PaymentKind::Payment,
            amount: Money(600),
            lines: vec![
                line(DebitType::Manual, 300, 0),
                line(DebitType::NewCard, 250, 0),
                line(DebitType::Overdue, 50, 50),
            ],
        })]
    );
}

/// Item 5: a copy brought in place of the material and a settlement without money have no
/// letter in Koha, and no receipt here.
#[test]
fn only_a_payment_and_a_write_off_have_a_receipt() {
    let library = library();
    library.choose(ChoiceKey::PaymentReceiptEmail, true);
    let ana = library.patron("1", ANA);
    let fine = library.owes(ana, "OVERDUE", 300);
    library.pay(ana, PaymentKind::Replacement, 100, &[fine]);
    library.pay(ana, PaymentKind::Compensation, 100, &[fine]);
    assert_eq!(library.notices(), 0);
}

/// Edge case 5 and item 4 stay with whoever sets the password: storing one, or taking it
/// away, queues nothing by itself, so an import or the switch tells nobody.
#[test]
fn storing_a_password_tells_nobody_by_itself() {
    let library = library();
    let ana = library.patron("1", ANA);
    for password_hash in [Some("hash".to_owned()), None] {
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::SetPassword {
                patron: ana,
                password_hash,
            }),
        )
        .unwrap();
    }
    assert_eq!(library.notices(), 0);
}

/// A library that was there before these messages has what a new one has: the warning of a
/// new password, and no welcome or receipt until it chooses.
#[test]
fn the_migration_brings_the_values_of_a_new_library() {
    let Library { dir, store, .. } = library();
    drop(store);
    let path = dir.path().join("elzevir.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DROP TABLE notice_payment_lines;
             DROP TABLE notice_payments;
             ALTER TABLE circulation_settings DROP COLUMN welcome_email;
             ALTER TABLE circulation_settings DROP COLUMN password_change_email;
             ALTER TABLE circulation_settings DROP COLUMN payment_receipt_email;
             PRAGMA user_version = 247;",
        )
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let policy = store.policy_in_force().unwrap();
    assert!(!policy.welcome_email().value);
    assert!(policy.password_change_email().value);
    assert!(!policy.payment_receipt_email().value);
}
