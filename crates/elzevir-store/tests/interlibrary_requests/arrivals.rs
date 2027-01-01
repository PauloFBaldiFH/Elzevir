// SPDX-License-Identifier: GPL-3.0-or-later
//! The book a partner library lent, from the day it arrives to the day it goes back
//! (docs/specs/circulation/interlibrary-loan.md, section 4), with the due dates compared
//! with those recorded from Koha.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove};
use elzevir_app::interlibrary::requests::{Arrival, Arrived, Place};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::item_move::ItemMove;
use elzevir_app::loans::{
    CheckedIn, CheckinRequest, CheckoutRefusal, CheckoutRequest, RenewRefusal, RenewRequest,
};
use elzevir_app::record_merge::{InstanceMerge, MergeRefusal, Read, WorkMerge};
use elzevir_app::work_move::{EmptiedHub, WorkMove};
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::checkout::{Confirm, Impossible};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::renewal::RenewalRefusal;
use elzevir_store::CommandFailed;
use jiff::{ToSpan as _, Zoned};

use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv");

/// Ten in the morning, `days` after today.
pub(super) fn at(days: i64) -> Zoned {
    let day = TODAY.checked_add(days.days()).unwrap();
    day.at(10, 0, 0, 0).in_tz("America/Sao_Paulo").unwrap()
}

pub(super) fn day(days: i64) -> Date {
    at(days).date()
}

/// The end of the day the oracle's `due` row says, `days` after the checkout.
fn koha_due(scenario: &str) -> String {
    let row = ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix("due\t"))
        .find_map(|row| row.strip_prefix(scenario)?.strip_prefix('\t'))
        .unwrap();
    let (days, hour) = row.split_once(' ').unwrap();
    format!("{} {hour}", day(days.parse().unwrap()))
}

fn minute(at: &Zoned) -> String {
    at.strftime("%Y-%m-%d %H:%M").to_string()
}

