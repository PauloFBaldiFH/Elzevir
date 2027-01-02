// SPDX-License-Identifier: GPL-3.0-or-later
//! The writer refuses a staff member's command without the permission it needs
//! (docs/specs/operations/staff-profiles.md, items 10 and 11): one command per permission.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::discharges::{DischargeCommand, DischargeId, IssueDischarge, ReverseDischarge};
use elzevir_app::serials::{FrequencyId, PatternId, SerialCommand, SerialRow};
use elzevir_app::unread_loans::GiveDueDate;
use std::collections::BTreeSet;

use elzevir_app::accounts::{
    AccountLineId, ManualEntry, PaymentRequest, ReduceCharge, SendId, VoidRequest,
};
use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::assistant::audit::{TurnEvent, TurnOutcome};
use elzevir_app::basket_groups::{GroupCommand, GroupId};
use elzevir_app::baskets::{BasketCommand, BasketDeletion, BasketId};
use elzevir_app::board::{Audience, BoardCommand, NoteContent, NoteKind, NoteText};
use elzevir_app::budgets::BudgetCommand;
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog_settings::CatalogSettingsCommand;
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{Choice, ChoiceKey, CirculationSettingsCommand};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::contents::{ContentCommand, ContentId};
use elzevir_app::currencies::CurrencyCommand;
use elzevir_app::holds::HoldCancellation;
use elzevir_app::invoices::{InvoiceCommand, InvoiceId};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::library_style::StyleCommand;
use elzevir_app::loans::CheckinRequest;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::print_settings::{AdjustmentId, PrintSettingsCommand};
use elzevir_app::purchase_suggestions::{SuggestionCommand, SuggestionId};
use elzevir_app::record_bin::{Restore, RestoredItems};
use elzevir_app::record_lists::{LibraryListChange, LibraryListCommand, ListId};
use elzevir_app::serial_issues::IssueCommand;
use elzevir_app::sip_terminals::{TerminalCommand, TerminalId};
use elzevir_app::source_servers::{ServerCommand, ServerId};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName};
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionDraft, SubscriptionId};
use elzevir_app::tasks::{Task, TaskCommand};
use elzevir_app::transfers::TransferId;
use elzevir_app::vendors::{ContractId, VendorCommand, VendorId};
use elzevir_domain::account::{ManualKind, PaymentKind, Reduction, RefundTo};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::hold::HoldId;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_domain::serial::renewal::RenewalForm;
use elzevir_domain::serial::subscription::Terms;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_domain::suspension::RestrictionKind;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn account(store: &ElzevirStore, login: &str, permissions: BTreeSet<Permission>) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions,
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("expected an account, got {created:?}")
    };
    id
}

fn note(audience: Audience, author: StaffId) -> WriteCommand {
    WriteCommand::Board(BoardCommand::Add(NoteContent {
        kind: NoteKind::Staff,
        audience,
        text: NoteText::new("Reunião às 14h").unwrap(),
        author,
        on: jiff::civil::date(2026, 12, 4),
    }))
}

/// A report draft, saved with the report studio permission.
fn report_command(author: StaffId) -> WriteCommand {
    WriteCommand::SaveReport(
        author,
        elzevir_app::reports::studio::Draft {
            id: 0,
            revision: 0,
            name: "Acervo".to_owned(),
            mode: "blocks".to_owned(),
            body: "{}".to_owned(),
        },
    )
}

/// A command of the circulation and fines permissions (staff-profiles.md, item 41).
fn due_date_command(at: jiff::Zoned) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::GiveDueDate(GiveDueDate {
        item: ItemId(1),
        day: at.date(),
        sure: false,
        at,
    }))
}

