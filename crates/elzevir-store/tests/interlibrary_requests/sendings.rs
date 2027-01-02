// SPDX-License-Identifier: GPL-3.0-or-later
//! Our book at a partner library, from the day it goes to the day it comes back
//! (docs/specs/circulation/interlibrary-loan.md, section 5), compared with what Koha answers
//! when the partner is one of its patrons.

use elzevir_app::catalog::{CatalogOutput, CatalogReader as _};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationRefusal};
use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _, OptionName,
};
use elzevir_app::commands::WriteCommand;
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::holds::{HoldAside, HoldLevel, HoldRequest};
use elzevir_app::interlibrary::requests::Sending;
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::loans::CheckoutRefusal;
use elzevir_app::transfers::TransferRequest;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::checkout::Confirm;

use super::arrivals::{at, day};
use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-lending-oracle.tsv");

/// What the oracle's row that starts with `start` says.
fn koha(start: &str) -> &'static str {
    ORACLE
        .lines()
        .find_map(|row| row.strip_prefix(start)?.strip_prefix('\t'))
        .unwrap()
}

fn sending(barcode: &str, days: i64) -> Sending {
    Sending {
        barcode: barcode.to_owned(),
        until: Some(day(days)),
        confirmed: false,
        exception: None,
    }
}

fn confirmed(barcode: &str, days: i64) -> Sending {
    Sending {
        confirmed: true,
        ..sending(barcode, days)
    }
}

impl Library {
    /// The choices of the oracle: what is not for loan goes with an exception, and a lost
    /// Item asks to confirm.
    fn as_koha_chose(&self) {
        for (choice, value) in [
            (
                ChoiceKey::AllowNotForLoanOverride,
                ChoiceValue::Boolean(true),
            ),
            (
                ChoiceKey::LostItemCheckout,
                ChoiceValue::Option(OptionName("confirm")),
            ),
        ] {
            let command = CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value,
                row_version: self.store.circulation_row().unwrap().row_version,
                reason: Some("Como no Koha".to_owned()),
            };
            submit(&self.store, WriteCommand::CirculationSettings(command));
        }
    }

    fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// One of our books, with one Item at the central branch.
    pub(super) fn our_book(&self, id: i64) -> String {
        let policy = self.store.policies().unwrap().first().unwrap().0;
        let raw = self.raw();
        raw.execute_batch(&format!(
            "INSERT INTO works (id, title) VALUES ({id}, 'Nosso {id}');
             INSERT INTO instances (id, work_id, title) VALUES ({id}, {id}, 'Nosso {id}');"
        ))
        .unwrap();
        let barcode = format!("NOSSO-{id}");
        raw.execute(
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             VALUES (?1, ?1, ?2, ?3, ?3, ?4)",
            rusqlite::params![id, barcode, self.central.0, policy.0],
        )
        .unwrap();
        barcode
    }

    /// A loan the first partner asks of us, approved.
    fn asked_of_us(&self) -> RequestId {
        let asker = Asker::Partner(self.first);
        let details = details("Nosso", self.central);
        let request = self.create(asker, RequestKind::Loan, details).unwrap();
        self.act(request, Act::Approve).unwrap();
        request
    }

    fn send_ours(
        &self,
        request: RequestId,
        sending: Sending,
    ) -> Result<RequestState, RequestRefusal> {
        self.send(RequestCommand::Send {
            request,
            row_version: self.read(request).row_version,
            sending,
            at: at(0),
        })?;
        Ok(self.read(request).row.state)
    }

    pub(super) fn hold(&self, patron: PatronId, barcode: &str) -> bool {
        let command = CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode: barcode.to_owned(),
            level: HoldLevel::Record,
            pickup: self.central,
            from: None,
            until: None,
            note: None,
            at: at(0),
            send: None,
            by_patron: false,
        });
        let answer = self.store.submit(WriteCommand::Circulation(command));
        answer.unwrap().wait().is_ok()
    }

    /// Sets the Item aside for the hold it answers.
    fn set_aside(&self, barcode: &str) {
        let hold = self.give_back(barcode, self.central).hold.unwrap();
        let command = CirculationCommand::SetHoldAside(HoldAside {
            hold: hold.found.hold(),
            barcode: barcode.to_owned(),
            desk: self.central,
            branch_desk: None,
            at: at(0),
        });
        submit(&self.store, WriteCommand::Circulation(command));
    }

    fn status(&self, id: i64, column: &str) {
        self.raw()
            .execute(
                &format!("UPDATE items SET {column} = 1 WHERE id = ?1"),
                [id],
            )
            .unwrap();
    }

    /// The day the catalog says the Item is on loan until.
    fn on_loan_until(&self, id: i64) -> Option<Date> {
        let instance = elzevir_domain::catalog::InstanceId(id);
        let items = self.store.items(instance).unwrap();
        items.first().unwrap().due?.day()
    }
}

