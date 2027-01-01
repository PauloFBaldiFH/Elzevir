// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons say they already returned, on SQLite: the whole cycle against the cases
//! recorded on the Koha oracle by `tools/koha-parity/return_claims.pl`, and what only the
//! Elzevir does (docs/specs/circulation/return-claims.md; evolution roadmap item W3-19).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{ManualEntry, PaymentRequest, SendId};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, NewInstance, NewItem, NewRecord,
    RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::inventory::{InventoryArea, InventoryFilters, InventoryScan};
use elzevir_app::item_status::{ItemStatusChange, LostFound, StatusKind};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanId};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::return_claims::{
    ClaimDone, ClaimSettlement, ClaimsDue, MakeClaim, ReturnClaimCommand, ReturnClaimId,
    ReturnClaimReader, ReturnClaimRefusal, SettleClaim,
};
use elzevir_domain::account::{ManualKind, PaymentKind};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::return_claim::ClaimOutcome;
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_domain::suspension::RestrictionOrigin;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::{ToSpan, Zoned};

const ORACLE: &str = include_str!("../../elzevir-domain/tests/data/koha-return-claims-oracle.tsv");

/// The day every Item is lent, at ten; it falls due fourteen days later.
const LENT: Date = date(2026, 12, 1);
const DUE: Date = date(2026, 12, 15);

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

/// Eleven in the morning of `day`.
fn on(day: Date) -> Zoned {
    day.at(11, 0, 0, 0).in_tz("America/Sao_Paulo").unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
    next: std::cell::Cell<usize>,
}

/// One branch, open every day, with the rules of the recording: fourteen days, 1.00 a day
/// and a processing fee of 3.00. Claims give the lost status 4.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    let library = Library {
        dir,
        store,
        branch,
        category,
        instance,
        next: std::cell::Cell::new(1),
    };
    library.rules(&[
        ("maxissueqty", "50"),
        ("issuelength", "14"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
        ("lost_item_processing_fee", "3.00"),
    ]);
    library.sql("UPDATE circulation_settings SET claim_returned_lost_value = 4");
    library
}

/// A fictional patron with an Item of 45.00 on loan.
struct Lent {
    patron: PatronId,
    item: ItemId,
    loan: LoanId,
    barcode: String,
}

impl Library {
    fn rules(&self, values: &[(&str, &str)]) {
        let values = values
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values,
            })),
        )
        .unwrap();
    }

    /// What no command writes, straight to the file.
    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute(sql, [])
            .unwrap();
    }

    fn read<T: rusqlite::types::FromSql>(&self, sql: &str, id: i64) -> T {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [id], |row| row.get(0)))
            .unwrap()
    }

    fn circulation(
        &self,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationRefusal> {
        match submit(&self.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(done)) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn person(&self) -> PatronId {
        let number = self.next.replace(self.next.get() + 1);
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: format!("FICT{number:04}"),
                surname: "Ficticio".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branch,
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

    fn checkout(&self, patron: PatronId, barcode: &str, day: Date) -> LoanId {
        self.circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: barcode.to_owned(),
            desk: self.branch,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            automatic_renewal: false,
            later_in_list: false,
            chosen_due: None,
            at: on(day),
        }))
        .unwrap();
        LoanId(self.read("SELECT max(id) FROM loans WHERE patron_id = ?1", patron.0))
    }

    fn lent(&self) -> Lent {
        let patron = self.person();
        let barcode = format!("L{:04}", patron.0);
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    barcode: Some(barcode.clone()),
                    replacement_price: Some(Money(4_500)),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        )
        .unwrap();
        let loan = self.checkout(patron, &barcode, LENT);
        Lent {
            patron,
            item: ItemId(self.read("SELECT item_id FROM loans WHERE id = ?1", loan.0)),
            loan,
            barcode,
        }
    }

    fn claim(&self, lent: &Lent, day: Date) -> Result<ClaimDone, ReturnClaimRefusal> {
        self.make(make(self, lent, day))
    }

    fn make(&self, asked: MakeClaim) -> Result<ClaimDone, ReturnClaimRefusal> {
        self.claims(ReturnClaimCommand::Make(asked))
    }

    fn settle(
        &self,
        lent: &Lent,
        (claim, how): (ReturnClaimId, ClaimSettlement),
        day: Date,
    ) -> Result<ClaimDone, ReturnClaimRefusal> {
        self.claims(ReturnClaimCommand::Settle(SettleClaim {
            patron: lent.patron,
            claim,
            item: lent.item,
            how,
            desk: self.branch,
            at: on(day),
        }))
    }

    fn claims(&self, command: ReturnClaimCommand) -> Result<ClaimDone, ReturnClaimRefusal> {
        match self.circulation(CirculationCommand::ReturnClaim(command)) {
            Ok(CirculationOutput::ReturnClaim(done)) => Ok(*done),
            Err(CirculationRefusal::ReturnClaim(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn checkin(&self, barcode: &str, day: Date) -> LostFound {
        let Ok(CirculationOutput::CheckedIn(done)) =
            self.circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.branch,
                at: on(day),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }))
        else {
            panic!("the check-in failed");
        };
        done.found
    }

    fn set_lost(&self, item: ItemId, to: i64, day: Date) {
        self.circulation(CirculationCommand::SetItemStatus(ItemStatusChange {
            desk: None,
            item,
            kind: StatusKind::Lost,
            from: self.lost(item),
            to,
            at: on(day),
            price: None,
        }))
        .unwrap();
    }

    fn lost(&self, item: ItemId) -> i64 {
        self.read("SELECT lost FROM items WHERE id = ?1", item.0)
    }

    fn pay(&self, patron: PatronId, kind: PaymentKind, day: Date) {
        let owed = self.read(
            "SELECT sum(outstanding) FROM account_lines WHERE patron_id = ?1",
            patron.0,
        );
        self.circulation(CirculationCommand::Pay(PaymentRequest {
            patron,
            kind,
            amount: Money(owed),
            lines: Vec::new(),
            desk: self.branch,
            at: on(day),
            send: None,
            method: None,
            register: None,
            terminal: None,
        }))
        .unwrap();
    }

    fn night(&self, day: Date) {
        self.circulation(CirculationCommand::ChargeOverdues { at: on(day) })
            .unwrap();
    }

    /// The account as the recording writes it.
    fn lines(&self, patron: PatronId) -> String {
        self.read::<Option<String>>(
            "SELECT group_concat(line, '; ') FROM (
                 SELECT coalesce(debit_type, credit_type) || ' ' || amount || ' ' || outstanding
                        || ' ' || coalesce(status, '-') AS line
                 FROM account_lines WHERE patron_id = ?1 ORDER BY id)",
            patron.0,
        )
        .unwrap_or_default()
    }

    /// The claims on the Item, in order, by outcome.
    fn outcomes(&self, item: ItemId) -> String {
        self.read::<Option<String>>(
            "SELECT group_concat(outcome, '; ') FROM (
                 SELECT coalesce(outcome, 'open') AS outcome FROM return_claims
                 WHERE item_id = ?1 ORDER BY id)",
            item.0,
        )
        .unwrap_or_else(|| "-".to_owned())
    }

    fn suspended(&self, patron: PatronId, today: Date) -> String {
        let until: Option<String> = self.read(
            "SELECT max(expires) FROM patron_restrictions WHERE patron_id = ?1",
            patron.0,
        );
        until.map_or_else(
            || "-".to_owned(),
            |until| {
                let until: Date = until.parse().unwrap();
                (until - today).get_days().to_string()
            },
        )
    }
}