fn circulation_command(permission: Permission, at: jiff::Zoned) -> WriteCommand {
    match permission {
        Permission::OperateDesk => {
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: "0001".to_owned(),
                desk: BranchId(1),
                at,
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            }))
        }
        Permission::CirculationBackOffice => {
            WriteCommand::Circulation(CirculationCommand::CancelTransfer(TransferId(1)))
        }
        Permission::ManageRestrictions => {
            WriteCommand::Circulation(CirculationCommand::LiftRestriction {
                patron: PatronId(1),
                kind: RestrictionKind::Suspension,
            })
        }
        Permission::Holds => {
            WriteCommand::Circulation(CirculationCommand::CancelHold(HoldCancellation {
                patron: PatronId(1),
                hold: HoldId(1),
                at,
                by_patron: false,
                reason: None,
            }))
        }
        Permission::ReorderHolds => WriteCommand::Circulation(CirculationCommand::MoveHold(
            elzevir_app::hold_queue::HoldMove {
                hold: HoldId(1),
                from: 2,
                to: 1,
                reason: "Prova amanhã".to_owned(),
            },
        )),
        Permission::ReceivePayments => {
            WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
                patron: PatronId(1),
                kind: PaymentKind::Payment,
                amount: Money(100),
                lines: Vec::new(),
                desk: BranchId(1),
                at,
                method: None,
                send: None,
                register: None,
                terminal: None,
            }))
        }
        Permission::ManualCharges => {
            WriteCommand::Circulation(CirculationCommand::PostManual(ManualEntry {
                patron: PatronId(1),
                kind: ManualKind::Charge,
                amount: Money(100),
                reason: "Chave perdida".to_owned(),
                barcode: None,
                desk: BranchId(1),
                at,
                send: SendId::parse(&"a".repeat(64)).unwrap(),
            }))
        }
        Permission::Discount | Permission::Refund => {
            WriteCommand::Circulation(CirculationCommand::ReduceCharge(ReduceCharge {
                patron: PatronId(1),
                line: AccountLineId(1),
                reduction: if permission == Permission::Refund {
                    Reduction::Refund(RefundTo::Patron)
                } else {
                    Reduction::Discount
                },
                amount: Money(100),
                reason: "Acordo".to_owned(),
                desk: BranchId(1),
                at,
                send: SendId::parse(&"b".repeat(64)).unwrap(),
                register: None,
                method: None,
            }))
        }
        Permission::WriteOff => {
            WriteCommand::Circulation(CirculationCommand::VoidCredit(VoidRequest {
                patron: PatronId(1),
                line: AccountLineId(1),
                note: None,
                desk: BranchId(1),
                at,
                register: None,
                no_money_left: false,
            }))
        }
        _ => discharge_command(permission, at),
    }
}

/// A command on the statements that a patron owes nothing (staff-profiles.md, items 43l and
/// 43m).
fn discharge_command(permission: Permission, at: jiff::Zoned) -> WriteCommand {
    let (patron, desk) = (PatronId(1), BranchId(1));
    WriteCommand::Circulation(CirculationCommand::Discharge(match permission {
        Permission::IssueDischarges => {
            DischargeCommand::IssueOnDate(IssueDischarge { patron, desk, at })
        }
        Permission::ReverseDischarges => DischargeCommand::Reverse(ReverseDischarge {
            patron,
            discharge: DischargeId(1),
            reason: "Engano".to_owned(),
            desk,
            at,
        }),
        _ => panic!("{permission:?} is not a circulation permission"),
    }))
}

/// A command of the patron permissions (staff-profiles.md, item 43b).
fn patron_command(permission: Permission, today: jiff::civil::Date) -> WriteCommand {
    match permission {
        Permission::EditPatrons => WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: PatronId(1),
            password_hash: None,
        }),
        Permission::MergePatrons => WriteCommand::Patrons(PatronCommand::Enrolment(
            elzevir_app::patron_enrolment::EnrolmentCommand::Merge {
                keeper: PatronId(1),
                cardnumber: "nenhuma".to_owned(),
                today,
            },
        )),
        Permission::AnonymizePatrons => {
            WriteCommand::Patrons(PatronCommand::Anonymize(PatronId(1)))
        }
        Permission::PatronPrivacy => WriteCommand::Patrons(PatronCommand::Export(PatronId(1))),
        Permission::SensitivePatronData => WriteCommand::Patrons(PatronCommand::RevealSensitive {
            patron: PatronId(1),
            field: elzevir_domain::patron::PatronFieldId(1),
        }),
        _ => panic!("{permission:?} is not a patron permission"),
    }
}

