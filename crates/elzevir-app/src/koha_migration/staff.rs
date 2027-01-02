// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's staff for the switch: `borrowers.flags`, `borrowers.userid` and
//! `user_permissions` become staff accounts that follow profiles
//! (docs/specs/operations/staff-profiles.md, items 16 to 20).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::marks::Marks;
use super::{KohaPlan, number, text};
use crate::patron_account::is_koha_hash;
use crate::staff::{Permission, valid_login};

/// A Koha staff account, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaStaff {
    /// `userid`, the login.
    pub login: String,
    /// Koha's bcrypt hash; `None` when Koha had none, or one older than bcrypt (item 19).
    pub password_hash: Option<String>,
    /// What the account may do (item 17).
    pub permissions: BTreeSet<Permission>,
    /// The Koha patron's `borrowernumber`, which `verify-koha` names the account by
    /// (koha-verification.md, item 27).
    #[serde(default)]
    pub borrowernumber: u64,
    /// Koha's home library (`borrowers.branchcode`) when the account ran Koha's reports and
    /// gets circulation here: the switch grants it as report branch (item 39).
    #[serde(default)]
    pub report_branch: Option<String>,
    /// Koha's home library when Koha kept each library apart (`IndependentBranches`) and the
    /// account was not a superlibrarian: the only branch where it works (item 42d).
    #[serde(default)]
    pub only_branch: Option<String>,
    /// Koha refused the account although the password was right: it comes disabled (item
    /// 19a).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

/// The Koha profiles and the accounts that follow them (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaStaffBatch {
    /// Each permission set, with the name a new profile for it takes, the most followed
    /// first.
    pub profiles: Vec<(String, BTreeSet<Permission>)>,
    /// The accounts, by login.
    pub accounts: Vec<KohaStaff>,
}

/// Why a Koha staff member gets no account (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StaffLeftover {
    /// Not `catalogue`: Koha's staff interface was closed to them.
    NoStaffInterface,
    /// No `userid`.
    NoLogin,
    /// A `userid` the Elzevir does not accept as a login.
    InvalidLogin,
}

/// What the writer did with the staff (item 20).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaStaffMigrated {
    /// Accounts created.
    pub accounts: usize,
    /// Of them, accounts without a password.
    pub without_password: usize,
    /// Of them, accounts keeping their own permissions past the profile limit.
    pub own_permissions: usize,
    /// Profiles created.
    pub profiles_created: usize,
    /// Existing profiles with the same permissions, used.
    pub profiles_reused: usize,
    /// Accounts left out for a login already in use.
    pub logins_taken: usize,
    /// Report branches granted from Koha's home library (item 39).
    pub report_branches: usize,
    /// Accounts that work only at Koha's home library (item 42d).
    pub limited: usize,
    /// Accounts Koha had locked, which come disabled (item 19a).
    pub locked: usize,
    /// The profiles the accounts follow that hold a permission given knowingly
    /// ([`Permission::GIVEN_KNOWINGLY`]), with those permissions (item 48).
    pub to_confirm: Vec<(String, BTreeSet<Permission>)>,
}

// Koha's module bits (`userflags`).
const SUPERLIBRARIAN: u32 = 0;
const CIRCULATE: u32 = 1;
const CATALOGUE: u32 = 2;
const PARAMETERS: u32 = 3;
const BORROWERS: u32 = 4;
const PERMISSIONS: u32 = 5;
const RESERVE_FOR_OTHERS: u32 = 6;
const EDIT_CATALOGUE: u32 = 9;
const ACQUISITION: u32 = 11;
const SUGGESTIONS: u32 = 12;
const TOOLS: u32 = 13;
const UPDATE_CHARGES: u32 = 10;
const REPORTS: u32 = 16;
const COURSE_RESERVES: u32 = 18;
const SERIALS: u32 = 15;
const STAFF_ACCESS: u32 = 17;
const LISTS: u32 = 20;
const INTERLIBRARY: u32 = 22;
const RECALLS: u32 = 27;
const ELECTRONIC_RESOURCES: u32 = 28;
const STOCK_ROTATION: u32 = 24;
const CASH_MANAGEMENT: u32 = 25;
const SIP2: u32 = 31;

/// The `borrowers` sub-permission to see the patrons of every library.
const ANY_LIBRARY: &str = "view_borrower_infos_from_any_libraries";

