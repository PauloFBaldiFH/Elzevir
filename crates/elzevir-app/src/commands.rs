// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed write commands (docs/architecture/05-implementation-decisions.md, §1).
//!
//! Every change to an institution's data is one of these values, sent to the writer
//! thread. Commands that change credentials use a separate audit payload.

use crate::reports::address::{AddressChange, Validity};
use crate::reports::delivery::DeliveryCommand;
use crate::reports::studio::LibraryChange;
use crate::restrictions::StaffRestrictionCommand;
use std::collections::BTreeSet;

use elzevir_domain::account::{PaymentKind, Reduction};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use serde::{Deserialize, Serialize};

use crate::appearance::{AppearanceCommand, AppearanceOutput, AppearanceRefusal};
use crate::baskets::BasketCommand;
use crate::board::{BoardCommand, BoardOutput, BoardRefusal};
use crate::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use crate::catalog_settings::{CatalogSettingsCommand, CatalogSettingsRefusal};
use crate::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use crate::circulation_settings::{CirculationSettingsCommand, CirculationSettingsRefusal};
use crate::contents::{ContentCommand, ContentOutput, ContentRefusal};
use crate::covers::{CoverCommand, CoverOutput, CoverRefusal};
use crate::discharge_classes::DischargeClassCommand;
use crate::discharges::DischargeCommand;
use crate::form_templates::{FormTemplateCommand, FormTemplateId, FormTemplateRefusal};
use crate::harvest_sources::{HarvestSourceCommand, HarvestSourceId, HarvestSourceRefusal};
use crate::invoices::InvoiceCommand;
use crate::loan_notes::LoanNoteCommand;
use crate::missed_searches::MissedSearchCommand;
use crate::modules::{ModuleCommand, ModuleRefusal};
use crate::oai::{OaiSetCommand, OaiSetId, OaiSetRefusal};
use crate::opac_rules::{OpacRulesCommand, OpacRulesRefusal};
use crate::page_problems::PageProblemCommand;
use crate::patron_messages::MessageCommand;
use crate::patrons::{CategoryChange, PatronCommand, PatronOutput, PatronRefusal};
use crate::purchase_suggestions::{SuggestionCommand, SuggestionOutput, SuggestionRefusal};
use crate::quality_rules::{QualityRulesCommand, QualityRulesRefusal};
use crate::record_defaults::{RecordDefaultsCommand, RecordDefaultsRefusal};
use crate::record_reports::{RecordReportCommand, ReportRefusal};
use crate::second_factor::{SecondFactorCommand, SecondFactorRefusal};
use crate::self_service::{StationAct, StationCommand, StationOutput, StationRefusal};
use crate::serial_issues::{IssueCommand, IssueOutput, IssueRefusal};
use crate::serials::{SerialCommand, SerialOutput, SerialRefusal};
use crate::sign_in_providers::{
    LinkCommand, LinkRefusal, PatronLinkRefusal, ProviderCommand, ProviderOutput, ProviderRefusal,
};
use crate::sip_terminals::{TerminalCommand, TerminalOutput, TerminalRefusal};
use crate::source_servers::ServerCommand;
use crate::staff::{Permission, StaffId};
use crate::staff_profiles::{ProfileCommand, ProfileOutput, ProfileRefusal};
use crate::subscriptions::{SubscriptionCommand, SubscriptionOutput, SubscriptionRefusal};
use crate::system_accounts::{Call, SystemAccountCommand, SystemAccountRefusal};
use crate::system_requests::Once;
use crate::tasks::TaskCommand;
use elzevir_data::module::Module;

/// Every write the application can make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteCommand {
    /// The write another system asked for with a key of its own, done once
    /// (docs/specs/operations/staff-api.md, item 15). The writer, the audit log and the
    /// History see the write inside.
    Once(Box<Once>),
    /// Internal administrator choice. The audit contains only revision and fingerprint.
    #[serde(skip_deserializing)]
    SelectCapture(crate::ai_settings::Selection),
    /// A change of the AI Center, never with the access key (assistant.md, section 2).
    #[serde(skip_deserializing)]
    AiCenter(Box<crate::ai_center::AiCenterCommand>),
    /// A change to the list of servers records are copied from (copy-cataloging.md, item 4).
    SourceServers(ServerCommand),
    /// A change of what the author uses with an AI key of their own, never with the key
    /// (assistant.md, item 2.11).
    #[serde(skip_deserializing)]
    OwnAi(Box<crate::own_ai_key::OwnAiCommand>),
    /// Audit an institution's authorized assistance, accepted only in process.
    #[serde(skip)]
    CaptureUsage([u8; 16], Box<crate::capture_usage::Event>),
    /// Audit one phase of a turn of the assistant, accepted only in process.
    #[serde(skip)]
    AssistantTurn([u8; 16], Box<crate::assistant::audit::TurnEvent>),
    /// Reviewed staff capture, accepted only in process.
    #[serde(skip)]
    ConfirmCapture(Box<crate::capture_confirmation::Confirmation>),
    /// Prepared response, recorded only by the Studio server.
    #[serde(skip)]
    RecordReportRun(StaffId, crate::reports::studio::Run),
    /// Internal, owner-bound report revision. Excluded from generic command input.
    #[serde(skip)]
    SaveReport(StaffId, crate::reports::studio::Draft),
    /// Owner-bound preference on an existing private report.
    #[serde(skip)]
    ChangeReportLibrary {
        /// Signed-in report owner.
        owner: StaffId,
        /// Stable definition ID.
        report_id: i64,
        /// Desired state, independent of the current revision.
        change: LibraryChange,
    },
    /// A change to a group of the reports of the institution.
    #[serde(skip)]
    ChangeReportGroup {
        /// Who asks.
        by: StaffId,
        /// Which group.
        group: crate::reports::institution::GroupId,
        /// What changes.
        change: crate::reports::institution::GroupChange,
    },
    /// `reports.keep`: the result of a report, as it was just read (reports.md, "Kept
    /// results"). Prepared in process only.
    #[serde(skip)]
    KeepReportResult(StaffId, Box<crate::reports::kept::Keep>),
    /// `reports.delete_result`: one result that was kept: who asks, the report it is of and
    /// which one.
    #[serde(skip)]
    DeleteReportResult(StaffId, i64, crate::reports::kept::ResultId),
    /// A change to what answers by address, and the keys (reports.md, "Reports by address").
    #[serde(skip)]
    ChangeReportAddress(StaffId, AddressChange),
    /// A change to the schedules of a report (reports.md, "Reports on a schedule").
    #[serde(skip)]
    ChangeReportSchedule(StaffId, crate::reports::schedule::ChangeSchedule),
    /// `reports.scheduled_run`: what the server did of the run of a day.
    #[serde(skip)]
    NoteReportSchedule(crate::reports::schedule::NoteSchedule),
    /// Where the results of reports go, and what became of a delivery (reports.md, "Delivery of
    /// a report").
    #[serde(skip)]
    ReportDelivery(DeliveryCommand),
    /// `reports.bring_groups`: the groups of reports the switch from Koha found, by name. One
    /// already here stays as it is (reports.md, "Reports of the institution", item 8).
    #[serde(skip)]
    BringReportGroups(Vec<crate::reports::institution::Shelf>),
    /// Adds a cash register of Koha with cash-ups of it (cash-register.md, item 44).
    BringKohaCash(Box<crate::koha_migration::KohaCashRegister>),
    /// Adds the rotations of Koha and its limits of Items (rotation.md, items 25 and 26).
    BringKohaRotations(Box<crate::koha_migration::KohaRotationsBatch>),
    /// The housebound patrons of Koha (home-delivery.md, items 18 to 20).
    BringKohaHomeDelivery(Box<crate::koha_migration::KohaHomeBatch>),
    /// The EDIFACT accounts of Koha (edifact.md, items 100 to 104).
    BringKohaEdi(Box<crate::koha_migration::KohaEdiBatch>),
    /// The messages of vendors that Koha received (the same spec, item 107).
    BringKohaEdiFiles(Vec<crate::koha_migration::KohaEdiFile>),
    /// Adds articles and sales of Koha's point of sale (sales.md, items 23 and 24).
    BringKohaSales(Box<crate::koha_migration::KohaSalesBatch>),
    /// Adds partner libraries of Koha, or requests to them (interlibrary-loan.md, section 10).
    BringKohaInterlibrary(Box<crate::koha_migration::KohaInterlibraryBatch>),
    /// Adds agreements, platforms, or packages of Koha, or says the records of titles
    /// (electronic-resources.md, section 11).
    BringKohaOnline(Box<crate::koha_migration::KohaOnlineBatch>),
    /// Adds a course of Koha, with what it has (course-reserves.md, items 28 to 30).
    BringKohaCourse(Box<crate::koha_migration::KohaCourse>),
    /// In-process repository operation. Its operator must come from an authorized session.
    #[serde(skip)]
    Repository(Box<crate::repository::RepositoryCommand>),
    /// Atomic import of independently identified semantic authorities.
    #[serde(skip)]
    ImportAuthorities(Box<crate::import::authority::Command>),
    /// Koha's standalone authorities, written by the switch (authority-merge.md, item 43).
    #[serde(skip)]
    MigrateKohaAuthorities(Box<crate::import::authority::koha::KohaAuthorityBatch>),
    /// `catalog.migrate_koha_list`: one Koha list, the library's or a patron's, with its
    /// titles and shares (docs/specs/opac/lists.md, items 30 to 35).
    MigrateKohaList(Box<crate::koha_migration::KohaList>),
    /// `labels.migrate_koha_batches`: Koha's label batches, all in one transaction so that
    /// the batches whose number is free keep it (docs/specs/catalog/labels.md, items 67 and
    /// 68).
    MigrateKohaLabelBatches(Vec<crate::koha_migration::KohaLabelBatch>),
    /// `cards.migrate_koha_batches`: Koha's card batches, all in one transaction, as the
    /// label batches come (docs/specs/circulation/patron-cards.md, item 47).
    MigrateKohaCardBatches(Vec<crate::koha_migration::KohaCardBatch>),
    /// `koha.switch_reported`: what the switch applied, stored without effect and did not
    /// bring; it changes nothing else (docs/specs/migration/koha-cutover.md, item 11a).
    KohaSwitchReported(Box<crate::koha_switch_report::SwitchReport>),
    /// `koha.switch_previewed`: the report made before the switch; it changes nothing else
    /// (docs/specs/migration/before-the-switch.md, item 2).
    KohaSwitchPreviewed(Box<crate::koha_switch_report::preview::SwitchPreview>),
    /// `koha.switch_accepted`: a staff account accepted that report; it changes nothing else
    /// (before-the-switch.md, item 13).
    KohaSwitchAccepted(crate::koha_switch_report::preview::AcceptSwitch),
    /// `operations.previous_copy_removed`: the operator's tools removed a previous copy
    /// kept by a restore; the files are gone and the audit row is the whole effect
    /// (docs/specs/operations/backup.md, "The previous copy").
    PreviousCopyRemoved(Box<crate::previous_copy::PreviousCopyRemoval>),
    /// `operations.previous_copy_put_back`: the operator put a previous copy back in
    /// place; the files have moved and the audit row, written in the database put back,
    /// says which copy and where the replaced state was saved.
    PreviousCopyPutBack(Box<crate::previous_copy::PreviousCopyPutBack>),
    /// `operations.restore_leftovers_removed`: the operator removed the folders that
    /// interrupted restores left beside the institution.
    RestoreLeftoversRemoved(Box<crate::previous_copy::RestoreLeftoversRemoval>),
    /// Reviewed circulation import submitted by a private batch owner.
    #[serde(skip)]
    ImportMovements(Box<crate::import::movements::Command>),
    /// Atomic import of private registration fields.
    #[serde(skip)]
    ImportPatrons(Box<crate::import::patron::Command>),
    /// Confirm both independent entity classes in one writer transaction.
    #[serde(skip)]
    ImportRegistrations(Box<crate::import::independent::RegistrationCommand>),
    /// Another operator's staged import batch removed from the library-wide list; the
    /// audit log keeps who removed whose batch (ADR 0017). Accepted only in process.
    #[serde(skip)]
    CancelImportBatch(Box<crate::import::batches::LibraryCancellation>),
    /// One reviewed page of a recipe written to the catalog (ADR 0016).
    #[serde(skip)]
    ImportRecipe(Box<crate::import::recipe::write::Page>),
    /// Everything that is left of a recipe confirmed, stopped or gone on
    /// with (ADR 0048).
    #[serde(skip)]
    ConfirmRecipe(crate::import::recipe::confirm::ConfirmationCommand),
    /// One reviewed page of a recipe's patron member (ADR 0020).
    #[serde(skip)]
    ImportRecipePatrons(Box<crate::import::recipe::patron_write::PatronPage>),
    /// Staff account management.
    Staff(StaffCommand),
    /// Catalog: records, items and their vocabularies.
    Catalog(CatalogCommand),
    /// Patrons and their categories.
    Patrons(PatronCommand),
    /// Circulation: rules, and later loans.
    Circulation(CirculationCommand),
    /// The notice board of the homes.
    Board(BoardCommand),
    /// Writes the news and pages (docs/specs/interface/news-and-pages.md).
    Content(ContentCommand),
    /// Keeps what the public searched for and did not find, sent by the server itself, or
    /// marks noise; the log never has the words (docs/specs/opac/searches-without-result.md,
    /// items 10 and 18).
    #[serde(skip)]
    MissedSearches(MissedSearchCommand),
    /// Writes on the mistakes the public reports in the records
    /// (docs/specs/opac/record-reports.md).
    RecordReports(RecordReportCommand),
    /// Writes on the problems the public reports in the pages of the OPAC
    /// (docs/specs/opac/page-problems.md).
    PageProblems(PageProblemCommand),
    /// Changes the library's name, logo, accent, background and icon (docs/specs/interface/appearance.md).
    Appearance(AppearanceCommand),
    /// Changes the catalog settings (docs/specs/catalog/automatic-barcodes.md, item 17).
    CatalogSettings(CatalogSettingsCommand),
    /// Changes the rules that hide copies from the public
    /// (docs/specs/catalog/opac-visibility.md, item 16).
    OpacRules(OpacRulesCommand),
    /// Changes the sets offered for harvest, or what is in one (docs/specs/opac/oai-pmh.md,
    /// items 11 to 11h).
    OaiSets(OaiSetCommand),
    /// Changes the repositories the library harvests, or a harvest of one
    /// (docs/specs/catalog/oai-harvesting.md, section 3).
    HarvestSources(HarvestSourceCommand),
    /// Changes the self-check terminals (docs/specs/circulation/sip2.md, items 35 to 39).
    SipTerminals(TerminalCommand),
    /// Changes the stations where patrons serve themselves
    /// (docs/specs/circulation/self-service.md, items 2 and 3).
    SelfService(StationCommand),
    /// What a patron does at one of them (items 8 to 12 there). The audit log keeps the command
    /// itself, and the station beside it.
    #[serde(skip)]
    AtStation(StationAct),
    /// Changes the providers of the institution's sign-in
    /// (docs/specs/operations/institutional-login.md, section 1).
    SignInProviders(ProviderCommand),
    /// Switches a module on or off (docs/specs/operations/modules.md, item 21).
    Modules(ModuleCommand),
    /// Receives or settles what a desk did without the server
    /// (docs/specs/circulation/offline.md).
    Offline(crate::offline::OfflineCommand),
    /// Changes the cash registers or their sessions
    /// (docs/specs/circulation/cash-register.md).
    Cash(crate::cash::CashCommand),
    /// Changes the connections with vendors or the messages that came from them
    /// (docs/specs/acquisitions/edifact.md).
    Edi(crate::edi::EdiCommand),
    /// Changes the service of books at home
    /// (docs/specs/circulation/home-delivery.md).
    HomeDelivery(crate::home_delivery::HomeDeliveryCommand),
    /// Changes the rotations or the Items on them, or sends those that are due
    /// (docs/specs/circulation/rotation.md).
    Rotation(crate::rotations::RotationCommand),
    /// Changes what the library sells, sells, or gives money back
    /// (docs/specs/circulation/sales.md).
    Sales(crate::sales::SalesCommand),
    /// Changes the courses, their offerings, or what is set aside for them
    /// (docs/specs/circulation/course-reserves.md, section 2).
    Courses(crate::courses::CourseCommand),
    /// Changes the interlibrary loans (docs/specs/circulation/interlibrary-loan.md).
    Interlibrary(crate::interlibrary::InterlibraryCommand),
    /// Changes the online collection
    /// (docs/specs/acquisitions/electronic-resources.md).
    Online(crate::online_collection::OnlineCommand),
    /// Changes what the library expects of a record, or reads the catalog for it
    /// (docs/specs/catalog/quality-rules.md, items 8 and 11).
    QualityRules(QualityRulesCommand),
    /// Changes the values a new record starts with (docs/specs/catalog/record-creation.md,
    /// items 38 to 45).
    RecordDefaults(RecordDefaultsCommand),
    /// Changes the record templates (docs/specs/catalog/record-templates.md, items 13 to
    /// 15).
    FormTemplates(FormTemplateCommand),
    /// Internal version selection. Serialize only metadata and fingerprints for audit.
    #[serde(skip_deserializing)]
    AuthorTable(Box<crate::call_number::versions::Command>),
    /// Changes the circulation choices of the institution
    /// (docs/specs/operations/policy-choices.md, item 13).
    CirculationSettings(CirculationSettingsCommand),
    /// Adds, removes or reorders an Instance's covers (docs/specs/catalog/covers.md).
    Cover(CoverCommand),
    /// Edits the serial frequencies and numbering patterns
    /// (docs/specs/serials/frequencies-and-patterns.md).
    Serials(SerialCommand),
    /// Purchase suggestions and their reasons (docs/specs/acquisitions/suggestions.md).
    PurchaseSuggestions(SuggestionCommand),
    /// Creates, edits or deletes a serial subscription (docs/specs/serials/subscriptions.md).
    Subscriptions(SubscriptionCommand),
    /// Changes, adds, deletes or generates a subscription's issues
    /// (docs/specs/serials/receiving.md).
    Issues(IssueCommand),
    /// Adds, edits or deletes a currency (docs/specs/acquisitions/budgets.md).
    Currencies(crate::currencies::CurrencyCommand),
    /// Adds, edits or deletes a vendor (docs/specs/acquisitions/vendors.md).
    Vendors(crate::vendors::VendorCommand),
    /// A change of the donors, accepted only in process: the log keeps the donor's number
    /// (docs/specs/acquisitions/gifts.md, item 14).
    #[serde(skip)]
    Donors(crate::donors::DonorCommand),
    /// A change of what enters without a purchase; the entry's note stays out of the log
    /// (docs/specs/acquisitions/gifts.md, item 26).
    Gifts(crate::gifts::GiftCommand),
    /// Creates or changes a basket of orders (docs/specs/acquisitions/orders.md).
    Baskets(BasketCommand),
    /// Creates, changes or deletes a basket group (docs/specs/acquisitions/orders.md,
    /// item 9).
    BasketGroups(crate::basket_groups::GroupCommand),
    /// Adds, changes or removes an order line (docs/specs/acquisitions/orders.md).
    OrderLines(crate::order_lines::LineCommand),
    /// Creates, changes, closes, reopens or deletes an invoice
    /// (docs/specs/acquisitions/receiving.md).
    Invoices(InvoiceCommand),
    /// Attaches a document to a basket or an invoice, or takes it out
    /// (docs/specs/acquisitions/purchase-documents.md).
    PurchaseFiles(crate::purchase_files::PurchaseFileCommand),
    /// Changes what an author sends to the repository
    /// (docs/specs/repository/academic-output.md, section 5).
    #[serde(skip)]
    Submissions(Box<crate::submissions::SubmissionCommand>),
    /// Opens and decides about what an author sent (the same, section 6).
    #[serde(skip)]
    ReviewSubmission(Box<crate::submissions::review::ReviewCommand>),
    /// Changes the library's own fields on purchases, or fills them
    /// (docs/specs/acquisitions/purchase-fields.md).
    PurchaseFields(crate::purchase_fields::PurchaseFieldCommand),
    /// Records claims of late order lines (docs/specs/acquisitions/late-orders.md).
    LateOrders(crate::late_orders::LateOrderCommand),
    /// Creates, changes, publishes or deletes a library list (docs/specs/opac/lists.md,
    /// item 13).
    LibraryLists(crate::record_lists::LibraryListCommand),
    /// A signed-in patron creates, changes or deletes one of their lists
    /// (docs/specs/opac/lists.md, item 20).
    PatronLists(crate::patron_lists::PatronListCommand),
    /// A patron asks to be told of a subscription's new issues, or the patron or staff
    /// stop it (docs/specs/serials/history-and-alerts.md, item 23).
    SerialAlerts(crate::serial_alerts::SerialAlertCommand),
    /// Adds, moves or removes patrons of a subscription's routing list, sets its note, or
    /// deletes it (docs/specs/serials/routing-lists.md, items 2 to 5).
    RoutingLists(crate::routing_lists::RoutingListCommand),
    /// Adds, edits, retires or deletes a sheet or a printer adjustment
    /// (docs/specs/catalog/labels.md, section 2).
    PrintSettings(crate::print_settings::PrintSettingsCommand),
    /// Creates, changes or deletes a label batch (docs/specs/catalog/labels.md, items 54 to
    /// 57).
    LabelBatches(crate::label_batches::LabelBatchCommand),
    /// A command of a live inventory (docs/specs/catalog/inventory.md, section 6).
    ShelfInventory(crate::shelf_inventory::ShelfInventoryCommand),
    /// Creates, changes or deletes a card batch (docs/specs/circulation/patron-cards.md,
    /// items 32 to 36).
    CardBatches(crate::card_batches::CardBatchCommand),
    /// Adds, edits or deletes a budget or a fund (docs/specs/acquisitions/budgets.md).
    Budgets(crate::budgets::BudgetCommand),
    /// Records a run of a task of the server (docs/specs/operations/tasks.md, item 7).
    Tasks(TaskCommand),
    /// What the version that started has, for the comparison after an update.
    Photograph(Box<crate::what_changed::RecordPhotograph>),
}