impl Library {
    /// The rules of the recording: five loans of fourteen days, renewed for seven.
    pub(super) fn lending(&self) {
        let named = elzevir_app::codes::NamedCode {
            table: elzevir_app::codes::CodeTable::ItemType,
            code: "P1".to_owned(),
            name: "Livros".to_owned(),
        };
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![named])),
        );
        let values = [
            ("maxissueqty", "5"),
            ("issuelength", "14"),
            ("renewalsallowed", "5"),
            ("renewalperiod", "7"),
            ("onshelfholds", "1"),
            ("reservesallowed", "5"),
            ("holds_per_record", "5"),
        ]
        .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())));
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: values.into(),
            })),
        );
    }

    pub(super) fn arrival(&self, barcode: &str, wanted_back: Option<Date>) -> Act {
        Act::Receive(Arrival {
            barcode: barcode.to_owned(),
            policy: self.store.policies().unwrap().first().unwrap().0,
            wanted_back,
            reference: String::new(),
        })
    }

    /// A book that arrived for Ana, under this barcode.
    pub(super) fn arrived(
        &self,
        title: &str,
        barcode: &str,
        wanted_back: Option<Date>,
    ) -> RequestId {
        let request = self.loan(title);
        self.act(request, asking(self.first)).unwrap();
        self.act(request, self.arrival(barcode, wanted_back))
            .unwrap();
        request
    }

    fn book(&self, request: RequestId) -> Arrived {
        self.read(request).arrived.unwrap()
    }

    fn place(&self, request: RequestId) -> Option<Place> {
        self.read(request).row.place
    }

    pub(super) fn lend(
        &self,
        (patron, barcode): (PatronId, &str),
        chosen_due: Option<Date>,
        confirmed: bool,
    ) -> Result<String, CheckoutRefusal> {
        self.check_out(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: self.central,
            on_site: false,
            confirmed,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due,
            automatic_renewal: false,
            at: at(0),
        })
    }

    pub(super) fn check_out(&self, request: CheckoutRequest) -> Result<String, CheckoutRefusal> {
        let command = WriteCommand::Circulation(CirculationCommand::Checkout(request));
        match self.store.submit(command).unwrap().wait() {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(done))) => {
                Ok(minute(&done.due))
            }
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn give_back(&self, barcode: &str, desk: BranchId) -> CheckedIn {
        let request = CheckinRequest {
            barcode: barcode.to_owned(),
            desk,
            at: at(1),
            returned: None,
            at_desk: true,
            parts_checked: false,
            fill_hold: true,
            branch_desk: None,
        };
        let command = WriteCommand::Circulation(CirculationCommand::Checkin(request));
        match submit(&self.store, command) {
            WriteOutput::Circulation(CirculationOutput::CheckedIn(done)) => done,
            other => panic!("{other:?}"),
        }
    }

    fn renew(&self, barcode: &str) -> Result<String, RenewRefusal> {
        let request = RenewRequest {
            barcode: barcode.to_owned(),
            override_limit: true,
            exception: None,
            desk: None,
            at: at(0),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        };
        let command = WriteCommand::Circulation(CirculationCommand::Renew(request));
        match self.store.submit(command).unwrap().wait() {
            Ok(WriteOutput::Circulation(CirculationOutput::Renewed(done))) => Ok(minute(&done.due)),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn count(&self, sql: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }
}

#[test]
fn the_loan_is_due_on_the_day_koha_gives_it() {
    let library = library();
    library.lending();
    let cases = [
        ("a request with no due date", None, None),
        ("due before the policy", Some(5), None),
        ("due after the policy", Some(40), None),
        ("due yesterday", Some(-1), None),
        ("the desk chooses 3 days, the request 5", Some(5), Some(3)),
        ("the desk chooses 9 days, the request 5", Some(5), Some(9)),
    ];
    for (scenario, wanted, chosen) in cases {
        let request = library.arrived(scenario, "ILL-A", wanted.map(day));
        if wanted == Some(-1) {
            // Koha asks nothing; here a day that has passed is confirmed, as any other.
            let asked = library.lend((library.ana, "ILL-A"), None, false);
            let Err(CheckoutRefusal::NeedsConfirmation(asked)) = asked else {
                panic!("{asked:?}")
            };
            assert!(
                asked.iter().any(|one| matches!(one, Confirm::DuePast(_))),
                "{asked:?}"
            );
        }
        let due = library.lend((library.ana, "ILL-A"), chosen.map(day), true);
        assert_eq!(due, Ok(koha_due(scenario)), "{scenario}");
        library.give_back("ILL-A", library.central);
        library.act(request, Act::SendBack).unwrap();
    }
    library.store.shutdown().unwrap();
}

#[test]
fn a_renewal_stops_at_the_day_of_the_partner_until_it_gives_more_time() {
    let library = library();
    library.lending();
    let request = library.arrived("Emprestado", "ILL-1", Some(day(5)));
    library.lend((library.ana, "ILL-1"), None, false).unwrap();
    // Koha: 12 days, seven past the day of the partner (DEV-0049).
    assert_eq!(
        koha_due("renewed once, the request 5"),
        format!("{} 23:59", day(12))
    );
    let refused = library.renew("ILL-1");
    let Err(RenewRefusal::Refused(RenewalRefusal::WantedBack { by })) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(by.date(), day(5));

    let wait = |days| RequestCommand::WantBack {
        request,
        row_version: library.read(request).row_version,
        day: Some(day(days)),
    };
    library.send(wait(9)).unwrap();
    let book = library.book(request);
    assert_eq!(
        (book.wanted_back, book.due_on),
        (Some(day(9)), Some(day(5)))
    );
    assert_eq!(library.renew("ILL-1"), Ok(format!("{} 23:59", day(9))));
    library.send(wait(40)).unwrap();
    assert_eq!(library.renew("ILL-1"), Ok(format!("{} 23:59", day(16))));
    let stale = RequestCommand::WantBack {
        request,
        row_version: 1,
        day: None,
    };
    assert_eq!(library.send(stale), Err(RequestRefusal::Stale));
    library.store.shutdown().unwrap();
}

#[test]
fn the_book_is_lent_only_to_who_asked_and_its_place_follows_its_loans() {
    let library = library();
    library.lending();
    let request = library.arrived("Só dela", "ILL-1", Some(day(20)));
    let kept = library.read(request);
    assert_eq!(kept.row.state, RequestState::Received);
    assert_eq!(kept.row.place, Some(Place::Waits));
    let next = |library: &Library| -> Vec<Next> {
        Next::ALL
            .into_iter()
            .filter(|next| library.queue(Some(*next), "").rows.len() == 1)
            .collect()
    };
    assert_eq!(next(&library), [Next::HandOver]);

    let refused = library.lend((library.bia, "ILL-1"), None, true);
    let Err(CheckoutRefusal::Impossible(why)) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(why, [Impossible::CameForAnother]);

    // Read before it is lent, it still waits for who asked.
    let read = library.give_back("ILL-1", library.central);
    assert_eq!(read.partner_book.unwrap().place, Place::Waits);
    library.lend((library.ana, "ILL-1"), None, false).unwrap();
    assert_eq!(library.place(request), Some(Place::Lent));
    assert_eq!(next(&library), [Next::Return]);
    for act in [
        Act::SendBack,
        Act::Cancel {
            reason: why_not("Sumiu"),
        },
    ] {
        assert_eq!(library.act(request, act), Err(RequestRefusal::BookLent));
    }

    let back = library.give_back("ILL-1", library.central).partner_book;
    let back = back.unwrap();
    assert_eq!((back.request, back.partner.as_str()), (request, "Primeira"));
    assert_eq!(back.place, Place::Back);
    assert_eq!(next(&library), [Next::SendBack]);
    assert_eq!(
        library.act(request, Act::SendBack),
        Ok(RequestState::SentBack)
    );
    assert_eq!(next(&library), [Next::Finished]);
    library.store.shutdown().unwrap();
}

fn why_not(text: &str) -> String {
    why(text)
}

#[test]
fn a_return_changes_only_the_request_of_the_book_returned() {
    let library = library();
    library.lending();
    // Koha marks the first request of the record: RET CHK (DEV-0050).
    let first = library.arrived("O mesmo título", "ILL-1", None);
    let second = library.arrived("O mesmo título", "ILL-2", None);
    for barcode in ["ILL-1", "ILL-2"] {
        library.lend((library.ana, barcode), None, true).unwrap();
    }
    library.give_back("ILL-2", library.central);
    assert_eq!(library.place(first), Some(Place::Lent));
    assert_eq!(library.place(second), Some(Place::Back));
    library.store.shutdown().unwrap();
}

#[test]
fn what_is_not_ours_is_in_no_export_and_matches_nothing() {
    let library = library();
    library.lending();
    let request = library.arrived("De outra biblioteca", "ILL-1", None);
    let hidden = "SELECT count(*) FROM instances WHERE opac_hidden = 1";
    assert_eq!(library.count(hidden), 1);
    assert_eq!(library.count("SELECT count(*) FROM match_keys"), 0);
    assert_eq!(
        library.count("SELECT count(*) FROM instances_to_catalog"),
        0
    );
    let mut out = Vec::new();
    export_marc21(&library.store, &mut out, &ExportOptions::default()).unwrap();
    assert!(out.is_empty(), "{}", String::from_utf8_lossy(&out));

    // Somebody who saves the record does not show it to the public.
    let raw = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    raw.execute("UPDATE instances SET opac_hidden = 0", [])
        .unwrap();
    raw.execute(
        "INSERT INTO match_keys (rule, key, instance_id) SELECT 1, 'x', id FROM instances",
        [],
    )
    .unwrap();
    assert_eq!(library.count(hidden), 1);
    assert_eq!(library.count("SELECT count(*) FROM match_keys"), 0);

    library.act(request, Act::SendBack).unwrap();
    for table in ["instances", "items", "works"] {
        assert_eq!(library.count(&format!("SELECT count(*) FROM {table}")), 0);
    }
    assert_eq!(library.count("SELECT count(*) FROM deleted_items"), 1);
    let book = library.book(request);
    assert_eq!((book.barcode.as_str(), book.item), ("ILL-1", None));
    library.store.shutdown().unwrap();
}

/// A record of the library's own beside the partner's, every block with the number 900.
fn add_ours(raw: &rusqlite::Connection) {
    raw.execute_batch(
        "INSERT INTO works (id, title) VALUES (900, 'Nosso');
         INSERT INTO hubs (id, title) VALUES (900, 'Nosso');
         INSERT INTO instances (id, work_id, title) VALUES (900, 900, 'Nosso');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT 900, 900, 'NOSSO-1', home_branch, holding_branch, policy_id FROM items;",
    )
    .unwrap();
}

/// The record of the partner and one of ours are neither merged nor moved into one another,
/// and the catalog deletes neither the Item nor the record (item 33).
#[test]
fn what_is_not_ours_is_not_mixed_with_what_is() {
    let library = library();
    library.lending();
    let request = library.arrived("De outra biblioteca", "ILL-1", None);
    let book = library.book(request);
    let (item, instance) = (book.item.unwrap(), book.instance.unwrap());
    let raw = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    add_ours(&raw);
    let ours = InstanceId(900);
    let one = |sql: &str, id: i64| -> i64 { raw.query_row(sql, [id], |row| row.get(0)).unwrap() };
    let version = |of: InstanceId| one("SELECT row_version FROM instances WHERE id = ?1", of.0);
    let moved = |of: ItemId| one("SELECT row_version FROM items WHERE id = ?1", of.0);
    let work = WorkId(one(
        "SELECT work_id FROM instances WHERE id = ?1",
        instance.0,
    ));
    let work_version = |of: WorkId| one("SELECT row_version FROM works WHERE id = ?1", of.0);

    let read = |id: InstanceId| Read {
        id,
        version: version(id),
    };
    let read_work = |id: WorkId| Read {
        id,
        version: work_version(id),
    };
    let merging = |kept, absorbed| {
        CatalogCommand::MergeInstances(InstanceMerge {
            kept: read(kept),
            absorbed: read(absorbed),
            decisions: Vec::new(),
            emptied: None,
        })
    };
    let merged = CatalogRefusal::Merge(MergeRefusal::OfPartner);
    let move_item = |item, to| {
        CatalogCommand::MoveItem(ItemMove {
            item,
            version: moved(item),
            to,
        })
    };
    let move_record = |instance, to| {
        CatalogCommand::MoveInstance(InstanceMove {
            instance,
            version: version(instance),
            to,
            emptied: EmptiedWork::Remove,
        })
    };
    let into_hub = CatalogCommand::MoveWork(WorkMove {
        work,
        version: work_version(work),
        to: Some(HubId(900)),
        emptied: EmptiedHub::Keep,
    });
    for (command, refusal) in [
        (merging(ours, instance), merged.clone()),
        (merging(instance, ours), merged.clone()),
        (
            CatalogCommand::MergeWorks(WorkMerge {
                kept: read_work(WorkId(900)),
                absorbed: read_work(work),
                decisions: Vec::new(),
                emptied: None,
            }),
            merged,
        ),
        (move_item(item, ours), CatalogRefusal::OfPartner),
        (move_item(ItemId(900), instance), CatalogRefusal::OfPartner),
        (
            move_record(instance, WorkId(900)),
            CatalogRefusal::OfPartner,
        ),
        (move_record(ours, work), CatalogRefusal::OfPartner),
        (into_hub, CatalogRefusal::OfPartner),
    ] {
        let answer = library.store.submit(WriteCommand::Catalog(command));
        let Err(CommandFailed::Rejected(WriteRefusal::Catalog(found))) = answer.unwrap().wait()
        else {
            panic!("not refused: {refusal:?}");
        };
        assert_eq!(found, refusal);
    }

    let deletion = CatalogCommand::DeleteItems(ItemDeletion {
        items: vec![item],
        delete_empty: true,
    });
    let deleted = submit(&library.store, WriteCommand::Catalog(deletion));
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(list)) = deleted else {
        panic!("{deleted:?}");
    };
    assert_eq!(
        list.items.first().unwrap().result,
        DeletedResult::Refused(DeleteRefusal::OfPartner)
    );
    assert_eq!(library.book(request), book);
    // By its request it goes, and ours stays.
    library.act(request, Act::SendBack).unwrap();
    assert_eq!(library.count("SELECT id FROM instances"), 900);
    assert_eq!(library.count("SELECT id FROM items"), 900);
    library.store.shutdown().unwrap();
}