fn make(library: &Library, lent: &Lent, day: Date) -> MakeClaim {
    MakeClaim {
        patron: lent.patron,
        loan: lent.loan,
        item: lent.item,
        note: Some(" Said on the phone ".to_owned()),
        charge: false,
        give_back: false,
        desk: library.branch,
        at: on(day),
    }
}

/// How the staff give up a claimed Item in the replay.
#[derive(Debug, Clone, Copy)]
enum GivenUp {
    /// On the claim.
    OnTheClaim,
    /// At the Item's page, as always.
    AtTheItem,
}

/// One case of the recording being replayed.
struct Replay<'a> {
    library: &'a Library,
    lent: Lent,
    given_up: GivenUp,
    day: Date,
}

impl Replay<'_> {
    fn step(&mut self, step: &str) {
        let (library, day) = (self.library, self.day);
        let (what, number) = step.split_once(' ').unwrap_or((step, "0"));
        let number: i64 = number.parse().unwrap();
        let (item, patron) = (self.lent.item, self.lent.patron);
        match what {
            "late" => self.day = DUE.checked_add(number.days()).unwrap(),
            "night" => library.night(day),
            "claim" | "claim+charge" | "claim+refund" => {
                library
                    .make(MakeClaim {
                        charge: what == "claim+charge",
                        give_back: what == "claim+refund",
                        ..make(library, &self.lent, day)
                    })
                    .unwrap();
            }
            // An earlier job charged for the loss and left the loan and the status alone.
            "charged" => library.sql(&format!(
                "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, item_id,
                                            loan_id, branch_id, created_at, updated_at)
                 VALUES ({}, 'LOST', 4500, 4500, {}, {}, {}, '{4}', '{4}')",
                patron.0,
                item.0,
                self.lent.loan.0,
                library.branch.0,
                on(LENT)
            )),
            // The status alone, as the long overdue run leaves it without charging.
            "mark" => library.sql(&format!(
                "UPDATE items SET lost = {number} WHERE id = {}",
                item.0
            )),
            "lost" => match self.given_up {
                GivenUp::OnTheClaim => {
                    let claims = library.store.return_claims(patron).unwrap();
                    let claim = claims.first().unwrap().id;
                    let how = ClaimSettlement::Lost { status: number };
                    library.settle(&self.lent, (claim, how), day).unwrap();
                }
                GivenUp::AtTheItem => library.set_lost(item, number, day),
            },
            "pay" => library.pay(patron, PaymentKind::Payment, day),
            "writeoff" => library.pay(patron, PaymentKind::Writeoff, day),
            "checkin" => {
                library.checkin(&self.lent.barcode, day);
            }
            // Koha's checkout checks the Item in by itself; here the desk does it first
            // (checkout.md), and the account is the same.
            "lend" => {
                library.checkin(&self.lent.barcode, day);
                library.checkout(library.person(), &self.lent.barcode, day);
            }
            "relend" => self.lent.loan = library.checkout(patron, &self.lent.barcode, day),
            other => panic!("{other}"),
        }
    }

    /// The columns of the recording after a step: lost status, loan, suspension, what is
    /// owed, the credit waiting and the account.
    fn state(&self) -> [String; 6] {
        let (library, patron) = (self.library, self.lent.patron);
        let loan: Option<i64> = library.read(
            "SELECT max(patron_id) FROM loans WHERE item_id = ?1",
            self.lent.item.0,
        );
        let side = |sign: &str| {
            library
                .read::<i64>(
                    &format!(
                        "SELECT coalesce(sum(abs(outstanding)), 0) FROM account_lines
                         WHERE patron_id = ?1 AND outstanding {sign} 0"
                    ),
                    patron.0,
                )
                .to_string()
        };
        [
            library.lost(self.lent.item).to_string(),
            match loan {
                None => "ended",
                Some(holder) if holder == patron.0 => "open",
                Some(_) => "another",
            }
            .to_owned(),
            library.suspended(patron, self.day),
            side(">"),
            side("<"),
            sorted(&library.lines(patron)),
        ]
    }
}