/// A change of the rules `kinds`, for any scope.
fn rules(kinds: &[&str]) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
        scope: RuleScopeKey::default(),
        values: kinds
            .iter()
            .map(|kind| ((*kind).to_owned(), Some("1".to_owned())))
            .collect(),
    }))
}

/// A minimal record with nothing in it, refused by the record itself
/// (docs/specs/circulation/desk-record.md, item 5).
fn desk_record_command(on: jiff::civil::Date) -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::AddDeskRecord(Box::new(
        elzevir_app::desk_record::DeskRecord {
            title: String::new(),
            author: String::new(),
            isbn: String::new(),
            barcode: String::new(),
            policy: elzevir_domain::catalog::PolicyId(0),
            branch: BranchId(1),
            on,
            confirmed: BTreeSet::new(),
        },
    )))
}

fn style_command() -> WriteCommand {
    let take_off = StyleCommand::TakeOff { row_version: 1 };
    WriteCommand::Appearance(AppearanceCommand::Style(take_off))
}

/// Refused as an end without its beginning, once the permission is there.
fn assistant_command() -> WriteCommand {
    let end = TurnEvent::Finished {
        authorization: 0,
        outcome: TurnOutcome::Answered,
        tools: Vec::new(),
        usage: None,
    };
    WriteCommand::AssistantTurn([0; 16], Box::new(end))
}

/// Refused as a server that is not there, once the permission is.
fn servers_command() -> WriteCommand {
    WriteCommand::SourceServers(ServerCommand::Remove {
        id: ServerId(1),
        row_version: 1,
    })
}

fn terminals_command() -> WriteCommand {
    WriteCommand::SipTerminals(TerminalCommand::Remove {
        id: TerminalId(1),
        row_version: 1,
        name: "Entrada".to_owned(),
        staff: StaffId(1),
    })
}

/// The first choice of the privacy policy, back to its default.
fn privacy_choice() -> WriteCommand {
    WriteCommand::CirculationSettings(CirculationSettingsCommand::Reset {
        choice: Choice(ChoiceKey::ServiceIdle),
        row_version: 1,
        reason: None,
    })
}

/// A command that takes a record out of the catalog for good, or undoes a merge.
fn hygiene_command(permission: Permission) -> WriteCommand {
    WriteCommand::Catalog(match permission {
        // A deletion that is not in the bin (record-bin.md, item 43).
        Permission::PurgeBin => {
            CatalogCommand::PurgeDeletion(elzevir_app::record_bin::PurgeDeletion { deletion: 1 })
        }
        // A merge that does not exist (record-merge.md, item 17).
        Permission::MergeRecords => {
            CatalogCommand::UndoMerge(elzevir_app::record_merge::UndoMerge {
                batch: elzevir_domain::catalog::BatchId(1),
            })
        }
        _ => panic!("{permission:?} is not a permission of the bin or of merging"),
    })
}

/// A new profile, named after the account that makes it.
fn profile_command(author: StaffId) -> WriteCommand {
    WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
        profile: None,
        name: ProfileName::new(&format!("Perfil {}", author.0)).unwrap(),
        permissions: BTreeSet::new(),
        read: None,
        second_factor: None,
    }))
}

/// A task of every hour, asked for.
fn task_command(at: &jiff::Zoned) -> WriteCommand {
    WriteCommand::Tasks(TaskCommand::Ask {
        task: Task::Fines,
        day: at.date(),
        at: at.timestamp(),
    })
}

fn notice_text_command() -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::SetShortNoticeText {
        kind: NoticeTextKind::Hold,
        branch: None,
        language: None,
        text: None,
        read: None,
    })
}

fn routing_command() -> WriteCommand {
    WriteCommand::RoutingLists(elzevir_app::routing_lists::RoutingListCommand {
        subscription: SubscriptionId(1),
        row_version: 0,
        change: elzevir_app::routing_lists::RoutingChange::Delete,
    })
}

/// When every command is given.
fn morning() -> jiff::Zoned {
    "2026-12-04T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn branch_command(author: StaffId) -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::CreateBranch {
        name: format!("Unidade {}", author.0),
    })
}

