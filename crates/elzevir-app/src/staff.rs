// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff accounts, passwords and permissions (initial RBAC).
//!
//! Passwords are hashed with Argon2id. Login answers the same way, and takes about the
//! same time, whether the login is unknown or the password is wrong.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::LazyLock;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};

/// Internal identifier of a staff account.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct StaffId(pub i64);

/// What a staff member may do. Starts small; grows with each module.
///
/// Koha: `userflags` and `permissions` tables; mapping them is part of the migrator.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// May log in to the staff interface at all.
    StaffInterface,
    /// May talk with the assistant, which sends the conversation to the library's AI
    /// provider (docs/specs/interface/assistant.md, section 5.1).
    Assistant,
    /// May operate the installation: the Koha switch report, previous copies and the
    /// memory report (docs/specs/operations/staff-profiles.md, item 41).
    ///
    /// Koha: the `parameters.parameters_remaining_permissions` permission.
    // Commands logged before the split name the broad permission, which it covered.
    #[serde(alias = "administration")]
    System,
    /// May see what the server does by itself and run a task now
    /// (docs/specs/operations/tasks.md, item 20).
    ///
    /// Koha: the `parameters.manage_background_jobs` permission.
    Tasks,
    /// May change the library's circulation policy: the rules that move no money, the
    /// calendar, the transfer limits and the choices of the loan and holds groups
    /// (item 41).
    ///
    /// Koha: the `parameters.manage_circ_rules` and `tools.edit_calendar` permissions.
    CirculationPolicy,
    /// May change what the library charges and what blocks a patron: the rules of fines,
    /// fees and suspensions, the choices of money and patron blocks, and the reasons for a
    /// desk exception (item 41).
    ///
    /// Koha: the `parameters.manage_circ_rules` permission.
    MoneyPolicy,
    /// May change the privacy choices, such as how long a service in progress lasts
    /// without activity (item 41).
    ///
    /// Koha: the `parameters.manage_sysprefs` permission.
    PrivacyPolicy,
    /// May change the notices' texts and when they go out (item 41).
    ///
    /// Koha: the `tools.edit_notices` and `edit_notice_status_triggers` permissions.
    NoticesPolicy,
    /// May change the settings of cataloguing work: the automatic barcode, the call number
    /// profiles and the author tables (item 41).
    ///
    /// Koha: the `parameters.manage_sysprefs` and `manage_classifications` permissions.
    CatalogPolicy,
    /// May keep the list of servers records are copied from
    /// (docs/specs/catalog/copy-cataloging.md, item 4).
    ///
    /// Koha: the `parameters.manage_search_targets` permission.
    CatalogServers,
    /// May keep the self-check terminals (docs/specs/circulation/sip2.md, item 37).
    ///
    /// Koha: the `sip2` permission.
    SelfCheckTerminals,
    /// May change how the portal looks and the public noticeboard (item 41).
    ///
    /// Koha: the `parameters.manage_sysprefs` permission.
    OpacAppearance,
    /// Writes the library's own style and HTML for the public pages
    /// (docs/specs/interface/library-style.md, item 12).
    ///
    /// Koha: `parameters.manage_sysprefs` (`OPACUserCSS`).
    OpacStyle,
    /// May add and edit records and Items.
    ///
    /// Koha: the `editcatalogue` permission.
    Cataloguing,
    /// May create a minimal record at the desk, for a book of the library that nobody has
    /// cataloged (docs/specs/circulation/desk-record.md, item 11).
    ///
    /// Koha: the `editcatalogue.fast_cataloging` permission.
    FastCataloging,
    /// May operate the desk: open a patron's record there, lend, renew, take Items back,
    /// mark printed notices and reveal the full ID number
    /// (docs/specs/operations/staff-profiles.md, item 41); holds and payments need
    /// [`Self::Holds`] and [`Self::ReceivePayments`] as well.
    ///
    /// Koha: the `circulate.circulate_remaining_permissions` permission.
    // Commands logged before the split name the broad permission, which it covered.
    #[serde(alias = "circulation")]
    OperateDesk,
    /// May lift a patron's suspension (item 41).
    ///
    /// Koha: the `circulate.manage_restrictions` permission.
    ManageRestrictions,
    /// May do the back office of circulation: send and receive transfers, set an Item
    /// aside for its hold, mark Item statuses, and keep the lists of statuses and of hold
    /// cancellation reasons (item 41).
    ///
    /// Koha: the `circulate.circulate_remaining_permissions` permission.
    CirculationBackOffice,
    /// May go past a situation that the block matrix sends to an exception, with a reason
    /// (docs/specs/circulation/desk-exceptions.md, item 1).
    ///
    /// Koha: the `circulate.force_checkout` and `circulate.override_renewals` permissions,
    /// and `circulate` for the preferences the matrix gathers.
    DeskException,
    /// May send what a desk did without the server, and decide the lines that wait
    /// (docs/specs/circulation/offline.md, item 28).
    ///
    /// Koha: the `circulate.circulate_remaining_permissions` permission.
    OfflineOperations,
    /// May ask for a loan to be returned sooner, for a hold that waits, and take the request
    /// back (docs/specs/circulation/recall.md, item 24).
    ///
    /// Koha: the `recalls.manage_recalls` permission.
    ManageRecalls,
    /// May keep Items for patrons between two days, change and cancel the bookings
    /// (docs/specs/circulation/bookings.md, item 21).
    ///
    /// Koha: the `circulate.manage_bookings` permission.
    ManageBookings,
    /// May lend with a due date other than the loan period's
    /// (docs/specs/circulation/checkout.md, item 36); past the loan period it also needs
    /// [`Self::DeskException`].
    ///
    /// Koha: none; the `SpecifyDueDate` preference gives it to every desk account.
    ChooseDueDate,
    /// May find patrons and open their records outside the desk
    /// (docs/specs/operations/staff-profiles.md, item 41).
    ///
    /// Koha: the `borrowers.list_borrowers` permission.
    SeePatrons,
    /// May see the patrons whose home branch is outside the branches where the account
    /// works; an account that works at every branch sees every patron without it
    /// (staff-profiles.md, item 42b). It opens nothing by itself.
    ///
    /// Koha: the `borrowers.view_borrower_infos_from_any_libraries` permission.
    SeeOtherBranchPatrons,
    /// May register and edit patrons, their categories and additional fields, guarantors,
    /// the spreadsheet import, enrolment renewal, card batches and the requests waiting for
    /// staff (item 41).
    ///
    /// Koha: the `borrowers.edit_borrowers` permission.
    // Commands logged before the split name the broad permission, which it covered.
    #[serde(alias = "patrons")]
    EditPatrons,
    /// May merge two patron records, which cannot be undone (item 41).
    ///
    /// Koha: the `borrowers.merge_borrowers` permission.
    MergePatrons,
    /// May anonymize a patron, apply the retention times and delete a record made by
    /// mistake, which cannot be undone (item 41).
    ///
    /// Koha: the `borrowers.delete_borrowers` and `tools.delete_anonymize_patrons`
    /// permissions.
    AnonymizePatrons,
    /// May export a patron's data, see a consented reading history and see who opened the
    /// record (item 41).
    ///
    /// Koha: the `borrowers.view_checkout_history` and `view_holds_history` permissions.
    PatronPrivacy,
    /// May see and change what patrons have in the fields the library marked as sensitive
    /// data, each time on the record of accesses
    /// (docs/specs/circulation/patron-attributes.md, item 28). No one has it until somebody
    /// gives it, and Koha has none such.
    SensitivePatronData,
    /// May run the reports of the institution, without writing any (docs/specs/operations/
    /// reports.md, "Running apart from creating"). The Studio runs them as well.
    ///
    /// Koha: the `reports.execute_reports` permission.
    RunReports,
    /// May design and preview reports on the institution-wide inventory projection.
    ReportStudio,
    /// May enter analytical SQL in the inventory studio.
    ReportSql,
    /// May download inventory preview rows.
    ReportExport,
    /// May place and cancel holds for patrons at the desk.
    ///
    /// Koha: the `reserveforothers` permission.
    Holds,
    /// May move a hold in the queue of its title, with a reason
    /// (docs/specs/circulation/holds.md, item 55).
    ///
    /// Koha: the `reserveforothers.modify_holds_priority` permission.
    ReorderHolds,
    /// May issue the statement that a patron owes nothing
    /// (docs/specs/circulation/discharge.md, item 10).
    ///
    /// Koha: the `borrowers.edit_borrowers` permission.
    IssueDischarges,
    /// May reverse such a statement (docs/specs/circulation/discharge.md, item 17).
    ///
    /// Koha: the `borrowers.edit_borrowers` permission, which lifts the restriction.
    ReverseDischarges,
    /// May receive a payment, and settle a debt by replacement or compensation
    /// (docs/specs/operations/staff-profiles.md, item 41).
    ///
    /// Koha: the `updatecharges.remaining_permissions` permission.
    #[serde(alias = "fines")]
    ReceivePayments,
    /// May write off a debt and void a credit (item 41).
    ///
    /// Koha: the `updatecharges.writeoff` permission.
    WriteOff,
    /// May post a manual charge or a manual credit (item 41; account.md, item 38).
    ///
    /// Koha: the `updatecharges.manual_invoice` and `manual_credit` permissions.
    ManualCharges,
    /// May take a discount off a charge (item 41; account.md, item 45).
    ///
    /// Koha: the `updatecharges.discount` permission.
    Discount,
    /// May give back what was paid of a charge (item 41; account.md, item 46).
    ///
    /// Koha: the `updatecharges.refund` permission, whose page pays the money out too.
    Refund,
    /// May open a cash register, put money in and take it out, and count it
    /// (docs/specs/circulation/cash-register.md, item 32).
    ///
    /// Koha: the `cash_management.cashup` permission.
    CashSessions,
    /// May close a cash session that somebody else opened, and give the reason of a
    /// difference larger than one person closes alone (items 32 and 33 there).
    ///
    /// Koha: the `cash_management.cashup` permission.
    CloseCashOfOthers,
    /// May keep the list of cash registers (item 37 there).
    ///
    /// Koha: the `parameters.manage_cash_registers` permission.
    CashRegisters,
    /// May keep the rotations of Items among branches
    /// (docs/specs/circulation/rotation.md, item 16).
    ///
    /// Koha: the `stockrotation.manage_rotas` permission.
    RotationPlans,
    /// May add Items to a rotation, take them out and keep them longer (the same item).
    ///
    /// Koha: the `stockrotation.manage_rota_items` permission.
    RotationItems,
    /// May handle the copies of articles from our own shelves
    /// (docs/specs/circulation/article-copies.md, item 22).
    ///
    /// Koha: the `circulate.circulate_remaining_permissions` permission.
    ArticleCopies,
    /// May keep the articles the library sells (docs/specs/circulation/sales.md, item 4).
    ///
    /// Koha: the `parameters.manage_accounts` permission.
    SaleArticles,
    /// May give money back of a sale (item 17 there).
    ///
    /// Koha: the `cash_management.anonymous_refund` permission.
    RefundSales,
    /// May keep the courses and the periods they are given in
    /// (docs/specs/circulation/course-reserves.md, item 20).
    ///
    /// Koha: the `coursereserves.manage_courses` permission.
    CourseReserves,
    /// May set an Item aside for a course, and change what the course says about it.
    ///
    /// Koha: the `coursereserves.add_reserves` permission.
    CourseItemsAdd,
    /// May take an Item out of a course.
    ///
    /// Koha: the `coursereserves.delete_reserves` permission.
    CourseItemsRemove,
    /// May keep the libraries books are exchanged with
    /// (docs/specs/circulation/interlibrary-loan.md, item 11).
    ///
    /// Koha: the `ill` permission, which covers the whole module.
    InterlibraryPartners,
    /// Sees the requests made to and by other libraries
    /// (docs/specs/circulation/interlibrary-loan.md, item 26).
    InterlibraryView,
    /// Handles those requests.
    InterlibraryRequests,
    /// Decides about the works authors send to the repository
    /// (docs/specs/repository/academic-output.md, item 23).
    RepositoryReview,
    /// Sees the platforms and the packages the library subscribes to
    /// (docs/specs/acquisitions/electronic-resources.md, item 3).
    ///
    /// Koha: the `erm` permission, which covers the whole module.
    OnlineCollectionView,
    /// Sees and changes the agreements about them, whose terms may be confidential.
    OnlineAgreements,
    /// Changes the platforms and the packages.
    OnlinePackages,
    /// May edit staff profiles and give them to staff accounts.
    ///
    /// Koha: the `permissions` and `staffaccess` permissions.
    StaffAccounts,
    /// May write the news and pages of the OPAC and the staff interface.
    ///
    /// Koha: the `tools.edit_additional_contents` permission.
    NewsAndPages,
    /// May edit the serial frequencies and numbering patterns
    /// (docs/specs/serials/frequencies-and-patterns.md, item 19).
    ///
    /// Koha: the whole `serials` module for frequencies, any of its sub-permissions for
    /// patterns.
    SerialSettings,
    /// May create serial subscriptions (docs/specs/serials/subscriptions.md, item 19).
    ///
    /// Koha: the `serials.create_subscription` permission.
    CreateSubscriptions,
    /// May edit serial subscriptions.
    ///
    /// Koha: the `serials.edit_subscription` permission.
    EditSubscriptions,
    /// May delete serial subscriptions.
    ///
    /// Koha: the `serials.delete_subscription` permission.
    DeleteSubscriptions,
    /// May receive a subscription's issues: change, add, delete and generate them
    /// (docs/specs/serials/receiving.md, item 21).
    ///
    /// Koha: the `serials.receive_serials` permission.
    ReceiveIssues,
    /// May claim late and missing issues from the vendor by e-mail
    /// (docs/specs/serials/late-issues.md, item 15).
    ///
    /// Koha: the `serials.claim_serials` permission.
    ClaimIssues,
    /// May renew serial subscriptions, one or several at once
    /// (docs/specs/serials/renewal-and-expiry.md, item 14).
    ///
    /// Koha: the `serials.renew_subscription` permission.
    RenewSubscriptions,
    /// May see the expiry worklist and the staff home's count of subscriptions that end
    /// soon (docs/specs/serials/renewal-and-expiry.md, item 14).
    ///
    /// Koha: the `serials.check_expiration` permission.
    CheckExpiry,
    /// May see, keep and print the routing lists of subscriptions, which name patrons
    /// (docs/specs/serials/routing-lists.md, item 6).
    ///
    /// Koha: the `serials.routing` permission.
    RoutingLists,
    /// May suggest a purchase for a patron, keep the reason lists and work through the
    /// suggestions (docs/specs/acquisitions/suggestions.md, item 23).
    ///
    /// Koha: the `suggestions` permission (`suggestions_create`, `suggestions_manage` and
    /// `suggestions_delete`).
    PurchaseSuggestions,
    /// May add, edit and delete the library's currencies and choose its own
    /// (docs/specs/acquisitions/budgets.md, item 6).
    ///
    /// Koha: the `acquisition.currencies_manage` permission.
    Currencies,
    /// May add, edit and delete vendors and their contacts
    /// (docs/specs/acquisitions/vendors.md, item 8).
    ///
    /// Koha: the `acquisition.vendors_manage` permission.
    Vendors,
    /// May add, edit and delete the vendors' contracts
    /// (docs/specs/acquisitions/vendors.md, item 22).
    ///
    /// Koha: the `acquisition.contracts_manage` permission.
    Contracts,
    /// May create, fill, publish and delete the library's lists in the OPAC
    /// (docs/specs/opac/lists.md, item 8).
    ///
    /// Koha: the `lists` permissions `edit_public_lists`, `delete_public_lists` and
    /// `edit_public_list_contents`, kept as one.
    PublicLists,
    /// May keep the sheets, printer adjustments, designs and images of labels and patron
    /// cards (docs/specs/catalog/labels.md, item 21).
    ///
    /// Koha: the `tools.label_creator` permission.
    LabelsAndCards,
    /// May change, in Item batches, the fields of Items the library chose for it, and nothing
    /// else of the catalog (docs/specs/catalog/item-batches.md, items 40 to 44).
    ///
    /// Koha: `tools.items_batchmod` and `editcatalogue.edit_items`, with their `_restricted`
    /// permissions.
    ChangeItemFields,
    /// May delete Items, one at a time or from a list
    /// (docs/specs/catalog/item-batches.md, item 22).
    ///
    /// Koha: the `tools.items_batchdel` permission.
    DeleteItems,
    /// May delete Instances, Works and Hubs, and bring back what is in the bin
    /// (docs/specs/catalog/record-bin.md, item 17).
    ///
    /// Koha: `editcatalogue.edit_catalogue`, which deletes a record, and
    /// `editcatalogue.records_restore`.
    DeleteRecords,
    /// May delete for good what is in the bin, which nobody can bring back
    /// (docs/specs/catalog/record-bin.md, item 44).
    ///
    /// Koha: no permission; `cleanup_database.pl --deleted-catalog` does it on the server.
    PurgeBin,
    /// May merge two records of the same resource into one, and undo a merge, whoever did it
    /// (docs/specs/catalog/record-merge.md, item 18).
    ///
    /// Koha: `editcatalogue.edit_catalogue`, which `cataloguing/merge.pl` asks for.
    MergeRecords,
    /// May add, edit, lock and delete budgets and close the year
    /// (docs/specs/acquisitions/budgets.md, item 15).
    ///
    /// Koha: the `acquisition.period_manage` permission.
    Budgets,
    /// May add, edit and delete the funds one may use (items 12 and 15).
    ///
    /// Koha: the `acquisition.budget_manage`, `budget_add_del` and `budget_modify`
    /// permissions.
    Funds,
    /// May use and edit every fund, whoever it names (item 12).
    ///
    /// Koha: the `acquisition.budget_manage_all` permission.
    AllFunds,
    /// May create baskets and manage the ones they created or are a user of
    /// (docs/specs/acquisitions/orders.md, item 4).
    ///
    /// Koha: the `acquisition.order_manage` permission.
    Orders,
    /// May manage every basket, whoever created it (item 4).
    ///
    /// Koha: the `acquisition.order_manage_all` permission.
    AllOrders,
    /// May create invoices, change them and their adjustments, and close them
    /// (docs/specs/acquisitions/receiving.md, item 2).
    ///
    /// Koha: the `acquisition.edit_invoices` permission.
    Invoices,
    /// May reopen a closed invoice, together with [`Self::Invoices`] (item 2).
    ///
    /// Koha: the `acquisition.reopen_closed_invoices` permission.
    ReopenInvoices,
    /// May merge invoices of one vendor (item 2).
    ///
    /// Koha: the `acquisition.merge_invoices` permission.
    MergeInvoices,
    /// May delete an invoice (item 2).
    ///
    /// Koha: the `acquisition.delete_invoices` permission.
    DeleteInvoices,
    /// May list late orders and claim them, and receive orders
    /// (docs/specs/acquisitions/late-orders.md, item 8).
    ///
    /// Koha: the `acquisition.order_receive` permission.
    ReceiveOrders,
    /// May delete a basket they manage, cancelling its lines (orders.md, item 7).
    ///
    /// Koha: the `acquisition.delete_baskets` permission.
    DeleteBaskets,
    /// May group closed baskets, and close, print, reopen and delete the groups
    /// (orders.md, item 9).
    ///
    /// Koha: the `acquisition.group_manage` permission.
    BasketGroups,
    /// May keep the donors and the material that comes without a purchase
    /// (docs/specs/acquisitions/gifts.md, item 13). Koha has none: a gift is an order there.
    Gifts,
}

