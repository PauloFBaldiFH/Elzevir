// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha does with the Item of a book another library lent, one rule after the other,
//! beside what is done here (docs/specs/circulation/interlibrary-loan.md, section 14).

use std::collections::BTreeSet;

use elzevir_app::catalog::CatalogOutput;
use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_app::interlibrary::requests::Place;
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::loans::{CheckoutRefusal, CheckoutRequest};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::checkin::Destination;
use elzevir_domain::checkout::{Confirm, Impossible};

use super::arrivals::{at, day};
use super::*;

const ORACLE: &str =
    include_str!("../../../elzevir-domain/tests/data/koha-interlibrary-item-oracle.tsv");

/// The rows of the oracle, each to be compared once.
struct Rows(BTreeSet<&'static str>);

impl Rows {
    fn of(kinds: &[&str]) -> Self {
        let rows = ORACLE.lines().filter(|row| {
            kinds.iter().any(|kind| {
                row.strip_prefix(kind)
                    .is_some_and(|rest| rest.starts_with('\t'))
            })
        });
        Self(rows.collect())
    }

    /// Koha answers so.
    fn koha(&mut self, row: &str) {
        assert!(self.0.remove(row), "{row}");
    }

    fn all_compared(self) {
        assert_eq!(self.0, BTreeSet::new());
    }
}

/// What the checkout refused, or asked to be confirmed, in the words of Koha.
fn keys(answer: Result<String, CheckoutRefusal>) -> String {
    match answer {
        Ok(_) => "lent".to_owned(),
        Err(CheckoutRefusal::Impossible(why)) => {
            let keys: Vec<_> = why
                .iter()
                .flat_map(Impossible::koha_keys)
                .copied()
                .collect();
            format!("error: {}", keys.join(" "))
        }
        Err(CheckoutRefusal::NeedsConfirmation(asked)) => {
            let keys: Vec<_> = asked.iter().map(Confirm::koha_key).collect();
            format!("confirm: {}", keys.join(" "))
        }
        Err(other) => panic!("{other:?}"),
    }
}

impl Library {
    /// The book of a request that arrived, asked for to be lent to Ana.
    fn asks_to_lend(&self, barcode: &str) -> String {
        keys(self.lend((self.ana, barcode), None, false))
    }

    fn chooses(&self, choice: ChoiceKey, yes: bool) {
        let command = CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(yes),
            row_version: self.store.circulation_row().unwrap().row_version,
            reason: Some("Como no Koha".to_owned()),
        };
        submit(&self.store, WriteCommand::CirculationSettings(command));
    }

    /// What the catalog answers when the Item is to be deleted.
    fn deleted(&self, barcode: &str) -> DeletedResult {
        let id = self.count(&format!("SELECT id FROM items WHERE barcode = '{barcode}'"));
        let deletion = CatalogCommand::DeleteItems(ItemDeletion {
            items: vec![ItemId(id)],
            delete_empty: true,
        });
        let deleted = submit(&self.store, WriteCommand::Catalog(deletion));
        let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(list)) = deleted else {
            panic!("{deleted:?}");
        };
        list.items.into_iter().next().unwrap().result
    }
}

#[test]
fn the_item_is_made_as_koha_makes_it() {
    let mut rows = Rows::of(&["made"]);
    let library = library();
    library.lending();
    let request = library.arrived("Emprestado", "ILL-1", None);
    // The desk types the barcode, and this one is what the page proposes.
    rows.koha("made\tbarcode\tILL- and the number of the request");
    assert_eq!(request.0, 1);
    let central = library.central.0;
    let of_the_branch = format!(
        "SELECT count(*) FROM items WHERE home_branch = {central} AND holding_branch = {central}"
    );
    assert_eq!(library.count(&of_the_branch), 1);
    rows.koha("made\thomebranch\tthe branch the desk chose");
    rows.koha("made\tholdingbranch\tthe branch the desk chose");
    // A code of a branch is no place on the shelves: here the Item has none.
    rows.koha("made\tlocation\tthe branch the desk chose");
    let placed = "SELECT count(*) FROM items WHERE sublocation_id IS NOT NULL";
    assert_eq!(library.count(placed), 0);
    rows.koha("made\tof the record\t1 Item");
    assert_eq!(library.count("SELECT count(*) FROM items"), 1);
    rows.koha("made\tthe public sees the record\tno");
    let hidden = "SELECT count(*) FROM instances WHERE opac_hidden = 1";
    assert_eq!(library.count(hidden), 1);
    rows.all_compared();
    library.store.shutdown().unwrap();
}