/// The lines of an account in the order of the alphabet: those one check-in writes come in
/// an order of their own on each side, all at the same moment.
fn sorted(lines: &str) -> String {
    let mut lines: Vec<&str> = lines.split("; ").collect();
    lines.sort_unstable();
    lines.join("; ")
}

/// The rules a case of the recording sets for what a finding gives back.
fn case_rules(library: &Library, settings: &str) {
    let has = |word: &str| settings.split(' ').any(|setting| setting == word);
    let given = ["restore", "charge", "refund_unpaid"]
        .into_iter()
        .find(|rule| has(rule))
        .unwrap_or(if has("none") { "0" } else { "refund" });
    library.rules(&[
        ("lostreturn", given),
        (
            "processingreturn",
            if matches!(given, "0" | "refund_unpaid") {
                given
            } else {
                "refund"
            },
        ),
        ("finedays", if has("days") { "1" } else { "0" }),
        ("suspension_chargeperiod", "1"),
    ]);
}

/// What the check-in leaves owed, and the lines, where Elzevir differs from Koha.
const FOUND_OTHERWISE: [(&str, &str, &str); 2] = [
    // A finding settles the charge that it does not give back (DEV-0063).
    (
        "charged and found, nothing given back",
        "4800",
        "LOST 4500 4500 FOUND; PROCESSING 300 300 FOUND",
    ),
    // The fine that the claim stopped goes on, where Koha adds 8.00 to the 5.00 (DEV-0062).
    (
        "charged late and found, fine charged",
        "800",
        "LOST 4500 0 FOUND; LOST_FOUND -4500 0 -; OVERDUE 800 800 RETURNED; \
         PROCESSING 300 0 FOUND; PROCESSING_FOUND -300 0 -",
    ),
];

/// Replays the recording and returns how many steps and cases it compared.
fn replay(given_up: GivenUp) -> (usize, usize) {
    let library = library();
    let (mut compared, mut cases) = (0, 0);
    let mut current: Option<(&str, Replay<'_>)> = None;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            case,
            step,
            settings,
            lost,
            loan,
            claims,
            suspended,
            owed,
            waiting,
            lines,
        ] = fields[..]
        else {
            panic!("{line}");
        };
        // Not here: the loan ended by the claim (item 2), a new status once paid, a claim
        // settled in Koha without touching the Item, and the second claim, refused below.
        if ["ends", "paid"].iter().any(|word| settings.contains(word))
            || case.starts_with("settled as")
            || lost == "error"
        {
            continue;
        }
        if current.as_ref().is_none_or(|(of, _)| *of != case) {
            case_rules(&library, settings);
            cases += 1;
            let lent = library.lent();
            let day = LENT;
            current = Some((
                case,
                Replay {
                    library: &library,
                    lent,
                    given_up,
                    day,
                },
            ));
        }
        let (_, replay) = current.as_mut().unwrap();
        replay.step(step);
        let lines = sorted(lines);
        let (owed, lines) = FOUND_OTHERWISE
            .iter()
            .find(|(of, _, _)| *of == case && step == "checkin")
            .map_or((owed, lines.as_str()), |(_, owed, lines)| (*owed, *lines));
        // The suspension stops at the claim, 5 days late, and not at the finding (DEV-0025).
        let suspended = if claims != "-" && suspended == "8" {
            "5"
        } else {
            suspended
        };
        let koha = [lost, loan, suspended, owed, waiting, lines].map(str::to_owned);
        assert_eq!(replay.state(), koha, "{case}, {step} ({given_up:?})");
        // Koha keeps a claim open when the Item is given up, and settles one found only
        // when a preference says how.
        let ours = library.outcomes(replay.lent.item);
        if !ours.contains("lost") && (settings.contains("auto") || step != "checkin") {
            assert_eq!(ours, claims.replace("FICTFOUND", "found"), "{case}, {step}");
        }
        compared += 1;
    }
    (compared, cases)
}

#[test]
fn the_whole_cycle_leaves_the_account_koha_leaves() {
    // 36 cases, less 5 that end the loan at the claim, 2 with a new status once paid and 2
    // that the staff settle in Koha without the Item.
    assert_eq!(replay(GivenUp::OnTheClaim), (89, 27));
}

#[test]
fn giving_up_at_the_page_of_the_item_settles_the_claim_too() {
    assert_eq!(replay(GivenUp::AtTheItem), (89, 27));
}

const CHARGED: &str = "PROCESSING 300 300 -; LOST 4500 4500 -";
const SETTLED: [ClaimSettlement; 3] = [
    ClaimSettlement::Lost { status: 1 },
    ClaimSettlement::Withdrawn,
    ClaimSettlement::BroughtByPatron,
];