impl Permission {
    /// Every permission, in the order the staff interface lists them.
    pub const ALL: [Self; 96] = [
        Self::StaffInterface,
        Self::Assistant,
        Self::System,
        Self::Tasks,
        Self::CirculationPolicy,
        Self::MoneyPolicy,
        Self::PrivacyPolicy,
        Self::NoticesPolicy,
        Self::CatalogPolicy,
        Self::CatalogServers,
        Self::SelfCheckTerminals,
        Self::OpacAppearance,
        Self::OpacStyle,
        Self::StaffAccounts,
        Self::NewsAndPages,
        Self::PurchaseSuggestions,
        Self::Currencies,
        Self::Vendors,
        Self::Contracts,
        Self::Budgets,
        Self::Funds,
        Self::AllFunds,
        Self::Orders,
        Self::AllOrders,
        Self::Invoices,
        Self::ReopenInvoices,
        Self::MergeInvoices,
        Self::DeleteInvoices,
        Self::ReceiveOrders,
        Self::DeleteBaskets,
        Self::BasketGroups,
        Self::Gifts,
        Self::Cataloguing,
        Self::FastCataloging,
        Self::PublicLists,
        Self::LabelsAndCards,
        Self::ChangeItemFields,
        Self::DeleteItems,
        Self::DeleteRecords,
        Self::PurgeBin,
        Self::MergeRecords,
        Self::OperateDesk,
        Self::DeskException,
        Self::OfflineOperations,
        Self::ManageRecalls,
        Self::ManageBookings,
        Self::ChooseDueDate,
        Self::ManageRestrictions,
        Self::CirculationBackOffice,
        Self::Holds,
        Self::ReorderHolds,
        Self::IssueDischarges,
        Self::ReverseDischarges,
        Self::ReceivePayments,
        Self::WriteOff,
        Self::ManualCharges,
        Self::Discount,
        Self::Refund,
        Self::CashSessions,
        Self::CloseCashOfOthers,
        Self::CashRegisters,
        Self::RotationPlans,
        Self::RotationItems,
        Self::ArticleCopies,
        Self::SaleArticles,
        Self::RefundSales,
        Self::CourseReserves,
        Self::CourseItemsAdd,
        Self::CourseItemsRemove,
        Self::InterlibraryPartners,
        Self::InterlibraryView,
        Self::InterlibraryRequests,
        Self::RepositoryReview,
        Self::OnlineCollectionView,
        Self::OnlineAgreements,
        Self::OnlinePackages,
        Self::SeePatrons,
        Self::SeeOtherBranchPatrons,
        Self::EditPatrons,
        Self::MergePatrons,
        Self::AnonymizePatrons,
        Self::PatronPrivacy,
        Self::SensitivePatronData,
        Self::RunReports,
        Self::ReportStudio,
        Self::ReportSql,
        Self::ReportExport,
        Self::SerialSettings,
        Self::CreateSubscriptions,
        Self::EditSubscriptions,
        Self::DeleteSubscriptions,
        Self::ReceiveIssues,
        Self::ClaimIssues,
        Self::RenewSubscriptions,
        Self::CheckExpiry,
        Self::RoutingLists,
    ];