/// The keys of Koha for what the checkout refused, as the oracle writes them.
fn keys(answer: Result<RequestState, RequestRefusal>) -> String {
    let (refused, asked) = match answer {
        Ok(_) => (Vec::new(), Vec::new()),
        Err(RequestRefusal::NotLent(why)) => match *why {
            CirculationRefusal::Checkout(CheckoutRefusal::Impossible(why)) => (
                why.iter()
                    .flat_map(elzevir_domain::checkout::Impossible::koha_keys)
                    .copied()
                    .collect(),
                Vec::new(),
            ),
            CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(asked)) => {
                (Vec::new(), asked.iter().map(Confirm::koha_key).collect())
            }
            other => panic!("{other:?}"),
        },
        Err(other) => panic!("{other:?}"),
    };
    let row = |found: Vec<&str>| match found.join(" ") {
        none if none.is_empty() => "-".to_owned(),
        some => some,
    };
    format!("{}\t{}", row(refused), row(asked))
}

#[test]
fn the_item_answers_a_partner_as_koha_answers_it() {
    let library = library();
    library.lending();
    library.as_koha_chose();
    let cases = [
        "free",
        "not for loan",
        "restricted",
        "withdrawn",
        "lost",
        "damaged",
        "lent to a patron",
        "a hold waits for the title",
        "set aside for a hold",
        "in transit",
    ];
    for (id, case) in (900..).zip(cases) {
        let barcode = library.our_book(id);
        match case {
            "not for loan" => library.status(id, "not_for_loan"),
            "restricted" | "withdrawn" | "lost" | "damaged" => library.status(id, case),
            "lent to a patron" => {
                library.lend((library.ana, &barcode), None, false).unwrap();
            }
            "a hold waits for the title" => assert!(library.hold(library.ana, &barcode)),
            "set aside for a hold" => {
                assert!(library.hold(library.ana, &barcode));
                library.set_aside(&barcode);
            }
            "in transit" => {
                let command = CirculationCommand::Transfer(TransferRequest {
                    barcode: barcode.clone(),
                    from: library.central,
                    to: library.annex,
                    ignore_hold: false,
                    at: at(0),
                });
                submit(&library.store, WriteCommand::Circulation(command));
            }
            _ => {}
        }
        let request = library.asked_of_us();
        let answer = library.send_ours(request, sending(&barcode, 14));
        assert_eq!(
            keys(answer),
            koha(&format!("ask\tpartner\t{case}")),
            "{case}"
        );
    }
    let open = "SELECT count(*) FROM transfers WHERE arrived_at IS NULL";
    assert_eq!(
        library.count(open),
        0,
        "what goes to a partner is in no transfer"
    );
    library.store.shutdown().unwrap();
}