#[test]
fn a_claim_is_refused_when_repeated_too_long_or_about_another_loan() {
    let library = library();
    let (one, other) = (library.lent(), library.lent());
    let late = date(2026, 12, 20);
    library.claim(&one, late).unwrap();
    assert_eq!(
        library.make(MakeClaim {
            charge: true,
            ..make(&library, &one, date(2026, 12, 22))
        }),
        Err(ReturnClaimRefusal::AlreadyClaimed { on: late })
    );
    assert_eq!(library.lines(one.patron), "", "nothing was charged");
    assert_eq!(
        library.make(MakeClaim {
            note: Some("a".repeat(1_001)),
            ..make(&library, &other, late)
        }),
        Err(ReturnClaimRefusal::NoteTooLong { length: 1_001 })
    );
    // The page showed the loan of somebody else, or of another Item.
    for wrong in [
        MakeClaim {
            patron: one.patron,
            ..make(&library, &other, late)
        },
        MakeClaim {
            item: one.item,
            ..make(&library, &other, late)
        },
    ] {
        assert_eq!(library.make(wrong), Err(ReturnClaimRefusal::NotOnLoan));
    }
    library.checkin(&other.barcode, late);
    assert_eq!(
        library.claim(&other, late),
        Err(ReturnClaimRefusal::NotOnLoan)
    );
    assert_eq!(library.outcomes(other.item), "-");
}

#[test]
fn the_choices_of_the_library_say_the_status_and_whether_the_patron_is_charged() {
    let library = library();
    for (choice, asked, charged) in [
        ("'no_charge'", true, false),
        ("'charge'", false, true),
        ("'ask'", true, true),
        ("NULL", false, false),
    ] {
        library.sql(&format!(
            "UPDATE circulation_settings SET claim_returned_charge_fee = {choice},
                    claim_returned_lost_value = NULL"
        ));
        let lent = library.lent();
        let done = library
            .make(MakeClaim {
                charge: asked,
                ..make(&library, &lent, LENT)
            })
            .unwrap();
        assert_eq!(!done.charged.is_empty(), charged, "{choice}");
        let lines = if charged { CHARGED } else { "" };
        assert_eq!(library.lines(lent.patron), lines, "{choice}");
        assert_eq!(library.lost(lent.item), 1, "with no number chosen");
    }
}

#[test]
fn a_claim_recorded_by_mistake_leaves_the_loan_as_if_there_had_been_none() {
    let library = library();
    library.rules(&[("lostreturn", "0"), ("processingreturn", "0")]);
    let lent = library.lent();
    let (claimed, withdrawn) = (date(2026, 12, 18), date(2026, 12, 20));
    library.night(claimed);
    let claim = library
        .make(MakeClaim {
            charge: true,
            ..make(&library, &lent, claimed)
        })
        .unwrap()
        .claim;
    library.night(withdrawn);
    assert_eq!(
        library.lines(lent.patron),
        format!("OVERDUE 300 300 LOST; {CHARGED}")
    );
    let done = library
        .settle(&lent, (claim, ClaimSettlement::Withdrawn), withdrawn)
        .unwrap();
    // Given back whole, though the rules of a finding give nothing.
    assert_eq!(done.given_back.lost_refunded, Some(Money(4_500)));
    assert_eq!(done.given_back.processing_refunded, Some(Money(300)));
    assert_eq!(library.lost(lent.item), 0);
    library.night(withdrawn);
    library.checkin(&lent.barcode, withdrawn);
    assert_eq!(
        library.lines(lent.patron),
        "OVERDUE 500 500 RETURNED; PROCESSING 300 0 FOUND; LOST 4500 0 FOUND; \
         LOST_FOUND -4500 0 -; PROCESSING_FOUND -300 0 -"
    );
    assert_eq!(library.outcomes(lent.item), "withdrawn");
}

#[test]
fn a_loan_whose_claim_was_withdrawn_may_be_claimed_again() {
    let library = library();
    let lent = library.lent();
    let first = library.claim(&lent, LENT).unwrap().claim;
    library.set_lost(lent.item, 2, LENT);
    // The loan ended at the Item's page, which settled the claim.
    assert_eq!(library.outcomes(lent.item), "lost");
    let refused = library.settle(&lent, (first, ClaimSettlement::Withdrawn), LENT);
    assert_eq!(
        refused,
        Err(ReturnClaimRefusal::Stale {
            outcome: Some(ClaimOutcome::Lost)
        })
    );

    let lent = library.lent();
    let first = library.claim(&lent, LENT).unwrap().claim;
    library
        .settle(&lent, (first, ClaimSettlement::Withdrawn), LENT)
        .unwrap();
    library.claim(&lent, LENT).unwrap();
    assert_eq!(library.outcomes(lent.item), "withdrawn; open");
}