#[test]
fn a_book_that_cannot_be_received_leaves_the_request_as_it_was() {
    let library = library();
    library.lending();
    library.arrived("O primeiro", "ILL-1", None);
    let request = library.loan("O segundo");
    let receive = |barcode: &str| library.arrival(barcode, None);
    assert_eq!(
        library.act(request, receive("ILL-2")),
        Err(RequestRefusal::NotNow {
            step: Step::Receive,
            state: RequestState::Approved
        })
    );
    library.act(request, asking(library.first)).unwrap();
    for bad in ["", "ILL 2", &"9".repeat(65)] {
        assert_eq!(
            library.act(request, receive(bad)),
            Err(RequestRefusal::BadBarcode)
        );
    }
    assert_eq!(
        library.act(request, receive("ILL-1")),
        Err(RequestRefusal::BarcodeTaken {
            title: "O primeiro".to_owned()
        })
    );
    let unknown = Act::Receive(Arrival {
        barcode: "ILL-2".to_owned(),
        policy: elzevir_domain::catalog::PolicyId(99),
        wanted_back: None,
        reference: String::new(),
    });
    assert_eq!(
        library.act(request, unknown),
        Err(RequestRefusal::UnknownPolicy)
    );
    let kept = library.read(request);
    assert_eq!((kept.row.state, kept.arrived), (RequestState::Sent, None));
    let day = RequestCommand::WantBack {
        request,
        row_version: kept.row_version,
        day: Some(TODAY),
    };
    assert_eq!(library.send(day), Err(RequestRefusal::NoBook));

    // One that never goes back ends with the reason, and can be asked for again.
    library.act(request, receive("ILL-2")).unwrap();
    let lost = Act::Cancel {
        reason: why("Perdido aqui"),
    };
    assert_eq!(library.act(request, lost), Ok(RequestState::Cancelled));
    assert_eq!(library.count("SELECT count(*) FROM items"), 1);
    library.act(request, Act::Reopen).unwrap();
    library.act(request, asking(library.second)).unwrap();
    library.act(request, receive("ILL-2")).unwrap();
    assert_eq!(library.place(request), Some(Place::Waits));
    library.store.shutdown().unwrap();
}