#[test]
fn what_stops_the_lending_is_what_stops_it_in_koha() {
    let mut rows = Rows::of(&["lend", "desk"]);
    let library = library();
    library.lending();
    library.chooses(ChoiceKey::AllowNotForLoanOverride, true);

    let request = library.arrived("Livre", "ILL-1", None);
    assert_eq!(library.asks_to_lend("ILL-1"), "lent");
    assert_eq!(library.read(request).row.place, Some(Place::Lent));
    rows.koha("lend\tnothing in the way\tlent\tCHK");
    library.give_back("ILL-1", library.central);
    assert_eq!(library.asks_to_lend("ILL-1"), "lent");
    assert_eq!(library.read(request).row.place, Some(Place::Lent));
    rows.koha("lend\tit came back and is lent again\tlent\tCHK");
    library.give_back("ILL-1", library.central);

    // Back on the shelf, Koha lends it to anybody; here only to who asked.
    rows.koha("desk\tthe patron who asked\t-\t-");
    rows.koha("desk\tanother patron\t-\t-");
    let another = library.lend((library.bia, "ILL-1"), None, true);
    assert_eq!(
        another,
        Err(CheckoutRefusal::Impossible(vec![
            Impossible::CameForAnother
        ]))
    );

    library.arrived("Não sai", "ILL-2", None);
    library.run("UPDATE items SET not_for_loan = 1 WHERE barcode = 'ILL-2'");
    assert_eq!(
        library.asks_to_lend("ILL-2"),
        "confirm: NOT_FOR_LOAN_FORCING"
    );
    rows.koha("lend\tan Item type that is not lent\tconfirm: NOT_FOR_LOAN_FORCING itemtype_notforloan\tREQ");

    library.arrived("Venceu ontem", "ILL-3", Some(day(-1)));
    assert_eq!(library.asks_to_lend("ILL-3"), "confirm: INVALID_DATE");
    rows.koha("lend\tthe day of return has passed\tconfirm: INVALID_DATE\tREQ");

    // Used in the library: Koha has a field for it, with a patron that stands for the use,
    // and its own checkout refuses that patron. Here it is an on-site loan to who asked.
    rows.koha("lend\tused in the library, by its card\terror: STATS\tREQ");
    library.chooses(ChoiceKey::OnSiteCheckouts, true);
    let request = library.arrived("Só na sala", "ILL-4", Some(day(9)));
    library
        .check_out(CheckoutRequest {
            patron: library.ana,
            barcode: "ILL-4".to_owned(),
            desk: library.central,
            on_site: true,
            confirmed: false,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: at(0),
        })
        .unwrap();
    assert_eq!(library.read(request).row.place, Some(Place::Lent));
    library.give_back("ILL-4", library.central);

    // Two Items on the record: each arrival makes a record of its own, so there never are.
    rows.koha("lend\tthe record has two Items\terrors: itemcount\tREQ");
    let most = "SELECT max(n) FROM (SELECT count(*) AS n FROM items GROUP BY instance_id)";
    assert_eq!(library.count(most), 1);

    library.run("UPDATE circulation_rules SET value = '0' WHERE kind = 'maxissueqty'");
    assert!(library.asks_to_lend("ILL-1").contains("TOO_MANY"));
    rows.koha("lend\tthe category lends 2 and has 2\tconfirm: TOO_MANY circulation_rule_TOO_MANY current_loan_count max_loans_allowed\tREQ");
    library.run("UPDATE circulation_rules SET value = '5' WHERE kind = 'maxissueqty'");

    library.run(&format!(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at,
                                    updated_at)
         VALUES ({}, 'MANUAL', 1000, 1000, '{now}', '{now}')",
        library.ana.0,
        now = at(0)
    ));
    assert_eq!(library.asks_to_lend("ILL-1"), "error: DEBT");
    rows.koha("lend\tthe patron owes over the limit\terror: DEBT\tREQ");
    library.run("UPDATE account_lines SET outstanding = 0");

    library.run("UPDATE patrons SET expires = '2001-01-01'");
    assert_eq!(library.asks_to_lend("ILL-1"), "error: EXPIRED");
    rows.koha("lend\tthe enrolment has ended\terror: EXPIRED\tREQ");
    rows.all_compared();
    library.store.shutdown().unwrap();
}