#[test]
fn only_a_claim_found_is_said_to_be_brought_and_only_an_open_one_is_given_up() {
    let library = library();
    let lent = library.lent();
    let claim = library.claim(&lent, LENT).unwrap().claim;
    let settle = |how| library.settle(&lent, (claim, how), LENT);
    assert_eq!(
        settle(ClaimSettlement::BroughtByPatron),
        Err(ReturnClaimRefusal::Stale { outcome: None })
    );
    library.checkin(&lent.barcode, LENT);
    for how in &SETTLED[..2] {
        assert_eq!(
            settle(*how),
            Err(ReturnClaimRefusal::Stale {
                outcome: Some(ClaimOutcome::FoundHere)
            })
        );
    }
    settle(ClaimSettlement::BroughtByPatron).unwrap();
    assert_eq!(library.outcomes(lent.item), "brought");
    let stranger = Lent {
        patron: library.person(),
        ..library.lent()
    };
    assert_eq!(
        library.settle(&stranger, (claim, SETTLED[0]), LENT),
        Err(ReturnClaimRefusal::UnknownClaim)
    );
}

#[test]
fn the_long_overdue_run_leaves_a_claimed_item_to_its_claim() {
    let library = library();
    let (claimed, forgotten) = (library.lent(), library.lent());
    library.claim(&claimed, DUE).unwrap();
    let at = on(date(2027, 3, 1));
    library
        .circulation(CirculationCommand::MarkLongOverdue {
            at,
            settings: LongOverdueSettings {
                days: 30,
                max_days: 366,
                lost_status: 2,
                charge: true,
                mark_returned: false,
                skip_lost_statuses: Vec::new(),
            },
        })
        .unwrap();
    assert_eq!(library.lost(claimed.item), 4);
    assert_eq!(library.lines(claimed.patron), "");
    assert_eq!(library.lost(forgotten.item), 2);
    assert_eq!(library.lines(forgotten.patron), CHARGED);
}

#[test]
fn an_inventory_that_sees_the_item_settles_the_claim_and_ends_the_loan() {
    let library = library();
    let lent = library.lent();
    library.claim(&lent, LENT).unwrap();
    let scan = InventoryScan {
        desk: None,
        barcodes: vec![lent.barcode.clone()],
        seen_on: DUE,
        at: on(DUE),
        area: InventoryArea::default(),
        filters: InventoryFilters {
            skip_on_loan: true,
            ..InventoryFilters::default()
        },
        scheme: ShelfScheme::Dewey,
        compare: false,
        out_of_order: false,
    };
    let command = WriteCommand::Catalog(CatalogCommand::Inventory(Box::new(scan)));
    submit(&library.store, command).unwrap();
    assert_eq!(library.lost(lent.item), 0);
    assert_eq!(library.outcomes(lent.item), "found");
    let open: i64 = library.read("SELECT count(*) FROM loans WHERE item_id = ?1", lent.item.0);
    assert_eq!(open, 0, "the loan ended");
}

/// The loan of a claim ends by itself in two ways, and each looks at the restriction of an
/// overdue notice as a return does (docs/specs/circulation/notices.md, item 17a).
#[test]
fn a_loan_a_claim_ends_ends_the_overdue_restriction_as_the_library_chose() {
    for (chosen, left) in [("NULL", 1), ("'when_no_overdue'", 0)] {
        for paid in [true, false] {
            let library = library();
            library.sql(&format!(
                "UPDATE circulation_settings SET overdue_restriction_end = {chosen}"
            ));
            let lent = library.lent();
            library.sql(&format!(
                "INSERT INTO patron_restrictions (patron_id, kind, created_at)
                 VALUES ({}, 'OVERDUES', '2026-12-18')",
                lent.patron.0
            ));
            let claimed = date(2026, 12, 18);
            library
                .make(MakeClaim {
                    charge: true,
                    ..make(&library, &lent, claimed)
                })
                .unwrap();
            if paid {
                library.pay(lent.patron, PaymentKind::Payment, date(2026, 12, 19));
            } else {
                library.checkin(&lent.barcode, date(2026, 12, 19));
            }
            let kept: i64 = library.read(
                "SELECT count(*) FROM patron_restrictions WHERE patron_id = ?1",
                lent.patron.0,
            );
            assert_eq!(kept, left, "{chosen}, paid: {paid}");
        }
    }
}

#[test]
fn the_record_lists_the_claims_and_the_history_shows_them_on_the_patron_and_the_item() {
    let library = library();
    let lent = library.lent();
    let claim = library.claim(&lent, LENT).unwrap().claim;
    library.settle(&lent, (claim, SETTLED[0]), DUE).unwrap();
    library.checkin(&lent.barcode, date(2027, 1, 5));
    let [listed] = &library.store.return_claims(lent.patron).unwrap()[..] else {
        panic!("one claim");
    };
    assert_eq!((listed.id, listed.loan), (claim, lent.loan));
    assert_eq!(listed.note.as_deref(), Some("Said on the phone"));
    assert_eq!(listed.settled, Some((ClaimOutcome::Lost, on(DUE))));
    assert_eq!(listed.found, Some(on(date(2027, 1, 5))));
    for (entity, id) in [
        (AuditEntity::Patron, lent.patron.0),
        (AuditEntity::Item, lent.item.0),
    ] {
        let told: String = library.read(
            &format!(
                "SELECT group_concat(a.kind) FROM audit_entities e
                 JOIN audit_log a ON a.seq = e.audit_seq
                 WHERE e.entity_kind = {} AND e.entity_id = ?1 AND a.kind LIKE '%claim%'",
                entity.number()
            ),
            id,
        );
        assert_eq!(told, "circ.claim_returned,circ.settle_return_claim");
    }
}