    /// The permissions whose work cannot be taken back, or that go past the library's own
    /// limits: a person gives them knowingly, so the profiles page points out the ones a
    /// profile got without anyone's choice (docs/specs/operations/staff-profiles.md,
    /// item 44).
    pub const GIVEN_KNOWINGLY: [Self; 3] = [
        Self::MergePatrons,
        Self::AnonymizePatrons,
        Self::DeskException,
    ];

    /// Stable name used in storage.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StaffInterface => "staff_interface",
            Self::Assistant => "assistant",
            Self::System => "system",
            Self::Tasks => "tasks",
            Self::CirculationPolicy => "circulation_policy",
            Self::MoneyPolicy => "money_policy",
            Self::PrivacyPolicy => "privacy_policy",
            Self::NoticesPolicy => "notices_policy",
            Self::CatalogPolicy => "catalog_policy",
            Self::CatalogServers => "catalog_servers",
            Self::SelfCheckTerminals => "self_check_terminals",
            Self::OpacAppearance => "opac_appearance",
            Self::OpacStyle => "opac_style",
            Self::Cataloguing => "cataloguing",
            Self::FastCataloging => "fast_cataloging",
            Self::OperateDesk => "operate_desk",
            Self::ManageRestrictions => "manage_restrictions",
            Self::CirculationBackOffice => "circulation_back_office",
            Self::DeskException => "desk_exception",
            Self::OfflineOperations => "offline_operations",
            Self::ManageRecalls => "manage_recalls",
            Self::ManageBookings => "manage_bookings",
            Self::ChooseDueDate => "choose_due_date",
            Self::SeePatrons => "see_patrons",
            Self::SeeOtherBranchPatrons => "see_other_branch_patrons",
            Self::EditPatrons => "edit_patrons",
            Self::MergePatrons => "merge_patrons",
            Self::AnonymizePatrons => "anonymize_patrons",
            Self::PatronPrivacy => "patron_privacy",
            Self::SensitivePatronData => "sensitive_patron_data",
            Self::RunReports => "run_reports",
            Self::ReportStudio => "report_studio",
            Self::ReportSql => "report_sql",
            Self::ReportExport => "report_export",
            Self::Holds => "holds",
            Self::ReorderHolds => "reorder_holds",
            Self::IssueDischarges => "issue_discharges",
            Self::ReverseDischarges => "reverse_discharges",
            Self::ReceivePayments => "receive_payments",
            Self::WriteOff => "write_off",
            Self::ManualCharges => "manual_charges",
            Self::Discount => "discount",
            Self::Refund => "refund",
            Self::CashSessions => "cash_sessions",
            Self::CloseCashOfOthers => "close_cash_of_others",
            Self::CashRegisters => "cash_registers",
            Self::RotationPlans => "rotation_plans",
            Self::RotationItems => "rotation_items",
            Self::ArticleCopies => "article_copies",
            Self::SaleArticles => "sale_articles",
            Self::RefundSales => "refund_sales",
            Self::CourseReserves => "course_reserves",
            Self::CourseItemsAdd => "course_items_add",
            Self::CourseItemsRemove => "course_items_remove",
            Self::InterlibraryPartners => "interlibrary_partners",
            Self::InterlibraryView => "interlibrary_view",
            Self::InterlibraryRequests => "interlibrary_requests",
            Self::RepositoryReview => "repository_review",
            Self::OnlineCollectionView => "online_collection_view",
            Self::OnlineAgreements => "online_agreements",
            Self::OnlinePackages => "online_packages",
            Self::StaffAccounts => "staff_accounts",
            Self::NewsAndPages => "news_and_pages",
            Self::SerialSettings => "serial_settings",
            Self::CreateSubscriptions => "create_subscriptions",
            Self::EditSubscriptions => "edit_subscriptions",
            Self::DeleteSubscriptions => "delete_subscriptions",
            Self::ReceiveIssues => "receive_issues",
            Self::ClaimIssues => "claim_issues",
            Self::RenewSubscriptions => "renew_subscriptions",
            Self::CheckExpiry => "check_expiry",
            Self::RoutingLists => "routing_lists",
            Self::PurchaseSuggestions => "purchase_suggestions",
            Self::Currencies => "currencies",
            Self::Vendors => "vendors",
            Self::Contracts => "contracts",
            Self::PublicLists => "public_lists",
            Self::LabelsAndCards => "labels_and_cards",
            Self::ChangeItemFields => "change_item_fields",
            Self::DeleteItems => "delete_items",
            Self::DeleteRecords => "delete_records",
            Self::PurgeBin => "purge_bin",
            Self::MergeRecords => "merge_records",
            Self::Budgets => "budgets",
            Self::Funds => "funds",
            Self::AllFunds => "all_funds",
            Self::Orders => "orders",
            Self::AllOrders => "all_orders",
            Self::Invoices => "invoices",
            Self::ReopenInvoices => "reopen_invoices",
            Self::MergeInvoices => "merge_invoices",
            Self::DeleteInvoices => "delete_invoices",
            Self::ReceiveOrders => "receive",
            Self::DeleteBaskets => "delete_baskets",
            Self::BasketGroups => "basket_groups",
            Self::Gifts => "gifts",
        }
    }

    /// Parses a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "staff_interface" => Some(Self::StaffInterface),
            "assistant" => Some(Self::Assistant),
            "system" => Some(Self::System),
            "tasks" => Some(Self::Tasks),
            "circulation_policy" => Some(Self::CirculationPolicy),
            "money_policy" => Some(Self::MoneyPolicy),
            "privacy_policy" => Some(Self::PrivacyPolicy),
            "notices_policy" => Some(Self::NoticesPolicy),
            "catalog_policy" => Some(Self::CatalogPolicy),
            "catalog_servers" => Some(Self::CatalogServers),
            "self_check_terminals" => Some(Self::SelfCheckTerminals),
            "opac_appearance" => Some(Self::OpacAppearance),
            "opac_style" => Some(Self::OpacStyle),
            "cataloguing" => Some(Self::Cataloguing),
            "fast_cataloging" => Some(Self::FastCataloging),
            "operate_desk" => Some(Self::OperateDesk),
            "manage_restrictions" => Some(Self::ManageRestrictions),
            "circulation_back_office" => Some(Self::CirculationBackOffice),
            "desk_exception" => Some(Self::DeskException),
            "offline_operations" => Some(Self::OfflineOperations),
            "manage_recalls" => Some(Self::ManageRecalls),
            "manage_bookings" => Some(Self::ManageBookings),
            "choose_due_date" => Some(Self::ChooseDueDate),
            "see_patrons" => Some(Self::SeePatrons),
            "see_other_branch_patrons" => Some(Self::SeeOtherBranchPatrons),
            "edit_patrons" => Some(Self::EditPatrons),
            "merge_patrons" => Some(Self::MergePatrons),
            "anonymize_patrons" => Some(Self::AnonymizePatrons),
            "patron_privacy" => Some(Self::PatronPrivacy),
            "sensitive_patron_data" => Some(Self::SensitivePatronData),
            "run_reports" => Some(Self::RunReports),
            "report_studio" => Some(Self::ReportStudio),
            "report_sql" => Some(Self::ReportSql),
            "report_export" => Some(Self::ReportExport),
            "holds" => Some(Self::Holds),
            "reorder_holds" => Some(Self::ReorderHolds),
            "issue_discharges" => Some(Self::IssueDischarges),
            "reverse_discharges" => Some(Self::ReverseDischarges),
            "receive_payments" => Some(Self::ReceivePayments),
            "write_off" => Some(Self::WriteOff),
            "manual_charges" => Some(Self::ManualCharges),
            "discount" => Some(Self::Discount),
            "refund" => Some(Self::Refund),
            "cash_sessions" => Some(Self::CashSessions),
            "close_cash_of_others" => Some(Self::CloseCashOfOthers),
            "cash_registers" => Some(Self::CashRegisters),
            "rotation_plans" => Some(Self::RotationPlans),
            "rotation_items" => Some(Self::RotationItems),
            "article_copies" => Some(Self::ArticleCopies),
            "sale_articles" => Some(Self::SaleArticles),
            "refund_sales" => Some(Self::RefundSales),
            "course_reserves" => Some(Self::CourseReserves),
            "course_items_add" => Some(Self::CourseItemsAdd),
            "course_items_remove" => Some(Self::CourseItemsRemove),
            "interlibrary_partners" => Some(Self::InterlibraryPartners),
            "interlibrary_view" => Some(Self::InterlibraryView),
            "interlibrary_requests" => Some(Self::InterlibraryRequests),
            "repository_review" => Some(Self::RepositoryReview),
            "online_collection_view" => Some(Self::OnlineCollectionView),
            "online_agreements" => Some(Self::OnlineAgreements),
            "online_packages" => Some(Self::OnlinePackages),
            "staff_accounts" => Some(Self::StaffAccounts),
            "news_and_pages" => Some(Self::NewsAndPages),
            "serial_settings" => Some(Self::SerialSettings),
            "create_subscriptions" => Some(Self::CreateSubscriptions),
            "edit_subscriptions" => Some(Self::EditSubscriptions),
            "delete_subscriptions" => Some(Self::DeleteSubscriptions),
            "receive_issues" => Some(Self::ReceiveIssues),
            "claim_issues" => Some(Self::ClaimIssues),
            "renew_subscriptions" => Some(Self::RenewSubscriptions),
            "check_expiry" => Some(Self::CheckExpiry),
            "routing_lists" => Some(Self::RoutingLists),
            "purchase_suggestions" => Some(Self::PurchaseSuggestions),
            "currencies" => Some(Self::Currencies),
            "vendors" => Some(Self::Vendors),
            "contracts" => Some(Self::Contracts),
            "public_lists" => Some(Self::PublicLists),
            "labels_and_cards" => Some(Self::LabelsAndCards),
            "change_item_fields" => Some(Self::ChangeItemFields),
            "delete_items" => Some(Self::DeleteItems),
            "delete_records" => Some(Self::DeleteRecords),
            "purge_bin" => Some(Self::PurgeBin),
            "merge_records" => Some(Self::MergeRecords),
            "budgets" => Some(Self::Budgets),
            "funds" => Some(Self::Funds),
            "all_funds" => Some(Self::AllFunds),
            "orders" => Some(Self::Orders),
            "all_orders" => Some(Self::AllOrders),
            "invoices" => Some(Self::Invoices),
            "reopen_invoices" => Some(Self::ReopenInvoices),
            "merge_invoices" => Some(Self::MergeInvoices),
            "delete_invoices" => Some(Self::DeleteInvoices),
            "receive" => Some(Self::ReceiveOrders),
            "delete_baskets" => Some(Self::DeleteBaskets),
            "basket_groups" => Some(Self::BasketGroups),
            "gifts" => Some(Self::Gifts),
            _ => None,
        }
    }

    /// The permissions split out of this one in task 8.1b (news and pages in 9.1a, serial
    /// settings in 10.1, purchase suggestions in 11.1a, subscriptions in 10.2c, currencies in
    /// 11.3a, budgets and funds in 11.3b, receiving issues in 10.3b, vendors in 10.4a, library
    /// lists in 9.8a, labels and cards in 9.14a, deleting Items in 9.6b1, renewing and
    /// checking the expiry of subscriptions in 10.6b1, routing lists in 10.7b1, receiving orders
    /// in 11.6a1, deleting baskets in 11.4a4, basket groups in 11.4a6, the desk exception in
    /// W1-8c, the parts of the circulation, fines, patrons and administration permissions in
    /// W2-06, deleting records in W3-02, and manual charges, discounts and refunds in W2-12), and the assistant, which came with no work of
    /// before. The command line still gives them along with it, as migrations 91, 108, 117, 120, 133, 139,
    /// 142, 144, 152, 155, 156, 164, 182, 192, 200, 203, 210, 225 and the split's did
    /// for the accounts of their time
    /// (docs/specs/operations/staff-profiles.md, items 10 and 43).
    #[must_use]
    pub const fn split_out(self) -> &'static [Self] {
        match self {
            Self::OperateDesk => &[
                Self::Holds,
                Self::ReorderHolds,
                Self::ReceivePayments,
                Self::WriteOff,
                Self::ManualCharges,
                Self::Discount,
                Self::Refund,
                Self::CashSessions,
                Self::DeskException,
                Self::OfflineOperations,
                Self::ManageRecalls,
                Self::ManageBookings,
                Self::ChooseDueDate,
                Self::ManageRestrictions,
                Self::CirculationBackOffice,
                Self::CourseReserves,
                Self::CourseItemsAdd,
                Self::CourseItemsRemove,
                Self::InterlibraryPartners,
                Self::InterlibraryView,
                Self::InterlibraryRequests,
                Self::ArticleCopies,
            ],
            Self::EditPatrons => &[
                Self::SeePatrons,
                Self::SeeOtherBranchPatrons,
                Self::MergePatrons,
                Self::AnonymizePatrons,
                Self::PatronPrivacy,
                Self::IssueDischarges,
                Self::ReverseDischarges,
            ],
            Self::Cataloguing => &[
                Self::PublicLists,
                Self::LabelsAndCards,
                Self::DeleteItems,
                Self::DeleteRecords,
            ],
            Self::System => &[
                Self::Tasks,
                Self::Assistant,
                Self::CirculationPolicy,
                Self::MoneyPolicy,
                Self::CloseCashOfOthers,
                Self::CashRegisters,
                Self::RotationPlans,
                Self::RotationItems,
                Self::SaleArticles,
                Self::RefundSales,
                Self::PrivacyPolicy,
                Self::NoticesPolicy,
                Self::CatalogPolicy,
                Self::CatalogServers,
                Self::SelfCheckTerminals,
                Self::OpacAppearance,
                Self::OpacStyle,
                Self::StaffAccounts,
                Self::NewsAndPages,
                Self::SerialSettings,
                Self::PurchaseSuggestions,
                Self::CreateSubscriptions,
                Self::EditSubscriptions,
                Self::DeleteSubscriptions,
                Self::ReceiveIssues,
                Self::ClaimIssues,
                Self::RenewSubscriptions,
                Self::CheckExpiry,
                Self::RoutingLists,
                Self::Currencies,
                Self::Vendors,
                Self::Contracts,
                Self::Budgets,
                Self::Funds,
                Self::AllFunds,
                Self::Orders,
                Self::AllOrders,
                Self::Invoices,
                Self::ReopenInvoices,
                Self::MergeInvoices,
                Self::DeleteInvoices,
                Self::ReceiveOrders,
                Self::DeleteBaskets,
                Self::BasketGroups,
                Self::Gifts,
                Self::OnlineCollectionView,
                Self::OnlineAgreements,
                Self::OnlinePackages,
            ],
            _ => &[],
        }
    }
}