/// What `C4::Auth::haspermission` grants an account with `flags` and the sub-permissions
/// `granted`, as `(module_bit, code)`, for each Koha page (item 17). `chooses_due_date` is
/// Koha's `SpecifyDueDate`, which lets every desk account type a due date (item 41).
///
/// Koha: `C4::Auth::haspermission`, `C4::Auth::getuserflags`.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one arm for each permission")]
pub fn koha_permissions(
    flags: u64,
    granted: &BTreeSet<(u32, String)>,
    chooses_due_date: bool,
) -> BTreeSet<Permission> {
    let module = |bit: u32| flags & (1 << SUPERLIBRARIAN) != 0 || flags & (1 << bit) != 0;
    let sub = |bit: u32, code: &str| module(bit) || granted.contains(&(bit, code.to_owned()));
    // Koha: `members/boraccount.pl`, `members/pay.pl` and `members/maninvoice.pl`.
    let account = |code: &str| sub(UPDATE_CHARGES, code) && sub(BORROWERS, "edit_borrowers");
    let patrons = |code: &str| sub(BORROWERS, code);
    let settings = || sub(PARAMETERS, "manage_sysprefs");
    let desk = || sub(CIRCULATE, "circulate_remaining_permissions");
    Permission::ALL
        .into_iter()
        .filter(|permission| match permission {
            Permission::StaffInterface => module(CATALOGUE),
            // Koha has no such work, so only an account that may do everything gets these.
            // And Koha shows the patrons served at home to whoever edits patrons; here others get
            // it by hand (home-delivery.md, item 20).
            Permission::Assistant | Permission::RepositoryReview | Permission::HomeDelivery => {
                module(SUPERLIBRARIAN)
            }
            // The parts of the four permissions W2-06 split read the sub-permissions of
            // Koha's own pages (staff-profiles.md, item 48). A permission that covers the
            // work of more than one page needs what each of them asks, so that the switch
            // never lets an account do what Koha refused it.
            Permission::System => sub(PARAMETERS, "parameters_remaining_permissions"),
            // docs/specs/operations/tasks.md, item 20.
            Permission::Tasks => sub(PARAMETERS, "manage_background_jobs"),
            Permission::CirculationPolicy => {
                sub(PARAMETERS, "manage_circ_rules")
                    && sub(PARAMETERS, "manage_transfers")
                    && sub(TOOLS, "edit_calendar")
            }
            Permission::MoneyPolicy => sub(PARAMETERS, "manage_circ_rules") && settings(),
            Permission::NoticesPolicy => {
                sub(TOOLS, "edit_notices") && sub(TOOLS, "edit_notice_status_triggers")
            }
            Permission::CatalogPolicy => settings() && sub(PARAMETERS, "manage_classifications"),
            Permission::CatalogServers => sub(PARAMETERS, "manage_search_targets"),
            Permission::SelfCheckTerminals => module(SIP2),
            Permission::OpacAppearance | Permission::OpacStyle | Permission::PrivacyPolicy => {
                settings()
            }
            Permission::StaffAccounts => module(PERMISSIONS) && module(STAFF_ACCESS),
            Permission::NewsAndPages => sub(TOOLS, "edit_additional_contents"),
            Permission::PurchaseSuggestions => sub(SUGGESTIONS, "suggestions_manage"),
            Permission::Currencies => sub(ACQUISITION, "currencies_manage"),
            Permission::Vendors => sub(ACQUISITION, "vendors_manage"),
            Permission::Contracts => sub(ACQUISITION, "contracts_manage"),
            Permission::PublicLists => sub(LISTS, "edit_public_lists"),
            Permission::LabelsAndCards => sub(TOOLS, "label_creator"),
            // Which fields comes from the two preferences of the restricted permissions
            // (item-batches.md, item 44).
            Permission::ChangeItemFields => {
                sub(TOOLS, "items_batchmod") || sub(EDIT_CATALOGUE, "edit_items")
            }
            Permission::DeleteItems => sub(TOOLS, "items_batchdel"),
            Permission::Budgets => sub(ACQUISITION, "period_manage"),
            Permission::Funds => sub(ACQUISITION, "budget_manage"),
            Permission::AllFunds => sub(ACQUISITION, "budget_manage_all"),
            Permission::Orders => sub(ACQUISITION, "order_manage"),
            Permission::AllOrders => sub(ACQUISITION, "order_manage_all"),
            Permission::Invoices => sub(ACQUISITION, "edit_invoices"),
            Permission::ReopenInvoices => sub(ACQUISITION, "reopen_closed_invoices"),
            Permission::MergeInvoices => sub(ACQUISITION, "merge_invoices"),
            Permission::DeleteInvoices => sub(ACQUISITION, "delete_invoices"),
            // docs/specs/acquisitions/late-orders.md, item 15.
            // Who receives orders receives gifts, which Koha orders at price zero
            // (docs/specs/acquisitions/gifts.md, item 13).
            Permission::ReceiveOrders | Permission::Gifts => sub(ACQUISITION, "order_receive"),
            Permission::DeleteBaskets => sub(ACQUISITION, "delete_baskets"),
            Permission::BasketGroups => sub(ACQUISITION, "group_manage"),
            // Koha deletes a record, and merges two, with the permission that edits them
            // (record-bin.md, item 17; record-merge.md, item 18).
            Permission::Cataloguing | Permission::DeleteRecords | Permission::MergeRecords => {
                sub(EDIT_CATALOGUE, "edit_catalogue")
            }
            // Koha purges on the server, with no permission of its own (record-bin.md, item
            // 44): only who may do everything there may do it here.
            Permission::PurgeBin => flags & (1 << SUPERLIBRARIAN) != 0,
            // Koha: `offline_circ/process_koc.pl`, for the offline operations.
            Permission::OperateDesk
            | Permission::CirculationBackOffice
            | Permission::ArticleCopies
            | Permission::OfflineOperations => desk(),
            // Whoever has `edit_catalogue` does the same with cataloguing (desk-record.md,
            // item 11).
            Permission::FastCataloging => sub(EDIT_CATALOGUE, "fast_cataloging"),
            Permission::ManageRestrictions => sub(CIRCULATE, "manage_restrictions"),
            // In Koha, circulation confirms what the block matrix now sends to an exception;
            // the two permissions of its own go past a suspension and a renewal limit
            // (docs/specs/circulation/desk-exceptions.md, item 2).
            Permission::DeskException => {
                desk() || sub(CIRCULATE, "force_checkout") || sub(CIRCULATE, "override_renewals")
            }
            // Koha gives it to every desk account while `SpecifyDueDate` is on
            // (staff-profiles.md, item 41).
            Permission::ChooseDueDate => chooses_due_date && desk(),
            Permission::ManageRecalls => sub(RECALLS, "manage_recalls"),
            Permission::ManageBookings => sub(CIRCULATE, "manage_bookings"),
            Permission::Holds => sub(RESERVE_FOR_OTHERS, "place_holds"),
            Permission::ReorderHolds => sub(RESERVE_FOR_OTHERS, "modify_holds_priority"),
            Permission::ReceivePayments => account("remaining_permissions"),
            Permission::WriteOff => account("writeoff"),
            Permission::ManualCharges => account("manual_invoice") && account("manual_credit"),
            // The account page asks its own two permissions besides the action's.
            Permission::Discount => account("discount") && account("remaining_permissions"),
            // Koha: `pos/register.pl`, where whoever counts one register counts them all.
            Permission::CashSessions | Permission::CloseCashOfOthers => {
                sub(CASH_MANAGEMENT, "cashup")
            }
            // Koha: `admin/cash_registers.pl`.
            Permission::CashRegisters => sub(PARAMETERS, "manage_cash_registers"),
            Permission::EdiConnections | Permission::EdiMessages => sub(ACQUISITION, "edi_manage"),
            Permission::RotationPlans => sub(STOCK_ROTATION, "manage_rotas"),
            Permission::RotationItems => sub(STOCK_ROTATION, "manage_rota_items"),
            // Koha: `admin/debit_types.pl`, where a kind of charge is marked as sold.
            Permission::SaleArticles => sub(PARAMETERS, "manage_accounts"),
            Permission::RefundSales => sub(CASH_MANAGEMENT, "anonymous_refund"),
            // Koha: `course_reserves/*.pl`.
            Permission::CourseReserves => sub(COURSE_RESERVES, "manage_courses"),
            Permission::CourseItemsAdd => sub(COURSE_RESERVES, "add_reserves"),
            Permission::CourseItemsRemove => sub(COURSE_RESERVES, "delete_reserves"),
            // Koha: `ill/ill-requests.pl`; the partners are patrons there.
            Permission::InterlibraryPartners
            | Permission::InterlibraryView
            | Permission::InterlibraryRequests => module(INTERLIBRARY),
            // Koha: `erm/erm.pl` and `Koha/REST/V1/ERM/**`.
            Permission::OnlineCollectionView
            | Permission::OnlineAgreements
            | Permission::OnlinePackages => module(ELECTRONIC_RESOURCES),
            Permission::Refund => account("refund") && account("remaining_permissions"),
            Permission::SeePatrons => patrons("list_borrowers") || patrons("edit_borrowers"),
            Permission::SeeOtherBranchPatrons => sub(BORROWERS, ANY_LIBRARY),
            Permission::EditPatrons
            | Permission::IssueDischarges
            | Permission::ReverseDischarges => patrons("edit_borrowers"),
            Permission::MergePatrons => patrons("merge_borrowers"),
            Permission::AnonymizePatrons => {
                patrons("delete_borrowers") && sub(TOOLS, "delete_anonymize_patrons")
            }
            Permission::PatronPrivacy => {
                patrons("view_checkout_history") && patrons("view_holds_history")
            }
            // Koha has no such mark, so nobody had it there (patron-attributes.md, item 28).
            Permission::SensitivePatronData => false,
            Permission::ReportStudio | Permission::ReportSql => sub(REPORTS, "create_reports"),
            Permission::RunReports | Permission::ReportExport => sub(REPORTS, "execute_reports"),
            // Koha: `serials => 1` on `serials/subscription-frequencies.pl`.
            Permission::SerialSettings => module(SERIALS),
            Permission::CreateSubscriptions => sub(SERIALS, "create_subscription"),
            Permission::EditSubscriptions => sub(SERIALS, "edit_subscription"),
            Permission::DeleteSubscriptions => sub(SERIALS, "delete_subscription"),
            Permission::ReceiveIssues => sub(SERIALS, "receive_serials"),
            Permission::ClaimIssues => sub(SERIALS, "claim_serials"),
            // docs/specs/serials/renewal-and-expiry.md, item 21.
            Permission::RenewSubscriptions => sub(SERIALS, "renew_subscription"),
            Permission::CheckExpiry => sub(SERIALS, "check_expiration"),
            // docs/specs/serials/routing-lists.md, item 21.
            Permission::RoutingLists => sub(SERIALS, "routing"),
        })
        .collect()
}