fn catalog_policy_command() -> WriteCommand {
    WriteCommand::CatalogSettings(CatalogSettingsCommand::Save {
        auto_barcode: AutoBarcode::Off,
        row_version: 1,
    })
}

fn list_command(at: jiff::Timestamp) -> WriteCommand {
    WriteCommand::LibraryLists(LibraryListCommand {
        change: LibraryListChange::Delete { list: ListId(1) },
        at,
    })
}

/// A command that needs `permission`, and nothing in the store to succeed or fail on.
#[expect(clippy::too_many_lines, reason = "one line for each permission")]
fn command_for(permission: Permission, author: StaffId) -> WriteCommand {
    let at = morning();
    match permission {
        Permission::StaffInterface => note(Audience::Staff, author),
        Permission::Assistant => assistant_command(),
        Permission::OpacAppearance => note(Audience::Public, author),
        Permission::OpacStyle => style_command(),
        Permission::CatalogPolicy => catalog_policy_command(),
        Permission::CatalogServers => servers_command(),
        Permission::SelfCheckTerminals => terminals_command(),
        Permission::System => WriteCommand::KohaSwitchReported(Box::default()),
        Permission::Tasks => task_command(&at),
        Permission::CirculationPolicy => rules(&["issuelength"]),
        Permission::MoneyPolicy => rules(&["fine"]),
        Permission::PrivacyPolicy => privacy_choice(),
        Permission::NoticesPolicy => notice_text_command(),
        Permission::StaffAccounts => profile_command(author),
        Permission::Cataloguing => branch_command(author),
        Permission::FastCataloging => desk_record_command(at.date()),
        Permission::PublicLists => list_command(at.timestamp()),
        Permission::LabelsAndCards => labels_command(),
        Permission::ChooseDueDate => due_date_command(at),
        Permission::OperateDesk
        | Permission::CirculationBackOffice
        | Permission::ManageRestrictions
        | Permission::Holds
        | Permission::ReorderHolds
        | Permission::IssueDischarges
        | Permission::ReverseDischarges
        | Permission::ReceivePayments
        | Permission::WriteOff
        | Permission::ManualCharges
        | Permission::Discount
        | Permission::Refund => circulation_command(permission, at),
        Permission::EditPatrons
        | Permission::MergePatrons
        | Permission::AnonymizePatrons
        | Permission::PatronPrivacy
        | Permission::SensitivePatronData => patron_command(permission, at.date()),
        Permission::ReportStudio => report_command(author),
        Permission::NewsAndPages => WriteCommand::Content(ContentCommand::Remove {
            id: ContentId(1),
            row_version: 1,
        }),
        Permission::SerialSettings => WriteCommand::Serials(SerialCommand::Move {
            row: SerialRow::Frequency(FrequencyId(1)),
            up: false,
        }),
        Permission::CreateSubscriptions
        | Permission::EditSubscriptions
        | Permission::DeleteSubscriptions
        | Permission::RenewSubscriptions => subscription_command(permission),
        Permission::ReceiveIssues => issue_command(),
        Permission::ClaimIssues => claim_command(),
        Permission::RoutingLists => routing_command(),
        Permission::PurchaseSuggestions
        | Permission::Currencies
        | Permission::Budgets
        | Permission::Vendors
        | Permission::Contracts
        | Permission::Funds
        | Permission::AllFunds
        | Permission::Orders
        | Permission::AllOrders
        | Permission::Invoices
        | Permission::ReopenInvoices
        | Permission::MergeInvoices
        | Permission::DeleteInvoices
        | Permission::ReceiveOrders
        | Permission::DeleteBaskets
        | Permission::BasketGroups
        | Permission::Gifts => acquisitions_command(permission),
        Permission::DeleteItems => delete_command(),
        Permission::DeleteRecords => restore_command(),
        Permission::PurgeBin | Permission::MergeRecords => hygiene_command(permission),
        // The report permissions guard reads, tested with the report studio; checking
        // expiry guards the expiry worklist (renewal-and-expiry.md, item 14).
        // The desk exception and the chosen due date are checked with the checkout they allow
        // (desk-exceptions.md; checkout.md, item 36).
        // The offline operations belong to a module that starts off, tested in `offline.rs`.
        // Seeing patrons opens a record and a card batch, which operating the desk opens too
        // (staff-profiles.md, item 43b).
        // Seeing the patrons of other branches opens nothing by itself (item 42b).
        // An account that changes some fields of Items sends the command of cataloguing, which
        // the writer then limits (item-batches.md, item 42).
        Permission::SeePatrons
        | Permission::SeeOtherBranchPatrons
        | Permission::ChangeItemFields
        | Permission::ReportSql
        | Permission::RunReports
        | Permission::ReportExport
        | Permission::CheckExpiry
        | Permission::DeskException
        | Permission::OfflineOperations
        // Their modules are off here, and the tests of each module ask for them.
        | Permission::CashSessions
        | Permission::ManageRecalls
        | Permission::ManageBookings
        | Permission::CloseCashOfOthers
        | Permission::CashRegisters
        | Permission::RotationPlans
        | Permission::EdiConnections
        | Permission::EdiMessages
        | Permission::HomeDelivery
        | Permission::RotationItems
        | Permission::ArticleCopies
        | Permission::SaleArticles
        | Permission::RefundSales
        | Permission::CourseReserves
        | Permission::CourseItemsAdd
        | Permission::CourseItemsRemove
        | Permission::InterlibraryPartners
        | Permission::InterlibraryView
        | Permission::InterlibraryRequests
        | Permission::RepositoryReview
        | Permission::OnlineCollectionView
        | Permission::OnlineAgreements
        | Permission::OnlinePackages => {
            panic!("{permission:?} guards no command")
        }
    }
}