#[test]
fn the_book_is_away_until_the_desk_reads_it() {
    let library = library();
    library.lending();
    let barcode = library.our_book(900);
    let request = library.asked_of_us();
    let sent = library.send_ours(request, sending(&barcode, 14));
    assert_eq!(sent, Ok(RequestState::AtPartner));
    let kept = library.read(request);
    let book = kept.sent.clone().unwrap();
    assert_eq!((book.barcode.as_str(), book.away), ("NOSSO-900", true));
    assert_eq!((book.sent_on, book.due_on), (TODAY, day(14)));
    assert_eq!(kept.row.due, Some(day(14)));
    let due = library
        .raw()
        .query_row("SELECT due FROM items_out", [], |row| {
            row.get::<_, String>(0)
        });
    let hour: String = due.unwrap().chars().skip(11).take(5).collect();
    assert_eq!(format!("14 {hour}"), koha("lent\tdays until it is due"));

    // Whoever looks at the Item sees it on loan, and until when.
    assert_eq!(koha("lent\ton loan"), "yes");
    assert_eq!(library.on_loan_until(900), Some(day(14)));
    assert_eq!(koha("lent\tmay be deleted"), "no: book_on_loan");
    let deletion = CatalogCommand::DeleteItems(ItemDeletion {
        items: vec![ItemId(900)],
        delete_empty: true,
    });
    let deleted = submit(&library.store, WriteCommand::Catalog(deletion));
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(list)) = deleted else {
        panic!("{deleted:?}")
    };
    assert_eq!(
        list.items.first().unwrap().result,
        DeletedResult::Refused(DeleteRefusal::OnLoan)
    );

    // One more week, as a renewal of the partner's loan in Koha.
    let wait = |days: Option<i64>| RequestCommand::WantBack {
        request,
        row_version: library.read(request).row_version,
        day: days.map(day),
    };
    assert_eq!(library.send(wait(None)), Err(RequestRefusal::NoReturnDay));
    library.send(wait(Some(21))).unwrap();
    assert_eq!(library.on_loan_until(900), Some(day(21)));
    let cancel = Act::Cancel {
        reason: why("Engano"),
    };
    assert!(matches!(
        library.act(request, cancel),
        Err(RequestRefusal::NotNow { .. })
    ));

    // A patron may ask for it, and it is theirs once it is back.
    assert_eq!(koha("lent\ta patron may ask for it"), "OK");
    assert!(library.hold(library.ana, &barcode));
    assert_eq!(koha("back\treturned"), "yes");
    assert_eq!(koha("back\twhat the desk is told"), "RESFOUND WASRETURNED");
    let back = library.give_back(&barcode, library.central);
    let from = back.from_partner.unwrap();
    assert_eq!((from.request, from.partner.as_str()), (request, "Primeira"));
    assert_eq!(from.late_since, None);
    assert!(back.hold.is_some());
    assert!(!back.local_use);
    assert_eq!(koha("back\ton loan"), "no");
    assert_eq!(library.on_loan_until(900), None);
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::CameBack);
    assert_eq!((kept.row.due, kept.sent.unwrap().away), (None, false));

    // Read twice in a row, it came back once.
    let again = library.give_back(&barcode, library.central);
    assert!(again.from_partner.is_none() && again.repeats.is_some());
    library.store.shutdown().unwrap();
}

#[test]
fn who_has_the_book_gives_it_back_before_it_goes_to_another() {
    let library = library();
    library.lending();
    let barcode = library.our_book(900);
    library.lend((library.bia, &barcode), None, false).unwrap();
    let first = library.asked_of_us();
    library.send_ours(first, confirmed(&barcode, 14)).unwrap();
    assert_eq!(library.count("SELECT count(*) FROM loans"), 0);

    // To another partner, and from it to a patron.
    let second = library.asked_of_us();
    let asked = library.send_ours(second, sending(&barcode, 5));
    let Err(RequestRefusal::NotLent(why)) = asked else {
        panic!("{asked:?}")
    };
    let asked = CheckoutRefusal::NeedsConfirmation(vec![Confirm::WithPartner]);
    assert_eq!(*why, CirculationRefusal::Checkout(asked));
    library.send_ours(second, confirmed(&barcode, 5)).unwrap();
    assert_eq!(library.read(first).row.state, RequestState::CameBack);
    assert_eq!(library.on_loan_until(900), Some(day(5)));
    let asked = library.lend((library.ana, &barcode), None, false);
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = asked else {
        panic!("{asked:?}")
    };
    let keys: Vec<_> = asked.iter().map(Confirm::koha_key).collect();
    assert_eq!(
        koha("lent\tto another patron"),
        format!("-\t{}", keys.join(" "))
    );
    library.lend((library.ana, &barcode), None, true).unwrap();
    assert_eq!(library.read(second).row.state, RequestState::CameBack);
    let away = "SELECT count(*) FROM interlibrary_sendings WHERE ended_at IS NULL";
    assert_eq!(library.count(away), 0);
    assert_eq!(library.count("SELECT count(*) FROM items_out"), 1);
    library.store.shutdown().unwrap();
}