/// Reads the staff into the plan (items 16 to 20).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, marks: &Marks, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut granted: BTreeMap<u64, BTreeSet<(u32, String)>> = BTreeMap::new();
    for row in rows(Table::UserPermissions) {
        let (Some(borrower), Some(bit), Some(code)) = (
            number(text(row, "borrowernumber").as_deref()),
            number(text(row, "module_bit").as_deref()).and_then(|bit| u32::try_from(bit).ok()),
            text(row, "code"),
        ) else {
            continue;
        };
        granted.entry(borrower).or_default().insert((bit, code));
    }
    let none = BTreeSet::new();
    let chooses_due_date =
        super::transfer_limits::preference(tables, "SpecifyDueDate").as_deref() == Some("1");
    let apart =
        super::transfer_limits::preference(tables, "IndependentBranches").as_deref() == Some("1");
    let mut accounts = Vec::new();
    for row in rows(Table::Borrowers) {
        let flags = number(text(row, "flags").as_deref()).unwrap_or(0);
        let borrower = number(text(row, "borrowernumber").as_deref());
        let sub = borrower.and_then(|borrower| granted.get(&borrower));
        if flags == 0 && sub.is_none() {
            continue;
        }
        let permissions = koha_permissions(flags, sub.unwrap_or(&none), chooses_due_date);
        let account = if permissions.contains(&Permission::StaffInterface) {
            match text(row, "userid") {
                None => Err(StaffLeftover::NoLogin),
                Some(login) if !valid_login(&login) => Err(StaffLeftover::InvalidLogin),
                Some(login) => Ok(KohaStaff {
                    login,
                    password_hash: text(row, "password").filter(|hash| is_koha_hash(hash)),
                    report_branch: (permissions.contains(&Permission::OperateDesk)
                        && runs_reports(flags, sub.unwrap_or(&none)))
                    .then(|| text(row, "branchcode"))
                    .flatten(),
                    only_branch: (apart && flags & (1 << SUPERLIBRARIAN) == 0)
                        .then(|| text(row, "branchcode"))
                        .flatten(),
                    permissions,
                    borrowernumber: borrower.unwrap_or(0),
                    locked: marks.locked(row),
                }),
            }
        } else {
            Err(StaffLeftover::NoStaffInterface)
        };
        match account {
            Ok(account) => accounts.push(account),
            Err(why) => *plan.staff_left.entry(why).or_default() += 1,
        }
    }
    accounts.sort_by(|a, b| a.login.cmp(&b.login));
    plan.staff_accounts = KohaStaffBatch {
        profiles: profiles(&accounts),
        accounts,
    };
}