/// Staff account commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaffCommand {
    /// Changes a local administrator's assignment for branch-scoped circulation reports.
    SetReportBranch {
        /// Target staff login in this institution.
        login: String,
        /// Branch ID for checkouts issued and returns received here.
        branch: i64,
        /// Whether to grant or revoke this assignment.
        grant: bool,
    },
    /// Creates an account.
    Create {
        /// Unique login.
        login: String,
        /// Argon2id hash (PHC string).
        password_hash: String,
        /// Granted permissions.
        permissions: BTreeSet<Permission>,
    },
    /// Saves, removes or gives a staff profile (docs/specs/operations/staff-profiles.md).
    Profile(ProfileCommand),
    /// Creates Koha's staff accounts and their profiles in the switch
    /// (docs/specs/operations/staff-profiles.md, items 16 to 20).
    MigrateKoha(Box<crate::koha_migration::KohaStaffBatch>),
    /// Records a refused sign-in; it changes nothing else
    /// (docs/specs/operations/staff-profiles.md, item 25).
    SignInRefused(crate::staff::SignInRefused),
    /// Records a sign-in that worked; it changes nothing else
    /// (docs/specs/operations/staff-profiles.md, item 25a).
    SignedIn(crate::staff::SignedIn),
    /// Links an account to a person of the institution's sign-in, or undoes it
    /// (docs/specs/operations/institutional-login.md, section 4).
    Link(LinkCommand),
    /// Turns the second factor of an account on or off, or uses a recovery code
    /// (docs/specs/operations/second-factor.md).
    SecondFactor(SecondFactorCommand),
    /// Changes an account of another system, or its keys
    /// (docs/specs/operations/staff-api.md, sections 1 and 2).
    SystemAccount(SystemAccountCommand),
    /// Keeps one call of another system. It is a record of its own, so the audit log has no
    /// line of it (the same specification, item 26).
    SystemCall(Box<Call>),
    /// Records a change of a session's active branch; it changes nothing else
    /// (docs/specs/operations/staff-profiles.md, item 52).
    ActiveBranch(crate::staff::ActiveBranchChanged),
    /// An account saved its own navigation (docs/specs/interface/personal-navigation.md).
    Navigation(crate::staff_navigation::NavigationSaved),
    /// An account saved its interface preferences
    /// (docs/specs/interface/account-preferences.md).
    Preferences(crate::staff_preferences::PreferencesSaved),
    /// An account saw what changed up to a version.
    ChangesSeen(crate::what_changed::ChangesSeen),
    /// An account chose the columns and the order of one list (the same specification,
    /// items 16 to 24).
    ListView(crate::staff_preferences::ListViewSaved),
    /// An account searched the catalog by another combination of fields
    /// (docs/specs/catalog/advanced-search.md, item 64).
    SearchCombination(crate::search_combination::CombinationUsed),
}