/// `permissions` with those split out of them (see [`Permission::split_out`]), for the
/// accounts the command line makes.
#[must_use]
pub fn with_split_out(permissions: BTreeSet<Permission>) -> BTreeSet<Permission> {
    let split = permissions
        .iter()
        .flat_map(|permission| permission.split_out())
        .copied()
        .collect::<Vec<_>>();
    permissions.into_iter().chain(split).collect()
}

/// A stored staff account.
#[derive(Clone, PartialEq, Eq)]
pub struct StaffAccount {
    /// Internal id.
    pub id: StaffId,
    /// Login name, unique per institution.
    pub login: String,
    /// Argon2id hash in PHC string format.
    pub password_hash: String,
    /// Granted permissions.
    pub permissions: BTreeSet<Permission>,
    /// Whether it may log in; a disabled account keeps its history and permissions
    /// (docs/specs/operations/staff-profiles.md, item 14).
    pub active: bool,
}

impl StaffAccount {
    /// The identity of this account, already proven, when the library lets it in: it is
    /// enabled and holds the staff interface. The same for every way of proving it
    /// (docs/specs/operations/identity.md, item 4).
    ///
    /// # Errors
    ///
    /// [`LoginRefused::Disabled`] or [`LoginRefused::NotStaff`], in this order.
    pub fn admitted(self) -> Result<StaffIdentity, LoginRefused> {
        if !self.active {
            return Err(LoginRefused::Disabled);
        }
        if !self.permissions.contains(&Permission::StaffInterface) {
            return Err(LoginRefused::NotStaff);
        }
        Ok(StaffIdentity {
            id: self.id,
            login: self.login,
            permissions: self.permissions,
        })
    }
}