/// A command of the subscription permissions, on a subscription that does not exist.
fn subscription_command(permission: Permission) -> WriteCommand {
    let command = match permission {
        Permission::CreateSubscriptions => SubscriptionCommand::Create {
            draft: Box::new(subscription_draft()),
        },
        Permission::EditSubscriptions => SubscriptionCommand::Edit {
            id: SubscriptionId(1),
            row_version: 1,
            draft: Box::new(subscription_draft()),
            expected_on: None,
        },
        Permission::RenewSubscriptions => SubscriptionCommand::Renew {
            id: SubscriptionId(1),
            row_version: 1,
            form: RenewalForm::default(),
            today: jiff::civil::date(2026, 12, 14),
            suggestion: None,
        },
        _ => SubscriptionCommand::Delete {
            id: SubscriptionId(1),
            row_version: 1,
        },
    };
    WriteCommand::Subscriptions(command)
}

/// A deletion of an Item that does not exist, which is reported gone (item-batches.md,
/// item 26).
fn delete_command() -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::DeleteItems(
        ItemDeletion::new(vec![ItemId(1)]).unwrap(),
    ))
}

/// A restoration of an Instance that is not in the bin (record-bin.md, item 16).
fn restore_command() -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::Restore(Restore {
        entity: EntityRef {
            entity: EntityKind::Instance,
            id: 1,
        },
        items: RestoredItems::default(),
    }))
}

/// A command of the labels and cards permission, on a row that does not exist.
const fn labels_command() -> WriteCommand {
    WriteCommand::PrintSettings(PrintSettingsCommand::DeleteAdjustment {
        id: AdjustmentId(1),
        row_version: 1,
    })
}