/// Whether Koha let the account run saved reports (item 39).
///
/// Koha: `C4::Auth::haspermission` with `{ reports => 'execute_reports' }`.
fn runs_reports(flags: u64, granted: &BTreeSet<(u32, String)>) -> bool {
    flags & (1 << SUPERLIBRARIAN) != 0
        || flags & (1 << REPORTS) != 0
        || granted.contains(&(REPORTS, "execute_reports".to_owned()))
}

/// One profile per permission set, the most followed first, then by the permissions;
/// named `Koha 1`, `Koha 2` and so on (item 18).
fn profiles(accounts: &[KohaStaff]) -> Vec<(String, BTreeSet<Permission>)> {
    let mut counts: BTreeMap<&BTreeSet<Permission>, usize> = BTreeMap::new();
    for account in accounts {
        *counts.entry(&account.permissions).or_default() += 1;
    }
    let mut sets: Vec<_> = counts.into_iter().collect();
    sets.sort_by(|(a, many), (b, more)| more.cmp(many).then_with(|| a.cmp(b)));
    sets.into_iter()
        .enumerate()
        .map(|(position, (set, _))| (format!("Koha {}", position + 1), set.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn granted(pairs: &[(u32, &str)]) -> BTreeSet<(u32, String)> {
        pairs
            .iter()
            .map(|(bit, code)| (*bit, (*code).to_owned()))
            .collect()
    }

    #[test]
    fn a_superlibrarian_may_do_all_that_koha_has() {
        // Koha has no mark of sensitive data, and nobody sees it until somebody says so.
        let all = Permission::ALL.into_iter();
        assert_eq!(
            koha_permissions(1, &BTreeSet::new(), true),
            all.filter(|one| *one != Permission::SensitivePatronData)
                .collect()
        );
    }

    #[test]
    fn a_module_flag_grants_its_sub_permissions() {
        // catalogue (4) + circulate (2) + borrowers (16) + updatecharges (1024).
        let desk = koha_permissions(4 | 2 | 16 | 1024, &BTreeSet::new(), false);
        assert_eq!(
            desk,
            [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ManageRestrictions,
                Permission::ArticleCopies,
                Permission::CirculationBackOffice,
                Permission::DeskException,
                Permission::OfflineOperations,
                Permission::ManageBookings,
                Permission::SeePatrons,
                Permission::SeeOtherBranchPatrons,
                Permission::EditPatrons,
                Permission::MergePatrons,
                Permission::PatronPrivacy,
                Permission::IssueDischarges,
                Permission::ReverseDischarges,
                Permission::ReceivePayments,
                Permission::WriteOff,
                Permission::ManualCharges,
                Permission::Discount,
                Permission::Refund,
            ]
            .into()
        );
    }

    #[test]
    fn sub_permissions_grant_only_what_they_name() {
        let some = granted(&[
            (CIRCULATE, "circulate_remaining_permissions"),
            (RESERVE_FOR_OTHERS, "place_holds"),
            (UPDATE_CHARGES, "remaining_permissions"),
            (REPORTS, "execute_reports"),
            (EDIT_CATALOGUE, "delete_all_items"),
            (EDIT_CATALOGUE, "fast_cataloging"),
            (PARAMETERS, "manage_search_targets"),
        ]);
        // Edge case 11: fines need `borrowers.edit_borrowers` as well.
        assert_eq!(
            koha_permissions(4, &some, false),
            [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ArticleCopies,
                Permission::CirculationBackOffice,
                Permission::DeskException,
                Permission::OfflineOperations,
                Permission::Holds,
                Permission::RunReports,
                Permission::ReportExport,
                Permission::FastCataloging,
                Permission::CatalogServers,
            ]
            .into()
        );
    }

    /// Item 48: a permission over the work of several Koha pages needs each of them, and the
    /// irreversible ones never come with the everyday ones.
    #[test]
    fn a_permission_over_several_pages_needs_each_of_them() {
        let holds = |codes: &[(u32, &str)], permission: Permission| {
            koha_permissions(4, &granted(codes), false).contains(&permission)
        };
        let edit = (BORROWERS, "edit_borrowers");
        for irreversible in [Permission::MergePatrons, Permission::AnonymizePatrons] {
            assert!(!holds(&[edit], irreversible));
        }
        let deletes = (BORROWERS, "delete_borrowers");
        let cleans = (TOOLS, "delete_anonymize_patrons");
        assert!(!holds(&[deletes], Permission::AnonymizePatrons));
        assert!(!holds(&[cleans], Permission::AnonymizePatrons));
        assert!(holds(&[deletes, cleans], Permission::AnonymizePatrons));
        // Receiving a payment does not allow a write-off, nor the other way round.
        let receives = (UPDATE_CHARGES, "remaining_permissions");
        assert!(holds(&[edit, receives], Permission::ReceivePayments));
        assert!(!holds(&[edit, receives], Permission::WriteOff));
        // Listing patrons is enough to see them, and not to edit them.
        let lists = (BORROWERS, "list_borrowers");
        assert!(holds(&[lists], Permission::SeePatrons));
        assert!(!holds(&[lists], Permission::EditPatrons));
        // The circulation rules alone do not open the calendar and the transfer limits.
        assert!(!holds(
            &[(PARAMETERS, "manage_circ_rules")],
            Permission::CirculationPolicy
        ));
    }

    /// Koha's circulation confirmed what the block matrix sends to an exception, and its
    /// two permissions of their own go past a rule (desk-exceptions.md, item 2).
    #[test]
    fn the_desk_exception_comes_from_circulation_and_its_overrides() {
        for code in [
            "circulate_remaining_permissions",
            "force_checkout",
            "override_renewals",
        ] {
            let permissions = koha_permissions(4, &granted(&[(CIRCULATE, code)]), false);
            assert!(permissions.contains(&Permission::DeskException), "{code}");
        }
        let other = koha_permissions(4, &granted(&[(CIRCULATE, "manage_restrictions")]), false);
        assert!(!other.contains(&Permission::DeskException));
    }

    /// `SpecifyDueDate` on gives it with the desk; off, to nobody (staff-profiles.md,
    /// item 41).
    #[test]
    fn choosing_the_due_date_comes_from_the_preference_and_the_desk() {
        let desk = granted(&[(CIRCULATE, "circulate_remaining_permissions")]);
        let chooses = |flags, granted: &BTreeSet<_>, preference| {
            koha_permissions(flags, granted, preference).contains(&Permission::ChooseDueDate)
        };
        assert!(chooses(4, &desk, true));
        assert!(!chooses(4, &desk, false));
        assert!(!chooses(4, &BTreeSet::new(), true));
        assert!(!chooses(1, &BTreeSet::new(), false));
    }

    #[test]
    fn staff_accounts_need_permissions_and_staffaccess() {
        let permissions = 4 | (1 << PERMISSIONS);
        assert!(
            !koha_permissions(permissions, &BTreeSet::new(), false)
                .contains(&Permission::StaffAccounts)
        );
        let both = permissions | (1 << STAFF_ACCESS);
        assert!(
            koha_permissions(both, &BTreeSet::new(), false).contains(&Permission::StaffAccounts)
        );
    }

    #[test]
    fn profiles_go_by_how_many_follow_them() {
        let account = |login: &str, permissions: &[Permission]| KohaStaff {
            login: login.to_owned(),
            password_hash: None,
            permissions: permissions.iter().copied().collect(),
            borrowernumber: 0,
            report_branch: None,
            only_branch: None,
            locked: false,
        };
        let desk = [Permission::StaffInterface, Permission::OperateDesk];
        let all = Permission::ALL;
        let named = profiles(&[account("a", &all), account("b", &desk), account("c", &desk)]);
        assert_eq!(
            named,
            vec![
                ("Koha 1".to_owned(), desk.into()),
                ("Koha 2".to_owned(), all.into()),
            ]
        );
    }
}