impl fmt::Debug for StaffAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StaffAccount")
            .field("id", &self.id)
            .field("login", &self.login)
            .field("permissions", &self.permissions)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

/// Port: where staff accounts are looked up.
pub trait StaffDirectory: Send + Sync {
    /// The account with this login, if any.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError>;
}

/// A staff sign-in refused for its login or password, as the audit log keeps it
/// (docs/specs/operations/staff-profiles.md, item 25).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SignInRefused {
    /// The account, when the typed login names one. The typed login itself is never
    /// kept: it may be a password typed into the wrong field.
    pub staff: Option<StaffId>,
    /// The address the connection came from, when the listener knows it.
    pub origin: Option<std::net::IpAddr>,
    /// Refusals in a row of this login from this origin, this one included.
    pub refusals: u32,
    /// The wait this refusal started, in seconds; zero when it started none.
    pub wait_seconds: u64,
    /// Attempts refused without checking the password during the wait before this one.
    pub unchecked: u32,
    /// Whether it was the code of the second factor, after the right password or the
    /// institution's sign-in: who tried knows one of them
    /// (docs/specs/operations/second-factor.md, item 11).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after_proof: bool,
}

/// A staff sign-in that worked, as the audit log keeps it when the library chose to record
/// them (docs/specs/operations/staff-profiles.md, item 25a).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SignedIn {
    /// The account.
    pub staff: StaffId,
    /// The address the connection came from, when the listener knows it.
    pub origin: Option<std::net::IpAddr>,
    /// The name of the institution's sign-in that proved the person; `None` for the password
    /// kept here (docs/specs/operations/institutional-login.md, item 23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Whether a code of the second factor was asked too
    /// (docs/specs/operations/second-factor.md, item 21).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_code: bool,
}

