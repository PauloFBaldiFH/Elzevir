// SPDX-License-Identifier: GPL-3.0-or-later
//! The guarantees' debt and the family debt at checkout, through the real store
//! (docs/specs/circulation/guarantors.md, items 10 and 11, edge cases 9 and 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckoutRefusal, CheckoutRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory,
};
use elzevir_domain::catalog::{BranchId, InstanceId, Money};
use elzevir_domain::checkout::{Confirm, Impossible, Owed, Passed};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule, Guarantor};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::policy::Source;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    instance: InstanceId,
}

impl Library {
    fn open() -> Self {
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
        let central = store.codes().unwrap().branches.first().unwrap().id;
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
        let values = [("maxissueqty", "5"), ("issuelength", "14")]
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect();
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values,
            })),
        )
        .unwrap();
        Self {
            dir,
            store,
            central,
            instance,
        }
    }

    fn patrons(&self, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
        match submit(&self.store, WriteCommand::Patrons(command)) {
            Ok(WriteOutput::Patrons(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn category(&self, name: &str) -> PatronCategoryId {
        let Ok(PatronOutput::CategoryChanged(Some(category))) =
            self.patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Until(date(2026, 12, 31)),
            }))
        else {
            panic!("no category");
        };
        category
    }

    fn rules(
        &self,
        category: PatronCategoryId,
        rule: GuaranteeRule,
        limits: (Option<i64>, Option<i64>),
    ) -> Result<PatronOutput, PatronRefusal> {
        self.patrons(PatronCommand::ChangeCategory(
            CategoryChange::SetGuarantee {
                category,
                rule,
                may_guarantee: rule != GuaranteeRule::Required,
                limits: GuaranteeLimits {
                    guarantees: limits.0.map(Money),
                    family: limits.1.map(Money),
                },
            },
        ))
    }

    fn patron(&self, card: &str, category: PatronCategoryId) -> PatronId {
        let Ok(PatronOutput::Added(patron)) =
            self.patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some(card.to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            })))
        else {
            panic!("no patron");
        };
        patron
    }

    fn guarantors(&self, patron: PatronId, guarantors: &[PatronId]) {
        let guarantors = guarantors
            .iter()
            .map(|&guarantor| Guarantor::Patron {
                patron: guarantor,
                relationship: String::new(),
            })
            .collect();
        self.patrons(PatronCommand::SetGuarantors {
            patron,
            guarantors,
            read: None,
        })
        .unwrap();
    }

    /// A debit of `cents`, written as an account line by a second connection, as a
    /// fixture: the store has no command that charges by hand.
    fn owes(&self, patron: PatronId, cents: i64) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                     created_at, updated_at)
                 VALUES (?1, 'OVERDUE', 'RETURNED', ?2, ?2, '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]')",
                [patron.0, cents],
            )
            .unwrap();
    }

    fn item(&self, barcode: &str) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn lend(&self, patron: PatronId, barcode: &str) -> Result<(), CheckoutRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: AT.parse().unwrap(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_))) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }
}

/// A debt as the refusal carries it: the amount, and the category's limit it passed if one,
/// else the rule that any debt asks to confirm, at Koha's default.
fn owed(cents: i64, limit: Option<i64>) -> Owed {
    Owed {
        owed: Money(cents),
        passed: match limit {
            Some(limit) => Passed::Category {
                limit: Money(limit),
            },
            None => Passed::AnyDebt(Source::KohaDefault),
        },
    }
}

#[test]
fn the_family_debt_blocks_or_asks_at_checkout() {
    let library = Library::open();
    let adults = library.category("Adulto");
    let minors = library.category("Infantil");
    // Adults' guarantees may owe 5.00 and their family 10.00; minors' family 6.00.
    library
        .rules(adults, GuaranteeRule::Allowed, (Some(500), Some(1000)))
        .unwrap();
    library
        .rules(minors, GuaranteeRule::Required, (None, Some(600)))
        .unwrap();
    assert_eq!(
        library.rules(adults, GuaranteeRule::Allowed, (Some(-1), None)),
        Err(PatronRefusal::BadCategory)
    );
    let stored = library.store.categories().unwrap();
    let limits = |category| {
        stored
            .iter()
            .find(|line| line.id == category)
            .unwrap()
            .limits
    };
    assert_eq!(limits(adults).guarantees, Some(Money(500)));
    assert_eq!(limits(minors).family, Some(Money(600)));

    let mother = library.patron("M1", adults);
    let father = library.patron("F1", adults);
    let first = library.patron("C1", minors);
    let second = library.patron("C2", minors);
    let stranger = library.patron("X1", adults);
    library.guarantors(first, &[mother, father]);
    library.guarantors(second, &[mother]);
    library.owes(first, 400);
    library.owes(second, 300);
    library.owes(father, 200);
    for barcode in ["0001", "0002"] {
        library.item(barcode);
    }

    // The mother's guarantees owe 7.00, over 5.00. Her family is her, the father and
    // both children: 9.00, the first child counted once (edge case 9).
    assert_eq!(
        library.lend(mother, "0001"),
        Err(CheckoutRefusal::Impossible(vec![
            Impossible::GuaranteesDebt(owed(700, Some(500)))
        ]))
    );
    // The father's guarantee owes 4.00 and the family 9.00, under the limits: every
    // debt asks the staff first (`AllFinesNeedOverride`), his own too.
    assert_eq!(
        library.lend(father, "0001"),
        Err(CheckoutRefusal::NeedsConfirmation(vec![
            Confirm::GuaranteesDebt(owed(400, None)),
            Confirm::FamilyDebt(owed(900, None)),
            Confirm::Debt(owed(200, None)),
        ]))
    );
    // The second child's family is the mother and her guarantees, without the father:
    // 7.00, over 6.00.
    assert_eq!(
        library.lend(second, "0001"),
        Err(CheckoutRefusal::Impossible(vec![Impossible::FamilyDebt(
            owed(700, Some(600))
        )]))
    );
    // A patron without guarantors or guarantees has no family debt.
    library.lend(stranger, "0001").unwrap();

    // A zero limit is off (edge case 10): the mother borrows.
    library
        .rules(adults, GuaranteeRule::Allowed, (Some(0), Some(0)))
        .unwrap();
    assert_eq!(
        library.store.categories().unwrap().first().unwrap().limits,
        GuaranteeLimits::default()
    );
    library.lend(mother, "0002").unwrap();
}

/// The limits of the family count what the patron's own limit counts, as in Koha
/// (docs/specs/circulation/account.md, item 8a); the discharge goes on asking for all of it.
#[test]
fn a_kind_of_debt_left_out_does_not_count_to_the_family_limits() {
    let library = Library::open();
    let adults = library.category("Adulto");
    library
        .rules(adults, GuaranteeRule::Allowed, (Some(500), Some(600)))
        .unwrap();
    let mother = library.patron("M1", adults);
    let child = library.patron("C1", adults);
    library.guarantors(child, &[mother]);
    library.owes(child, 700);
    library.item("0001");
    library.lend(mother, "0001").unwrap_err();
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::DebtsNotCounted),
            value: ChoiceValue::OptionSet(OptionSet::from_text("OVERDUE").unwrap()),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
    library.lend(mother, "0001").unwrap();
}