/// A command of the acquisitions permissions, on rows that do not exist.
fn acquisitions_command(permission: Permission) -> WriteCommand {
    match permission {
        Permission::Currencies => {
            WriteCommand::Currencies(CurrencyCommand::Delete(CurrencyCode::parse("USD").unwrap()))
        }
        Permission::Budgets => WriteCommand::Budgets(BudgetCommand::DeleteBudget(BudgetId(1))),
        Permission::Vendors => WriteCommand::Vendors(VendorCommand::Delete {
            id: VendorId(1),
            row_version: 1,
        }),
        Permission::Contracts => {
            WriteCommand::Vendors(VendorCommand::DeleteContract(ContractId(1)))
        }
        Permission::Funds | Permission::AllFunds => {
            WriteCommand::Budgets(BudgetCommand::DeleteFund {
                id: FundId(1),
                desk: None,
            })
        }
        Permission::Orders | Permission::AllOrders => {
            WriteCommand::Baskets(BasketCommand::SetUsers {
                id: BasketId(1),
                row_version: 1,
                users: Vec::new(),
            })
        }
        Permission::Invoices => WriteCommand::Invoices(InvoiceCommand::Close {
            id: InvoiceId(1),
            row_version: 1,
            today: jiff::civil::date(2026, 12, 17),
        }),
        Permission::ReopenInvoices => WriteCommand::Invoices(InvoiceCommand::Reopen {
            id: InvoiceId(1),
            row_version: 1,
        }),
        Permission::MergeInvoices => WriteCommand::Invoices(InvoiceCommand::Merge {
            id: InvoiceId(1),
            row_version: 1,
            header: elzevir_app::invoices::InvoiceHeader::default(),
            others: vec![(InvoiceId(2), 1)],
        }),
        Permission::DeleteInvoices => WriteCommand::Invoices(InvoiceCommand::Delete {
            id: InvoiceId(1),
            row_version: 1,
        }),
        // A claim that the store refuses for its unknown vendor, after the permission.
        Permission::ReceiveOrders => {
            WriteCommand::LateOrders(elzevir_app::late_orders::LateOrderCommand::Claim(
                elzevir_app::late_orders::OrderClaim {
                    vendor: VendorId(1),
                    lines: vec![elzevir_app::order_lines::LineId(1)],
                    today: jiff::civil::date(2026, 1, 1),
                },
            ))
        }
        Permission::PurchaseSuggestions => {
            WriteCommand::PurchaseSuggestions(SuggestionCommand::Delete {
                id: SuggestionId(1),
                reader: None,
            })
        }
        Permission::DeleteBaskets => WriteCommand::Baskets(BasketCommand::Delete(BasketDeletion {
            id: BasketId(1),
            row_version: 1,
            delete_records: false,
            at: jiff::Timestamp::UNIX_EPOCH.in_tz("UTC").unwrap(),
        })),
        Permission::BasketGroups => WriteCommand::BasketGroups(GroupCommand::Delete {
            id: GroupId(1),
            row_version: 1,
        }),
        Permission::Gifts => WriteCommand::Donors(elzevir_app::donors::DonorCommand::Delete {
            id: elzevir_app::donors::DonorId(1),
            row_version: 1,
        }),
        other => panic!("{} is not an acquisitions permission", other.as_str()),
    }
}

/// An issue that the store refuses for its unknown subscription, after the permission.
fn issue_command() -> WriteCommand {
    WriteCommand::Issues(IssueCommand::Add {
        subscription: SubscriptionId(1),
        edit: IssueEdit {
            number: "1".to_owned(),
            planned: None,
            published: None,
            published_on: None,
            note: None,
            state: IssueState::Arrived,
        },
    })
}

struct Blank;

impl elzevir_domain::serial::numbering::CalendarNames for Blank {
    fn weekday(&self, _index: u8, _short: bool) -> String {
        String::new()
    }

    fn month(&self, _index: u8, _short: bool) -> String {
        String::new()
    }

    fn season(&self, _index: u8, _short: bool) -> String {
        String::new()
    }
}

/// A claim that the store refuses for its unknown vendor, after the permission.
fn claim_command() -> WriteCommand {
    use elzevir_app::serial_claims::ClaimRecord;
    use elzevir_app::serial_issues::{IssueId, LanguageNumbering, LateNumbering};
    WriteCommand::Issues(IssueCommand::Claim(Box::new(ClaimRecord {
        vendor: VendorId(1),
        issues: vec![IssueId(1)],
        today: jiff::civil::date(2026, 1, 1),
        carry_notes: false,
        numbering: LateNumbering {
            library: LanguageNumbering {
                names: elzevir_domain::serial::names::NameTable::from_names(&Blank),
                formulas: Vec::new(),
            },
            languages: Vec::new(),
        },
    })))
}

/// A subscription that the store refuses for its unknown title, after the permission.
fn subscription_draft() -> SubscriptionDraft {
    let day = jiff::civil::date(2026, 1, 1);
    SubscriptionDraft {
        instance: InstanceId(1),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(1),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: day,
            start: day,
            length: None,
            typed_end: Some(day),
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    }
}