/// Port: where staff sign-ins are recorded.
pub trait SignInJournal: Send + Sync {
    /// Records one refusal.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn refused(&self, refusal: SignInRefused) -> Result<(), StaffDirectoryError>;

    /// Records a sign-in that worked, when the library chose to record them.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn accepted(&self, signed_in: SignedIn) -> Result<(), StaffDirectoryError>;
}

/// A staff member changed the active branch of their session (interface §22 item 2;
/// docs/specs/operations/staff-profiles.md, items 51 to 55).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActiveBranchChanged {
    /// The account whose session changed branch.
    pub staff: StaffId,
    /// The branch the session was at; `None` when it was at the first branch because the
    /// account had never chosen one.
    pub from: Option<i64>,
    /// The branch the session is at now.
    pub to: i64,
}

/// Why a change of the active branch was not recorded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActiveBranchError {
    /// The chosen branch does not exist (any more).
    #[error("unknown branch {0}")]
    UnknownBranch(i64),
    /// The store could not record it.
    #[error(transparent)]
    Storage(#[from] StaffDirectoryError),
}

/// Port: where the changes of a session's active branch are recorded and read back.
pub trait ActiveBranches: Send + Sync {
    /// Records one change, in the account's name.
    ///
    /// # Errors
    ///
    /// A branch that does not exist, and storage failures.
    fn changed(&self, change: ActiveBranchChanged) -> Result<(), ActiveBranchError>;