#[test]
fn the_book_comes_back_and_leaves_beside_koha() {
    let mut rows = Rows::of(&["hold", "back", "gone"]);
    let library = library();
    library.lending();

    library.chooses(ChoiceKey::SendBackAtOnce, false);

    // Koha takes a hold on it, and keeps the book for it when it is returned (DEV-0052).
    let request = library.arrived("Também querem", "ILL-1", None);
    library.lend((library.ana, "ILL-1"), None, false).unwrap();
    assert!(!library.hold(library.bia, "ILL-1"));
    rows.koha("hold\tanother patron, while it is lent\tOK");
    let back = library.give_back("ILL-1", library.central);
    assert_eq!(back.hold, None);
    assert_eq!(library.read(request).row.place, Some(Place::Back));
    rows.koha("back\tanother patron waits for it\tResFound WasReturned\tRET");

    let request = library.arrived("Daqui", "ILL-2", None);
    library.lend((library.ana, "ILL-2"), None, false).unwrap();
    let back = library.give_back("ILL-2", library.central);
    assert_eq!(back.destination, Destination::Stays);
    assert_eq!(library.read(request).row.place, Some(Place::Back));
    rows.koha("back\tat its branch\tWasReturned\tRET");

    let request = library.arrived("De longe", "ILL-3", None);
    library.lend((library.ana, "ILL-3"), None, false).unwrap();
    let back = library.give_back("ILL-3", library.annex);
    assert!(
        matches!(back.destination, Destination::Needs { to, .. } if to == library.central),
        "{:?}",
        back.destination
    );
    assert_eq!(library.read(request).row.place, Some(Place::Back));
    rows.koha("back\tat another branch\tNeedsTransfer TransferTrigger WasReturned\tRET");
    rows.koha("back\tat another branch, where it is then\tthere\tno transfer");
    let there = format!(
        "SELECT count(*) FROM items WHERE barcode = 'ILL-3' AND holding_branch = {}",
        library.annex.0
    );
    assert_eq!(library.count(&there), 1);

    // Lost while it is lent: the request stays as it was, until somebody ends it.
    let request = library.arrived("Perdido", "ILL-4", None);
    library.lend((library.ana, "ILL-4"), None, false).unwrap();
    library.run("UPDATE items SET lost = 1 WHERE barcode = 'ILL-4'");
    assert_eq!(library.read(request).row.state, RequestState::Received);
    rows.koha("gone\tlost while lent, the request\tCHK");

    // Koha deletes it as any other Item once it is back; here it leaves by its request.
    rows.koha("gone\tmay be deleted while lent\tno: book_on_loan");
    rows.koha("gone\tmay be deleted once returned\tyes");
    let refused = |why| DeletedResult::Refused(why);
    assert_eq!(library.deleted("ILL-4"), refused(DeleteRefusal::OnLoan));
    assert_eq!(library.deleted("ILL-2"), refused(DeleteRefusal::OfPartner));
    // Koha leaves the Item and its record in the catalog for ever; here both go with it.
    rows.koha("gone\tthe request once finished leaves the Item\tin the catalog");
    let request = library.arrived("Devolvido", "ILL-5", None);
    let before = library.count("SELECT count(*) FROM items");
    library.act(request, Act::SendBack).unwrap();
    assert_eq!(library.count("SELECT count(*) FROM items"), before - 1);
    rows.all_compared();
    library.store.shutdown().unwrap();
}