#[test]
fn anonymizing_the_patron_takes_the_note_out_of_the_claim_and_of_the_history() {
    let library = library();
    let lent = library.lent();
    library.claim(&lent, LENT).unwrap();
    library.checkin(&lent.barcode, LENT);
    let kept = |library: &Library| -> (i64, i64) {
        (
            library.read(
                "SELECT count(note) FROM return_claims WHERE patron_id = ?1",
                lent.patron.0,
            ),
            library.read(
                "SELECT count(*) FROM audit_log WHERE command LIKE '%Said on%' AND ?1 > 0",
                1,
            ),
        )
    };
    assert_eq!(kept(&library), (1, 1));
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(lent.patron)),
    )
    .unwrap();
    assert_eq!(kept(&library), (0, 0));
    assert_eq!(library.outcomes(lent.item), "found", "the claim stays");
}

#[test]
fn a_loan_claimed_before_it_was_due_does_not_suspend_and_a_withdrawn_claim_does_not_count() {
    let library = library();
    library.rules(&[("finedays", "1"), ("suspension_chargeperiod", "1")]);
    let found = DUE.checked_add(8.days()).unwrap();

    let on_time = library.lent();
    library
        .claim(&on_time, LENT.checked_add(3.days()).unwrap())
        .unwrap();
    library.checkin(&on_time.barcode, found);
    assert_eq!(library.suspended(on_time.patron, found), "-");

    let mistaken = library.lent();
    let claim = library
        .claim(&mistaken, LENT.checked_add(3.days()).unwrap())
        .unwrap();
    library
        .settle(&mistaken, (claim.claim, ClaimSettlement::Withdrawn), DUE)
        .unwrap();
    library.checkin(&mistaken.barcode, found);
    assert_eq!(library.suspended(mistaken.patron, found), "8");
}

#[test]
fn a_suspension_keeps_the_day_of_the_claim_that_stopped_the_days_late() {
    let library = library();
    library.rules(&[("finedays", "1"), ("suspension_chargeperiod", "1")]);
    let claimed = DUE.checked_add(5.days()).unwrap();
    let found = DUE.checked_add(8.days()).unwrap();
    let lent = library.lent();
    library.claim(&lent, claimed).unwrap();
    library.checkin(&lent.barcode, found);
    assert_eq!(library.suspended(lent.patron, found), "5");
    let origin: String = library.read(
        "SELECT origin FROM patron_restrictions WHERE patron_id = ?1",
        lent.patron.0,
    );
    let Ok(RestrictionOrigin::LateReturn(late)) = serde_json::from_str(&origin) else {
        panic!("{origin}");
    };
    assert_eq!(
        (late.claimed, late.returned, late.days_late),
        (Some(claimed), found, 5)
    );
}

#[test]
fn a_claim_past_its_term_is_given_up_and_charged_unless_somebody_settles_it_first() {
    let library = library();
    let (late, found, recent) = (library.lent(), library.lent(), library.lent());
    library.claim(&late, date(2026, 12, 18)).unwrap();
    library.claim(&found, date(2026, 12, 18)).unwrap();
    library.claim(&recent, date(2026, 12, 20)).unwrap();
    let day = date(2026, 12, 28);
    let due = |day| library.store.claims_due(&on(day)).unwrap();

    // Without a term nobody is given up; the preview counts who would be.
    assert_eq!(due(day), ClaimsDue::default());
    let preview = |days| {
        let choice = ChoiceKey::ClaimReturnedTermDays;
        let value = ChoiceValue::WholeNumber(days);
        CirculationSettingsStore::impact(&library.store, choice, value, &on(day)).unwrap()
    };
    assert_eq!(preview(0), None);
    assert_eq!(preview(10), Some(Impact::ClaimsToGiveUp { claims: 2 }));

    library.sql("UPDATE circulation_settings SET claim_returned_term_days = 10");
    assert_eq!(due(date(2026, 12, 27)).lost.len(), 0);
    let lost = due(day).lost;
    assert_eq!(
        lost.iter().map(|claim| claim.item).collect::<Vec<_>>(),
        [late.item, found.item]
    );

    // One turns up between the reading and the command, which is refused.
    library.checkin(&found.barcode, day);
    let mut done = lost
        .into_iter()
        .map(|claim| library.claims(ReturnClaimCommand::Settle(claim)));
    let given_up = done.next().unwrap().unwrap();
    assert_eq!(
        given_up
            .charged
            .iter()
            .map(|(_, amount)| amount.0)
            .sum::<i64>(),
        4_800
    );
    assert_eq!(
        done.next().unwrap(),
        Err(ReturnClaimRefusal::Stale {
            outcome: Some(ClaimOutcome::FoundHere)
        })
    );
    assert_eq!(library.lost(late.item), 1);
    assert_eq!(library.lost(found.item), 0);
    let claims = library.store.return_claims(late.patron).unwrap();
    assert!(!claims[0].on_loan);
    assert_eq!(due(day), ClaimsDue::default());
}