    /// The branch this account chose last, so that its next session starts there.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn last(&self, staff: StaffId) -> Result<Option<i64>, StaffDirectoryError>;
}

/// A storage failure while looking up staff.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("staff directory unavailable: {0}")]
pub struct StaffDirectoryError(pub String);

/// An authenticated staff member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffIdentity {
    /// Internal id.
    pub id: StaffId,
    /// Login name.
    pub login: String,
    /// Granted permissions.
    pub permissions: BTreeSet<Permission>,
}

/// Permissions required to inspect mixed private data after staff authentication.
#[must_use]
pub fn can_inventory_sources(permissions: &BTreeSet<Permission>) -> bool {
    [
        Permission::Cataloguing,
        Permission::EditPatrons,
        Permission::OperateDesk,
    ]
    .iter()
    .all(|permission| permissions.contains(permission))
}

/// Whether `permissions` may create a minimal record at the desk: its own permission, or
/// cataloging, which does as much and more (docs/specs/circulation/desk-record.md, item
/// 11).
///
/// Koha: `fast_cataloging` or `edit_catalogue`, on `cataloguing/addbiblio.pl`.
#[must_use]
pub fn creates_desk_records(permissions: &BTreeSet<Permission>) -> bool {
    permissions.contains(&Permission::FastCataloging)
        || permissions.contains(&Permission::Cataloguing)
}