#[test]
fn a_book_the_partner_does_not_give_back_is_lost() {
    let library = library();
    library.lending();
    let barcode = library.our_book(900);
    let request = library.asked_of_us();
    library.send_ours(request, sending(&barcode, 14)).unwrap();
    let lose = |reason: &str| RequestCommand::Lose {
        request,
        row_version: library.read(request).row_version,
        reason: reason.to_owned(),
        at: at(1),
    };
    assert!(library.send(lose(" ")).is_err());
    library.send(lose("Enchente")).unwrap();
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::Cancelled);
    assert_eq!(kept.reason, "Enchente");
    assert!(!kept.sent.unwrap().away);
    assert_eq!(library.count("SELECT lost FROM items"), 1);
    assert_eq!(library.on_loan_until(900), None);

    // Taken up again, another of our books goes for the same request.
    let other = library.our_book(901);
    library.act(request, Act::Reopen).unwrap();
    library.act(request, Act::Approve).unwrap();
    library.send_ours(request, sending(&other, 9)).unwrap();
    assert_eq!(library.read(request).sent.unwrap().barcode, other);
    // The one that was lost turns up at the desk: it is no longer of this request.
    let found = library.give_back(&barcode, library.central);
    assert!(found.from_partner.is_none());
    assert_eq!(library.read(request).row.state, RequestState::AtPartner);
    library.store.shutdown().unwrap();
}

#[test]
fn what_cannot_be_sent_leaves_the_request_as_it_was() {
    let library = library();
    library.lending();
    library.as_koha_chose();
    let barcode = library.our_book(900);
    library.arrived("De outra", "ILL-1", None);
    let request = library.asked_of_us();
    let no_day = Sending {
        until: None,
        ..sending(&barcode, 1)
    };
    let yesterday = RequestRefusal::PastDay(day(-1));
    let unknown = CirculationRefusal::Checkout(CheckoutRefusal::UnknownBarcode);
    for (sending, refusal) in [
        (no_day, RequestRefusal::NoReturnDay),
        (sending(&barcode, -1), yesterday),
        (sending("ILL-1", 5), RequestRefusal::NotOurs),
        (
            sending("NADA", 5),
            RequestRefusal::NotLent(Box::new(unknown)),
        ),
    ] {
        assert_eq!(library.send_ours(request, sending), Err(refusal));
    }
    // Not for loan by the library's choice: only with an exception, of who may open one.
    library.status(900, "not_for_loan");
    let answer = library.send_ours(request, confirmed(&barcode, 5));
    let Err(RequestRefusal::NotLent(why)) = answer else {
        panic!("{answer:?}")
    };
    assert!(matches!(
        *why,
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsException(_))
    ));
    let exception = Sending {
        exception: Some(DeskException {
            reason: None,
            note: "A diretora autorizou".to_owned(),
            authorized_by: None,
        }),
        ..confirmed(&barcode, 5)
    };
    let answer = library.send_ours(request, exception);
    let Err(RequestRefusal::NotLent(why)) = answer else {
        panic!("{answer:?}")
    };
    assert!(matches!(
        *why,
        CirculationRefusal::Checkout(CheckoutRefusal::ExceptionNotPermitted(_))
    ));
    assert_eq!(library.read(request).row.state, RequestState::Approved);
    assert_eq!(library.count("SELECT count(*) FROM items_out"), 0);

    // What one of our patrons asked for is not sent to a partner.
    let ours = library.loan("Para a Ana");
    assert!(matches!(
        library.send_ours(ours, sending(&barcode, 5)),
        Err(RequestRefusal::NotNow { .. })
    ));
    library.store.shutdown().unwrap();
}

#[test]
fn the_queue_starts_at_the_book_that_should_be_back() {
    let library = library();
    library.lending();
    let mut sent = Vec::new();
    for (id, days) in [(900, 14), (901, 3), (902, 9)] {
        let barcode = library.our_book(id);
        let request = library.asked_of_us();
        library.send_ours(request, sending(&barcode, days)).unwrap();
        sent.push(request);
    }
    let queue = library.queue(Some(Next::ComeBack), "");
    let days: Vec<_> = queue.rows.iter().map(|row| row.due).collect();
    assert_eq!(days, [Some(day(3)), Some(day(9)), Some(day(14))]);
    library.give_back("NOSSO-901", library.central);
    let queue = library.queue(Some(Next::ComeBack), "");
    let left: Vec<_> = queue.rows.iter().map(|row| row.id).collect();
    assert_eq!(
        left,
        sent.iter()
            .skip(2)
            .chain(sent.first())
            .copied()
            .collect::<Vec<_>>()
    );
    library.store.shutdown().unwrap();
}