#[test]
fn settled_claims_are_erased_after_the_days_the_library_keeps_them() {
    let library = library();
    let (old, new, open) = (library.lent(), library.lent(), library.lent());
    for lent in [&old, &new, &open] {
        library.claim(lent, date(2026, 12, 16)).unwrap();
    }
    library.checkin(&old.barcode, date(2026, 12, 17));
    library.checkin(&new.barcode, date(2026, 12, 18));
    let day = date(2026, 12, 28);
    let forget = || {
        let command = CirculationCommand::ForgetReturnClaims { at: on(day) };
        let Ok(CirculationOutput::ReturnClaimsForgotten { removed }) = library.circulation(command)
        else {
            panic!("the claims were not erased");
        };
        removed
    };
    // By default they are kept always.
    assert_eq!(
        (library.store.claims_due(&on(day)).unwrap().old, forget()),
        (0, 0)
    );

    let choice = ChoiceKey::CleanUpReturnClaimsDays;
    let value = ChoiceValue::WholeNumber(10);
    assert_eq!(
        CirculationSettingsStore::impact(&library.store, choice, value, &on(day)).unwrap(),
        Some(Impact::ClaimsToForget { claims: 1 })
    );
    library.sql("UPDATE circulation_settings SET clean_up_return_claims_days = 10");
    assert_eq!(
        (library.store.claims_due(&on(day)).unwrap().old, forget()),
        (1, 1)
    );
    let left = |lent: &Lent| library.store.return_claims(lent.patron).unwrap().len();
    assert_eq!((left(&old), left(&new), left(&open)), (0, 1, 1));
    assert_eq!(forget(), 0);
}

#[test]
fn the_loans_that_may_be_claimed_leave_out_the_claimed_and_say_what_was_charged() {
    let library = library();
    let lent = library.lent();
    let claimable = || library.store.claimable_loans(lent.patron).unwrap();
    let [loan] = &claimable()[..] else {
        panic!("one loan");
    };
    assert_eq!(
        (loan.loan, loan.item, loan.charged),
        (lent.loan, lent.item, false)
    );
    assert_eq!(loan.book.title, "Dom Casmurro");
    assert_eq!(loan.book.barcode.as_deref(), Some(&*lent.barcode));

    let made = library.claim(&lent, date(2026, 12, 18)).unwrap();
    assert!(claimable().is_empty());
    let withdrawn = (made.claim, ClaimSettlement::Withdrawn);
    library
        .settle(&lent, withdrawn, date(2026, 12, 19))
        .unwrap();
    assert_eq!(claimable().len(), 1);
}

#[test]
fn the_books_looked_for_come_in_the_order_of_the_shelves_and_leave_when_settled() {
    let library = library();
    library.sql("INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Acervo'), (2, 1, 'Infantil')");
    // Claimed in this order; the places are given out of it.
    let places = [
        ("NULL", "NULL"),
        ("2", "'028.5 A1'"),
        ("1", "'Gibi 3'"),
        ("1", "'869.3 A1'"),
        ("1", "'150 B2'"),
    ];
    let lent = places.map(|(location, call_number)| {
        let lent = library.lent();
        library.claim(&lent, date(2026, 3, 5)).unwrap();
        library.sql(&format!(
            "UPDATE items SET sublocation_id = {location}, call_number = {call_number} WHERE id = {}",
            lent.item.0
        ));
        lent
    });
    let read = |branch, page| library.store.looked_for(branch, page).unwrap();
    let order = |branch| -> Vec<String> {
        let page = read(branch, 1);
        assert_eq!(page.total, u64::try_from(page.rows.len()).unwrap());
        page.rows
            .iter()
            .map(|row| row.book.call_number.clone().unwrap_or_default())
            .collect()
    };
    let shelves = ["150 B2", "869.3 A1", "Gibi 3", "028.5 A1", ""];
    assert_eq!(order(Some(library.branch)), shelves);
    assert_eq!(order(None), shelves);
    assert_eq!(read(None, 2).rows, []);
    assert_eq!(read(None, 2).total, 5);
    // Another branch has none of them.
    assert_eq!(
        order(Some(BranchId(library.branch.0 + 1))),
        Vec::<String>::new()
    );

    // Found at the desk, or given up: nobody looks for it any more.
    let [_, _, comic, novel, _] = &lent;
    library.checkin(&novel.barcode, date(2026, 3, 6));
    library.set_lost(comic.item, 1, date(2026, 3, 6));
    assert_eq!(order(None), ["150 B2", "028.5 A1", ""]);
}

#[test]
fn a_loss_paid_or_written_off_gives_the_status_the_library_chose() {
    let library = library();
    let lost_status = |lent: &Lent| library.lost(lent.item);
    let (day, later) = (date(2026, 3, 5), date(2026, 3, 6));
    let lose = || {
        let lent = library.lent();
        library.set_lost(lent.item, 1, day);
        lent
    };
    // As in a new Koha, nothing was chosen: the status stays.
    let untouched = lose();
    library.pay(untouched.patron, PaymentKind::Payment, later);
    assert_eq!(lost_status(&untouched), 1);

    library.sql(
        "UPDATE circulation_settings SET update_item_lost_status_when_paid = 5,
                                         update_item_lost_status_when_writeoff = 6",
    );
    let (paid, written_off) = (lose(), lose());
    library.pay(paid.patron, PaymentKind::Payment, later);
    library.pay(written_off.patron, PaymentKind::Writeoff, later);
    assert_eq!((lost_status(&paid), lost_status(&written_off)), (5, 6));
    let since: String = library.read("SELECT lost_on FROM items WHERE id = ?1", paid.item.0);
    assert!(since.starts_with("2026-03-05"), "{since}");
    // The History of the Item tells the payment that changed it.
    let told: i64 = library.read(
        &format!(
            "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = 'circ.pay' AND e.entity_id = ?1 AND e.entity_kind = {}",
            AuditEntity::Item.number()
        ),
        paid.item.0,
    );
    assert_eq!(told, 1);

    // Found with the charge kept: the book is on the shelf, and paying does not lose it again.
    library.rules(&[("lostreturn", "0")]);
    let found = lose();
    library.checkin(&found.barcode, later);
    library.pay(found.patron, PaymentKind::Payment, later);
    assert_eq!(lost_status(&found), 0);
}