impl StaffIdentity {
    /// May inspect mixed sources containing catalog, patron and circulation data.
    #[must_use]
    pub fn can_inventory_sources(&self) -> bool {
        can_inventory_sources(&self.permissions)
    }

    /// May create a minimal record at the desk ([`creates_desk_records`]).
    #[must_use]
    pub fn creates_desk_records(&self) -> bool {
        creates_desk_records(&self.permissions)
    }

    /// Whether this staff member holds `permission`.
    #[must_use]
    pub fn can(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

/// Why a login did not succeed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoginRefused {
    /// Unknown login or wrong password; deliberately indistinguishable.
    #[error("invalid login or password")]
    InvalidCredentials,
    /// Correct credentials, but the account may not use the staff interface.
    #[error("this account may not use the staff interface")]
    NotStaff,
    /// Correct credentials, but the account is disabled.
    #[error("this account is disabled")]
    Disabled,
    /// The directory failed.
    #[error(transparent)]
    Unavailable(#[from] StaffDirectoryError),
}

/// Whether `login` may name a staff account: 1 to 64 ASCII letters, digits, dots,
/// underscores or hyphens.
#[must_use]
pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 64
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Hash compared against when the login is unknown, so that response time does not reveal
/// which logins exist.
pub(crate) static DECOY_HASH: LazyLock<Option<String>> =
    LazyLock::new(|| hash_password("decoy").ok());

/// Checks `login` and `password` and returns the staff identity: the local provider of
/// the identity port ([`crate::identity`]), which the sign-ins ask.
///
/// # Errors
///
/// See [`LoginRefused`].
pub fn log_in(
    directory: &dyn StaffDirectory,
    login: &str,
    password: &str,
) -> Result<StaffIdentity, LoginRefused> {
    let Some(account) = directory.by_login(login)? else {
        if let Some(decoy) = DECOY_HASH.as_deref() {
            // Spend the same effort as a real check; the result is irrelevant.
            let _same_cost = verify_password(password, decoy);
        }
        return Err(LoginRefused::InvalidCredentials);
    };
    // An account from Koha keeps Koha's bcrypt hash until a new password is set
    // (docs/specs/operations/staff-profiles.md, item 19).
    if !crate::patron_account::password_matches(password, &account.password_hash) {
        return Err(LoginRefused::InvalidCredentials);
    }
    account.admitted()
}

/// Hashes a password with Argon2id (default parameters) and a random salt.
///
/// # Errors
///
/// Fails only if the system random source is unavailable.
pub fn hash_password(password: &str) -> Result<String, PasswordHashError> {
    let hash: PasswordHash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| PasswordHashError(e.to_string()))?;
    Ok(hash.to_string())
}

/// Hashing a password failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot hash password: {0}")]
pub struct PasswordHashError(pub String);

/// Whether `password` matches `hash`. A malformed hash never matches.
#[must_use]
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OneAccount(StaffAccount);

    impl StaffDirectory for OneAccount {
        fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
            Ok((login == self.0.login).then(|| self.0.clone()))
        }
    }

    fn directory(permissions: &[Permission]) -> OneAccount {
        OneAccount(StaffAccount {
            id: StaffId(7),
            login: "ana".to_owned(),
            password_hash: hash_password("correct horse").unwrap(),
            permissions: permissions.iter().copied().collect(),
            active: true,
        })
    }

    /// Commands logged before the split of W2-06 hold the broad names
    /// (docs/specs/operations/staff-profiles.md, items 43a to 43d).
    #[test]
    fn the_names_from_before_the_split_still_read() {
        for (before, now) in [
            ("circulation", Permission::OperateDesk),
            ("fines", Permission::ReceivePayments),
            ("patrons", Permission::EditPatrons),
            ("administration", Permission::System),
        ] {
            let read: Permission = serde_json::from_value(before.into()).unwrap();
            assert_eq!(read, now, "{before}");
        }
    }

    #[test]
    fn a_disabled_account_is_told_only_after_the_password() {
        let mut dir = directory(&[Permission::StaffInterface]);
        dir.0.active = false;
        assert_eq!(
            log_in(&dir, "ana", "wrong"),
            Err(LoginRefused::InvalidCredentials)
        );
        assert_eq!(
            log_in(&dir, "ana", "correct horse"),
            Err(LoginRefused::Disabled)
        );
        assert!(valid_login("ana.souza-2"));
        assert!(!valid_login("ana souza"));
        assert!(!valid_login(""));
    }

    #[test]
    fn correct_credentials_log_in() {
        let dir = directory(&[Permission::StaffInterface]);
        let who = log_in(&dir, "ana", "correct horse").unwrap();
        assert_eq!(who.id, StaffId(7));
        assert!(who.can(Permission::StaffInterface));
        assert!(!who.can(Permission::System));
    }

    #[test]
    fn wrong_password_and_unknown_login_look_the_same() {
        let dir = directory(&[Permission::StaffInterface]);
        assert_eq!(
            log_in(&dir, "ana", "wrong"),
            Err(LoginRefused::InvalidCredentials)
        );
        assert_eq!(
            log_in(&dir, "nobody", "correct horse"),
            Err(LoginRefused::InvalidCredentials)
        );
    }

    #[test]
    fn accounts_without_staff_permission_are_refused() {
        let dir = directory(&[]);
        assert_eq!(
            log_in(&dir, "ana", "correct horse"),
            Err(LoginRefused::NotStaff)
        );
    }

    #[test]
    fn hashes_are_argon2id_and_salted() {
        let a = hash_password("same").unwrap();
        let b = hash_password("same").unwrap();
        assert!(a.starts_with("$argon2id$"));
        assert_ne!(a, b);
        assert!(verify_password("same", &a));
        assert!(!verify_password("same", "not a hash"));
    }

    #[test]
    fn permission_names_round_trip() {
        for p in [Permission::StaffInterface, Permission::System] {
            assert_eq!(Permission::from_name(p.as_str()), Some(p));
        }
    }

    #[test]
    fn debug_output_hides_the_password_hash() {
        let dir = directory(&[]);
        assert!(!format!("{:?}", dir.0).contains("argon2"));
    }
}