fn not_permitted(result: &Result<WriteOutput, CommandFailed<WriteRefusal>>) -> bool {
    matches!(
        result,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_)))
    )
}

#[test]
fn each_permission_is_needed_for_its_commands_and_enough_for_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let commanded = [
        Permission::StaffInterface,
        Permission::Assistant,
        Permission::System,
        Permission::Tasks,
        Permission::CirculationPolicy,
        Permission::MoneyPolicy,
        Permission::PrivacyPolicy,
        Permission::NoticesPolicy,
        Permission::CatalogPolicy,
        Permission::CatalogServers,
        Permission::SelfCheckTerminals,
        Permission::OpacAppearance,
        Permission::OpacStyle,
        Permission::StaffAccounts,
        Permission::Cataloguing,
        Permission::OperateDesk,
        Permission::ChooseDueDate,
        Permission::Holds,
        Permission::ReceivePayments,
        Permission::EditPatrons,
        Permission::MergePatrons,
        Permission::AnonymizePatrons,
        Permission::PatronPrivacy,
        Permission::SensitivePatronData,
        Permission::ReportStudio,
        Permission::NewsAndPages,
        Permission::SerialSettings,
        Permission::CreateSubscriptions,
        Permission::EditSubscriptions,
        Permission::DeleteSubscriptions,
        Permission::RenewSubscriptions,
        Permission::ReceiveIssues,
        Permission::ClaimIssues,
        Permission::PurchaseSuggestions,
        Permission::Currencies,
        Permission::Vendors,
        Permission::Contracts,
        Permission::Budgets,
        Permission::ReceiveOrders,
        Permission::BasketGroups,
        Permission::Gifts,
        Permission::PublicLists,
        Permission::LabelsAndCards,
        Permission::DeleteItems,
        Permission::DeleteRecords,
        Permission::Invoices,
        Permission::DeleteInvoices,
    ];
    for permission in commanded {
        let all_but: BTreeSet<_> = Permission::ALL
            .into_iter()
            .filter(|other| *other != permission && *other != Permission::StaffInterface)
            .chain((permission != Permission::StaffInterface).then_some(Permission::StaffInterface))
            .collect();
        let only: BTreeSet<_> = [Permission::StaffInterface, permission].into();
        let without = account(&store, &format!("sem-{}", permission.as_str()), all_but);
        let with = account(&store, &format!("com-{}", permission.as_str()), only);
        let refused = store
            .submit_as(without.0, command_for(permission, without))
            .unwrap()
            .wait();
        assert_eq!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
                permission
            ))),
            "{permission:?}"
        );
        let passed = store
            .submit_as(with.0, command_for(permission, with))
            .unwrap()
            .wait();
        assert!(!not_permitted(&passed), "{permission:?}: {passed:?}");
    }
}

#[test]
fn a_change_of_rules_that_charge_and_that_do_not_needs_both_permissions() {
    // staff-profiles.md, item 43d: the refusal names the one that is missing.
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let both = [Permission::CirculationPolicy, Permission::MoneyPolicy];
    for (login, held, missing) in [
        ("prazos", vec![both[0]], Some(both[1])),
        ("multas", vec![both[1]], Some(both[0])),
        ("ambos", both.to_vec(), None),
    ] {
        let staff = account(
            &store,
            login,
            held.into_iter()
                .chain([Permission::StaffInterface])
                .collect(),
        );
        let result = store
            .submit_as(staff.0, rules(&["issuelength", "fine"]))
            .unwrap()
            .wait();
        let named = match result {
            Ok(_) => None,
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(named))) => Some(named),
            Err(other) => panic!("{login}: {other:?}"),
        };
        assert_eq!(named, missing, "{login}");
    }
}

#[test]
fn fund_commands_need_funds_or_all_funds() {
    // budgets.md, item 15: Koha's `budget_manage_all` passes without `budget_modify`.
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for (login, permission, allowed) in [
        ("orcamentos", Permission::Budgets, false),
        ("fundos", Permission::Funds, true),
        ("todos", Permission::AllFunds, true),
    ] {
        let staff = account(
            &store,
            login,
            [Permission::StaffInterface, permission].into(),
        );
        let result = store
            .submit_as(staff.0, command_for(Permission::Funds, staff))
            .unwrap()
            .wait();
        assert_eq!(
            !not_permitted(&result),
            allowed,
            "{permission:?}: {result:?}"
        );
    }
}