/// A credit the library uses by itself (account.md, item 40) settles a loss as a payment does.
#[test]
fn a_credit_that_pays_by_itself_settles_a_loss() {
    let library = library();
    library.sql(
        "UPDATE circulation_settings SET auto_use_credits = 1,
                                         update_item_lost_status_when_paid = 5",
    );
    let lent = library.lent();
    library.set_lost(lent.item, 1, date(2026, 3, 5));
    let owed: i64 = library.read(
        "SELECT sum(outstanding) FROM account_lines WHERE patron_id = ?1",
        lent.patron.0,
    );
    library
        .circulation(CirculationCommand::PostManual(ManualEntry {
            patron: lent.patron,
            kind: ManualKind::Credit,
            amount: Money(owed),
            reason: "Doou outro exemplar".to_owned(),
            barcode: None,
            desk: library.branch,
            at: on(date(2026, 3, 6)),
            send: SendId::parse(&"a".repeat(64)).unwrap(),
        }))
        .unwrap();
    assert_eq!(library.lost(lent.item), 5);
    let told: i64 = library.read(
        &format!(
            "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = 'circ.manual_credit' AND e.entity_id = ?1 AND e.entity_kind = {}",
            AuditEntity::Item.number()
        ),
        lent.item.0,
    );
    assert_eq!(told, 1, "the History of the Item tells it");
}

/// The library's choices about a lost Item hold for a claim that charges
/// (docs/specs/circulation/return-claims.md, items 5 and 14).
#[test]
fn a_claim_charges_and_forgives_as_the_library_chose_for_a_loss() {
    let library = library();
    library
        .sql("UPDATE circulation_settings SET charge_lost_items = 0, forgive_lost_item_fine = 1");
    let lent = library.lent();
    let (claimed, withdrawn) = (date(2026, 12, 18), date(2026, 12, 20));
    library.night(claimed);
    let done = library
        .make(MakeClaim {
            charge: true,
            ..make(&library, &lent, claimed)
        })
        .unwrap();
    assert_eq!(done.charged, []);
    assert_eq!(done.forgiven, Some(Money(300)));
    assert_eq!(
        library.lines(lent.patron),
        "OVERDUE 300 0 LOST; FORGIVEN -300 0 -"
    );
    library
        .settle(&lent, (done.claim, ClaimSettlement::Withdrawn), withdrawn)
        .unwrap();
    // The mistake costs the library nothing: the fine is owed again, and goes on.
    library.night(withdrawn);
    assert_eq!(
        library.lines(lent.patron),
        "OVERDUE 500 500 UNRETURNED; FORGIVEN -300 0 VOID; VOID 300 0 -"
    );
}

/// The terms of a refund count from the day the Item was lost, also when the claim gives back
/// an earlier charge (docs/specs/circulation/return-claims.md, item 7).
#[test]
fn a_claim_gives_an_earlier_charge_back_only_within_the_term() {
    let library = library();
    library.rules(&[("lostreturn", "refund"), ("processingreturn", "refund")]);
    library.sql("UPDATE circulation_settings SET lost_refund_days = 10");
    let lost = date(2026, 12, 20);
    for (days, back) in [(9, Some(Money(4_500))), (10, None)] {
        let lent = library.lent();
        library.sql(&format!(
            "UPDATE items SET lost = 2, lost_on = '{}' WHERE id = {}",
            on(lost),
            lent.item.0
        ));
        library.sql(&format!(
            "INSERT INTO account_lines (patron_id, item_id, loan_id, debit_type, amount,
                                        outstanding, created_at, updated_at)
             VALUES ({}, {}, {}, 'LOST', 4500, 4500, '{at}', '{at}')",
            lent.patron.0,
            lent.item.0,
            lent.loan.0,
            at = on(lost)
        ));
        let done = library
            .make(MakeClaim {
                give_back: true,
                ..make(&library, &lent, lost.saturating_add(days.days()))
            })
            .unwrap();
        assert_eq!(done.given_back.lost_refunded, back, "{days} days");
    }
}

/// An Item without a price of its own costs what its policy says, and the processing fee takes
/// the policy's note, at a claim as at any loss (docs/specs/circulation/lost-items.md, item 4a).
#[test]
fn a_claim_charges_the_price_and_the_note_of_the_policy() {
    let library = library();
    let lent = library.lent();
    library.sql("UPDATE items SET replacement_price_cents = NULL");
    library.sql(&format!(
        "INSERT INTO policy_loss_charges (policy_id, default_price_cents, fee_note)
         SELECT policy_id, 2500, 'Council of November' FROM items WHERE id = {}",
        lent.item.0
    ));
    library
        .make(MakeClaim {
            charge: true,
            ..make(&library, &lent, LENT)
        })
        .unwrap();
    assert_eq!(
        library.lines(lent.patron),
        "PROCESSING 300 300 -; LOST 2500 2500 -"
    );
    let note: Option<String> = library.read(
        "SELECT note FROM account_lines WHERE debit_type = 'PROCESSING' AND patron_id = ?1",
        lent.patron.0,
    );
    assert_eq!(note.as_deref(), Some("Council of November"));
}
