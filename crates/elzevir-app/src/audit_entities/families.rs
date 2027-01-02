// SPDX-License-Identifier: GPL-3.0-or-later
//! The declarations of the smaller command families: covers, serials, acquisitions, staff
//! profiles, patron categories, password recovery, enrolment and detail requests.

use super::{AuditEntity as E, SIP_TERMINALS, Touched, Touches, Untouched, one};
use crate::basket_groups::GroupCommand;
use crate::baskets::{BasketCommand, BasketOutput};
use crate::budgets::{BudgetCommand, BudgetOutput};
use crate::catalog::CatalogOutput;
use crate::commands::WriteOutput;
use crate::covers::CoverCommand;
use crate::donors::DonorCommand;
use crate::gifts::{GiftCommand, GiftOutput};
use crate::invoice_adjustments::AdjustmentChange;
use crate::invoices::{InvoiceCommand, InvoiceOutput};
use crate::late_orders::LateOrderCommand;
use crate::online_collection::agreements::AgreementCommand;
use crate::online_collection::costs::CostCommand;
use crate::online_collection::titles::TitleCommand;
use crate::online_collection::usage::UsageCommand;
use crate::online_collection::{OnlineCommand, OnlineOutput};
use crate::order_lines::{LineCommand, LineOutput};
use crate::password_recovery::{RecoveryCommand, RecoveryOutput};
use crate::patron_details::DetailsCommand;
use crate::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use crate::patrons::{CategoryChange, PatronOutput};
use crate::purchase_fields::PurchaseFieldCommand;
use crate::purchase_files::{FileOwner, PurchaseFileCommand, PurchaseOwner};
use crate::registries::{RegistryChange, RegistryEntry};
use crate::serial_alerts::{SerialAlertChange, SerialAlertCommand};
use crate::serial_issues::IssueCommand;
use crate::sign_in_providers::{ProviderCommand, ProviderOutput};
use crate::sip_terminals::{TerminalCommand, TerminalOutput};
use crate::source_servers::{Brought, ServerCommand, ServerOutput};
use crate::staff_profiles::ProfileCommand;
use crate::subscriptions::{SubscriptionCommand, SubscriptionOutput};
use crate::vendors::{VendorCommand, VendorOutput};
use elzevir_domain::acquisitions::amount::Amount;

/// An Instance's covers.
pub(super) fn cover(command: &CoverCommand) -> Touched {
    match command {
        CoverCommand::Add { instance, .. }
        | CoverCommand::Remove { instance, .. }
        | CoverCommand::MakeMain { instance, .. }
        | CoverCommand::RemoveLink { instance } => one(E::Instance, instance.0),
        CoverCommand::Looked { .. } | CoverCommand::Searched { .. } => {
            Touched::Nothing(Untouched::Run)
        }
        CoverCommand::MigrateKoha { .. } => Touched::Nothing(Untouched::Bulk),
    }
}

/// A subscription.
pub(super) fn subscription(command: &SubscriptionCommand, output: &WriteOutput) -> Touched {
    match command {
        SubscriptionCommand::Create { .. } => as_variant!(output, WriteOutput::Subscriptions)
            .and_then(|done| {
                if let SubscriptionOutput::Saved { id, .. } = done {
                    Some(id.0)
                } else {
                    None
                }
            })
            .map_or(Touched::Nothing(Untouched::Run), |id| {
                one(E::Subscription, id)
            }),
        SubscriptionCommand::Edit { id, .. }
        | SubscriptionCommand::Delete { id, .. }
        | SubscriptionCommand::EditHistory { id, .. }
        | SubscriptionCommand::Renew { id, .. }
        | SubscriptionCommand::Close { id, .. }
        | SubscriptionCommand::Reopen { id, .. } => one(E::Subscription, id.0),
        SubscriptionCommand::ChangeSeveral(_)
        | SubscriptionCommand::PlanSeveral { .. }
        | SubscriptionCommand::CallOffSeveral { .. }
        | SubscriptionCommand::MakePlanned { .. }
        | SubscriptionCommand::StopPlanned { .. }
        | SubscriptionCommand::UndoSeveral { .. } => {
            let changed = as_variant!(output, WriteOutput::Subscriptions).and_then(|done| {
                if let SubscriptionOutput::Batch(done) = done {
                    Some(&done.changed)
                } else {
                    None
                }
            });
            Touches::default()
                .ids(
                    E::Subscription,
                    changed.into_iter().flatten().map(|id| id.0),
                )
                .or(Untouched::Run)
        }
        SubscriptionCommand::MigrateKoha { .. } => Touched::Nothing(Untouched::Bulk),
    }
}