#[derive(Serialize)]
#[serde(untagged)]
enum AuditPayload<'a> {
    Donor(crate::donors::DonorAudit),
    CaptureUsage(&'a crate::capture_usage::Event),
    AssistantTurn(&'a crate::assistant::audit::TurnEvent),
    /// A step of a harvest, with how many records and never which.
    HarvestStep {
        run: i64,
        records: usize,
    },
    OaiSetRead {
        set: OaiSetId,
        joined: usize,
        left: usize,
    },
    Capture {
        #[serde(flatten)]
        origins: &'a serde_json::Value,
        #[serde(skip_serializing_if = "crate::capture_confirmation::Assistance::is_empty")]
        assistance: &'a crate::capture_confirmation::Assistance,
    },
    ReportRun(&'a crate::reports::studio::Run),
    RecipeConfirmation(&'a crate::import::recipe::confirm::ConfirmationCommand),
    ReportKept {
        report_id: i64,
        revision: i64,
        lines: usize,
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        patron_fields: &'a [String],
    },
    ReportResultDeleted {
        report_id: i64,
        result: i64,
    },
    ReportAddress {
        report_id: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        minutes: Option<i64>,
    },
    ReportKey {
        name: &'a str,
    },
    ReportSchedule {
        report_id: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<&'a str>,
    },
    ReportScheduledRun {
        schedule: i64,
        day: jiff::civil::Date,
        #[serde(skip_serializing_if = "Option::is_none")]
        stopped: Option<&'static str>,
    },
    ReportDelivery {
        report_id: i64,
        to: &'a str,
        outcome: &'static str,
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        patron_fields: &'a [String],
    },
    ReportOwnAddress {
        given: bool,
    },
    ReportDestination {
        name: &'a str,
        personal: bool,
    },
    ReportShare {
        report_id: i64,
        revision: i64,
        recipient: i64,
        grant: bool,
    },
    ReportCategory {
        report_id: i64,
        assigned: bool,
    },
    ReportFavorite {
        report_id: i64,
        favorite: bool,
    },
    ReportPin {
        report_id: i64,
        revision: i64,
        pinned: bool,
    },
    ReportGiven {
        report_id: i64,
        revision: i64,
        name: &'a str,
        shelved: bool,
    },
    ReportShelved {
        report_id: i64,
        shelved: bool,
    },
    ReportRemoved {
        report_id: i64,
        revision: i64,
        name: &'a str,
    },
    ReportGroup {
        report_group: i64,
        removed: bool,
    },
    Report {
        report_id: i64,
        previous_revision: i64,
    },
    Repository(serde_json::Value),
    /// A command carrying a library image file, without its bytes (patron-cards.md,
    /// item 9).
    LibraryImage(serde_json::Value),
    Staff {
        target: &'a str,
    },
    StaffAccount {
        staff: StaffId,
    },
    Patron {
        target: PatronId,
        access_enabled: bool,
    },
    Registration {
        rows: usize,
    },
    /// Whose staged import batch was removed, its format and size, never its contents
    /// (import-recipe.md, step 4m, point 10).
    ImportBatch(&'a crate::import::batches::LibraryCancellation),
    /// The late run's day, without the language packs it carries (late-issues.md, item 7).
    LateRun {
        today: jiff::civil::Date,
    },
    /// A claim's vendor, issues and day, without the language packs (late-issues.md,
    /// item 21).
    Claim {
        vendor: crate::vendors::VendorId,
        issues: &'a [crate::serial_issues::IssueId],
        today: jiff::civil::Date,
    },
    Guarantors {
        guarantee: PatronId,
        guarantors: usize,
    },
    PasswordRecovery {
        patron: Option<PatronId>,
    },
    /// Never the number of the person there (institutional-login.md, item 31).
    PatronSignIn {
        #[serde(skip_serializing_if = "Option::is_none")]
        patron: Option<PatronId>,
        provider: &'a str,
        /// The names of the fields it brought (item 44).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        fields: Vec<&'a str>,
    },
    Details {
        patron: PatronId,
        fields: Vec<&'a str>,
    },
    /// Who reads a message written, or the message that ended; never its text.
    PatronMessage {
        patron: PatronId,
        #[serde(skip_serializing_if = "Option::is_none")]
        audience: Option<crate::patron_messages::Audience>,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<crate::patron_messages::PatronMessageId>,
    },
    Erasure {
        patron: PatronId,
    },
    /// Whose answer to the privacy policy, and which (privacy-policy-consent.md, item 11).
    PolicyAnswer {
        patron: PatronId,
        accepted: bool,
    },
    /// Who chose to keep their searches on the account, and which way.
    KeepsSearches {
        patron: PatronId,
        keeps: bool,
    },
    /// Nothing of a search kept or forgotten, not even whose it was (own-searches.md, item 14).
    KeptSearches {},
    /// Whose note and of which Item, never its text (loan-notes.md, item 12).
    LoanNote {
        patron: PatronId,
        item: elzevir_domain::catalog::ItemId,
    },
    /// The patron, the list and the kind of change, never the list's name or its records
    /// (lists.md, item 20).
    PatronList {
        patron: PatronId,
        list: Option<crate::record_lists::ListId>,
        change: &'static str,
    },
    /// An image's hash and size, never its bytes (news-and-pages.md, item 17).
    Image {
        sha256: &'a str,
        bytes: usize,
    },
    /// A new cover's Instance, hash and size, never its bytes (covers.md, item 7).
    Cover {
        instance: elzevir_domain::catalog::InstanceId,
        sha256: &'a str,
        bytes: usize,
    },
    /// Nothing but who and when: with a moment beside it, even how many terms would say more
    /// than the day, and a term marked as noise may be a name (searches-without-result.md,
    /// items 10 and 18).
    MissedSearches {},
    /// Its length alone: the text of each published style is kept with the styles.
    LibraryStyle {
        bytes: usize,
    },
    /// Who suggested and from which record, never what was typed: the note is the
    /// reader's own words (suggestions.md, item 3).
    Suggestion {
        patron: Option<PatronId>,
        instance: Option<elzevir_domain::catalog::InstanceId>,
    },
    Command(&'a WriteCommand),
}

/// What a successful command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutput {
    /// Committed a staff capture profile selection.
    CaptureSettings,
    /// The settings of the AI Center after a change.
    AiCenter(Box<crate::ai_center::AiSettings>),
    /// What a change to the list of servers did.
    SourceServers(crate::source_servers::ServerOutput),
    /// What a person uses with an AI key of their own, after a change.
    OwnAi(Box<crate::own_ai_key::OwnAi>),
    /// Sequence of the committed audit event of a use of AI.
    CaptureUsage(i64),
    /// Native family created by staff capture.
    Capture(crate::capture_confirmation::CreatedFamily),
    /// Identifier of the saved report.
    ReportSaved(i64),
    /// The private report preference was applied.
    ReportLibraryChanged,
    /// The prepared response may be released.
    ReportRunRecorded,
    /// Optional receipt for a repository upload.
    Repository(Option<Box<crate::repository::UploadReceipt>>),
    /// Authority review counts after confirmation.
    AuthoritiesImported(crate::import::independent::Review),
    /// How many Koha authority records or see-also links a switch batch wrote.
    KohaAuthoritiesMigrated(usize),
    /// What the switch did with one Koha list.
    KohaListMigrated(crate::koha_migration::KohaListWritten),
    /// How many groups of reports the switch created.
    ReportGroupsBrought(usize),
    /// What bringing a cash register of Koha did.
    KohaCashBrought(crate::koha_migration::KohaCashMigrated),
    /// What bringing the rotations of Koha did.
    KohaRotationsBrought(crate::koha_migration::KohaRotationsMigrated),
    /// What came of the housebound patrons of Koha.
    KohaHomeDeliveryBrought(crate::koha_migration::KohaHomeMigrated),
    /// What came of the EDIFACT accounts of Koha.
    KohaEdiBrought(crate::koha_migration::KohaEdiMigrated),
    /// What came of its messages of vendors.
    KohaEdiFilesBrought(crate::koha_migration::KohaEdiFilesMigrated),
    /// What bringing articles and sales of Koha did.
    KohaSalesBrought(crate::koha_migration::KohaSalesMigrated),
    /// What bringing partners and requests of Koha did.
    KohaInterlibraryBrought(crate::koha_migration::KohaRequestsMigrated),
    /// What bringing electronic resources of Koha did.
    KohaOnlineBrought(crate::koha_migration::KohaOnlineMigrated),
    /// What bringing a course of Koha did.
    KohaCourseBrought(crate::koha_migration::KohaCourseMigrated),
    /// A result was kept, with this number.
    ReportResultKept(i64),
    /// A destination of the results was made, with this number.
    ReportDestinationMade(i64),
    /// What the switch did with each Koha label batch, in Koha's order.
    KohaLabelBatchesMigrated(Vec<crate::koha_migration::KohaBatchWritten>),
    /// What the switch did with each Koha card batch, in Koha's order.
    KohaCardBatchesMigrated(Vec<crate::koha_migration::KohaCardBatchWritten>),
    /// Only aggregate private registration counts leave the writer.
    PatronsImported(crate::import::patron::Review),
    /// Reviewed circulation events committed.
    MovementsImported,
    /// Both reviewed class imports committed.
    RegistrationsImported,
    /// The removal of another operator's import batch was audited.
    ImportBatchCancelled,
    /// One reviewed recipe page committed.
    RecipeImported {
        /// Records created.
        created: usize,
        /// Row identities bound to records.
        bound: usize,
        /// Items created.
        items_created: usize,
        /// Item identities bound to stored Items by barcode.
        items_bound: usize,
    },
    /// A confirmation of everything that is left of a recipe was made, or
    /// changed state; its number.
    RecipeConfirmed(i64),
    /// A part of a confirmed recipe was not written: a row stopped it, or
    /// nobody is writing that confirmation any more. The confirmation says
    /// which.
    RecipeStopped,
    /// One reviewed page of a recipe's patron member committed.
    RecipePatronsImported {
        /// Patrons created.
        created: usize,
    },
    /// A report branch assignment was applied.
    ReportBranchUpdated,
    /// A refused staff sign-in is in the audit log.
    SignInRecorded,
    /// A change of a session's active branch is in the audit log.
    ActiveBranchRecorded,
    /// An account's own navigation was stored.
    NavigationSaved,
    /// An account's interface preferences were stored.
    PreferencesSaved,
    /// The combination of fields an account last searched by was stored.
    SearchCombinationKept,
    /// The switch report is in the audit log.
    KohaSwitchReportRecorded,
    /// The report before the switch is in the audit log.
    KohaSwitchPreviewRecorded,
    /// The acceptance of that report is in the audit log.
    KohaSwitchAcceptanceRecorded,
    /// The removal of a previous copy is in the audit log.
    PreviousCopyRemovalRecorded,
    /// The return to a previous copy is in the audit log.
    PreviousCopyPutBackRecorded,
    /// The removal of restore leftovers is in the audit log.
    RestoreLeftoversRemovalRecorded,
    /// A staff account was created.
    StaffCreated(StaffId),
    /// A catalog command succeeded.
    Catalog(CatalogOutput),
    /// A patron command succeeded.
    Patrons(PatronOutput),
    /// A circulation command succeeded.
    Circulation(CirculationOutput),
    /// A board command succeeded.
    Board(BoardOutput),
    /// A news and pages command succeeded.
    Content(ContentOutput),
    /// The searches without a result were written, or a mark of noise was.
    MissedSearchesKept,
    /// A report of a mistake in this record was kept, solved or reopened.
    RecordReported(elzevir_domain::catalog::InstanceId),
    /// A problem in a page was kept, solved, reopened or told.
    PageProblemKept,
    /// The cataloger was told of the reports.
    RecordReportsTold,
    /// Koha's catalog concerns were kept as reports.
    RecordReportsMigrated(crate::koha_migration::KohaTicketsMigrated),
    /// An appearance command succeeded.
    Appearance(AppearanceOutput),
    /// A catalog settings command succeeded.
    CatalogSettings,
    /// The rules that hide copies from the public were saved.
    OpacRules,
    /// A set offered for harvest was kept, deleted or read again.
    OaiSets(OaiSetId),
    /// A repository to harvest, or a harvest of it, changed.
    HarvestSources(HarvestSourceId),
    /// The self-check terminals changed.
    SipTerminals(TerminalOutput),
    /// The stations where patrons serve themselves changed.
    SelfService(StationOutput),
    /// The providers of the institution's sign-in changed.
    SignInProviders(ProviderOutput),
    /// The links of the staff to them changed.
    StaffLinks,
    /// The second factor of a staff account changed.
    SecondFactor,
    /// This account of another system changed.
    SystemAccount(StaffId),
    /// A call of another system is on record.
    SystemCall,
    /// A module was switched on or off.
    Modules,
    /// A file or a line of an offline desk was dealt with.
    Offline(crate::offline::OfflineOutput),
    /// A cash register or a session of one was changed.
    Cash(crate::cash::CashOutput),
    /// A connection with a vendor was changed, or a message received or changed.
    Edi(crate::edi::EdiOutput),
    /// The service of books at home was changed.
    HomeDelivery(crate::home_delivery::HomeDeliveryOutput),
    /// A rotation or its Items were changed, or Items were sent.
    Rotation(crate::rotations::RotationOutput),
    /// An article was changed, or a sale was made or given back.
    Sales(crate::sales::SalesOutput),
    /// A course, an offering, or an Item set aside for one was changed.
    Courses(crate::courses::CourseOutput),
    /// The interlibrary loans were changed.
    Interlibrary(crate::interlibrary::InterlibraryOutput),
    /// The online collection was changed.
    Online(crate::online_collection::OnlineOutput),
    /// The rules of what a record must have were saved or read the catalog.
    QualityRules,
    /// The default values of a content type were kept or removed.
    RecordDefaults,
    /// A record template changed, or was chosen for the form of a record.
    FormTemplates(Option<FormTemplateId>),
    /// New section revision, including rollbacks.
    AuthorTable(i64),
    /// A circulation choices command succeeded.
    CirculationSettings,
    /// A cover command succeeded.
    Cover(CoverOutput),
    /// A serials command succeeded.
    Serials(SerialOutput),
    /// A currency command succeeded.
    Currencies(crate::currencies::CurrencyOutput),
    /// A vendor command succeeded.
    Vendors(crate::vendors::VendorOutput),
    /// The result of a donor command.
    Donors(crate::donors::DonorOutput),
    /// The result of a command of the entries without a purchase.
    Gifts(crate::gifts::GiftOutput),
    /// A document of a purchase was attached or taken out.
    PurchaseFiles,
    /// The work an author sends changed.
    Submission(crate::submissions::SubmissionId),
    /// A work sent was opened or decided about, and the record of an approval.
    Reviewed(Option<elzevir_domain::catalog::InstanceId>),
    /// The library's own fields on purchases changed.
    PurchaseFields(crate::purchase_fields::PurchaseFieldOutput),
    /// A basket command succeeded.
    Baskets(crate::baskets::BasketOutput),
    /// A basket group command succeeded.
    BasketGroups(crate::basket_groups::GroupOutput),
    /// An order line command succeeded.
    OrderLines(crate::order_lines::LineOutput),
    /// An invoice command succeeded.
    Invoices(crate::invoices::InvoiceOutput),
    /// A late order command succeeded.
    LateOrders(crate::late_orders::LateOrderOutput),
    /// A library list command succeeded.
    LibraryLists(crate::record_lists::LibraryListOutput),
    /// A patron list command succeeded.
    PatronLists(crate::patron_lists::PatronListOutput),
    /// An alert request command succeeded.
    SerialAlerts(crate::serial_alerts::SerialAlertOutput),
    /// A routing list command succeeded.
    RoutingLists(crate::routing_lists::RoutingListOutput),
    /// A sheet or printer adjustment command succeeded.
    PrintSettings(crate::print_settings::PrintSettingsOutput),
    /// A label batch command succeeded.
    LabelBatches(crate::label_batches::LabelBatchOutput),
    /// The answer of a live inventory.
    ShelfInventory(crate::shelf_inventory::ShelfInventoryOutput),
    /// A card batch command succeeded.
    CardBatches(crate::card_batches::CardBatchOutput),
    /// A budget or fund command succeeded.
    Budgets(crate::budgets::BudgetOutput),
    /// What was recorded of a run of a task of the server.
    Tasks(crate::tasks::TaskOutput),
    /// What the version that started has was recorded.
    Photographed,
    /// That an account saw what changed was recorded.
    ChangesSeen,
    /// A subscription command succeeded.
    Subscriptions(SubscriptionOutput),
    /// An issue command succeeded.
    Issues(IssueOutput),
    /// A purchase suggestion command succeeded.
    PurchaseSuggestions(SuggestionOutput),
    /// The accounts whose permissions a profile change replaced.
    Profile(ProfileOutput),
    /// What the switch did with Koha's staff.
    KohaStaffMigrated(crate::koha_migration::KohaStaffMigrated),
}

/// Why a command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteRefusal {
    /// The command belongs to a module that is off (docs/specs/operations/modules.md,
    /// item 15).
    #[error("the module is off")]
    ModuleOff(Module),
    /// A daily limit of requests to the AI provider leaves no room for another.
    #[error("daily limit of {} requests reached", .0.limit)]
    CaptureDailyLimit(crate::capture_usage::DailyLimit),
    /// A change of the AI Center breaks one of its rules.
    #[error(transparent)]
    AiCenter(#[from] crate::ai_center::AiRefusal),
    /// A change to the list of servers was refused.
    #[error(transparent)]
    SourceServers(#[from] crate::source_servers::ServerRefusal),
    /// Another administrator saved a newer choice.
    #[error("capture settings changed")]
    CaptureSettingsConflict,
    /// Capture requires a fresh review.
    #[error("capture requires a fresh authorized review")]
    CaptureConflict,
    /// Replay returns the committed IDs after rolling back the redundant audit.
    #[error("capture previously confirmed")]
    CaptureReplay(crate::capture_confirmation::CreatedFamily),
    /// The report changed or this revision cannot be saved.
    #[error("report revision refused")]
    ReportRevision,
    /// The report was not saved or moved, and the person can do something about it.
    #[error(transparent)]
    Report(#[from] crate::reports::institution::ReportRefusal),
    /// Domain refusal from the repository.
    #[error(transparent)]
    Repository(crate::repository::RepositoryError),
    /// Idempotent replay rolls back its redundant audit entry.
    #[error("repository upload already committed")]
    RepositoryReplay(Box<crate::repository::UploadReceipt>),
    /// Authority confirmation lost its reviewed identity, version or authorization.
    #[error("authority import requires a new authorized review")]
    AuthorityImport,
    /// Private registration plan is stale, unauthorized or conflicts with a native patron.
    #[error("registration import requires a new authorized review")]
    PatronImport,
    /// Circulation evidence or authorization changed.
    #[error("movement import requires a new authorized review")]
    MovementImport,
    /// Assignment requires an existing operator and branch.
    #[error("unknown staff login or branch")]
    UnknownReportAssignment,
    /// A session's active branch must be a branch that exists.
    #[error("unknown branch {0}")]
    UnknownActiveBranch(i64),
    /// The account saved its navigation elsewhere after this form was drawn.
    #[error("the navigation was saved elsewhere meanwhile")]
    NavigationChanged,
    /// The account saved its preferences elsewhere after this form was drawn.
    #[error("the preferences were saved elsewhere meanwhile")]
    PreferencesChanged,
    /// The staff account that sent the command lacks the permission it needs
    /// (docs/specs/operations/staff-profiles.md, item 11).
    #[error("this staff account lacks the `{}` permission", .0.as_str())]
    NotPermitted(Permission),
    /// The staff account holds the permission, and not at the branch of the operation
    /// (docs/specs/operations/staff-profiles.md, item 42).
    #[error("this staff account holds the `{}` permission, and not at branch {}", permission.as_str(), branch.0)]
    OutOfReach {
        /// What the operation needs.
        permission: Permission,
        /// Where it was tried.
        branch: BranchId,
    },
    /// The command names a patron of a branch whose patrons the staff account does not see
    /// (docs/specs/operations/staff-profiles.md, item 42b).
    #[error("this staff account does not see the patrons of branch {}", .0.0)]
    PatronOutOfSight(BranchId),
    /// The login is already taken.
    #[error("login `{0}` is already in use")]
    LoginTaken(String),
    /// A catalog command was refused.
    #[error(transparent)]
    Catalog(#[from] CatalogRefusal),
    /// A patron command was refused.
    #[error(transparent)]
    Patrons(#[from] PatronRefusal),
    /// A circulation command was refused.
    #[error(transparent)]
    Circulation(#[from] CirculationRefusal),
    /// A board command was refused.
    #[error(transparent)]
    Board(#[from] BoardRefusal),
    /// The acceptance of the report before the switch from Koha was refused.
    #[error(transparent)]
    KohaSwitch(#[from] crate::koha_switch_report::preview::AcceptRefusal),
    /// A news and pages command was refused.
    #[error(transparent)]
    Content(#[from] ContentRefusal),
    /// An appearance command was refused.
    #[error(transparent)]
    Appearance(#[from] AppearanceRefusal),
    /// A catalog settings command was refused.
    #[error(transparent)]
    CatalogSettings(#[from] CatalogSettingsRefusal),
    /// A change to the rules that hide copies was refused.
    #[error(transparent)]
    OpacRules(#[from] OpacRulesRefusal),
    /// A change to the sets offered for harvest was refused.
    #[error(transparent)]
    OaiSets(#[from] OaiSetRefusal),
    /// A change to the repositories the library harvests was refused.
    #[error(transparent)]
    HarvestSources(#[from] HarvestSourceRefusal),
    /// A change to the self-check terminals was refused.
    #[error(transparent)]
    SipTerminals(#[from] TerminalRefusal),
    /// A change to the stations, or something asked for at one, was refused.
    #[error(transparent)]
    SelfService(#[from] StationRefusal),
    /// A change to the providers of the institution's sign-in was refused.
    #[error("{0}")]
    SignInProviders(#[from] ProviderRefusal),
    /// A change to the links of the staff to them was refused.
    #[error("{0}")]
    StaffLinks(#[from] LinkRefusal),
    /// A change to a second factor was refused.
    #[error("{0}")]
    SecondFactor(#[from] SecondFactorRefusal),
    /// A change to an account of another system was refused.
    #[error("{0}")]
    SystemAccount(#[from] SystemAccountRefusal),
    /// The request of another system wrote before.
    #[error("a request with this key was already done")]
    RequestRepeated,
    /// A patron was not linked at the institution's sign-in, or not unlinked.
    #[error(transparent)]
    PatronLinks(#[from] PatronLinkRefusal),
    /// A module was not switched.
    #[error(transparent)]
    Modules(#[from] ModuleRefusal),
    /// A file or a line of an offline desk was refused.
    #[error(transparent)]
    Offline(#[from] crate::offline::OfflineRefusal),
    /// A cash register or a session of one was not changed.
    #[error(transparent)]
    Cash(#[from] crate::cash::CashRefusal),
    /// A change of a connection with a vendor or of a message was refused.
    #[error(transparent)]
    Edi(#[from] crate::edi::EdiRefusal),
    /// A change of the service of books at home was refused.
    #[error(transparent)]
    HomeDelivery(#[from] crate::home_delivery::HomeDeliveryRefusal),
    /// A change of a rotation or of its Items was refused.
    #[error(transparent)]
    Rotation(#[from] crate::rotations::RotationRefusal),
    /// A sale, a refund of one, or a change of an article was refused.
    #[error(transparent)]
    Sales(#[from] crate::sales::SalesRefusal),
    /// A course, an offering, or what is set aside for one was not changed.
    #[error(transparent)]
    Courses(#[from] crate::courses::CourseRefusal),
    /// The interlibrary loans were not changed.
    #[error(transparent)]
    Interlibrary(#[from] crate::interlibrary::InterlibraryRefusal),
    /// The online collection was not changed.
    #[error(transparent)]
    Online(#[from] crate::online_collection::OnlineRefusal),
    /// A change to what the library expects of a record was refused.
    #[error(transparent)]
    QualityRules(#[from] QualityRulesRefusal),
    /// A report of a mistake in a record was refused.
    #[error(transparent)]
    RecordReport(#[from] ReportRefusal),
    /// A change to the default values of a new record was refused.
    #[error(transparent)]
    RecordDefaults(#[from] RecordDefaultsRefusal),
    /// A change to the record templates was refused.
    #[error(transparent)]
    FormTemplates(#[from] FormTemplateRefusal),
    /// A section change failed validation or lost a race.
    #[error(transparent)]
    AuthorTable(#[from] crate::call_number::versions::Refusal),
    /// A circulation choices command was refused.
    #[error(transparent)]
    CirculationSettings(#[from] CirculationSettingsRefusal),
    /// A cover command was refused.
    #[error(transparent)]
    Cover(#[from] CoverRefusal),
    /// A serials command was refused.
    #[error(transparent)]
    Serials(#[from] SerialRefusal),
    /// A currency command was refused.
    #[error(transparent)]
    Currencies(#[from] crate::currencies::CurrencyChangeRefusal),
    /// A vendor command was refused.
    #[error(transparent)]
    Vendors(#[from] crate::vendors::VendorChangeRefusal),
    /// A donor command was refused.
    #[error(transparent)]
    Donors(#[from] crate::donors::DonorChangeRefusal),
    /// A change to the documents of a purchase was refused.
    #[error(transparent)]
    PurchaseFiles(#[from] crate::purchase_files::PurchaseFileRefusal),
    /// The work an author sends was not changed.
    #[error(transparent)]
    Submissions(#[from] crate::submissions::SubmissionRefusal),
    /// The decision about a work sent was refused.
    #[error(transparent)]
    ReviewSubmission(#[from] crate::submissions::review::ReviewRefusal),
    /// A change to the library's own fields on purchases was refused.
    #[error(transparent)]
    PurchaseFields(#[from] crate::purchase_fields::PurchaseFieldRefusal),
    /// A command of the entries without a purchase was refused.
    #[error(transparent)]
    Gifts(#[from] crate::gifts::GiftChangeRefusal),
    /// A basket command was refused.
    #[error(transparent)]
    Baskets(#[from] crate::baskets::BasketChangeRefusal),
    /// A basket group command was refused.
    #[error(transparent)]
    BasketGroups(#[from] crate::basket_groups::GroupChangeRefusal),
    /// An order line command was refused.
    #[error(transparent)]
    OrderLines(#[from] crate::order_lines::LineChangeRefusal),
    /// An invoice command was refused.
    #[error(transparent)]
    Invoices(#[from] crate::invoices::InvoiceChangeRefusal),
    /// A late order command was refused.
    #[error(transparent)]
    LateOrders(#[from] crate::late_orders::LateOrderRefusal),
    /// A library list command was refused.
    #[error(transparent)]
    LibraryLists(#[from] crate::record_lists::LibraryListRefusal),
    /// A patron list command was refused.
    #[error(transparent)]
    PatronLists(#[from] crate::patron_lists::PatronListRefusal),
    /// An alert request command was refused.
    #[error(transparent)]
    SerialAlerts(#[from] crate::serial_alerts::SerialAlertRefusal),
    /// A routing list command was refused.
    #[error(transparent)]
    RoutingLists(#[from] crate::routing_lists::RoutingListRefusal),
    /// A sheet or printer adjustment command was refused.
    #[error(transparent)]
    PrintSettings(#[from] crate::print_settings::PrintSettingsRefusal),
    /// A label batch command was refused.
    #[error(transparent)]
    LabelBatches(#[from] crate::label_batches::LabelBatchRefusal),
    /// A command of a live inventory was refused.
    #[error(transparent)]
    ShelfInventory(#[from] crate::shelf_inventory::ShelfInventoryRefusal),
    /// A card batch command was refused.
    #[error(transparent)]
    CardBatches(#[from] crate::card_batches::CardBatchRefusal),
    /// A budget or fund command was refused.
    #[error(transparent)]
    Budgets(#[from] crate::budgets::BudgetChangeRefusal),
    /// A run of a task did not start or end.
    #[error(transparent)]
    Tasks(#[from] crate::tasks::TaskRefusal),
    /// A subscription command was refused.
    #[error(transparent)]
    Subscriptions(#[from] SubscriptionRefusal),
    /// An issue command was refused.
    #[error(transparent)]
    Issues(#[from] IssueRefusal),
    /// A purchase suggestion command was refused.
    #[error(transparent)]
    PurchaseSuggestions(#[from] SuggestionRefusal),
    /// A staff profile command was refused.
    #[error(transparent)]
    Profile(#[from] ProfileRefusal),
}

/// The audit name of a change of patron categories.
const fn category_kind(change: &CategoryChange) -> &'static str {
    match change {
        CategoryChange::Create { .. } => "patrons.create_category",
        CategoryChange::Update { .. } => "patrons.update_category",
        CategoryChange::Delete(_) => "patrons.delete_category",
        CategoryChange::SetGuarantee { .. } => "patrons.set_category_guarantee",
        CategoryChange::SetExpiryNotice { .. } => "patrons.set_category_expiry_notice",
        CategoryChange::SetSelfRenewal { .. } => "patrons.set_category_self_renewal",
        CategoryChange::SetAges { .. } => "patrons.set_category_ages",
        CategoryChange::SetLongOverdue { .. } => "patrons.set_category_long_overdue",
        CategoryChange::SetShelfPickup { .. } => "patrons.set_category_shelf_pickup",
        CategoryChange::SetWaiting { .. } => "patrons.set_category_waiting",
        CategoryChange::SetSuggests { .. } => "patrons.set_category_suggests",
        CategoryChange::SetSends { .. } => "patrons.set_category_sends",
    }
}

/// The audit name of a change of additional patron fields.
const fn field_kind(change: &crate::patron_fields::FieldChange) -> &'static str {
    match change {
        crate::patron_fields::FieldChange::Create(_) => "patrons.create_field",
        crate::patron_fields::FieldChange::Update { .. } => "patrons.update_field",
        crate::patron_fields::FieldChange::Delete(_) => "patrons.delete_field",
    }
}

/// The audit name of a patron command.
const fn patron_kind(command: &PatronCommand) -> &'static str {
    match command {
        PatronCommand::ChangeCategory(change) => category_kind(change),
        PatronCommand::ChangeField(change) => field_kind(change),
        PatronCommand::ChangeTemplate(change) => match **change {
            crate::patron_template::PatronTemplateChange::Save { .. } => "patrons.save_template",
            crate::patron_template::PatronTemplateChange::Reset { .. } => "patrons.reset_template",
        },
        PatronCommand::Add(_) => "patrons.add",
        PatronCommand::AddDependent(_) => "patrons.add_dependent",
        PatronCommand::AddAlike(_) => "patrons.add_alike",
        PatronCommand::Update(_) => "patrons.update",
        PatronCommand::View(_) => "patrons.view",
        PatronCommand::Consult(_) => "patrons.consult",
        PatronCommand::EndService(_) => "patrons.end_service",
        PatronCommand::RevealCpf(_) => "patrons.reveal_cpf",
        PatronCommand::RevealContacts(_) => "patrons.reveal_contacts",
        PatronCommand::RevealSensitive { .. } => "patrons.reveal_sensitive",
        PatronCommand::ViewReadingHistory(_) => "patrons.view_reading_history",
        PatronCommand::CountSignIn { .. } => "patrons.count_sign_in",
        PatronCommand::NoteActivity { .. } => "patrons.note_activity",
        PatronCommand::ViewWaitingHolds { .. } => "patrons.view_waiting_holds",
        PatronCommand::ViewHoldQueue { .. } => "patrons.view_hold_queue",
        PatronCommand::ViewListed { .. } => "patrons.view_listed",
        PatronCommand::ViewNotices { .. } => "patrons.view_notices",
        PatronCommand::SetPassword { .. } => "patrons.set_password",
        PatronCommand::ChangeOwnPassword { .. } => "patrons.change_own_password",
        PatronCommand::SetReadingHistory { .. } => "patrons.set_reading_history",
        PatronCommand::ForgetOwnHistory { .. } => "patrons.forget_own_history",
        PatronCommand::SetDueNotices { .. } => "patrons.set_due_notices",
        PatronCommand::SetAutoRenew { .. } => "patrons.set_auto_renew",
        PatronCommand::SetNoticeLanguage { .. } => "patrons.set_notice_language",
        PatronCommand::SetGuarantors { .. } => "patrons.set_guarantors",
        PatronCommand::SetRelationships { .. } => "patrons.set_relationships",
        PatronCommand::SetGuarantorView { .. } => "patrons.set_guarantor_view",
        PatronCommand::Anonymize(_) => "patrons.anonymize",
        PatronCommand::Delete(_) => "patrons.delete",
        PatronCommand::Export(_) => "patrons.export",
        PatronCommand::ApplyRetention { .. } => "patrons.apply_retention",
        PatronCommand::MigrateKoha(_) => "patrons.migrate_koha",
        PatronCommand::MigrateKohaCirculation(_) => "patrons.migrate_koha_circulation",
        PatronCommand::MigrateKohaAccounts(_) => "patrons.migrate_koha_accounts",
        PatronCommand::MigrateKohaHistory(_) => "patrons.migrate_koha_history",
        PatronCommand::MigrateKohaRules(_) => "patrons.migrate_koha_rules",
        PatronCommand::MigrateKohaCalendar(_) => "patrons.migrate_koha_calendar",
        PatronCommand::MigrateKohaAttributes(_) => "patrons.migrate_koha_attributes",
        PatronCommand::MigrateKohaStatuses(_) => "patrons.migrate_koha_statuses",
        PatronCommand::MigrateKohaGuarantors(_) => "patrons.migrate_koha_guarantors",
        PatronCommand::ImportSheet(_) => "patrons.import_sheet",
        PatronCommand::Recovery(command) => command.kind(),
        PatronCommand::SignInLink(command) => command.kind(),
        PatronCommand::SelfRegister(_) => "patrons.self_register",
        PatronCommand::RegistrationRequest(request) => request.kind(),
        PatronCommand::RegistrationsTold { .. } => "patrons.registrations_told",
        PatronCommand::Enrolment(command) => command.kind(),
        PatronCommand::Details(command) => command.kind(),
        PatronCommand::Erasure(command) => command.kind(),
        PatronCommand::AnswerPolicy(_) => "patrons.answer_policy",
        PatronCommand::KeptSearches(command) => command.kind(),
        PatronCommand::CloseAccount(_) => "patrons.close_account",
        PatronCommand::Message(command) => command.kind(),
        PatronCommand::Batch(command) => command.kind(),
    }
}

/// [`WriteCommand::kind`] of a command of the catalog.
const fn catalog_kind(command: &CatalogCommand) -> &'static str {
    match command {
        CatalogCommand::CreateBranch { .. } => "catalog.create_branch",
        CatalogCommand::CreatePolicy { .. } => "catalog.create_policy",
        CatalogCommand::CreateHub { .. } => "catalog.create_hub",
        CatalogCommand::AddRecord(_) => "catalog.add_record",
        CatalogCommand::AddPart(_) => "catalog.add_part",
        CatalogCommand::AddItem(_) => "catalog.add_item",
        CatalogCommand::ImportRecord(_) => "catalog.import_record",
        CatalogCommand::ReplaceRecord { .. } => "catalog.replace_record",
        CatalogCommand::UpdateWork(_) => "catalog.update_work",
        CatalogCommand::ConfirmIdentifiers(_) => "catalog.confirm_identifiers",
        CatalogCommand::ConfirmIdentifier(_) => "catalog.confirm_identifier",
        CatalogCommand::UpdateInstance(_) => "catalog.update_instance",
        CatalogCommand::AddInstance(_) => "catalog.add_instance",
        CatalogCommand::AddWork(_) => "catalog.add_work",
        CatalogCommand::AddExpression(_) => "catalog.add_expression",
        CatalogCommand::AddRelatedWork(_) => "catalog.add_related_work",
        CatalogCommand::SaveItems(_) => "catalog.save_items",
        CatalogCommand::MoveItem(_) => "catalog.move_item",
        CatalogCommand::MoveInstance(_) => "catalog.move_instance",
        CatalogCommand::MoveWork(_) => "catalog.move_work",
        CatalogCommand::ChangeItems(_) => "catalog.change_items",
        CatalogCommand::ChangeItemList(_) => "catalog.change_item_list",
        CatalogCommand::TemporaryPlace(_) => "catalog.temporary_place",
        CatalogCommand::TemporaryPlacesInSearch => "catalog.temporary_places_in_search",
        CatalogCommand::DeleteItems(_) => "catalog.delete_items",
        CatalogCommand::DeleteBlock(_) => "catalog.delete_block",
        CatalogCommand::Restore(_) => "catalog.restore",
        CatalogCommand::RestoreDeletion(_) => "catalog.restore_deletion",
        CatalogCommand::FinishCataloging(_) => "catalog.finish_cataloging",
        CatalogCommand::AddDeskRecord(_) => "catalog.add_desk_record",
        CatalogCommand::ReviewDeskRecord(_) => "catalog.review_desk_record",
        CatalogCommand::PurgeDeletion(_) => "catalog.purge_deletion",
        CatalogCommand::UndoSave(_) => "catalog.undo_save",
        CatalogCommand::MergeInstances(_) => "catalog.merge_instances",
        CatalogCommand::MergeWorks(_) => "catalog.merge_works",
        CatalogCommand::MergeHubs(_) => "catalog.merge_hubs",
        CatalogCommand::UndoMerge(_) => "catalog.undo_merge",
        CatalogCommand::Batch(command) => command.kind(),
        CatalogCommand::CallNumbers(command) => command.kind(),
        CatalogCommand::KeepNumbers(_) => "catalog.keep_call_numbers",
        CatalogCommand::TellLabels(command) => command.news.kind(),
        CatalogCommand::Import(command) => command.kind(),
        CatalogCommand::TellApart(_) => "catalog.tell_records_apart",
        CatalogCommand::ChangeSavedList(_) => "catalog.change_saved_list",
        CatalogCommand::ChangeTemplate(_) => "catalog.change_template",
        CatalogCommand::ChangeSavedSearch(_) => "catalog.change_saved_search",
        CatalogCommand::NameCodes(_) => "catalog.name_codes",
        CatalogCommand::NameKohaPlaces(_) => "catalog.name_koha_places",
        CatalogCommand::ChangeRegistry(_) => "catalog.change_registry",
        CatalogCommand::SetTypeTranslations(_) => "catalog.set_type_translations",
        CatalogCommand::SetStatements(_) => "catalog.set_statements",
        CatalogCommand::EditStatements(_) => "catalog.edit_statements",
        CatalogCommand::UpdateAgent(_) => "catalog.update_agent",
        CatalogCommand::LinkAuthority(_) => "catalog.link_authority",
        CatalogCommand::UnlinkAuthority(_) => "catalog.unlink_authority",
        CatalogCommand::NameInWork(_) => "catalog.name_in_work",
        CatalogCommand::MergeAuthorities(_) => "catalog.merge_authorities",
        CatalogCommand::MarkDistinct(_) => "catalog.mark_distinct_authorities",
        CatalogCommand::DeleteAuthorities(_) => "catalog.delete_authorities",
        CatalogCommand::MakeAuthority(_) => "catalog.make_authority",
        CatalogCommand::DescribeAuthority(_) => "catalog.describe_authority",
        CatalogCommand::RelateAuthorities(relating) if relating.remove => {
            "catalog.unrelate_authorities"
        }
        CatalogCommand::RelateAuthorities(_) => "catalog.relate_authorities",
        CatalogCommand::LinkToRecords(_) => "catalog.link_to_authority_records",
        CatalogCommand::UndoAuthorityMerge(_) => "catalog.undo_authority_merge",
        CatalogCommand::HubToSeries(_) => "catalog.hub_to_series",
        CatalogCommand::UpdateSubject(_) => "catalog.update_subject",
        CatalogCommand::Inventory(_) => "catalog.inventory",
    }
}

/// The audit name of a staff account command.
const fn staff_kind(command: &StaffCommand) -> &'static str {
    match command {
        StaffCommand::SetReportBranch { .. } => "staff.report_branch",
        StaffCommand::Create { .. } => "staff.create",
        StaffCommand::MigrateKoha(_) => "staff.migrate_koha",
        StaffCommand::SignInRefused(_) => "staff.sign_in_refused",
        StaffCommand::SignedIn(_) => "staff.signed_in",
        StaffCommand::ActiveBranch(_) => "staff.active_branch",
        StaffCommand::Navigation(_) => "staff.navigation",
        StaffCommand::Preferences(_) => "staff.preferences",
        StaffCommand::ChangesSeen(_) => "staff.changes_seen",
        StaffCommand::ListView(_) => "staff.list_view",
        StaffCommand::SearchCombination(_) => "staff.search_combination",
        StaffCommand::Profile(command) => command.kind(),
        StaffCommand::Link(command) => command.kind(),
        StaffCommand::SecondFactor(command) => command.kind(),
        StaffCommand::SystemAccount(command) => command.kind(),
        StaffCommand::SystemCall(_) => "staff.system_call",
    }
}

/// The audit name of a noticeboard command.
const fn board_kind(command: &BoardCommand) -> &'static str {
    match command {
        BoardCommand::Add(_) => "board.add",
        BoardCommand::Update { .. } => "board.update",
        BoardCommand::Remove { .. } => "board.remove",
        BoardCommand::ArrivalsSeen(_) => "board.arrivals_seen",
    }
}

/// Whether `granted` has the two permissions.
fn both(granted: &BTreeSet<Permission>, one: Permission, other: Permission) -> bool {
    granted.contains(&one) && granted.contains(&other)
}

/// Whether `granted` has the orders of the staff member or of everyone, as Koha's
/// `order_manage_all` passes where `order_manage` is missing (orders.md, item 4).
fn takes_orders(granted: &BTreeSet<Permission>) -> bool {
    granted.contains(&Permission::Orders) || granted.contains(&Permission::AllOrders)
}

impl WriteCommand {
    /// The write itself, without the key of the request that asked for it.
    #[must_use]
    pub fn inner(&self) -> &Self {
        match self {
            Self::Once(once) => once.command.inner(),
            command => command,
        }
    }

    /// How many rows a batch of the Koha switch brings, the only thing its audit entry
    /// keeps.
    fn switch_rows(&self) -> Option<usize> {
        match self {
            // Logins and password hashes stay out of the audit log (item 20).
            Self::Staff(StaffCommand::MigrateKoha(batch)) => Some(batch.accounts.len()),
            // The rows of a file are the vendor's (electronic-resources.md, item 33).
            Self::Online(crate::online_collection::OnlineCommand::Titles(command)) => {
                command.rows()
            }
            // The same, of a report of usage (item 51).
            Self::Online(crate::online_collection::OnlineCommand::Usage(command)) => command.rows(),
            // The texts and images are the library's own, already in the contents
            // (news-and-pages.md, item 24).
            Self::Content(ContentCommand::MigrateKoha { batch, .. }) => Some(batch.contents.len()),
            // Koha's numbers stay at the edge (frequencies-and-patterns.md, item 21).
            Self::Serials(SerialCommand::MigrateKoha { batch }) => {
                Some(batch.frequencies.len() + batch.patterns.len())
            }
            // Koha's numbers stay at the edge (subscriptions.md, item 25).
            // A list's name and titles say something about its owner (lists.md, item 20).
            Self::Subscriptions(SubscriptionCommand::MigrateKoha { .. })
            | Self::MigrateKohaList(_) => Some(1),
            // Koha's numbers and the issues' texts stay at the edge (receiving.md, item 24.5).
            Self::Issues(IssueCommand::MigrateKoha(issues)) => Some(issues.issues.len()),
            // Headings stay at the edge, as the authority import keeps them (item 43 of
            // authority-merge.md).
            Self::MigrateKohaAuthorities(batch) => Some(batch.len()),
            // A batch's description and Items stay at the edge, as the lists' do.
            Self::MigrateKohaLabelBatches(batches) => Some(batches.len()),
            Self::BringReportGroups(shelves) => Some(shelves.len()),
            Self::BringKohaCash(register) => Some(register.cash_ups.len()),
            Self::BringKohaRotations(batch) => Some(batch.len()),
            Self::BringKohaHomeDelivery(batch) => Some(batch.len()),
            Self::BringKohaEdi(batch) => Some(batch.len()),
            Self::BringKohaEdiFiles(files) => Some(files.len()),
            Self::BringKohaSales(batch) => Some(batch.articles.len() + batch.sales.len()),
            // Requests name patrons: only their count is written.
            Self::BringKohaInterlibrary(batch) => Some(batch.len()),
            Self::BringKohaOnline(batch) => Some(batch.len()),
            Self::ImportPatrons(command) => Some(command.rows.len()),
            Self::BringKohaCourse(course) => Some(course.entries.len() + course.items.len()),
            // Card batches name patrons: only their count is written (patron-cards.md,
            // item 44).
            Self::MigrateKohaCardBatches(batches) => Some(batches.len()),
            // Koha's numbers stay at the edge (late-orders.md, item 15).
            Self::LateOrders(crate::late_orders::LateOrderCommand::MigrateKoha(lines)) => {
                Some(lines.len())
            }
            // Which patron had which Item stays out of the audit log (lgpd.md, item 38).
            Self::Patrons(PatronCommand::MigrateKohaCirculation(batch)) => Some(
                batch.loans.len()
                    + batch.holds.len()
                    + batch.transfers.len()
                    + batch.claims.len()
                    + batch.groups.len(),
            ),
            // The values say something about their patrons (lgpd.md, item 5).
            Self::Patrons(PatronCommand::MigrateKohaAttributes(batch)) => Some(batch.values.len()),
            Self::Patrons(PatronCommand::MigrateKohaHistory(batch)) => {
                Some(batch.returned.len() + batch.ended_holds.len())
            }
            // Readers' numbers and texts stay out of the audit log (suggestions.md, item 29).
            Self::PurchaseSuggestions(SuggestionCommand::MigrateKoha(batch)) => {
                Some(batch.suggestions.len())
            }
            _ => None,
        }
    }

    fn report_audit(&self) -> Option<AuditPayload<'_>> {
        Some(match self {
            Self::ChangeReportLibrary {
                report_id, change, ..
            } => library_audit(*report_id, change),
            Self::ChangeReportGroup { group, change, .. } => AuditPayload::ReportGroup {
                report_group: group.0,
                removed: matches!(change, crate::reports::institution::GroupChange::Remove),
            },
            Self::RecordReportRun(_, run) => AuditPayload::ReportRun(run),
            // Neither an answer nor a line: they may be of a patron.
            Self::KeepReportResult(_, keep) => AuditPayload::ReportKept {
                report_id: keep.report_id,
                revision: keep.revision,
                lines: keep.whole.lines.len(),
                patron_fields: &keep.whole.personal,
            },
            Self::DeleteReportResult(_, report_id, result) => AuditPayload::ReportResultDeleted {
                report_id: *report_id,
                result: result.0,
            },
            Self::ChangeReportAddress(_, change) => address_audit(change),
            Self::ChangeReportSchedule(_, changed) => AuditPayload::ReportSchedule {
                report_id: changed.report_id,
                name: changed.change.name(),
            },
            Self::NoteReportSchedule(note) => scheduled_audit(note),
            Self::ReportDelivery(DeliveryCommand::Note(note)) => AuditPayload::ReportDelivery {
                report_id: note.report_id,
                to: &note.to,
                outcome: note.outcome.code(),
                patron_fields: &note.personal,
            },
            // The address itself is on its page.
            Self::ReportDelivery(DeliveryCommand::Address(_, address)) => {
                AuditPayload::ReportOwnAddress {
                    given: address.is_some(),
                }
            }
            Self::ReportDelivery(DeliveryCommand::Change(_, change)) => {
                AuditPayload::ReportDestination {
                    name: change.name(),
                    personal: change.personal(),
                }
            }
            Self::SaveReport(_, draft) => AuditPayload::Report {
                report_id: draft.id,
                previous_revision: draft.revision,
            },
            _ => return None,
        })
    }

    /// Payload stored alongside the actor and action. Credential changes record the target
    /// and, for patrons, whether OPAC access was enabled. Other commands keep their
    /// existing representation for readers such as the catalog history.
    #[must_use]
    pub fn audit_payload(&self) -> impl Serialize {
        if let Some(payload) = self.report_audit() {
            return payload;
        }
        if let Some(rows) = self.switch_rows() {
            return AuditPayload::Registration { rows };
        }
        if let Self::Issues(command) = self
            && let Some(payload) = issue_audit(command)
        {
            return payload;
        }
        match self {
            Self::ImportMovements(cmd) => AuditPayload::Registration {
                rows: cmd.document.rows().len(),
            },
            Self::ImportRegistrations(cmd) => AuditPayload::Registration {
                rows: cmd.patrons.as_ref().map_or(0, |p| p.rows.len())
                    + cmd
                        .authorities
                        .as_ref()
                        .map_or(0, |a| a.document.prepared().units.len())
                    + cmd.catalog.as_ref().map_or(0, |c| c.records.len()),
            },
            Self::ImportAuthorities(cmd) => AuditPayload::Registration {
                rows: cmd.document.prepared().units.len(),
            },
            Self::ImportRecipe(page) => AuditPayload::Registration {
                rows: page.rows.len(),
            },
            Self::ConfirmRecipe(command) => AuditPayload::RecipeConfirmation(command),
            Self::ImportRecipePatrons(page) => AuditPayload::Registration {
                rows: page.rows.len(),
            },
            Self::CancelImportBatch(removed) => AuditPayload::ImportBatch(removed),
            Self::CaptureUsage(_, event) => AuditPayload::CaptureUsage(event),
            Self::AssistantTurn(_, event) => AuditPayload::AssistantTurn(event),
            Self::HarvestSources(command) if let Some(step) = command.step() => harvest_audit(step),
            // How many records, never the whole list of a large set.
            Self::OaiSets(OaiSetCommand::Refresh(refresh)) => set_audit(refresh),
            Self::ConfirmCapture(c) => AuditPayload::Capture {
                origins: c.origins(),
                assistance: c.assistance(),
            },
            Self::Content(ContentCommand::AddImage { image, .. }) => AuditPayload::Image {
                sha256: image.sha256(),
                bytes: image.bytes().len(),
            },
            // Only how many: the switch's images are the library's own, the others come
            // from the outside sources (covers.md, items 16 and 21).
            Self::Cover(
                command @ (CoverCommand::MigrateKoha { .. }
                | CoverCommand::Looked { .. }
                | CoverCommand::Searched { .. }),
            ) => AuditPayload::Registration {
                rows: command.registration_rows(),
            },
            Self::Cover(CoverCommand::Add {
                instance, cover, ..
            }) => AuditPayload::Cover {
                instance: *instance,
                sha256: cover.sha256(),
                bytes: cover.image().bytes.len(),
            },
            Self::Appearance(AppearanceCommand::Style(command)) => AuditPayload::LibraryStyle {
                bytes: command.bytes(),
            },
            Self::Appearance(command) if let Some(image) = command.image() => AuditPayload::Image {
                sha256: image.sha256(),
                bytes: image.bytes().len(),
            },
            Self::PrintSettings(crate::print_settings::PrintSettingsCommand::Image(command))
                if let Some(payload) = command.audited() =>
            {
                AuditPayload::LibraryImage(payload)
            }
            Self::PurchaseSuggestions(SuggestionCommand::Create(new)) => suggestion_audit(new),
            Self::Circulation(command) if let Some(payload) = circulation_audit(command) => payload,
            Self::MissedSearches(_) => AuditPayload::MissedSearches {},
            Self::Donors(command) => AuditPayload::Donor(command.audited()),
            Self::Repository(cmd) => AuditPayload::Repository(cmd.audit_payload()),
            Self::Submissions(cmd) => AuditPayload::Repository(cmd.audit_payload()),
            Self::ReviewSubmission(cmd) => AuditPayload::Repository(cmd.audit_payload()),
            Self::Staff(command) if let Some(payload) = staff_audit(command) => payload,
            Self::Patrons(command) if let Some(payload) = patron_audit(command) => payload,
            Self::PatronLists(command) => {
                let (patron, list, change) = command.audited();
                AuditPayload::PatronList {
                    patron,
                    list,
                    change,
                }
            }
            Self::AtStation(act) => act.command.audit_payload(),
            _ => AuditPayload::Command(self),
        }
    }

    /// Whether this is a confirmed page of an import, with up to a thousand rows and all
    /// that goes with them, which the writer puts in a transaction of its own.
    #[must_use]
    pub const fn writes_a_page(&self) -> bool {
        matches!(
            self,
            Self::ImportAuthorities(_)
                | Self::ImportMovements(_)
                | Self::ImportPatrons(_)
                | Self::ImportRegistrations(_)
                | Self::ImportRecipe(_)
                | Self::ImportRecipePatrons(_)
        )
    }

    /// Short, stable name for the audit log.
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one arm for each kind of command")]
    pub const fn kind(&self) -> &'static str {
        match self {
            // Only the write inside gets to the audit log.
            Self::Once(_) => "staff_api.once",
            Self::RecordReportRun(_, _) => "reports.run",
            Self::SaveReport(_, _) => "reports.save",
            Self::ChangeReportLibrary { change, .. } => change.kind(),
            Self::ChangeReportGroup { .. } => "reports.group",
            Self::KeepReportResult(..) => "reports.keep",
            Self::DeleteReportResult(..) => "reports.delete_result",
            Self::ChangeReportAddress(_, change) => change.kind(),
            Self::ChangeReportSchedule(_, changed) => changed.change.kind(),
            Self::NoteReportSchedule(_) => "reports.scheduled_run",
            Self::ReportDelivery(command) => command.kind(),
            Self::ImportMovements(_) => "movements.import",
            Self::ImportRegistrations(_) => "registrations.import",
            Self::ImportRecipe(_) => "recipe.import",
            Self::ConfirmRecipe(_) => "recipe.confirm",
            Self::ImportRecipePatrons(_) => "recipe.import_patrons",
            Self::CancelImportBatch(_) => "import.batch_cancelled",
            Self::ImportAuthorities(_) => "authorities.import",
            Self::MigrateKohaAuthorities(_) => "catalog.migrate_koha_authorities",
            Self::MigrateKohaList(_) => "catalog.migrate_koha_list",
            Self::MigrateKohaLabelBatches(_) => "labels.migrate_koha_batches",
            Self::BringReportGroups(_) => "reports.bring_groups",
            Self::BringKohaCash(_) => "koha.bring_cash",
            Self::BringKohaRotations(_) => "koha.bring_rotations",
            Self::BringKohaHomeDelivery(_) => "koha.bring_home_delivery",
            Self::BringKohaEdi(_) => "koha.bring_edi",
            Self::BringKohaEdiFiles(_) => "koha.bring_edi_files",
            Self::BringKohaSales(_) => "koha.bring_sales",
            Self::BringKohaInterlibrary(_) => "koha.bring_interlibrary",
            Self::BringKohaOnline(_) => "koha.bring_online",
            Self::BringKohaCourse(_) => "koha.bring_course",
            Self::MigrateKohaCardBatches(_) => "cards.migrate_koha_batches",
            Self::KohaSwitchReported(_) => "koha.switch_reported",
            Self::KohaSwitchPreviewed(_) => "koha.switch_previewed",
            Self::KohaSwitchAccepted(_) => "koha.switch_accepted",
            Self::PreviousCopyRemoved(_) => "operations.previous_copy_removed",
            Self::PreviousCopyPutBack(_) => "operations.previous_copy_put_back",
            Self::RestoreLeftoversRemoved(_) => "operations.restore_leftovers_removed",
            Self::ImportPatrons(_) => "patrons.import",
            Self::SelectCapture(_) => "ai.select_capture",
            Self::AiCenter(command) => command.change.kind(),
            Self::SourceServers(command) => command.kind(),
            Self::OwnAi(command) => command.change.kind(),
            Self::CaptureUsage(_, event) => event.kind(),
            Self::AssistantTurn(_, event) => event.kind(),
            Self::ConfirmCapture(_) => "catalog.confirm_capture",
            Self::Repository(cmd) => cmd.kind(),
            Self::Staff(command) => staff_kind(command),
            Self::Catalog(command) => catalog_kind(command),
            Self::Patrons(command) => patron_kind(command),
            Self::Circulation(command) => command.kind(),
            Self::Board(command) => board_kind(command),
            Self::Content(command) => command.kind(),
            Self::MissedSearches(command) => command.kind(),
            Self::RecordReports(command) => command.kind(),
            Self::PageProblems(command) => command.kind(),
            Self::Appearance(command) => command.kind(),
            Self::CatalogSettings(command) => command.kind(),
            Self::OpacRules(command) => command.kind(),
            Self::OaiSets(command) => command.kind(),
            Self::HarvestSources(command) => command.kind(),
            Self::SipTerminals(command) => command.kind(),
            Self::SelfService(command) => command.kind(),
            Self::AtStation(act) => act.command.kind(),
            Self::SignInProviders(command) => command.kind(),
            Self::Modules(command) => command.kind(),
            Self::Offline(command) => command.kind(),
            Self::Cash(command) => command.kind(),
            Self::Rotation(command) => command.kind(),
            Self::Edi(command) => command.kind(),
            Self::HomeDelivery(command) => command.kind(),
            Self::Sales(command) => command.kind(),
            Self::Courses(command) => command.kind(),
            Self::Interlibrary(command) => command.kind(),
            Self::Online(command) => command.kind(),
            Self::QualityRules(command) => command.kind(),
            Self::RecordDefaults(command) => command.kind(),
            Self::FormTemplates(command) => command.kind(),
            Self::AuthorTable(command) => command.kind(),
            Self::CirculationSettings(command) => command.kind(),
            Self::Cover(command) => command.kind(),
            Self::Serials(command) => command.kind(),
            Self::Currencies(command) => command.kind(),
            Self::Vendors(command) => command.kind(),
            Self::Donors(command) => command.kind(),
            Self::Gifts(command) => command.kind(),
            Self::Baskets(command) => command.kind(),
            Self::BasketGroups(command) => command.kind(),
            Self::OrderLines(command) => command.kind(),
            Self::Invoices(command) => command.kind(),
            Self::PurchaseFiles(command) => command.kind(),
            Self::Submissions(command) => command.kind(),
            Self::ReviewSubmission(command) => command.kind(),
            Self::PurchaseFields(command) => command.kind(),
            Self::LateOrders(command) => command.kind(),
            Self::LibraryLists(command) => command.kind(),
            Self::PatronLists(command) => command.kind(),
            Self::SerialAlerts(command) => command.kind(),
            Self::RoutingLists(command) => command.kind(),
            Self::PrintSettings(command) => command.kind(),
            Self::LabelBatches(command) => command.kind(),
            Self::ShelfInventory(command) => command.kind(),
            Self::CardBatches(command) => command.kind(),
            Self::Budgets(command) => command.kind(),
            Self::Tasks(command) => command.kind(),
            Self::Photograph(_) => "operations.version_started",
            Self::Subscriptions(command) => command.kind(),
            Self::Issues(command) => command.kind(),
            Self::PurchaseSuggestions(command) => command.kind(),
        }
    }

    /// The module the command belongs to, by its kind or by the policy choice it changes
    /// (docs/specs/operations/modules.md, items 15 and 20).
    #[must_use]
    pub fn module(&self) -> Option<Module> {
        use crate::circulation_settings::CirculationSettingsCommand as Settings;
        match self {
            Self::Once(once) => once.command.module(),
            Self::CirculationSettings(
                Settings::Save { choice, .. }
                | Settings::Reset { choice, .. }
                | Settings::SaveException { choice, .. }
                | Settings::RemoveException { choice, .. },
            ) => Module::of_choice(choice.0.key()),
            Self::AtStation(_) => Some(Module::SelfService),
            _ => Module::of_command(self.kind()),
        }
    }

    /// The permission a staff member needs to submit this command
    /// (docs/specs/operations/staff-profiles.md, items 10 and 11). Checked where a person's
    /// request becomes a command, and again by the writer.
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one arm for each kind of command")]
    pub fn permission(&self) -> Permission {
        match self {
            Self::Once(once) => once.command.permission(),
            Self::Circulation(command) => circulation_permission(command),
            Self::ImportMovements(_) => Permission::OperateDesk,
            Self::Patrons(command) => patron_permission(command),
            // A patron's own list command comes with no staff account; staff never send it,
            // as `allowed` says (lists.md, item 26).
            // Koha: `borrowers.edit_borrowers` to see and remove a patron's requests
            // (history-and-alerts.md, item 22).
            Self::ImportPatrons(_)
            | Self::ImportRecipePatrons(_)
            | Self::PatronLists(_)
            | Self::SerialAlerts(_)
            | Self::MigrateKohaCardBatches(_) => Permission::EditPatrons,
            // A card batch shows patrons' names and changes none of them: it needs what
            // opens their records, so operating the desk passes too, as `allowed` says
            // (patron-cards.md, item 37; staff-profiles.md, item 43b).
            Self::CardBatches(_) => Permission::SeePatrons,
            Self::Board(command) => command.permission(),
            Self::RecordReportRun(_, _)
            | Self::KeepReportResult(..)
            | Self::DeleteReportResult(..)
            | Self::ChangeReportSchedule(..)
            | Self::NoteReportSchedule(_) => Permission::RunReports,
            Self::ReviewSubmission(_) => Permission::RepositoryReview,
            Self::ReportDelivery(command) => command.permission(),
            Self::ChangeReportAddress(_, change) => change.permission(),
            Self::SaveReport(_, _)
            | Self::ChangeReportLibrary { .. }
            | Self::ChangeReportGroup { .. } => Permission::ReportStudio,
            // Koha: `tools.edit_additional_contents`.
            Self::Content(_)
            // The public's own problem comes with no staff member (page-problems.md, item 10).
            | Self::PageProblems(_) => Permission::NewsAndPages,
            Self::MissedSearches(command) => command.permission(),
            // Koha: the `serials` module (frequencies-and-patterns.md, item 19).
            Self::Serials(_) => Permission::SerialSettings,
            // Koha: `acquisition.currencies_manage` (budgets.md, item 6).
            Self::Currencies(_) => Permission::Currencies,
            // Koha: `acquisition.contracts_manage` (vendors.md, item 22).
            Self::Vendors(command) if command.changes_a_contract() => Permission::Contracts,
            // Koha: `acquisition.vendors_manage` (vendors.md, item 8).
            Self::Vendors(_) => Permission::Vendors,
            // Koha has none: a gift there is an order (gifts.md, item 13).
            Self::Donors(_) | Self::Gifts(_) => Permission::Gifts,
            Self::BasketGroups(_) => Permission::BasketGroups,
            Self::Baskets(command) => basket_permission(command),
            // Koha: `acquisition.order_manage` (orders.md, item 4).
            Self::OrderLines(_) => Permission::Orders,
            Self::Invoices(command) => invoice_permission(command),
            Self::PurchaseFiles(command) => command.permission(),
            Self::PurchaseFields(command) => command.permission(),
            Self::LateOrders(command) => command.permission(),
            // Koha: `lists.edit_public_lists` and its siblings, kept as one (lists.md, item 8).
            // The switch runs with no staff member, as the rest of the switch does.
            Self::LibraryLists(_) | Self::MigrateKohaList(_) => Permission::PublicLists,
            // Koha: `tools.label_creator` (labels.md, item 21).
            Self::PrintSettings(_) => Permission::LabelsAndCards,
            Self::Catalog(command) => catalog_permission(command),
            Self::Budgets(command) => command.permission(),
            Self::Subscriptions(command) => subscription_permission(command),
            // Koha: `serials.routing` (routing-lists.md, item 6).
            Self::RoutingLists(_) => Permission::RoutingLists,
            // Koha: `serials.claim_serials` (late-issues.md, item 15).
            Self::Issues(IssueCommand::Claim(_)) => Permission::ClaimIssues,
            // Koha: `serials.receive_serials` (receiving.md, item 21).
            Self::Issues(_) => Permission::ReceiveIssues,
            // Koha: the `suggestions` module; a reader's own suggestion on the OPAC comes
            // with no staff account and passes (suggestions.md, item 23).
            Self::PurchaseSuggestions(_) => Permission::PurchaseSuggestions,
            // Whoever reads the catalog may say what is wrong in it (record-reports.md, item 22).
            Self::RecordReports(RecordReportCommand::ReportByStaff(_)) => {
                Permission::StaffInterface
            }
            Self::Staff(command) => staff_permission(command),
            // Koha: `manage_sysprefs` and `manage_classifications` for the settings of
            // cataloguing work (staff-profiles.md, item 43d).
            Self::AuthorTable(_)
            | Self::CatalogSettings(_)
            | Self::OpacRules(_)
            // Koha: `parameters.manage_oai_sets`.
            | Self::OaiSets(_)
            | Self::QualityRules(_)
            | Self::RecordDefaults(_) => Permission::CatalogPolicy,
            Self::FormTemplates(command) => command.permission(),
            Self::Appearance(command) => command.permission(),
            Self::CirculationSettings(command) => command.permission(),
            Self::AssistantTurn(_, _) => Permission::Assistant,
            // Koha: `circulate_remaining_permissions` (offline.md, item 28).
            Self::Offline(_) => Permission::OfflineOperations,
            Self::Cash(command) => command.permission(),
            Self::Rotation(command) => command.permission(),
            Self::Edi(command) => command.permission(),
            Self::HomeDelivery(command) => command.permission(),
            Self::Sales(command) => command.permission(),
            Self::Courses(command) => command.permission(),
            Self::Interlibrary(command) => command.permission(),
            Self::Online(command) => command.permission(),
            // Koha: `parameters.manage_search_targets`. Whoever catalogs marks the servers of
            // their own searches, below (copy-cataloging.md, item 4).
            Self::SourceServers(command) if !command.is_mark() => Permission::CatalogServers,
            // Koha: `parameters.manage_oai_servers` for the list; a harvest is an import.
            Self::HarvestSources(command) if command.changes_list() => Permission::CatalogServers,
            // Koha: the `sip2` module.
            // Koha: `manage_sysprefs`, where the self check is.
            Self::SipTerminals(_) | Self::SelfService(_) => Permission::SelfCheckTerminals,
            Self::AtStation(act) => act.command.permission(),
            // Koha: `parameters.manage_identity_providers`. The writer asks for the system too.
            Self::SignInProviders(_) => Permission::StaffAccounts,
            Self::OwnAi(command) => command.change.permission(),
            // Koha: `parameters.manage_background_jobs` (tasks.md, item 20).
            Self::Tasks(_) => Permission::Tasks,
            // Koha: `parameters_remaining_permissions`. The installation's own work comes
            // with no staff member.
            // Koha: `manage_sysprefs`, as each module is a preference there.
            Self::Modules(_)
            | Self::KohaSwitchReported(_)
            | Self::KohaSwitchPreviewed(_)
            | Self::KohaSwitchAccepted(_)
            | Self::PreviousCopyRemoved(_)
            | Self::PreviousCopyPutBack(_)
            | Self::RestoreLeftoversRemoved(_)
            | Self::BringKohaCash(_)
            | Self::BringKohaRotations(_)
            | Self::BringKohaHomeDelivery(_)
            | Self::BringKohaEdi(_)
            | Self::BringKohaEdiFiles(_)
            | Self::BringKohaSales(_)
            | Self::BringKohaInterlibrary(_)
            | Self::BringKohaOnline(_)
            | Self::BringKohaCourse(_)
            | Self::Photograph(_)
            | Self::SelectCapture(_)
            | Self::AiCenter(_) => Permission::System,
            // Koha: `tools.upload_local_cover_images`; here editing the record is enough
            // (covers.md, section 5). Koha: `catalogue` to build a label batch and
            // `tools.label_creator` to print it; here cataloguing for both, as spine labels
            // need today (labels.md, item 58). The public's own report and what an author
            // sends come with no staff member (record-reports.md, item 12).
            Self::SourceServers(_)
            | Self::RecordReports(_)
            | Self::LabelBatches(_)
            | Self::ShelfInventory(_)
            | Self::MigrateKohaLabelBatches(_)
            | Self::BringReportGroups(_)
            | Self::Cover(_)
            | Self::CaptureUsage(_, _)
            | Self::ConfirmCapture(_)
            | Self::Repository(_)
            | Self::Submissions(_)
            | Self::ImportAuthorities(_)
            | Self::MigrateKohaAuthorities(_)
            | Self::ImportRegistrations(_)
            | Self::ImportRecipe(_)
            | Self::ConfirmRecipe(_)
            | Self::HarvestSources(_)
            | Self::CancelImportBatch(_) => Permission::Cataloguing,
        }
    }

    /// The branch where the work of this command happens, for the reach of the account that
    /// sends it (docs/specs/operations/staff-profiles.md, item 42a): the desk of a loan, of
    /// a payment or of a transfer, and the branch a session moves to. `None` for work that belongs to no branch.
    #[must_use]
    pub const fn branch(&self) -> Option<BranchId> {
        match self {
            Self::Circulation(command) => command.desk(),
            Self::Catalog(CatalogCommand::AddDeskRecord(record)) => Some(record.branch),
            Self::Staff(StaffCommand::ActiveBranch(change)) => Some(BranchId(change.to)),
            Self::Offline(command) => Some(command.branch()),
            Self::Cash(command) => Some(command.branch()),
            Self::Rotation(command) => command.branch(),
            Self::Sales(command) => command.branch(),
            _ => None,
        }
    }

    /// The permission that a staff member holding `granted` lacks for this command, which
    /// a refusal names: a change of rules may need two (staff-profiles.md, item 43d).
    #[must_use]
    pub fn lacking(&self, granted: &BTreeSet<Permission>) -> Permission {
        match self {
            Self::Once(once) => Some(once.command.lacking(granted)),
            Self::Circulation(CirculationCommand::SetRules(change)) => {
                change.needs().find(|needed| !granted.contains(needed))
            }
            Self::Courses(command) if granted.contains(&command.permission()) => command.needs(),
            _ => None,
        }
        .unwrap_or_else(|| self.permission())
    }

    /// Whether no staff account may ask for it: it is of the patron, of a station, or of the
    /// server itself.
    const fn is_not_of_staff(&self) -> bool {
        matches!(
            self,
            // No staff page changes a patron's lists (lists.md, item 26), and only the
            // switch brings Koha's.
            // Only the patron reads a message meant for them (patron-messages.md, item 4).
            Self::PatronLists(_)
            | Self::MigrateKohaList(_)
            // Only a station does what is asked for at it, and only its browser gives its code
            // (self-service.md, items 3 and 5).
            | Self::AtStation(_)
            | Self::SelfService(StationCommand::Authorize { .. })
            // Only the server says what is in a set (oai-pmh.md, item 11d).
            | Self::OaiSets(OaiSetCommand::Refresh(_))
            // Only the server records what each version had (what-changed.md, item 3).
            | Self::Photograph(_)
            | Self::Patrons(PatronCommand::Message(MessageCommand::Read { .. }))
            // Nor does the staff write a note of theirs (loan-notes.md, item 2).
            | Self::Circulation(CirculationCommand::LoanNote(LoanNoteCommand::Write { .. }))
        )
    }

    /// Whether a staff member holding `granted` may submit this command: the staff
    /// interface and [`Self::permission`], except that a patron's record opens for seeing
    /// patrons as well as for operating the desk, as its pages do.
    #[must_use]
    pub fn allowed(&self, granted: &BTreeSet<Permission>) -> bool {
        if !granted.contains(&Permission::StaffInterface) || self.is_not_of_staff() {
            return false;
        }
        match self {
            Self::Once(once) => once.command.allowed(granted),
            Self::Tasks(command) if command.only_the_server_sends() => false,
            // A card batch shows patrons' names, so it needs what opens their records
            // (patron-cards.md, item 37); Koha asks `tools.label_creator`.
            Self::Patrons(
                PatronCommand::View(_)
                | PatronCommand::ViewListed { .. }
                | PatronCommand::RevealCpf(_)
                | PatronCommand::RevealContacts(_)
                | PatronCommand::Message(_),
            )
            | Self::CardBatches(_) => {
                granted.contains(&Permission::OperateDesk)
                    || granted.contains(&Permission::SeePatrons)
            }
            // What is sensitive is changed by who may see it, and a field stops being
            // sensitive the same way (patron-attributes.md, items 29 and 32).
            Self::Patrons(command) if command.touches_sensitive() => {
                granted.contains(&patron_permission(command))
                    && granted.contains(&Permission::SensitivePatronData)
            }
            // A rule that charges or suspends needs the policy of money and patron blocks,
            // and any other the circulation policy (staff-profiles.md, item 43d).
            Self::Circulation(CirculationCommand::SetRules(change)) => {
                change.needs().all(|needed| granted.contains(&needed))
            }
            Self::Courses(command) => {
                granted.contains(&command.permission())
                    && command
                        .needs()
                        .is_none_or(|needed| granted.contains(&needed))
            }
            // A profile answers choices and rules of several permissions
            // (library-profiles.md, item 13).
            Self::CirculationSettings(command) => command.allowed(granted),
            // A batch of any operator may hold patrons and loans, so removing one needs
            // what reads such sources (import-recipe.md, step 4m, point 10).
            Self::CancelImportBatch(_) => crate::staff::can_inventory_sources(granted),
            // Only the server says how a harvest goes (oai-harvesting.md, item 14).
            Self::HarvestSources(command) if command.step().is_some() => false,
            // Only the patron asks for alerts (history-and-alerts.md, item 23).
            Self::SerialAlerts(command) if !command.staff_may_send() => false,
            // Koha: `budget_manage_all` passes where `budget_modify` is missing (budgets.md,
            // item 15); the writer then checks the fund itself.
            Self::Budgets(command) if command.changes_a_fund() => {
                granted.contains(&Permission::Funds) || granted.contains(&Permission::AllFunds)
            }
            // Koha's basket page needs `order_manage` and a basket the staff member may
            // manage before `delete_baskets` (orders.md, item 7).
            Self::Baskets(BasketCommand::Delete(_)) => {
                granted.contains(&Permission::DeleteBaskets) && takes_orders(granted)
            }
            // Closing into a new group also needs `group_manage`, as Koha offers the box
            // only to staff with it (orders.md, item 9).
            Self::Baskets(BasketCommand::Close { group: true, .. }) => {
                granted.contains(&Permission::BasketGroups) && takes_orders(granted)
            }
            // Koha: `order_manage_all` passes where `order_manage` is missing, as
            // `CanUserManageBasket` lets it; the writer then checks the basket itself
            // (orders.md, item 4).
            Self::Baskets(_)
            | Self::OrderLines(_)
            | Self::Edi(
                crate::edi::EdiCommand::Order { .. } | crate::edi::EdiCommand::OrderGroup { .. },
            ) => takes_orders(granted),
            // Only the server says how a round went (edifact.md, item 83), and what it does in
            // the name of somebody takes what that person needs (item 88).
            Self::Edi(crate::edi::EdiCommand::Exchanged { .. }) => false,
            Self::Edi(crate::edi::EdiCommand::Alone(command)) => {
                Self::Edi((**command).clone()).allowed(granted)
            }
            // The same for an expected date changed from the late list (late-orders.md,
            // item 6).
            Self::LateOrders(command) if command.changes_a_delivery_date() => takes_orders(granted),
            // Koha creates invoices only on its receiving page, with `order_receive`; the
            // Elzevir's receiving page does too (receiving.md, items 2 and 19).
            Self::Invoices(InvoiceCommand::Add { .. }) => {
                granted.contains(&Permission::Invoices)
                    || granted.contains(&Permission::ReceiveOrders)
            }
            // Koha's page offers "Reopen" only with `edit_invoices` as well
            // (receiving.md, item 2).
            Self::Invoices(InvoiceCommand::Reopen { .. }) => {
                both(granted, Permission::ReopenInvoices, Permission::Invoices)
            }
            // A batch that changes a status needs the desk's permission too
            // (item-batches.md, item 17).
            Self::Issues(command) if command.deletes_items() => {
                both(granted, Permission::ReceiveIssues, Permission::DeleteItems)
            }
            Self::Catalog(CatalogCommand::ChangeItemList(change)) if change.needs_circulation() => {
                crate::item_list::may_change_lists(granted)
                    && granted.contains(&Permission::CirculationBackOffice)
            }
            // An account that changes only some fields sends the same command; the writer
            // then keeps it to those fields (item-batches.md, item 42).
            Self::Catalog(
                CatalogCommand::ChangeItemList(_) | CatalogCommand::TemporaryPlace(_),
            ) => crate::item_list::may_change_lists(granted),
            // Deleting the records left without Items needs the permission to delete
            // records too, as Koha shows `del_records` only with `edit_catalogue`
            // (item-batches.md, item 31).
            Self::Catalog(CatalogCommand::DeleteItems(deletion)) if deletion.delete_empty => {
                both(granted, Permission::DeleteItems, Permission::DeleteRecords)
            }
            // Koha: `addbiblio.pl` asks `fast_cataloging` or `edit_catalogue`
            // (desk-record.md, item 11).
            Self::Catalog(CatalogCommand::AddDeskRecord(_)) => {
                crate::staff::creates_desk_records(granted)
            }
            // The Items under a block go with it (record-bin.md, item 29).
            Self::Catalog(CatalogCommand::DeleteBlock(deletion)) if deletion.with_items => {
                both(granted, Permission::DeleteRecords, Permission::DeleteItems)
            }
            // Whoever runs reports marks favorites too; the writer then checks that the report
            // is of the institution (reports.md, "Running apart from creating").
            Self::RecordReportRun(_, _)
            | Self::KeepReportResult(..)
            | Self::DeleteReportResult(..)
            | Self::ChangeReportSchedule(..)
            | Self::NoteReportSchedule(_)
            | Self::ReportDelivery(DeliveryCommand::Note(_) | DeliveryCommand::Address(..))
            | Self::ChangeReportAddress(
                _,
                AddressChange::NewKey(_) | AddressChange::DeleteKey { .. },
            )
            | Self::ChangeReportLibrary {
                change: LibraryChange::Favorite(_),
                ..
            } => crate::reports::institution::may_run(granted),
            _ => granted.contains(&self.permission()),
        }
    }
}

/// The audit payload of a set read again: how many records came in and left.
fn set_audit(refresh: &crate::oai::OaiSetRefresh) -> AuditPayload<'static> {
    AuditPayload::OaiSetRead {
        set: refresh.set,
        joined: refresh.joined.len(),
        left: refresh.left.len(),
    }
}

/// The audit payload of a step of a harvest: which one, and how many records.
fn harvest_audit((run, records): (i64, usize)) -> AuditPayload<'static> {
    AuditPayload::HarvestStep { run, records }
}

/// What `audit_log` keeps of the circulation commands that carry personal data: only how many
/// chats and numbers changed (message-preferences.md, item 27), and of a note about a loan,
/// whose and of which Item (loan-notes.md, item 12).
fn circulation_audit(command: &CirculationCommand) -> Option<AuditPayload<'_>> {
    match command {
        CirculationCommand::ReadTelegram { changes, .. } => Some(AuditPayload::Registration {
            rows: changes.len(),
        }),
        CirculationCommand::LoanNote(command) => command
            .audited()
            .map(|(patron, item)| AuditPayload::LoanNote { patron, item }),
        _ => None,
    }
}

/// What the log keeps of a change of a staff account in the place of the command: never a
/// password, not even its hash, nor the key of a second factor, nor a digest of its codes.
fn staff_audit(command: &StaffCommand) -> Option<AuditPayload<'_>> {
    Some(match command {
        StaffCommand::Create { login, .. }
        | StaffCommand::Profile(ProfileCommand::Open { login, .. }) => {
            AuditPayload::Staff { target: login }
        }
        StaffCommand::Profile(
            ProfileCommand::SetPassword { staff, .. }
            | ProfileCommand::ChangeOwnPassword { staff, .. },
        ) => AuditPayload::StaffAccount { staff: *staff },
        StaffCommand::SecondFactor(command) => AuditPayload::StaffAccount {
            staff: command.staff(),
        },
        _ => return None,
    })
}

/// The audit payload of the patron commands that carry personal data, which stays out
/// (patron-account.md, items 33, 38 and 52; guarantors.md, item 8).
fn patron_audit(command: &PatronCommand) -> Option<AuditPayload<'_>> {
    Some(match command {
        PatronCommand::SetPassword {
            patron,
            password_hash,
        } => AuditPayload::Patron {
            target: *patron,
            access_enabled: password_hash.is_some(),
        },
        // Never the hash (patron-account.md, item 62).
        PatronCommand::ChangeOwnPassword { patron, .. } => AuditPayload::Patron {
            target: *patron,
            access_enabled: true,
        },
        // Never the key nor the password (patron-account.md, item 33).
        PatronCommand::Recovery(command) => AuditPayload::PasswordRecovery {
            patron: match command {
                crate::password_recovery::RecoveryCommand::Start { patron, .. } => Some(*patron),
                _ => None,
            },
        },
        PatronCommand::SignInLink(command) => AuditPayload::PatronSignIn {
            patron: command.patron(),
            provider: &command.provider().name,
            fields: command.fields(),
        },
        // Neither the person's data nor the password hash (patron-account.md, item 38), nor
        // whoever signed in (lgpd.md, item 33b).
        PatronCommand::SelfRegister(_)
        | PatronCommand::RegistrationRequest(_)
        | PatronCommand::RegistrationsTold { .. }
        | PatronCommand::CountSignIn { .. }
        | PatronCommand::NoteActivity { .. } => AuditPayload::Registration { rows: 1 },
        // The patrons and their password hashes stay out of the audit log: only how many
        // lines (patron-sheet.md, item 14).
        PatronCommand::ImportSheet(import) => AuditPayload::Registration {
            rows: import.lines.len() + import.refused.len(),
        },
        // The fields, never their values (patron-account.md, item 52).
        PatronCommand::Details(command) => {
            let (patron, fields) = command.audited();
            AuditPayload::Details { patron, fields }
        }
        // Never the text (patron-messages.md, item 6).
        PatronCommand::Message(command) => {
            let (audience, message) = command.audited();
            AuditPayload::PatronMessage {
                patron: command.patron(),
                audience,
                message,
            }
        }
        // Never the reason for declining (patron-account.md, item 83).
        PatronCommand::Erasure(command) => AuditPayload::Erasure {
            patron: command.patron(),
        },
        PatronCommand::AnswerPolicy(answer) => AuditPayload::PolicyAnswer {
            patron: answer.patron,
            accepted: answer.accepted,
        },
        PatronCommand::KeptSearches(command) => command
            .audited()
            .map_or(AuditPayload::KeptSearches {}, |(patron, keeps)| {
                AuditPayload::KeepsSearches { patron, keeps }
            }),
        // Without names: an outside guarantor is personal data (guarantors.md, item 8).
        PatronCommand::SetGuarantors {
            patron, guarantors, ..
        } => AuditPayload::Guarantors {
            guarantee: *patron,
            guarantors: guarantors.len(),
        },
        _ => return None,
    })
}

/// Payload of a change to where a report is or whose it is.
fn library_audit(report_id: i64, change: &LibraryChange) -> AuditPayload<'_> {
    match change {
        LibraryChange::Share {
            revision,
            recipient,
            grant,
        } => AuditPayload::ReportShare {
            report_id,
            revision: *revision,
            recipient: recipient.0,
            grant: *grant,
        },
        LibraryChange::Category(name) => AuditPayload::ReportCategory {
            report_id,
            assigned: !name.is_empty(),
        },
        LibraryChange::Favorite(favorite) => AuditPayload::ReportFavorite {
            report_id,
            favorite: *favorite,
        },
        LibraryChange::Pin { revision, pinned } => AuditPayload::ReportPin {
            report_id,
            revision: *revision,
            pinned: *pinned,
        },
        LibraryChange::Give {
            revision,
            name,
            shelf,
        } => AuditPayload::ReportGiven {
            report_id,
            revision: *revision,
            name,
            shelved: shelf.is_some(),
        },
        LibraryChange::Shelve(place) => AuditPayload::ReportShelved {
            report_id,
            shelved: place.is_some(),
        },
        LibraryChange::Remove { revision, name } => AuditPayload::ReportRemoved {
            report_id,
            revision: *revision,
            name,
        },
    }
}

/// Payload of what the server did of the run of a schedule on a day.
fn scheduled_audit(note: &crate::reports::schedule::NoteSchedule) -> AuditPayload<'_> {
    use crate::reports::schedule::ScheduleRun;
    AuditPayload::ReportScheduledRun {
        schedule: note.schedule.0,
        day: note.day,
        stopped: match &note.run {
            ScheduleRun::Claim => None,
            ScheduleRun::Stopped(why) => Some(why.code()),
        },
    }
}

/// Payload of what is done to the address of a report and to the keys that open it; never the
/// hash of a key.
fn address_audit(change: &AddressChange) -> AuditPayload<'_> {
    match change {
        AddressChange::Mark {
            report_id,
            validity,
        } => AuditPayload::ReportAddress {
            report_id: *report_id,
            minutes: validity.map(Validity::minutes),
        },
        AddressChange::Publish { report_id, .. } => AuditPayload::ReportAddress {
            report_id: *report_id,
            minutes: None,
        },
        AddressChange::NewKey(key) => AuditPayload::ReportKey { name: &key.name },
        AddressChange::DeleteKey { name, .. } => AuditPayload::ReportKey { name },
    }
}

/// The audit payload of the serial issue commands that carry language packs: the late
/// run's day, and a claim's vendor, issues and day (late-issues.md, items 7 and 21).
fn issue_audit(command: &IssueCommand) -> Option<AuditPayload<'_>> {
    match command {
        IssueCommand::MarkLate { today, .. } => Some(AuditPayload::LateRun { today: *today }),
        IssueCommand::Claim(record) => Some(AuditPayload::Claim {
            vendor: record.vendor,
            issues: &record.issues,
            today: record.today,
        }),
        _ => None,
    }
}

/// Who suggested and from which record, never what was typed (suggestions.md, item 3).
const fn suggestion_audit(new: &crate::purchase_suggestions::NewSuggestion) -> AuditPayload<'_> {
    AuditPayload::Suggestion {
        patron: new.patron,
        instance: new.instance,
    }
}

/// What a staff member needs to change accounts, their own or another's.
const fn staff_permission(command: &StaffCommand) -> Permission {
    match command {
        // Koha: any staff member changes the library of their own session
        // (`changelibrary`); the account sends it for itself.
        // An account's own navigation is its own too (personal-navigation.md, item 1),
        // and so are its preferences (account-preferences.md, item 1) and its password
        // (staff-profiles.md, item 15b), which the writer changes for nobody else.
        StaffCommand::ActiveBranch(_)
        | StaffCommand::Profile(ProfileCommand::ChangeOwnPassword { .. })
        | StaffCommand::SignedIn(_)
        | StaffCommand::Navigation(_)
        | StaffCommand::Preferences(_)
        | StaffCommand::ChangesSeen(_)
        | StaffCommand::ListView(_)
        | StaffCommand::SearchCombination(_)
        // The server keeps it, with no account behind.
        | StaffCommand::SystemCall(_)
        // Its own links too; the writer checks that it is its own.
        | StaffCommand::Link(LinkCommand::Link { .. } | LinkCommand::UnlinkOwn { .. })
        // Its own second factor, by the same rule.
        | StaffCommand::SecondFactor(
            SecondFactorCommand::TurnOn { .. }
            | SecondFactorCommand::NewCodes { .. }
            | SecondFactorCommand::Recover { .. }
            | SecondFactorCommand::TurnOff(_),
        ) => {
            Permission::StaffInterface
        }
        // Koha: `permissions` and `staffaccess`.
        _ => Permission::StaffAccounts,
    }
}

fn reduction_permission(reduction: Reduction) -> Permission {
    match reduction {
        Reduction::Discount => Permission::Discount,
        Reduction::Refund(_) => Permission::Refund,
    }
}

/// The permission a circulation command needs (docs/specs/operations/staff-profiles.md,
/// items 41, 43a and 43d). The nightly runs come with no staff member.
fn circulation_permission(command: &CirculationCommand) -> Permission {
    match command {
        // As the list of its pieces (docs/specs/circulation/kits.md, item 15).
        CirculationCommand::Kit(_) => Permission::Cataloguing,
        // Koha: `circulate_remaining_permissions` for the desk, which here also marks
        // printed notices and sends notices again (staff-profiles.md, item 41).
        CirculationCommand::Checkout(_)
        | CirculationCommand::CheckoutAtTerminal(_)
        | CirculationCommand::UndoCheckout(_)
        | CirculationCommand::Checkin(_)
        // Whoever takes the kit back counts it (docs/specs/circulation/kits.md, item 5).
        | CirculationCommand::CountPieces(_)
        | CirculationCommand::Renew(_)
        | CirculationCommand::ReturnClaim(_)
        | CirculationCommand::RehearseRenewals(_)
        // Recorded in the patron's name (docs/specs/circulation/discharge.md, item 21).
        | CirculationCommand::Discharge(DischargeCommand::Ask(_))
        | CirculationCommand::MarkNotice { .. }
        | CirculationCommand::ResendNotice { .. } => Permission::OperateDesk,
        // Koha: `circulate_remaining_permissions` too; the back office of item 41.
        CirculationCommand::SetHoldAside(_)
        | CirculationCommand::LoanNote(_)
        | CirculationCommand::SetItemStatus(_)
        | CirculationCommand::NotOnShelf(_)
        | CirculationCommand::ItemFoundAgain(_)
        | CirculationCommand::Shipment(_)
        | CirculationCommand::ChangeStatusName(_)
        | CirculationCommand::Transfer(_)
        | CirculationCommand::CancelTransfer(_)
        | CirculationCommand::ChangeCancellationReason(_)
        | CirculationCommand::StaffRestriction(StaffRestrictionCommand::ChangeType(_)) => {
            Permission::CirculationBackOffice
        }
        // Koha: `circulate.manage_restrictions`.
        CirculationCommand::LiftRestriction { .. }
        | CirculationCommand::StaffRestriction(
            StaffRestrictionCommand::Place(_) | StaffRestrictionCommand::Lift(_),
        ) => Permission::ManageRestrictions,
        // Koha: `borrowers.edit_borrowers`, which here is a permission of its own.
        CirculationCommand::Discharge(DischargeCommand::Reverse(_))
        | CirculationCommand::DischargeClass(DischargeClassCommand::Reverse { .. }) => {
            Permission::ReverseDischarges
        }
        CirculationCommand::Discharge(_) | CirculationCommand::DischargeClass(_) => {
            Permission::IssueDischarges
        }
        // Koha: `reserveforothers`.
        CirculationCommand::PlaceHold(_)
        | CirculationCommand::PlaceHoldAtTerminal(_)
        | CirculationCommand::HoldAnyEdition(_)
        | CirculationCommand::TakeEditionOut(_)
        | CirculationCommand::CancelHold(_)
        | CirculationCommand::RequestHoldCancellation(_)
        | CirculationCommand::SuspendHold(_)
        | CirculationCommand::ChangeHoldPickup(_)
        | CirculationCommand::ActOnWaitingHolds(_)
        | CirculationCommand::CollectWaitingHold(_) => Permission::Holds,
        // Koha: `reserveforothers.modify_holds_priority`.
        CirculationCommand::MoveHold(_) => Permission::ReorderHolds,
        // Koha: `recalls.manage_recalls`.
        CirculationCommand::Recall(_) => Permission::ManageRecalls,
        CirculationCommand::Booking(booking) => booking.permission(),
        // Koha: `updatecharges.writeoff` to write off, and to void a credit, which takes
        // back what was received.
        CirculationCommand::VoidCredit(_) => Permission::WriteOff,
        CirculationCommand::Pay(pay) if pay.kind == PaymentKind::Writeoff => Permission::WriteOff,
        // Koha: `updatecharges.manual_invoice` and `manual_credit`.
        CirculationCommand::PostManual(_) | CirculationCommand::ChargeRequest(_) => {
            Permission::ManualCharges
        }
        // Koha: `updatecharges.discount`, and `refund` with its payout.
        CirculationCommand::ReduceCharge(request) => reduction_permission(request.reduction),
        // Koha: `updatecharges.remaining_permissions`.
        CirculationCommand::Pay(_) | CirculationCommand::UseCredits(_) => {
            Permission::ReceivePayments
        }
        CirculationCommand::GiveDueDate(_) => Permission::ChooseDueDate,
        // Koha: `parameters.manage_circ_rules`.
        CirculationCommand::SetRules(change) => change
            .needs()
            .next()
            .unwrap_or(Permission::CirculationPolicy),
        // Koha: `tools.edit_calendar` and `parameters.manage_transfers`. The starting rules
        // come from the installation, with no staff member.
        CirculationCommand::ChangeCalendar(_)
        | CirculationCommand::PostponeDues(_)
        | CirculationCommand::SetStartingRules { .. }
        | CirculationCommand::SetTransferLimits(_)
        | CirculationCommand::SetItemLimits(_)
        | CirculationCommand::SetPullOrder(_)
        | CirculationCommand::ChangeBranchGroup(_)
        | CirculationCommand::ChangeBranchDesk(_)
        | CirculationCommand::ChangeDeskStatus(_)
        | CirculationCommand::ChangeShelfRule(_)
        | CirculationCommand::ChangeNoRenewal(_)
        | CirculationCommand::DesignateHolds { .. }
        | CirculationCommand::ResumeSuspendedHolds { .. }
        | CirculationCommand::FollowRequests { .. }
        | CirculationCommand::ChargeOverdues { .. }
        | CirculationCommand::MarkLongOverdue { .. }
        | CirculationCommand::ExpireHolds { .. }
        | CirculationCommand::ForgetReturnClaims { .. }
        | CirculationCommand::AutoRenew { .. } => Permission::CirculationPolicy,
        // Koha: `parameters.manage_auth_values`, where `PAYMENT_TYPE` is, and
        // `parameters.manage_itemtypes`, where the default replacement cost is.
        CirculationCommand::ChangePaymentMethod(_) | CirculationCommand::SetLossCharge(_) => {
            Permission::MoneyPolicy
        }
        // Koha: `tools.edit_notices` and `edit_notice_status_triggers`.
        CirculationCommand::SetOverdueNoticeRule(_)
        | CirculationCommand::SetNoticeText { .. }
        | CirculationCommand::SetShortNoticeText { .. }
        | CirculationCommand::SetDueNotices { .. }
        | CirculationCommand::MigrateKohaNoticeTexts(_)
        | CirculationCommand::ReadTelegram { .. }
        | CirculationCommand::QueueOverdueNotices { .. }
        | CirculationCommand::QueueDueNotices { .. }
        | CirculationCommand::QueueExpiryNotices { .. }
        | CirculationCommand::QueueHoldReminders { .. }
        | CirculationCommand::MarkOverdueReport { .. }
        | CirculationCommand::MarkPassedOnReport { .. }
        | CirculationCommand::QueueAccountMessage { .. } => Permission::NoticesPolicy,
    }
}

/// The permission a patron command needs (docs/specs/operations/staff-profiles.md,
/// items 41 and 43b).
const fn patron_permission(command: &PatronCommand) -> Permission {
    match command {
        // Koha: `circulate_remaining_permissions`; seeing patrons opens the record too, as
        // `WriteCommand::allowed` says. The notices of patrons are listed for the desk, which
        // sends them again (notices.md, item 41). Whoever opens the record writes the messages
        // on it (patron-messages.md, item 2).
        PatronCommand::View(_)
        | PatronCommand::Consult(_)
        | PatronCommand::EndService(_)
        | PatronCommand::RevealCpf(_)
        | PatronCommand::RevealContacts(_)
        | PatronCommand::ViewListed { .. }
        | PatronCommand::ViewNotices { .. }
        | PatronCommand::Message(_) => Permission::OperateDesk,
        // The lists of holds exist to act on them (holds.md, items 30 and 59).
        PatronCommand::ViewWaitingHolds { .. } | PatronCommand::ViewHoldQueue { .. } => {
            Permission::Holds
        }
        // Koha: `borrowers.merge_borrowers`; merging cannot be undone (item 41).
        PatronCommand::Enrolment(crate::patron_enrolment::EnrolmentCommand::Merge { .. }) => {
            Permission::MergePatrons
        }
        // Koha: `borrowers.delete_borrowers` and `tools.delete_anonymize_patrons`.
        // Answering a patron who asks for it is the same act (lgpd.md, item 49).
        PatronCommand::Anonymize(_)
        | PatronCommand::Delete(_)
        | PatronCommand::ApplyRetention { .. }
        | PatronCommand::Erasure(_) => Permission::AnonymizePatrons,
        // Koha: `borrowers.view_checkout_history`, the data the export carries.
        PatronCommand::Export(_) | PatronCommand::ViewReadingHistory(_) => {
            Permission::PatronPrivacy
        }
        PatronCommand::RevealSensitive { .. } => Permission::SensitivePatronData,
        // Koha: `borrowers.edit_borrowers`.
        _ => Permission::EditPatrons,
    }
}

/// The permission of a command on the catalog.
const fn catalog_permission(command: &CatalogCommand) -> Permission {
    match command {
        // Koha: `tools.items_batchdel` (item-batches.md, item 22).
        CatalogCommand::DeleteItems(_) => Permission::DeleteItems,
        // Koha: `editcatalogue.edit_catalogue` (record-bin.md, item 29).
        CatalogCommand::DeleteBlock(_) => Permission::DeleteRecords,
        CatalogCommand::Restore(restore) => restore.permission(),
        CatalogCommand::RestoreDeletion(restore) => restore.permission(),
        CatalogCommand::PurgeDeletion(_) => Permission::PurgeBin,
        // What a batch keeps for its undoing goes as the bin does (record-batches.md, item 49).
        CatalogCommand::Batch(command) => command.permission(),
        CatalogCommand::Import(command) => command.permission(),
        // Koha: `editcatalogue.fast_cataloging` (desk-record.md, item 11).
        CatalogCommand::AddDeskRecord(_) => Permission::FastCataloging,
        // Koha: `editcatalogue.edit_catalogue` (record-merge.md, item 18).
        CatalogCommand::MergeInstances(_)
        | CatalogCommand::MergeWorks(_)
        | CatalogCommand::MergeHubs(_)
        | CatalogCommand::UndoMerge(_)
        | CatalogCommand::TellApart(_) => Permission::MergeRecords,
        _ => Permission::Cataloguing,
    }
}

/// The permission a command on baskets needs.
const fn basket_permission(command: &BasketCommand) -> Permission {
    match command {
        // Koha: `acquisition.group_manage`, to close into a new group too (orders.md, item 9).
        BasketCommand::Close { group: true, .. } => Permission::BasketGroups,
        // Koha: `acquisition.delete_baskets` (orders.md, item 7).
        BasketCommand::Delete(_) => Permission::DeleteBaskets,
        // Koha: `acquisition.order_manage` (orders.md, item 4).
        _ => Permission::Orders,
    }
}

/// The permission an invoice command needs.
const fn invoice_permission(command: &InvoiceCommand) -> Permission {
    match command {
        // Koha: `acquisition.delete_invoices`, `reopen_closed_invoices` and
        // `merge_invoices`; the rest `edit_invoices` (receiving.md, item 2).
        InvoiceCommand::Delete { .. } => Permission::DeleteInvoices,
        InvoiceCommand::Merge { .. } => Permission::MergeInvoices,
        InvoiceCommand::Reopen { .. } => Permission::ReopenInvoices,
        // Koha: `acquisition.order_receive`, all `finishreceive.pl` and `parcel.pl`'s
        // undoing ask (receiving.md, items 11 and 20).
        InvoiceCommand::Receive(_) | InvoiceCommand::UndoReceipt(_) => Permission::ReceiveOrders,
        _ => Permission::Invoices,
    }
}

/// The permission a subscription command needs.
const fn subscription_permission(command: &SubscriptionCommand) -> Permission {
    match command {
        // Koha: `serials.create_subscription`, `edit_subscription` and
        // `delete_subscription` (subscriptions.md, item 19).
        // The switch runs with no staff member, as the rest of the switch does.
        SubscriptionCommand::Create { .. } | SubscriptionCommand::MigrateKoha { .. } => {
            Permission::CreateSubscriptions
        }
        SubscriptionCommand::Delete { .. } => Permission::DeleteSubscriptions,
        // Koha: `serials.renew_subscription` (renewal-and-expiry.md, item 14).
        SubscriptionCommand::Renew { .. }
        | SubscriptionCommand::UndoSeveral { renewal: true, .. }
        | SubscriptionCommand::CallOffSeveral { renewal: true, .. }
        | SubscriptionCommand::MakePlanned { renewal: true, .. } => Permission::RenewSubscriptions,
        // A batch asks for the permission of what it changes (subscription-batches.md,
        // items 4 and 13).
        SubscriptionCommand::ChangeSeveral(batch)
        | SubscriptionCommand::PlanSeveral { batch, .. }
            if batch.change.renews() =>
        {
            Permission::RenewSubscriptions
        }
        // Koha: `serials.edit_subscription` (history-and-alerts.md, item 4); closing and
        // reopening need it too, as `cud-close` and `cud-reopen` do
        // (renewal-and-expiry.md, item 14).
        SubscriptionCommand::Edit { .. }
        | SubscriptionCommand::EditHistory { .. }
        | SubscriptionCommand::Close { .. }
        | SubscriptionCommand::Reopen { .. }
        | SubscriptionCommand::ChangeSeveral(_)
        | SubscriptionCommand::PlanSeveral { .. }
        | SubscriptionCommand::CallOffSeveral { .. }
        | SubscriptionCommand::MakePlanned { .. }
        // The server stops a batch, with no staff member.
        | SubscriptionCommand::StopPlanned { .. }
        | SubscriptionCommand::UndoSeveral { .. } => Permission::EditSubscriptions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::WorkUpdate;
    use elzevir_domain::catalog::WorkId;
    use elzevir_domain::statement::EntityKind;

    #[test]
    fn catalog_edits_need_cataloguing_and_staff_accounts_their_own_permission() {
        let edit = WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work: WorkId(1),
            row_version: 1,
            changes: Vec::new(),
        })));
        assert_eq!(edit.permission(), Permission::Cataloguing);
        assert_eq!(edit.kind(), "catalog.update_work");
        let account = WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::new(),
        });
        assert_eq!(account.permission(), Permission::StaffAccounts);
    }

    #[test]
    fn deleting_the_empty_records_needs_deleting_records_as_well() {
        use crate::item_deletion::ItemDeletion;
        let deletion = ItemDeletion::new(vec![elzevir_domain::catalog::ItemId(1)]).unwrap();
        let items = WriteCommand::Catalog(CatalogCommand::DeleteItems(deletion.clone()));
        let records = WriteCommand::Catalog(CatalogCommand::DeleteItems(deletion.deleting_empty()));
        let deleter: BTreeSet<Permission> =
            [Permission::StaffInterface, Permission::DeleteItems].into();
        let both: BTreeSet<Permission> = [
            Permission::StaffInterface,
            Permission::DeleteItems,
            Permission::DeleteRecords,
        ]
        .into();
        let cataloguer: BTreeSet<Permission> = [
            Permission::StaffInterface,
            Permission::DeleteItems,
            Permission::Cataloguing,
        ]
        .into();
        assert!(items.allowed(&deleter));
        assert!(!records.allowed(&deleter));
        assert!(records.allowed(&both));
        assert!(!records.allowed(&cataloguer));
    }

    #[test]
    fn deleting_a_block_with_items_needs_deleting_items_as_well() {
        let delete = |with_items| {
            WriteCommand::Catalog(CatalogCommand::DeleteBlock(
                crate::block_deletion::BlockDeletion {
                    block: elzevir_domain::statement::EntityRef {
                        entity: EntityKind::Instance,
                        id: 1,
                    },
                    read: Vec::new(),
                    with_items,
                    emptied: None,
                },
            ))
        };
        let records: BTreeSet<Permission> =
            [Permission::StaffInterface, Permission::DeleteRecords].into();
        let mut both = records.clone();
        both.insert(Permission::DeleteItems);
        assert!(delete(false).allowed(&records));
        assert!(!delete(true).allowed(&records));
        assert!(delete(true).allowed(&both));
        both.remove(&Permission::DeleteRecords);
        assert!(!delete(true).allowed(&both));
    }

    #[test]
    fn restoring_needs_the_permission_of_deleting() {
        use crate::record_bin::{Restore, RestoreDeletion, RestoredItems};
        let restore = |entity| {
            WriteCommand::Catalog(CatalogCommand::Restore(Restore {
                entity: elzevir_domain::statement::EntityRef { entity, id: 1 },
                items: RestoredItems::default(),
            }))
        };
        for entity in [EntityKind::Hub, EntityKind::Work, EntityKind::Instance] {
            assert_eq!(restore(entity).permission(), Permission::DeleteRecords);
        }
        assert_eq!(
            restore(EntityKind::Item).permission(),
            Permission::DeleteItems
        );
        let whole = |records| {
            WriteCommand::Catalog(CatalogCommand::RestoreDeletion(RestoreDeletion {
                deletion: 1,
                records,
            }))
        };
        assert_eq!(whole(true).permission(), Permission::DeleteRecords);
        assert_eq!(whole(false).permission(), Permission::DeleteItems);
    }

    #[test]
    fn a_batch_with_a_status_needs_the_back_office_of_circulation_as_well() {
        use crate::item_list::{ItemListChange, ListSet};
        let at: jiff::Zoned = "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let batch = |set| {
            let change = ItemListChange::new(
                vec![elzevir_domain::catalog::ItemId(1)],
                vec![set],
                at.clone(),
            )
            .unwrap();
            WriteCommand::Catalog(CatalogCommand::ChangeItemList(Box::new(change)))
        };
        let cataloguer: BTreeSet<Permission> =
            [Permission::StaffInterface, Permission::Cataloguing].into();
        let both: BTreeSet<Permission> = [
            Permission::StaffInterface,
            Permission::Cataloguing,
            Permission::CirculationBackOffice,
        ]
        .into();
        let desk: BTreeSet<Permission> =
            [Permission::StaffInterface, Permission::OperateDesk].into();
        assert!(batch(ListSet::CallNumber(None)).allowed(&cataloguer));
        assert!(!batch(ListSet::Lost(1)).allowed(&cataloguer));
        assert!(!batch(ListSet::Lost(1)).allowed(&desk));
        assert!(batch(ListSet::Lost(1)).allowed(&both));
        let returns = ItemListChange::with_loans(
            vec![elzevir_domain::catalog::ItemId(1)],
            vec![],
            crate::item_list::ListLoans::MarkedReturned,
            at.clone(),
        )
        .unwrap();
        let returns = WriteCommand::Catalog(CatalogCommand::ChangeItemList(Box::new(returns)));
        assert!(!returns.allowed(&cataloguer));
        assert!(returns.allowed(&both));
    }

    #[test]
    fn permission_names_round_trip() {
        for permission in Permission::ALL {
            assert_eq!(Permission::from_name(permission.as_str()), Some(permission));
        }
    }
}