#[test]
fn a_hold_does_not_keep_the_book_and_one_with_nobody_goes_back() {
    let library = library();
    library.lending();
    let request = library.arrived("Também querem", "ILL-1", None);
    library.lend((library.ana, "ILL-1"), None, false).unwrap();
    let hold = elzevir_app::holds::HoldRequest {
        exception: None,
        patron: library.bia,
        barcode: "ILL-1".to_owned(),
        level: elzevir_app::holds::HoldLevel::Record,
        pickup: library.central,
        from: None,
        until: None,
        note: None,
        at: at(0),
        send: None,
        by_patron: false,
    };
    let command = WriteCommand::Circulation(CirculationCommand::PlaceHold(hold));
    let answer = library.store.submit(command).unwrap().wait();
    let Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refused)))) =
        answer
    else {
        panic!("{answer:?}")
    };
    assert_eq!(refused, elzevir_app::holds::HoldRefused::OfPartner);
    // One placed before this was refused still does not keep the book, nor lets it go.
    library.run(&format!(
        "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at,
                            item_level, channel)
         SELECT {}, instance_id, {}, 1, '{}', '{}', 0, 1 FROM items",
        library.bia.0,
        library.central.0,
        day(0),
        at(0)
    ));
    let back = library.give_back("ILL-1", library.central);
    assert_eq!((back.hold, back.set_aside), (None, None));
    assert_eq!(
        library.act(request, Act::SendBack),
        Err(RequestRefusal::BookStays)
    );

    // With who asked forgotten, the book still goes back.
    let other = library.arrived("De ninguém", "ILL-3", None);
    let raw = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let nobody = "UPDATE interlibrary_requests SET patron_id = NULL WHERE id = ?1";
    raw.execute(nobody, [other.0]).unwrap();
    assert_eq!(library.place(other), Some(Place::Back));
    assert_eq!(
        library.act(other, Act::SendBack),
        Ok(RequestState::SentBack)
    );
    library.store.shutdown().unwrap();
}