/// A subscription's issues.
pub(super) fn issue(command: &IssueCommand) -> Touched {
    match command {
        IssueCommand::Change { subscription, .. }
        | IssueCommand::Add { subscription, .. }
        | IssueCommand::Delete { subscription, .. }
        | IssueCommand::Generate { subscription, .. } => one(E::Subscription, subscription.0),
        IssueCommand::Claim(claim) => one(E::Vendor, claim.vendor.0),
        IssueCommand::MarkLate { .. } => Touched::Nothing(Untouched::Run),
        IssueCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// A patron's alert on a subscription.
pub(super) fn serial_alert(command: &SerialAlertCommand) -> Touched {
    let touches = Touches::default().id(E::Patron, command.patron.0);
    match command.change {
        SerialAlertChange::Ask(subscription) | SerialAlertChange::Stop(subscription) => {
            touches.id(E::Subscription, subscription.0)
        }
        SerialAlertChange::StopAll => touches,
    }
    .or(Untouched::Run)
}

/// A vendor and its contracts.
pub(super) fn vendor(command: &VendorCommand, output: &WriteOutput) -> Touched {
    match command {
        VendorCommand::Add(_) => as_variant!(output, WriteOutput::Vendors)
            .and_then(|done| {
                if let VendorOutput::Saved { id, .. } = done {
                    Some(id.0)
                } else {
                    None
                }
            })
            .map_or(Touched::Nothing(Untouched::Run), |id| one(E::Vendor, id)),
        VendorCommand::Edit { id, .. } | VendorCommand::Delete { id, .. } => one(E::Vendor, id.0),
        VendorCommand::AddContract { vendor, .. } => one(E::Vendor, vendor.0),
        // A contract is named by its own id only; the vendor's page lists its contracts.
        VendorCommand::EditContract { .. }
        | VendorCommand::DeleteContract(_)
        | VendorCommand::ChangePaymentMethod(_) => Touched::Nothing(Untouched::NoHistory),
        VendorCommand::MigrateKoha(_) | VendorCommand::NameItemSources => {
            Touched::Nothing(Untouched::Bulk)
        }
    }
}

/// An agreement, a platform, or a package of electronic resources. The vendor's History
/// shows the agreements that name it (electronic-resources.md, item 14).
pub(super) fn online(command: &OnlineCommand, output: &WriteOutput) -> Touched {
    let Some(output) = as_variant!(output, WriteOutput::Online) else {
        return Touched::Nothing(Untouched::Run);
    };
    match *output {
        OnlineOutput::Agreement(id) => {
            let vendor = match command {
                OnlineCommand::Agreement(
                    AgreementCommand::Add(details) | AgreementCommand::Change { details, .. },
                ) => details.vendor,
                OnlineCommand::Agreement(AgreementCommand::Delete { .. })
                | OnlineCommand::Platform(_)
                | OnlineCommand::Package(_)
                | OnlineCommand::Titles(_)
                | OnlineCommand::Usage(_)
                | OnlineCommand::Cost(_)
                | OnlineCommand::Refresh { .. } => None,
            };
            Touches::default()
                .id(E::OnlineAgreement, id.0)
                .maybe(E::Vendor, vendor.map(|vendor| vendor.0))
                .or(Untouched::Run)
        }
        OnlineOutput::Platform(id) => one(E::OnlinePlatform, id.0),
        OnlineOutput::Package(id) => one(E::OnlinePackage, id.0),
        OnlineOutput::Cost(id) => {
            let invoice = if let OnlineCommand::Cost(CostCommand::Add { invoice, .. }) = command {
                Some(invoice.0)
            } else {
                None
            };
            Touches::default()
                .id(E::OnlinePackage, id.0)
                .maybe(E::Invoice, invoice)
                .or(Untouched::Run)
        }
        OnlineOutput::Refreshed(_) => Touched::Nothing(Untouched::Run),
        // What was put to use or discarded: never each slice, nor the cleaning.
        OnlineOutput::Usage(done) => {
            let shows = matches!(
                command,
                OnlineCommand::Usage(
                    UsageCommand::Begin(_)
                        | UsageCommand::Use { .. }
                        | UsageCommand::Discard { .. }
                )
            );
            if shows {
                one(E::OnlinePlatform, done.platform.0)
            } else {
                Touched::Nothing(Untouched::Run)
            }
        }
        // The beginning and the end of a file, and what was done by hand: never each slice.
        OnlineOutput::Titles(done) => {
            let is_read = matches!(command, OnlineCommand::Titles(TitleCommand::Read { .. }));
            let begins = matches!(command, OnlineCommand::Titles(TitleCommand::Begin { .. }));
            if begins || (done.is_finished && !is_read) {
                one(E::OnlinePackage, done.package.0)
            } else {
                Touched::Nothing(Untouched::Run)
            }
        }
    }
}

/// A server records are copied from. The servers of the file each start their History with
/// the entry; a mark is the operator's own and shows in none.
pub(super) fn source_server(command: &ServerCommand, output: &WriteOutput) -> Touched {
    match command {
        ServerCommand::Add(_)
        | ServerCommand::EnterFromFile(_)
        | ServerCommand::MigrateKoha(_)
        | ServerCommand::Import(_) => match as_variant!(output, WriteOutput::SourceServers) {
            Some(ServerOutput::Saved { id, .. }) => one(E::SourceServer, id.0),
            Some(
                ServerOutput::Entered(ids) | ServerOutput::Brought(Brought { entered: ids, .. }),
            ) => Touches::default()
                .ids(E::SourceServer, ids.iter().map(|id| id.0))
                .or(Untouched::Run),
            Some(
                ServerOutput::Moved
                | ServerOutput::Removed
                | ServerOutput::Marked
                | ServerOutput::Heard
                | ServerOutput::Discovery,
            )
            | None => Touched::Nothing(Untouched::Run),
        },
        ServerCommand::Edit { id, .. }
        | ServerCommand::SetState { id, .. }
        | ServerCommand::Move { id, .. }
        | ServerCommand::Remove { id, .. } => one(E::SourceServer, id.0),
        ServerCommand::Mark { .. } => Touched::Nothing(Untouched::NoHistory),
        ServerCommand::Heard(_) | ServerCommand::Discovery(_) => Touched::Nothing(Untouched::Run),
    }
}

/// A provider of the institution's sign-in; the number of a new one comes with the answer.
pub(super) fn sign_in_provider(command: &ProviderCommand, output: &WriteOutput) -> Touched {
    let id = match command {
        ProviderCommand::Edit { id, .. }
        | ProviderCommand::Remove { id, .. }
        | ProviderCommand::Tested { id, .. }
        | ProviderCommand::OfferToPatrons { id, .. }
        | ProviderCommand::OfferToStaff { id, .. } => Some(*id),
        ProviderCommand::Add(_) | ProviderCommand::BringFromKoha(_) => {
            match as_variant!(output, WriteOutput::SignInProviders) {
                Some(ProviderOutput::Saved { id, .. }) => Some(*id),
                Some(ProviderOutput::Removed) | None => None,
            }
        }
    };
    id.map_or(Touched::Nothing(Untouched::Run), |id| {
        one(E::SignInProvider, id.0)
    })
}

/// The register of self-check terminals and the account of the terminal. What the file brings
/// is in the register's History alone.
pub(super) fn sip_terminal(command: &TerminalCommand, output: &WriteOutput) -> Touched {
    let staff = match command {
        TerminalCommand::Add(entry) | TerminalCommand::Change { entry, .. } => Some(entry.staff.0),
        TerminalCommand::Remove { staff, .. } => Some(staff.0),
        TerminalCommand::SortRule(_) => None,
        TerminalCommand::EnterFromFile(_) => {
            let done = as_variant!(output, WriteOutput::SipTerminals);
            if !matches!(done, Some(TerminalOutput::Entered(Some(_)))) {
                // They had entered before.
                return Touched::Nothing(Untouched::Run);
            }
            None
        }
    };
    Touches::default()
        .id(E::Settings, SIP_TERMINALS)
        .maybe(E::StaffAccount, staff)
        .or(Untouched::Run)
}

/// A donor; the number of a new one comes with the answer.
pub(super) fn donor(command: &DonorCommand, output: &WriteOutput) -> Touched {
    command
        .donor()
        .or_else(|| as_variant!(output, WriteOutput::Donors).map(|done| done.donor()))
        .map_or(Touched::Nothing(Untouched::Run), |id| one(E::Donor, id.0))
}

/// An entry without a purchase, with its donor when the entry is opened or changed, and the
/// Items and the record of an accepted title.
pub(super) fn gift(command: &GiftCommand, output: &WriteOutput) -> Touched {
    let done = as_variant!(output, WriteOutput::Gifts);
    let entry = command.entry().or_else(|| done.map(GiftOutput::entry));
    let donor = match command {
        GiftCommand::Create { entry, .. } | GiftCommand::Edit { entry, .. } => entry.donor,
        GiftCommand::Delete { .. }
        | GiftCommand::AddTitle { .. }
        | GiftCommand::EditTitle { .. }
        | GiftCommand::RemoveTitle { .. }
        | GiftCommand::Refuse { .. }
        | GiftCommand::Accept { .. }
        | GiftCommand::Reopen { .. } => None,
    };
    let accepted = done.and_then(|done| as_variant!(done, GiftOutput::Accepted));
    let mut touches = Touches::default()
        .maybe(E::GiftEntry, entry.map(|entry| entry.0))
        .maybe(E::Donor, donor.map(|donor| donor.0))
        .maybe(E::Instance, accepted.map(|accepted| accepted.instance.0));
    for item in accepted.map_or(&[][..], |accepted| &accepted.items) {
        touches = touches.id(E::Item, item.0);
    }
    touches.or(Untouched::Run)
}

/// A basket.
pub(super) fn basket(command: &BasketCommand, output: &WriteOutput) -> Touched {
    match command {
        BasketCommand::Add { vendor, .. } => {
            let basket = as_variant!(output, WriteOutput::Baskets).and_then(|done| {
                if let BasketOutput::Saved { id, .. } = done {
                    Some(id.0)
                } else {
                    None
                }
            });
            Touches::default()
                .id(E::Vendor, vendor.0)
                .maybe(E::Basket, basket)
                .or(Untouched::Run)
        }
        BasketCommand::Edit { id, .. }
        | BasketCommand::SetUsers { id, .. }
        | BasketCommand::Close { id, .. }
        | BasketCommand::Reopen { id, .. }
        | BasketCommand::RecordOrderMail { id, .. } => one(E::Basket, id.0),
        BasketCommand::Delete(deletion) => one(E::Basket, deletion.id.0),
        BasketCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// The basket or invoice a change is about.
fn purchase(owner: PurchaseOwner) -> Touched {
    match owner {
        PurchaseOwner::Basket(id) => one(E::Basket, id.0),
        PurchaseOwner::Invoice(id) => one(E::Invoice, id.0),
    }
}

/// A document, in the history of the basket, invoice or agreement it is attached to.
pub(super) fn purchase_file(command: &PurchaseFileCommand) -> Touched {
    match command.owner() {
        FileOwner::Basket(id) => one(E::Basket, id.0),
        FileOwner::Invoice(id) => one(E::Invoice, id.0),
        FileOwner::Agreement(id) => one(E::OnlineAgreement, id.0),
    }
}

/// The library's own fields: filling them is in the history of the basket or invoice.
pub(super) fn purchase_field(command: &PurchaseFieldCommand) -> Touched {
    match command {
        PurchaseFieldCommand::Fill { owner, .. } => purchase(*owner),
        PurchaseFieldCommand::Add(_)
        | PurchaseFieldCommand::Edit { .. }
        | PurchaseFieldCommand::Delete { .. } => Touched::Nothing(Untouched::NoHistory),
        PurchaseFieldCommand::BringKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// A basket group: the baskets it groups.
pub(super) fn group(command: &GroupCommand) -> Touched {
    match command {
        GroupCommand::Add {
            vendor, baskets, ..
        } => Touches::default()
            .id(E::Vendor, vendor.0)
            .ids(E::Basket, baskets.iter().map(|basket| basket.0))
            .or(Untouched::Run),
        GroupCommand::Edit { baskets, .. } => Touches::default()
            .ids(E::Basket, baskets.iter().map(|basket| basket.0))
            .or(Untouched::NoHistory),
        GroupCommand::Close { .. } | GroupCommand::Reopen { .. } | GroupCommand::Delete { .. } => {
            Touched::Nothing(Untouched::NoHistory)
        }
    }
}

/// An order line. The hold placed for the reader who suggested the purchase is named by the
/// hold alone: the link to the reader is the hold's, and ends with it.
pub(super) fn line(command: &LineCommand, output: &WriteOutput) -> Touched {
    let (saved, holds) = as_variant!(output, WriteOutput::OrderLines)
        .and_then(|done| {
            if let LineOutput::Saved { id, holds, .. } = done {
                Some((id.0, holds.as_slice()))
            } else {
                None
            }
        })
        .unzip();
    let holds = holds.unwrap_or_default();
    match command {
        LineCommand::Add {
            basket, instance, ..
        } => Touches::default()
            .id(E::Basket, basket.0)
            .id(E::Instance, instance.0)
            .maybe(E::OrderLine, saved)
            .ids(E::Hold, holds.iter().map(|hold| hold.0))
            .or(Untouched::Run),
        LineCommand::AddWithRecord { basket, .. } => Touches::default()
            .id(E::Basket, basket.0)
            .maybe(E::OrderLine, saved)
            .ids(E::Hold, holds.iter().map(|hold| hold.0))
            .or(Untouched::Run),
        LineCommand::Edit { id, .. } | LineCommand::Remove { id, .. } => one(E::OrderLine, id.0),
        LineCommand::Cancel(cancel) => one(E::OrderLine, cancel.id.0),
        LineCommand::Transfer(transfer) => Touches::default()
            .id(E::OrderLine, transfer.id.0)
            .id(E::Basket, transfer.basket.0)
            .or(Untouched::Run),
        LineCommand::Duplicate(duplication) => Touches::default()
            .ids(E::OrderLine, duplication.lines.iter().map(|line| line.0))
            .id(E::Basket, duplication.basket.0)
            .maybe(E::Fund, duplication.fund.map(|fund| fund.0))
            .or(Untouched::Run),
        LineCommand::ChangeCancelReason(_) | LineCommand::ChangeSheetModel(_) => {
            Touched::Nothing(Untouched::NoHistory)
        }
        LineCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// An invoice and what is received on it.
pub(super) fn invoice(command: &InvoiceCommand, output: &WriteOutput) -> Touched {
    match command {
        InvoiceCommand::Add { vendor, .. } => {
            let invoice = as_variant!(output, WriteOutput::Invoices).and_then(|done| {
                if let InvoiceOutput::Saved { id, .. } = done {
                    Some(id.0)
                } else {
                    None
                }
            });
            Touches::default()
                .id(E::Vendor, vendor.0)
                .maybe(E::Invoice, invoice)
                .or(Untouched::Run)
        }
        InvoiceCommand::Edit { id, .. }
        | InvoiceCommand::Close { id, .. }
        | InvoiceCommand::Reopen { id, .. }
        | InvoiceCommand::Delete { id, .. } => one(E::Invoice, id.0),
        InvoiceCommand::Merge { id, others, .. } => Touches::default()
            .id(E::Invoice, id.0)
            .ids(E::Invoice, others.iter().map(|(other, _)| other.0))
            .or(Untouched::Run),
        InvoiceCommand::Adjustment(AdjustmentChange::Add { invoice, .. }) => {
            one(E::Invoice, invoice.0)
        }
        // An adjustment is named by its own id; the invoice's page lists them.
        InvoiceCommand::Adjustment(
            AdjustmentChange::Edit { .. } | AdjustmentChange::Delete { .. },
        )
        | InvoiceCommand::AdjustmentReason(_) => Touched::Nothing(Untouched::NoHistory),
        InvoiceCommand::Receive(receipt) => {
            let holds = as_variant!(output, WriteOutput::Invoices)
                .and_then(|done| as_variant!(done, InvoiceOutput::Received))
                .map_or(&[][..], |done| done.holds.as_slice());
            Touches::default()
                .id(E::OrderLine, receipt.line.0)
                .id(E::Invoice, receipt.invoice.0)
                .id(E::Fund, receipt.fund.0)
                .ids(E::Item, receipt.items.iter().map(|item| item.0))
                .ids(E::Hold, holds.iter().map(|hold| hold.0))
                .or(Untouched::Run)
        }
        InvoiceCommand::UndoReceipt(undo) => one(E::OrderLine, undo.line.0),
        InvoiceCommand::MigrateKoha(_)
        | InvoiceCommand::MigrateKohaReasons(_)
        | InvoiceCommand::MigrateKohaReceipts(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// A claim of late order lines.
pub(super) fn late_order(command: &LateOrderCommand) -> Touched {
    match command {
        LateOrderCommand::Claim(claim) => Touches::default()
            .id(E::Vendor, claim.vendor.0)
            .ids(E::OrderLine, claim.lines.iter().map(|line| line.0))
            .or(Untouched::Run),
        LateOrderCommand::ChangeDelivery(change) => one(E::OrderLine, change.line.0),
        LateOrderCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// A budget and its funds.
pub(super) fn budget(command: &BudgetCommand, output: &WriteOutput) -> Touched {
    let done = as_variant!(output, WriteOutput::Budgets);
    match command {
        BudgetCommand::AddBudget(_) => done
            .and_then(|done| {
                if let BudgetOutput::BudgetSaved(id) = done {
                    Some(id.0)
                } else {
                    None
                }
            })
            .map_or(Touched::Nothing(Untouched::Run), |id| one(E::Budget, id)),
        BudgetCommand::EditBudget { id, .. } | BudgetCommand::DeleteBudget(id) => {
            one(E::Budget, id.0)
        }
        BudgetCommand::CopyBudget(copy) => {
            let copied = done.and_then(|done| {
                if let BudgetOutput::Copied { id, .. } = done {
                    Some(id.0)
                } else {
                    None
                }
            });
            Touches::default()
                .id(E::Budget, copy.from.0)
                .maybe(E::Budget, copied)
                .or(Untouched::Run)
        }
        BudgetCommand::MoveLines(moved) => {
            // The funds whose money the close carried, each with the one it went to, so that
            // it is not carried again (budgets.md, item 25).
            let carried = done
                .and_then(|done| as_variant!(done, BudgetOutput::LinesMoved))
                .into_iter()
                .flatten()
                .filter(|fund| fund.unspent_moved > Amount::ZERO)
                .flat_map(|fund| [Some(fund.fund), fund.to])
                .flatten()
                .map(|fund| fund.0);
            Touches::default()
                .id(E::Budget, moved.from.0)
                .id(E::Budget, moved.to.0)
                .ids(E::Fund, carried)
                .or(Untouched::Run)
        }
        BudgetCommand::AddFund { budget, .. } => {
            let fund = done.and_then(|done| {
                if let BudgetOutput::FundSaved(id) = done {
                    Some(id.0)
                } else {
                    None
                }
            });
            Touches::default()
                .id(E::Budget, budget.0)
                .maybe(E::Fund, fund)
                .or(Untouched::Run)
        }
        BudgetCommand::EditFund { id, .. } | BudgetCommand::DeleteFund { id, .. } => {
            one(E::Fund, id.0)
        }
        BudgetCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
    }
}

/// Staff profiles and the accounts given one.
pub(super) fn profile(command: &ProfileCommand, output: &WriteOutput) -> Touched {
    // The accounts whose permissions changed or that were signed out, as the store says.
    let accounts = as_variant!(output, WriteOutput::Profile).map_or_else(Vec::new, |done| {
        done.changed
            .iter()
            .map(|(staff, _)| staff.0)
            .chain(done.signed_out.iter().map(|staff| staff.0))
            .collect()
    });
    let touches = Touches::default().ids(E::StaffAccount, accounts);
    match command {
        ProfileCommand::Save { profile, .. } => {
            let created = as_variant!(output, WriteOutput::Profile).and_then(|done| done.created);
            touches.maybe(
                E::StaffProfile,
                profile.or(created).map(|profile| profile.0),
            )
        }
        ProfileCommand::Remove(profile) => touches.id(E::StaffProfile, profile.0),
        ProfileCommand::Give { staff, profile } => touches
            .id(E::StaffAccount, staff.0)
            .id(E::StaffProfile, profile.0),
        ProfileCommand::Open { login, profile, .. } => {
            touches.login(login).id(E::StaffProfile, profile.0)
        }
        ProfileCommand::SetPassword { staff, .. }
        | ProfileCommand::ChangeOwnPassword { staff, .. }
        | ProfileCommand::SetActive { staff, .. }
        | ProfileCommand::SetReach { staff, .. }
        | ProfileCommand::SetEmergency { staff, .. } => touches.id(E::StaffAccount, staff.0),
    }
    // Only an output from another family (a store bug) leaves a save with no profile.
    .or(Untouched::NoHistory)
}

/// A patron category.
pub(super) fn category(change: &CategoryChange, output: &PatronOutput) -> Touched {
    match change {
        CategoryChange::Create { .. } => as_variant!(output, PatronOutput::CategoryChanged)
            .copied()
            .flatten()
            .map_or(Touched::Nothing(Untouched::Run), |id| {
                one(E::PatronCategory, id.0)
            }),
        CategoryChange::Update { category, .. }
        | CategoryChange::Delete(category)
        | CategoryChange::SetGuarantee { category, .. }
        | CategoryChange::SetLongOverdue { category, .. }
        | CategoryChange::SetShelfPickup { category, .. }
        | CategoryChange::SetWaiting { category, .. }
        | CategoryChange::SetSuggests { category, .. }
        | CategoryChange::SetSends { category, .. }
        | CategoryChange::SetExpiryNotice { category, .. }
        | CategoryChange::SetSelfRenewal { category, .. }
        | CategoryChange::SetAges { category, .. } => one(E::PatronCategory, category.0),
    }
}

/// A patron's password recovery. Only the start names the patron; the rest go by the
/// key, and a finished recovery says whose it was.
pub(super) fn recovery(command: &RecoveryCommand, output: &PatronOutput) -> Touched {
    match command {
        RecoveryCommand::Start { patron, .. } => one(E::Patron, patron.0),
        RecoveryCommand::Finish { .. } => as_variant!(output, PatronOutput::Recovery)
            .and_then(|done| {
                if let RecoveryOutput::Finished(patron) = done {
                    patron.map(|patron| patron.0)
                } else {
                    None
                }
            })
            .map_or(Touched::Nothing(Untouched::Run), |id| one(E::Patron, id)),
        RecoveryCommand::Withdraw { .. } => Touched::Nothing(Untouched::Run),
    }
}

/// A patron's enrolment.
pub(super) fn enrolment(command: &EnrolmentCommand, output: &PatronOutput) -> Touched {
    match command {
        EnrolmentCommand::Renew { patron, .. }
        | EnrolmentCommand::RenewOwn { patron, .. }
        | EnrolmentCommand::ReplaceCard { patron, .. }
        | EnrolmentCommand::AcceptRegistration { patron, .. } => one(E::Patron, patron.0),
        EnrolmentCommand::Merge { keeper, .. } => {
            let merged = as_variant!(output, PatronOutput::Enrolment).and_then(|done| {
                if let EnrolmentOutput::Merged(merged) = done {
                    Some(merged.merged.0)
                } else {
                    None
                }
            });
            Touches::default()
                .id(E::Patron, keeper.0)
                .maybe(E::Patron, merged)
                .or(Untouched::Run)
        }
    }
}

/// A patron's request to change their details.
pub(super) fn details(command: &DetailsCommand) -> Touched {
    match command {
        DetailsCommand::Ask { patron, .. }
        | DetailsCommand::Approve(patron)
        | DetailsCommand::Deny(patron) => one(E::Patron, patron.0),
    }
}

/// A row of the registries: a branch and a circulation policy have a History; a shelving
/// place and a collection have none in this version.
pub(super) fn registry(change: &RegistryChange, output: &CatalogOutput) -> Touched {
    let entry = match change {
        RegistryChange::Create { .. } => as_variant!(output, CatalogOutput::RegistryChanged)
            .copied()
            .flatten(),
        RegistryChange::Rename { entry, .. } | RegistryChange::Delete(entry) => Some(*entry),
        RegistryChange::Contact { branch, .. }
        | RegistryChange::BarcodePrefix { branch, .. }
        | RegistryChange::WorkNetwork { branch, .. }
        | RegistryChange::RequestsMail { branch, .. }
        | RegistryChange::Registration { branch, .. }
        | RegistryChange::NewItemPlace { branch, .. }
        | RegistryChange::InTheOpac { branch, .. }
        | RegistryChange::HoldPickup { branch, .. } => Some(RegistryEntry::Branch(*branch)),
        RegistryChange::KohaNewItemPlace { .. } => return Touched::Nothing(Untouched::Bulk),
    };
    match entry {
        Some(RegistryEntry::Branch(branch)) => one(E::Branch, branch.0),
        Some(RegistryEntry::Policy(policy)) => one(E::CirculationPolicy, policy.0),
        Some(RegistryEntry::Sublocation(_) | RegistryEntry::Collection(_)) | None => {
            Touched::Nothing(Untouched::NoHistory)
        }
    }
}