#[test]
fn basket_commands_need_orders_or_all_orders() {
    // orders.md, item 4: Koha's `order_manage_all` passes without `order_manage`.
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for (login, permission, allowed) in [
        ("fornecedores", Permission::Vendors, false),
        ("pedidos", Permission::Orders, true),
        ("todos-pedidos", Permission::AllOrders, true),
    ] {
        let staff = account(
            &store,
            login,
            [Permission::StaffInterface, permission].into(),
        );
        let result = store
            .submit_as(staff.0, command_for(Permission::Orders, staff))
            .unwrap()
            .wait();
        assert_eq!(
            !not_permitted(&result),
            allowed,
            "{permission:?}: {result:?}"
        );
    }
}

#[test]
fn reopening_an_invoice_needs_reopen_invoices_and_invoices() {
    // receiving.md, item 2: Koha's page offers "Reopen" only with `reopen_closed_invoices`
    // and `edit_invoices`.
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for (login, permissions, allowed) in [
        ("notas", vec![Permission::Invoices], false),
        ("reabrir", vec![Permission::ReopenInvoices], false),
        (
            "ambas",
            vec![Permission::Invoices, Permission::ReopenInvoices],
            true,
        ),
    ] {
        let staff = account(
            &store,
            login,
            permissions
                .into_iter()
                .chain([Permission::StaffInterface])
                .collect(),
        );
        let result = store
            .submit_as(staff.0, command_for(Permission::ReopenInvoices, staff))
            .unwrap()
            .wait();
        assert_eq!(!not_permitted(&result), allowed, "{login}: {result:?}");
    }
}

#[test]
fn deleting_a_basket_needs_delete_baskets_and_orders() {
    // orders.md, item 7: Koha's basket page needs `order_manage` before `delete_baskets`.
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for (login, permissions, allowed) in [
        ("so-apagar", vec![Permission::DeleteBaskets], false),
        ("so-pedidos", vec![Permission::Orders], false),
        (
            "apagar-pedidos",
            vec![Permission::DeleteBaskets, Permission::Orders],
            true,
        ),
        (
            "apagar-todos",
            vec![Permission::DeleteBaskets, Permission::AllOrders],
            true,
        ),
    ] {
        let staff = account(
            &store,
            login,
            permissions
                .into_iter()
                .chain([Permission::StaffInterface])
                .collect(),
        );
        let result = store
            .submit_as(staff.0, command_for(Permission::DeleteBaskets, staff))
            .unwrap()
            .wait();
        assert_eq!(!not_permitted(&result), allowed, "{login}: {result:?}");
    }
}

#[test]
fn a_patron_record_opens_for_the_desk_or_seeing_patrons_and_the_system_needs_no_account() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let reveal = || WriteCommand::Patrons(PatronCommand::RevealCpf(PatronId(1)));
    for (login, permission, allowed) in [
        ("balcao", Permission::OperateDesk, true),
        ("ver", Permission::SeePatrons, true),
        // Editing does not imply seeing (staff-profiles.md, item 40).
        ("cadastro", Permission::EditPatrons, false),
        ("acervo", Permission::Cataloguing, false),
    ] {
        let staff = account(
            &store,
            login,
            [Permission::StaffInterface, permission].into(),
        );
        let result = store.submit_as(staff.0, reveal()).unwrap().wait();
        assert_eq!(!not_permitted(&result), allowed, "{login}: {result:?}");
    }
    // Every permission but the staff interface is not enough.
    let away = account(
        &store,
        "fora",
        Permission::ALL
            .into_iter()
            .filter(|permission| *permission != Permission::StaffInterface)
            .collect(),
    );
    let result = store.submit_as(away.0, reveal()).unwrap().wait();
    assert!(not_permitted(&result), "{result:?}");
    // No actor: the command line, the nightly runs and the patron's own requests.
    let result = store.submit(reveal()).unwrap().wait();
    assert!(!not_permitted(&result), "{result:?}");
}
