// SPDX-License-Identifier: GPL-3.0-or-later
//! Which entities a write command touched, so that its `audit_log` entry shows in each of
//! their histories (docs/specs/catalog/history.md, section 4).
//!
//! Every command kind declares here, in a `match` with no wildcard arm, either the
//! entities it touched or why it touches none whose history is read. A new command kind
//! that does not declare fails to compile, and `clippy::wildcard_enum_match_arm` keeps a
//! catch-all arm from hiding one.
#![deny(clippy::wildcard_enum_match_arm)]

/// The payload of `$value` when it is the one-field variant `$variant`. A command's output
/// is matched this way, not with a wildcard arm: the output is not what declares.
macro_rules! as_variant {
    ($value:expr, $variant:path) => {
        if let $variant(inner) = $value {
            Some(inner)
        } else {
            None
        }
    };
}

mod accounts;
mod families;

use elzevir_domain::catalog::{ItemId, PolicyId};
use elzevir_domain::guarantor::Guarantor;
use elzevir_domain::patron::PatronId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use crate::authority_own_relations::AuthorityRelating;
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::{CatalogCommand, CatalogOutput};
use crate::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use crate::commands::{StaffCommand, WriteCommand, WriteOutput};
use crate::form_templates::FormTemplateCommand;
use crate::holds::HoldId;
use crate::oai::OaiSetCommand;
use crate::patrons::{PatronCommand, PatronOutput};
use crate::quality_rules::QualityRulesCommand;
use crate::record_merge::items;
use crate::restrictions::StaffRestrictionCommand;
use crate::shelf_inventory::ShelfInventoryOutput;
use crate::tasks::{Task, TaskCommand};

/// A kind of entity whose history the audit log is read for. The number is what
/// `audit_entities.entity_kind` stores, and never changes once released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuditEntity {
    /// A Hub of the catalog.
    Hub,
    /// A Work.
    Work,
    /// An Instance.
    Instance,
    /// An Item.
    Item,
    /// A patron.
    Patron,
    /// A hold, while it is placed (an ended hold is a new row).
    Hold,
    /// A line of a patron's account.
    AccountLine,
    /// An agent authority.
    Agent,
    /// A subject authority.
    Subject,
    /// A serial subscription, with its issues and routing list.
    Subscription,
    /// A vendor.
    Vendor,
    /// A basket of orders.
    Basket,
    /// An order line.
    OrderLine,
    /// An invoice.
    Invoice,
    /// A fund.
    Fund,
    /// A budget.
    Budget,
    /// A staff account.
    StaffAccount,
    /// A staff profile.
    StaffProfile,
    /// A branch.
    Branch,
    /// A patron category.
    PatronCategory,
    /// A circulation policy.
    CirculationPolicy,
    /// The institution's circulation rules, as one entity (id [`RULES`]).
    CirculationRules,
    /// One row of settings of the institution (ids [`CATALOG_SETTINGS`],
    /// [`APPEARANCE`], [`CIRCULATION_SETTINGS`], [`AI_CENTER`], [`OPAC_SETTINGS`]).
    Settings,
    /// A server records are copied from.
    SourceServer,
    /// A donor of the library (docs/specs/acquisitions/gifts.md, item 14).
    Donor,
    /// An entry without a purchase (docs/specs/acquisitions/gifts.md, item 26).
    GiftEntry,
    /// A task the server runs by itself, by its number (docs/specs/operations/tasks.md,
    /// item 18).
    Task,
    /// A saved report, of a person or of the institution.
    Report,
    /// An address outside the accounts that gets results of reports.
    ReportDestination,
    /// A cash register (docs/specs/circulation/cash-register.md, item 42).
    CashRegister,
    /// One use of a cash register, from its opening to its count.
    CashSession,
    /// A course (docs/specs/circulation/course-reserves.md, item 22).
    Course,
    /// A course in one period.
    CourseOffering,
    /// A partner library (docs/specs/circulation/interlibrary-loan.md, item 13).
    PartnerLibrary,
    /// A request between libraries (item 29 of the same).
    InterlibraryRequest,
    /// A batch of requests between libraries (item 108 of the same).
    InterlibraryBatch,
    /// An agreement about electronic resources
    /// (docs/specs/acquisitions/electronic-resources.md, item 14).
    OnlineAgreement,
    /// A platform of electronic resources (item 17 of the same).
    OnlinePlatform,
    /// A package of electronic resources (item 19 of the same).
    OnlinePackage,
    /// A provider of the institution's sign-in
    /// (docs/specs/operations/institutional-login.md, item 7).
    SignInProvider,
    /// A rotation of Items among branches (docs/specs/circulation/rotation.md, item 17).
    Rotation,
    /// A connection with a vendor (docs/specs/acquisitions/edifact.md, item 35).
    EdiConnection,
    /// A message of a vendor (the same item).
    EdiMessage,
    /// A patron who gets books at home (docs/specs/circulation/home-delivery.md, item 16).
    HomeDelivery,
    /// A copy of an article from our own shelves
    /// (docs/specs/circulation/article-copies.md, item 23).
    ArticleCopy,
    /// What the library sells (docs/specs/circulation/sales.md, item 22).
    SaleArticle,
    /// A sale (the same item).
    Sale,
}

/// The id of the one [`AuditEntity::CirculationRules`] entity.
pub const RULES: i64 = 1;
/// The id of the catalog settings row as an [`AuditEntity::Settings`] entity.
pub const CATALOG_SETTINGS: i64 = 1;
/// The id of the appearance row as an [`AuditEntity::Settings`] entity.
pub const APPEARANCE: i64 = 2;
/// The id of the circulation choices row as an [`AuditEntity::Settings`] entity.
pub const CIRCULATION_SETTINGS: i64 = 3;
/// The id of the AI Center's row as an [`AuditEntity::Settings`] entity.
pub const AI_CENTER: i64 = 4;
/// The id of the OPAC settings row as an [`AuditEntity::Settings`] entity.
pub const OPAC_SETTINGS: i64 = 5;
/// The id of the quality settings row as an [`AuditEntity::Settings`] entity.
pub const QUALITY_SETTINGS: i64 = 6;
/// The id of the switches of the modules as an [`AuditEntity::Settings`] entity.
pub const MODULES: i64 = 9;
/// The id of the default values of a new record as an [`AuditEntity::Settings`] entity.
pub const RECORD_DEFAULTS: i64 = 7;
/// The id of the sets offered for harvest as an [`AuditEntity::Settings`] entity.
pub const OAI_SETS: i64 = 8;
/// The id of the self-check terminals as an [`AuditEntity::Settings`] entity.
pub const SIP_TERMINALS: i64 = 10;
/// The id of the repositories to harvest as an [`AuditEntity::Settings`] entity.
pub const HARVEST_SOURCES: i64 = 11;
/// The id of the record templates as an [`AuditEntity::Settings`] entity.
pub const FORM_TEMPLATES: i64 = 12;
/// The id of the self-service stations as an [`AuditEntity::Settings`] entity.
pub const SELF_SERVICE: i64 = 13;
/// The id of the codes vendors know the library by as an [`AuditEntity::Settings`] entity.
pub const EDI_OWN_CODES: i64 = 14;
/// The id of who takes books to patrons at home as an [`AuditEntity::Settings`] entity.
pub const HOME_DELIVERY_HELPERS: i64 = 15;

impl AuditEntity {
    /// Every kind, in number order.
    pub const ALL: [Self; 47] = [
        Self::Hub,
        Self::Work,
        Self::Instance,
        Self::Item,
        Self::Patron,
        Self::Hold,
        Self::AccountLine,
        Self::Agent,
        Self::Subject,
        Self::Subscription,
        Self::Vendor,
        Self::Basket,
        Self::OrderLine,
        Self::Invoice,
        Self::Fund,
        Self::Budget,
        Self::StaffAccount,
        Self::StaffProfile,
        Self::Branch,
        Self::PatronCategory,
        Self::CirculationPolicy,
        Self::CirculationRules,
        Self::Settings,
        Self::SourceServer,
        Self::Donor,
        Self::GiftEntry,
        Self::Task,
        Self::Report,
        Self::ReportDestination,
        Self::CashRegister,
        Self::CashSession,
        Self::Course,
        Self::CourseOffering,
        Self::PartnerLibrary,
        Self::InterlibraryRequest,
        Self::InterlibraryBatch,
        Self::OnlineAgreement,
        Self::OnlinePlatform,
        Self::OnlinePackage,
        Self::SignInProvider,
        Self::Rotation,
        Self::ArticleCopy,
        Self::SaleArticle,
        Self::Sale,
        Self::EdiConnection,
        Self::EdiMessage,
        Self::HomeDelivery,
    ];

    /// The number `audit_entities.entity_kind` stores. Hub to Item keep the numbers of
    /// migration 37.
    #[must_use]
    pub const fn number(self) -> i64 {
        match self {
            Self::Hub => 1,
            Self::Work => 2,
            Self::Instance => 3,
            Self::Item => 4,
            Self::Patron => 5,
            Self::Hold => 6,
            Self::AccountLine => 7,
            Self::Agent => 8,
            Self::Subject => 9,
            Self::Subscription => 10,
            Self::Vendor => 11,
            Self::Basket => 12,
            Self::OrderLine => 13,
            Self::Invoice => 14,
            Self::Fund => 15,
            Self::Budget => 16,
            Self::StaffAccount => 17,
            Self::StaffProfile => 18,
            Self::Branch => 19,
            Self::PatronCategory => 20,
            Self::CirculationPolicy => 21,
            Self::CirculationRules => 22,
            Self::Settings => 23,
            Self::SourceServer => 24,
            Self::Donor => 25,
            Self::GiftEntry => 26,
            Self::Task => 27,
            Self::Report => 28,
            Self::ReportDestination => 29,
            Self::CashRegister => 30,
            Self::CashSession => 31,
            Self::Course => 32,
            Self::CourseOffering => 33,
            Self::PartnerLibrary => 34,
            Self::InterlibraryRequest => 35,
            Self::InterlibraryBatch => 36,
            Self::OnlineAgreement => 37,
            Self::OnlinePlatform => 38,
            Self::OnlinePackage => 39,
            Self::SignInProvider => 40,
            Self::Rotation => 43,
            Self::ArticleCopy => 44,
            Self::SaleArticle => 41,
            Self::Sale => 42,
            Self::EdiConnection => 45,
            Self::EdiMessage => 46,
            Self::HomeDelivery => 47,
        }
    }

    /// The catalog entity of the same number, for Hub to Item.
    #[must_use]
    pub const fn of_catalog(kind: EntityKind) -> Self {
        match kind {
            EntityKind::Hub => Self::Hub,
            EntityKind::Work => Self::Work,
            EntityKind::Instance => Self::Instance,
            EntityKind::Item => Self::Item,
        }
    }
}

/// How a touched entity is named. Most commands carry the id; a few name an Item by its
/// barcode or an account by its login, which the store turns into the id in the same
/// transaction.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityKey {
    /// The row id.
    Id(i64),
    /// An Item by barcode.
    Barcode(String),
    /// A staff account by login.
    Login(String),
}

/// One entity a command touched.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Touch {
    /// Which kind of entity.
    pub entity: AuditEntity,
    /// Which one.
    pub key: EntityKey,
}

/// Why a command touches no entity whose history is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untouched {
    /// A periodic run or a batch over many entities that does not list them; its own
    /// report and the entities' current state say what it did.
    Run,
    /// A bulk import or a step of the switch from Koha, which keeps its own report.
    Bulk,
    /// A record with no history reader in this version: notices, print settings, label
    /// and card batches, library lists, content, the noticeboard, covers' lookups,
    /// serial frequencies, currencies, purchase suggestions, reasons and status names.
    NoHistory,
    /// A patron's own lists and kept searches: what a patron keeps there is reading
    /// interest, which staff histories do not show (docs/specs/circulation/lgpd.md).
    PatronPrivate,
    /// A setting of the institution's assistant or repository, or the removal of a
    /// restore's previous copy, audited only by kind.
    Internal,
}

/// What a command touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Touched {
    /// These entities, at least one.
    Entities(Vec<Touch>),
    /// None, for this reason.
    Nothing(Untouched),
}

impl Touched {
    /// The entities, empty when there are none.
    #[must_use]
    pub fn entities(&self) -> &[Touch] {
        match self {
            Self::Entities(touches) => touches,
            Self::Nothing(_) => &[],
        }
    }
}

/// Collects touches, then says [`Touched`]: entities when any, else `otherwise`.
#[derive(Default)]
struct Touches(Vec<Touch>);

impl Touches {
    fn id(mut self, entity: AuditEntity, id: i64) -> Self {
        self.0.push(Touch {
            entity,
            key: EntityKey::Id(id),
        });
        self
    }

    fn ids(mut self, entity: AuditEntity, ids: impl IntoIterator<Item = i64>) -> Self {
        for id in ids {
            self = self.id(entity, id);
        }
        self
    }

    fn maybe(self, entity: AuditEntity, id: Option<i64>) -> Self {
        self.ids(entity, id)
    }

    fn barcode(mut self, barcode: &str) -> Self {
        self.0.push(Touch {
            entity: AuditEntity::Item,
            key: EntityKey::Barcode(barcode.to_owned()),
        });
        self
    }

    fn login(mut self, login: &str) -> Self {
        self.0.push(Touch {
            entity: AuditEntity::StaffAccount,
            key: EntityKey::Login(login.to_owned()),
        });
        self
    }

    fn catalog(mut self, entities: Vec<EntityRef>) -> Self {
        for entity in entities {
            self = self.id(AuditEntity::of_catalog(entity.entity), entity.id);
        }
        self
    }

    fn authority(self, authority: &LinkedAuthority) -> Self {
        match authority {
            LinkedAuthority::Agent(agent) => self.id(AuditEntity::Agent, agent.0),
            LinkedAuthority::Subject(subject) => self.id(AuditEntity::Subject, subject.0),
        }
    }

    fn or(mut self, otherwise: Untouched) -> Touched {
        if self.0.is_empty() {
            return Touched::Nothing(otherwise);
        }
        self.0.sort();
        self.0.dedup();
        Touched::Entities(self.0)
    }
}

fn guarantor_patron(guarantor: &Guarantor) -> Option<i64> {
    if let Guarantor::Patron { patron, .. } = guarantor {
        Some(patron.0)
    } else {
        None
    }
}

/// What an account did to a report.
fn of_report(staff: crate::staff::StaffId, report: i64) -> Touched {
    Touches::default()
        .id(AuditEntity::StaffAccount, staff.0)
        .id(AuditEntity::Report, report)
        .or(Untouched::Bulk)
}

fn one(entity: AuditEntity, id: i64) -> Touched {
    Touches::default().id(entity, id).or(Untouched::Run)
}

/// The entities `command` touched, given what it returned.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one arm for each group of commands")]
pub fn touched(command: &WriteCommand, output: &WriteOutput) -> Touched {
    use crate::reports::delivery::{DeliveryCommand, Outcome as O};
    use AuditEntity as E;
    match command {
        WriteCommand::Once(once) => touched(&once.command, output),
        WriteCommand::SelectCapture(_) | WriteCommand::AiCenter(_) | WriteCommand::OwnAi(_) => {
            one(E::Settings, AI_CENTER)
        }
        WriteCommand::CaptureUsage(..)
        | WriteCommand::AssistantTurn(..)
        | WriteCommand::Repository(_)
        // The library has nothing to look at before it is sent, and its author no history.
        | WriteCommand::Submissions(_)
        // A previous copy is a folder beside the institution, not an entity with a
        // history; the audit row names it (backup.md, "The previous copy").
        | WriteCommand::PreviousCopyRemoved(_)
        | WriteCommand::PreviousCopyPutBack(_)
        | WriteCommand::RestoreLeftoversRemoved(_)
        // The result it keeps, or why there is none, shows on the page of the report.
        | WriteCommand::NoteReportSchedule(_) => Touched::Nothing(Untouched::Internal),
        // Of the patron who sent it, as opening their record; an approval, of the record too.
        WriteCommand::ReviewSubmission(review) => Touches::default()
            .id(E::Patron, review.author.0)
            .ids(
                E::Instance,
                as_variant!(output, WriteOutput::Reviewed)
                    .copied()
                    .flatten()
                    .map(|record| record.0),
            )
            .or(Untouched::Run),
        WriteCommand::ReportDelivery(DeliveryCommand::Note(note)) => match note.outcome {
            // A message about to leave; what became of it is another line.
            O::Waiting => Touched::Nothing(Untouched::Internal),
            O::Shown | O::Told | O::Sent | O::Not(_) => one(E::Report, note.report_id),
        },
        WriteCommand::ReportDelivery(DeliveryCommand::Change(staff, change)) => {
            use crate::reports::delivery::DestinationChange as C;
            let touched = Touches::default().id(E::StaffAccount, staff.0);
            match change {
                C::Make(_) => touched.maybe(
                    E::ReportDestination,
                    as_variant!(output, WriteOutput::ReportDestinationMade).copied(),
                ),
                C::Set(id, _, _) | C::Delete(id, _) => touched.id(E::ReportDestination, id.0),
            }
            .or(Untouched::Bulk)
        }
        WriteCommand::ConfirmCapture(_) => {
            let Some(family) = as_variant!(output, WriteOutput::Capture) else {
                return Touched::Nothing(Untouched::Bulk);
            };
            Touches::default()
                .id(E::Work, family.work.0)
                .id(E::Instance, family.instance.0)
                .or(Untouched::Bulk)
        }
        WriteCommand::RecordReportRun(staff, _) | WriteCommand::ReportDelivery(DeliveryCommand::Address(staff, _)) | WriteCommand::ChangeReportGroup { by: staff, .. } => one(E::StaffAccount, staff.0),
        WriteCommand::KeepReportResult(staff, keep) => of_report(*staff, keep.report_id),
        WriteCommand::ChangeReportAddress(staff, change) => {
            use crate::reports::address::AddressChange as C;
            match change {
                C::Mark { report_id, .. } | C::Publish { report_id, .. } => of_report(*staff, *report_id),
                C::NewKey(_) | C::DeleteKey { .. } => one(E::StaffAccount, staff.0),
            }
        }
        WriteCommand::ChangeReportSchedule(staff, changed) => of_report(*staff, changed.report_id),
        WriteCommand::DeleteReportResult(staff, report_id, _) => of_report(*staff, *report_id),
        WriteCommand::SaveReport(staff, _) => Touches::default()
            .id(E::StaffAccount, staff.0)
            .maybe(E::Report, as_variant!(output, WriteOutput::ReportSaved).copied())
            .or(Untouched::Bulk),
        WriteCommand::ChangeReportLibrary { owner: staff, report_id, change } => {
            use crate::reports::studio::LibraryChange as C;
            let touched = Touches::default().id(E::StaffAccount, staff.0);
            match change {
                // What a person keeps for themselves changes nothing of the report.
                C::Favorite(_) | C::Category(_) | C::Share { .. } => touched,
                C::Give { .. } | C::Shelve(_) | C::Remove { .. } | C::Pin { .. } => touched.id(E::Report, *report_id),
            }
            .or(Untouched::Bulk)
        }
        WriteCommand::ImportAuthorities(_)
        | WriteCommand::MigrateKohaAuthorities(_)
        | WriteCommand::MigrateKohaList(_)
        | WriteCommand::MigrateKohaLabelBatches(_)
        | WriteCommand::BringReportGroups(_)
        | WriteCommand::BringKohaCash(_)
        | WriteCommand::BringKohaRotations(_)
        | WriteCommand::BringKohaHomeDelivery(_)
        | WriteCommand::BringKohaEdi(_)
        | WriteCommand::BringKohaEdiFiles(_)
        | WriteCommand::BringKohaSales(_)
        | WriteCommand::BringKohaInterlibrary(_)
        | WriteCommand::BringKohaOnline(_)
        | WriteCommand::BringKohaCourse(_)
        | WriteCommand::MigrateKohaCardBatches(_)
        // The report of the switch names preferences and Koha's rules, which its own page
        // reads (koha-cutover.md, item 11a).
        | WriteCommand::KohaSwitchReported(_)
        | WriteCommand::KohaSwitchPreviewed(_)
        | WriteCommand::KohaSwitchAccepted(_)
        | WriteCommand::ImportMovements(_)
        | WriteCommand::ImportPatrons(_)
        | WriteCommand::ImportRegistrations(_)
        | WriteCommand::CancelImportBatch(_)
        | WriteCommand::ImportRecipe(_)
        | WriteCommand::ConfirmRecipe(_)
        | WriteCommand::ImportRecipePatrons(_) => Touched::Nothing(Untouched::Bulk),
        WriteCommand::Staff(command) => staff(command, output),
        // A command's output always comes from its own family; another output would be a
        // store bug, and it then touches nothing rather than something wrong.
        WriteCommand::Catalog(command) => as_variant!(output, WriteOutput::Catalog)
            .map_or(Touched::Nothing(Untouched::Run), |result| {
                catalog(command, result)
            }),
        WriteCommand::Patrons(command) => as_variant!(output, WriteOutput::Patrons)
            .map_or(Touched::Nothing(Untouched::Run), |result| {
                patrons(command, result)
            }),
        WriteCommand::Circulation(command) => as_variant!(output, WriteOutput::Circulation)
            .map_or(Touched::Nothing(Untouched::Run), |result| {
                circulation(command, result)
            }),
        WriteCommand::Board(_)
        | WriteCommand::Content(_)
        // A page of the OPAC has no history (page-problems.md, item 16).
        | WriteCommand::PageProblems(_)
        | WriteCommand::Serials(_)
        | WriteCommand::PurchaseSuggestions(_)
        | WriteCommand::Currencies(_)
        | WriteCommand::LibraryLists(_)
        | WriteCommand::PrintSettings(_)
        | WriteCommand::LabelBatches(_)
        | WriteCommand::CardBatches(_)
        // Reading the catalog for a rule is nobody's decision.
        | WriteCommand::QualityRules(QualityRulesCommand::Measure)
        // What a search finds changes by itself all day: only the choices of people are the
        // history of the sets.
        | WriteCommand::OaiSets(OaiSetCommand::Refresh(_)) => Touched::Nothing(Untouched::NoHistory),
        // The book read is in its Item's History; opening and ending a session touch none.
        WriteCommand::ShelfInventory(_) => match as_variant!(output, WriteOutput::ShelfInventory) {
            Some(ShelfInventoryOutput::Read(reading, _)) => reading
                .found
                .as_ref()
                .map_or(Touched::Nothing(Untouched::Run), |found| one(E::Item, found.item.0)),
            Some(ShelfInventoryOutput::Opened(_) | ShelfInventoryOutput::Closed(_)) | None => {
                Touched::Nothing(Untouched::NoHistory)
            }
        },
        WriteCommand::PatronLists(_) => Touched::Nothing(Untouched::PatronPrivate),
        WriteCommand::RecordReports(_) => as_variant!(output, WriteOutput::RecordReported)
            .map_or(Touched::Nothing(Untouched::Run), |instance| one(E::Instance, instance.0)),
        WriteCommand::Appearance(_) => one(E::Settings, APPEARANCE),
        WriteCommand::AuthorTable(_) | WriteCommand::CatalogSettings(_) => one(E::Settings, CATALOG_SETTINGS),
        WriteCommand::OpacRules(_) => one(E::Settings, OPAC_SETTINGS),
        WriteCommand::OaiSets(_) => one(E::Settings, OAI_SETS),
        // The history is of what people asked; how a harvest goes is on its page.
        WriteCommand::HarvestSources(command) if command.step().is_some() => {
            Touched::Nothing(Untouched::NoHistory)
        }
        WriteCommand::HarvestSources(_) => one(E::Settings, HARVEST_SOURCES),
        WriteCommand::SipTerminals(command) => families::sip_terminal(command, output),
        WriteCommand::SelfService(_) => one(E::Settings, SELF_SERVICE),
        WriteCommand::AtStation(act) => touched(&act.command, output),
        WriteCommand::SignInProviders(command) => families::sign_in_provider(command, output),
        WriteCommand::Modules(_) => one(E::Settings, MODULES),
        WriteCommand::Offline(_) => offline(output),
        WriteCommand::Cash(command) => cash(command, output),
        WriteCommand::Rotation(command) => rotation(command, output),
        WriteCommand::Edi(_) => edi(output),
        WriteCommand::HomeDelivery(_) => home_delivery(output),
        WriteCommand::Sales(command) => sales(command, output),
        WriteCommand::Courses(_) => course(output),
        WriteCommand::Interlibrary(_) => interlibrary(output),
        WriteCommand::Online(command) => families::online(command, output),
        WriteCommand::QualityRules(_) => one(E::Settings, QUALITY_SETTINGS),
        WriteCommand::RecordDefaults(_) => one(E::Settings, RECORD_DEFAULTS),
        // What a record's form shows is no change of the record (record-templates.md, item 1c).
        WriteCommand::FormTemplates(FormTemplateCommand::Choose { .. }) => {
            Touched::Nothing(Untouched::NoHistory)
        }
        WriteCommand::FormTemplates(_) => one(E::Settings, FORM_TEMPLATES),
        WriteCommand::CirculationSettings(command) => choices(command),
        WriteCommand::Cover(command) => families::cover(command),
        WriteCommand::Subscriptions(command) => families::subscription(command, output),
        WriteCommand::Issues(command) => families::issue(command),
        WriteCommand::SerialAlerts(command) => families::serial_alert(command),
        WriteCommand::RoutingLists(command) => one(E::Subscription, command.subscription.0),
        WriteCommand::Vendors(command) => families::vendor(command, output),
        WriteCommand::SourceServers(command) => families::source_server(command, output),
        WriteCommand::Donors(command) => families::donor(command, output),
        WriteCommand::Gifts(command) => families::gift(command, output),
        WriteCommand::Baskets(command) => families::basket(command, output),
        WriteCommand::BasketGroups(command) => families::group(command),
        WriteCommand::OrderLines(command) => families::line(command, output),
        WriteCommand::Invoices(command) => families::invoice(command, output),
        WriteCommand::PurchaseFiles(command) => families::purchase_file(command),
        WriteCommand::PurchaseFields(command) => families::purchase_field(command),
        WriteCommand::LateOrders(command) => families::late_order(command),
        WriteCommand::Budgets(command) => families::budget(command, output),
        // The run is in the history of its task (tasks.md, item 5).
        // What a person asked for, and not what the server does every hour.
        WriteCommand::Tasks(TaskCommand::Ask { task, .. }) => one(E::Task, task.number()),
        // The fines are what a wrong date does most harm to (clock.md, item 10).
        WriteCommand::Tasks(TaskCommand::ConfirmClock { .. }) => one(E::Task, Task::Fines.number()),
        WriteCommand::Tasks(_) | WriteCommand::Photograph(_) | WriteCommand::MissedSearches(_) => Touched::Nothing(Untouched::Run),
    }
}

fn staff(command: &StaffCommand, output: &WriteOutput) -> Touched {
    use AuditEntity as E;
    match command {
        StaffCommand::SetReportBranch { login, branch, .. } => Touches::default()
            .login(login)
            .id(E::Branch, *branch)
            .or(Untouched::Run),
        StaffCommand::Create { .. } => as_variant!(output, WriteOutput::StaffCreated)
            .map_or(Touched::Nothing(Untouched::Run), |staff| {
                one(E::StaffAccount, staff.0)
            }),
        StaffCommand::Profile(command) => families::profile(command, output),
        StaffCommand::MigrateKoha(_) => Touched::Nothing(Untouched::Bulk),
        // A refusal for a login that names no account touches nothing: the entry keeps the
        // attempt (staff-profiles.md, item 25).
        StaffCommand::SignInRefused(refused) => Touches::default()
            .maybe(E::StaffAccount, refused.staff.map(|staff| staff.0))
            .or(Untouched::Run),
        StaffCommand::SignedIn(signed_in) => one(E::StaffAccount, signed_in.staff.0),
        StaffCommand::Link(command) => one(E::StaffAccount, command.staff().0),
        StaffCommand::SecondFactor(command) => one(E::StaffAccount, command.staff().0),
        StaffCommand::SystemAccount(_) => as_variant!(output, WriteOutput::SystemAccount)
            .map_or(Touched::Nothing(Untouched::Run), |staff| {
                one(E::StaffAccount, staff.0)
            }),
        // The account's own change, kept on the account and on the branch it went to.
        StaffCommand::ActiveBranch(change) => Touches::default()
            .id(E::StaffAccount, change.staff.0)
            .id(E::Branch, change.to)
            .or(Untouched::Run),
        StaffCommand::ChangesSeen(_) => Touched::Nothing(Untouched::NoHistory),
        StaffCommand::Navigation(saved) => one(E::StaffAccount, saved.staff.0),
        StaffCommand::Preferences(saved) => one(E::StaffAccount, saved.staff.0),
        StaffCommand::ListView(saved) => one(E::StaffAccount, saved.staff.0),
        // Kept by itself at a search, so it is no act of the account to tell; and a call of
        // another system is on a record of its own (staff-api.md, item 26).
        StaffCommand::SearchCombination(_) | StaffCommand::SystemCall(_) => {
            Touched::Nothing(Untouched::Internal)
        }
    }
}

/// What a change of the policy choices touches.
fn choices(command: &crate::circulation_settings::CirculationSettingsCommand) -> Touched {
    use crate::library_profiles::ProfileChange;
    let changes = command.profile_changes().unwrap_or_default();
    // A profile may change rules too, and their History shows it (library-profiles.md,
    // item 19).
    if changes
        .iter()
        .any(|c| matches!(c, ProfileChange::Rule { .. }))
    {
        Touches::default()
            .id(AuditEntity::Settings, CIRCULATION_SETTINGS)
            .id(AuditEntity::CirculationRules, RULES)
            .or(Untouched::Run)
    } else {
        one(AuditEntity::Settings, CIRCULATION_SETTINGS)
    }
}

/// The Items a save of the grid wrote.
fn saved_items(output: &CatalogOutput) -> Vec<i64> {
    if let CatalogOutput::ItemsSaved { items, .. } = output {
        items.iter().map(|item| item.0).collect()
    } else {
        Vec::new()
    }
}

/// The Items that a merge, or its undoing, took to another record.
fn items_moved(output: &CatalogOutput) -> Vec<i64> {
    as_variant!(output, CatalogOutput::Merged)
        .map(|merged| &merged.moved)
        .or_else(|| as_variant!(output, CatalogOutput::Unmerged).map(|unmerged| &unmerged.moved))
        .map(|moved| items(moved))
        .unwrap_or_default()
}

/// An authority that has its earlier heading again (undo.md, item 22).
fn renamed_back(records: Touches, output: &CatalogOutput) -> Touches {
    match as_variant!(output, CatalogOutput::Undone).and_then(|undone| undone.authority) {
        Some(authority) => records.authority(&authority),
        None => records,
    }
}

/// Both sides of each link to the record of an authority.
fn linked(records: Touches, linking: &crate::authority_linking::RecordLinking) -> Touches {
    linking.links.iter().fold(records, |touches, link| {
        touches.authority(&link.from).authority(&link.into)
    })
}

/// A branch, a policy or a Hub that did not exist before.
fn created(records: Touches, output: &CatalogOutput) -> Touches {
    use AuditEntity as E;
    records
        .maybe(
            E::Branch,
            as_variant!(output, CatalogOutput::Branch).map(|b| b.0),
        )
        .maybe(
            E::CirculationPolicy,
            as_variant!(output, CatalogOutput::Policy).map(|p| p.0),
        )
        .maybe(E::Hub, as_variant!(output, CatalogOutput::Hub).map(|h| h.0))
}

fn catalog(command: &CatalogCommand, output: &CatalogOutput) -> Touched {
    use AuditEntity as E;
    let records = Touches::default().catalog(crate::history::touched(command, output));
    let touches = match command {
        CatalogCommand::CreateBranch { .. }
        | CatalogCommand::CreatePolicy { .. }
        | CatalogCommand::CreateHub { .. } => created(records, output),
        CatalogCommand::AddRecord(_)
        | CatalogCommand::AddPart(_)
        | CatalogCommand::ImportRecord(_)
        | CatalogCommand::ReplaceRecord { .. }
        | CatalogCommand::AddInstance(_)
        | CatalogCommand::AddWork(_)
        | CatalogCommand::AddExpression(_)
        | CatalogCommand::AddRelatedWork(_)
        | CatalogCommand::ChangeItems(_)
        | CatalogCommand::DeleteBlock(_)
        | CatalogCommand::Restore(_)
        | CatalogCommand::RestoreDeletion(_)
        | CatalogCommand::FinishCataloging(_)
        | CatalogCommand::AddDeskRecord(_)
        | CatalogCommand::ReviewDeskRecord(_)
        | CatalogCommand::PurgeDeletion(_)
        | CatalogCommand::ConfirmIdentifier(_)
        | CatalogCommand::ConfirmIdentifiers(_)
        | CatalogCommand::MoveInstance(_)
        | CatalogCommand::MoveWork(_)
        | CatalogCommand::SetStatements(_)
        | CatalogCommand::EditStatements(_)
        | CatalogCommand::MergeWorks(_)
        | CatalogCommand::MergeHubs(_)
        | CatalogCommand::Batch(_)
        | CatalogCommand::Import(_)
        | CatalogCommand::HubToSeries(_)
        | CatalogCommand::TemporaryPlacesInSearch => records,
        // Each saved row is in its Item's History too (history.md, section 6).
        CatalogCommand::SaveItems(_) => records.ids(E::Item, saved_items(output)),
        CatalogCommand::DeleteItems(_) | CatalogCommand::ChangeItemList(_) => {
            records.ids(E::Item, items_changed(output))
        }
        CatalogCommand::TemporaryPlace(_) => {
            let outcomes = as_variant!(output, CatalogOutput::TemporaryPlaces);
            let done = (outcomes.into_iter().flatten()).filter(|one| one.result.is_done());
            records.ids(E::Item, done.map(|one| one.item.0))
        }
        CatalogCommand::CallNumbers(_)
        | CatalogCommand::KeepNumbers(_)
        | CatalogCommand::TellLabels(_) => {
            let items = crate::call_batches::items_of(output);
            records.ids(E::Item, items.iter().map(|(item, _)| item.0))
        }
        CatalogCommand::AddItem(_) => records.maybe(
            E::Item,
            as_variant!(output, CatalogOutput::Item).map(|i| i.0),
        ),
        CatalogCommand::UpdateWork(update) => records.id(E::Work, update.work.0),
        CatalogCommand::UpdateInstance(update) => records.id(E::Instance, update.instance.0),
        CatalogCommand::MoveItem(moved) => records.id(E::Item, moved.item.0),
        CatalogCommand::UpdateAgent(update) => records.id(E::Agent, update.agent.0),
        CatalogCommand::UpdateSubject(update) => records.id(E::Subject, update.subject.0),
        CatalogCommand::UndoSave(_) => renamed_back(records, output),
        // Each Item that changed record is in its own History too (record-merge.md, item 19).
        CatalogCommand::MergeInstances(_) | CatalogCommand::UndoMerge(_) => {
            records.ids(E::Item, items_moved(output))
        }
        CatalogCommand::TellApart(told) => {
            records.ids(E::Instance, told.named().into_iter().map(|id| id.0))
        }
        CatalogCommand::LinkAuthority(link) => records.id(E::Work, link.work.0),
        CatalogCommand::UnlinkAuthority(unlink) => records.authority(&unlink.authority),
        CatalogCommand::NameInWork(change) => records
            .id(E::Work, change.work.work.0)
            .authority(&change.authority),
        CatalogCommand::MergeAuthorities(merge) => records
            .authority(&merge.pair.from())
            .authority(&merge.pair.into()),
        CatalogCommand::UndoAuthorityMerge(undo) => apart(records, &undo.removed, output),
        CatalogCommand::MarkDistinct(marked) => marked
            .others
            .iter()
            .fold(records.authority(&marked.one), Touches::authority),
        CatalogCommand::DeleteAuthorities(deletion) => deletion
            .authorities
            .iter()
            .fold(records, |touches, deleted| {
                touches.authority(&deleted.authority)
            }),
        CatalogCommand::MakeAuthority(_) => made(records, output),
        CatalogCommand::DescribeAuthority(description) => records.authority(&description.authority),
        CatalogCommand::RelateAuthorities(relating) => related(records, relating),
        CatalogCommand::LinkToRecords(linking) => linked(records, linking),
        CatalogCommand::ChangeSavedList(_)
        | CatalogCommand::ChangeSavedSearch(_)
        | CatalogCommand::ChangeTemplate(_)
        | CatalogCommand::NameCodes(_)
        | CatalogCommand::NameKohaPlaces(_)
        | CatalogCommand::SetTypeTranslations(_) => return Touched::Nothing(Untouched::NoHistory),
        CatalogCommand::Inventory(_) => return Touched::Nothing(Untouched::Run),
        CatalogCommand::ChangeRegistry(change) => return families::registry(change, output),
    };
    touches.or(Untouched::Run)
}

/// The two authorities of a relation: both say it (authorities.md, item 120).
fn related(records: Touches, relating: &AuthorityRelating) -> Touches {
    records
        .authority(&relating.one.authority)
        .authority(&relating.other.authority)
}

/// The authority made, which only the answer names.
fn made(records: Touches, output: &CatalogOutput) -> Touches {
    if let CatalogOutput::AuthorityWritten { authority, .. } = output {
        return records.authority(authority);
    }
    records
}

/// The two authorities of a merge that was undone: the one that came back may have another
/// number now (authority-merge.md, item 57).
fn apart(records: Touches, removed: &LinkedAuthority, output: &CatalogOutput) -> Touches {
    let records = records.authority(removed);
    match as_variant!(output, CatalogOutput::AuthoritiesApart) {
        Some(apart) => records.authority(&apart.back).authority(&apart.kept),
        None => records,
    }
}

/// The Items a list of them deleted or changed; a refused or unchanged one was not. The
/// History of one that went starts again if it is restored (record-bin.md, item 18).
fn items_changed(output: &CatalogOutput) -> Vec<i64> {
    use crate::{item_deletion::DeletedResult, item_list::ItemResult};
    let deleted = as_variant!(output, CatalogOutput::ItemsDeleted)
        .into_iter()
        .flat_map(|deleted| &deleted.items)
        .filter(|outcome| matches!(outcome.result, DeletedResult::Deleted))
        .map(|outcome| outcome.item.0);
    let changed = as_variant!(output, CatalogOutput::ItemListChanged)
        .into_iter()
        .flatten()
        .filter(|outcome| matches!(outcome.result, ItemResult::Changed { .. }))
        .map(|outcome| outcome.item.0);
    deleted.chain(changed).collect()
}

fn patrons(command: &PatronCommand, output: &PatronOutput) -> Touched {
    use AuditEntity as E;
    let patron = |id: i64| one(E::Patron, id);
    match command {
        PatronCommand::ChangeCategory(change) => families::category(change, output),
        PatronCommand::ChangeField(_)
        | PatronCommand::ChangeTemplate(_)
        | PatronCommand::SetRelationships { .. }
        | PatronCommand::RegistrationsTold { .. } => Touched::Nothing(Untouched::NoHistory),
        PatronCommand::Add(_) | PatronCommand::AddAlike(_) => {
            as_variant!(output, PatronOutput::Added)
                .map_or(Touched::Nothing(Untouched::Run), |added| patron(added.0))
        }
        PatronCommand::AddDependent(new) => as_variant!(output, PatronOutput::Added).map_or(
            Touched::Nothing(Untouched::Run),
            |added| {
                Touches::default()
                    .id(E::Patron, added.0)
                    .id(E::Patron, new.guarantor.0)
                    .or(Untouched::Run)
            },
        ),
        PatronCommand::Update(update) => patron(update.patron.0),
        PatronCommand::View(id)
        | PatronCommand::Consult(id)
        | PatronCommand::EndService(id)
        | PatronCommand::RevealCpf(id)
        | PatronCommand::RevealContacts(id)
        | PatronCommand::RevealSensitive { patron: id, .. }
        | PatronCommand::ViewReadingHistory(id)
        | PatronCommand::Anonymize(id)
        | PatronCommand::Delete(id)
        | PatronCommand::Export(id)
        | PatronCommand::SetPassword { patron: id, .. }
        | PatronCommand::ChangeOwnPassword { patron: id, .. }
        | PatronCommand::SetReadingHistory { patron: id, .. }
        | PatronCommand::ForgetOwnHistory { patron: id, .. }
        | PatronCommand::SetDueNotices { patron: id, .. }
        | PatronCommand::SetAutoRenew { patron: id, .. }
        | PatronCommand::SetNoticeLanguage { patron: id, .. }
        | PatronCommand::SetGuarantorView { patron: id, .. } => patron(id.0),
        PatronCommand::ViewWaitingHolds { patrons, .. }
        | PatronCommand::ViewHoldQueue { patrons, .. }
        | PatronCommand::ViewListed { patrons }
        | PatronCommand::ViewNotices { patrons } => Touches::default()
            .ids(E::Patron, patrons.iter().map(|id| id.0))
            .or(Untouched::Run),
        PatronCommand::SetGuarantors {
            patron: id,
            guarantors,
            ..
        } => Touches::default()
            .id(E::Patron, id.0)
            .ids(E::Patron, guarantors.iter().filter_map(guarantor_patron))
            .or(Untouched::Run),
        // The count is of nobody.
        PatronCommand::ApplyRetention { .. }
        | PatronCommand::CountSignIn { .. }
        | PatronCommand::NoteActivity { .. } => Touched::Nothing(Untouched::Run),
        PatronCommand::MigrateKoha(_)
        | PatronCommand::MigrateKohaCirculation(_)
        | PatronCommand::MigrateKohaAccounts(_)
        | PatronCommand::MigrateKohaHistory(_)
        | PatronCommand::MigrateKohaRules(_)
        | PatronCommand::MigrateKohaCalendar(_)
        | PatronCommand::MigrateKohaAttributes(_)
        | PatronCommand::MigrateKohaStatuses(_)
        | PatronCommand::MigrateKohaGuarantors(_)
        | PatronCommand::ImportSheet(_) => Touched::Nothing(Untouched::Bulk),
        PatronCommand::Recovery(command) => families::recovery(command, output),
        PatronCommand::SignInLink(_) => as_variant!(output, PatronOutput::SignInLink)
            .map_or(Touched::Nothing(Untouched::Run), |id| patron(id.0)),
        // A kept or withdrawn request is not a patron yet.
        PatronCommand::SelfRegister(_) | PatronCommand::RegistrationRequest(_) => {
            as_variant!(output, PatronOutput::SelfRegistered)
                .map_or(Touched::Nothing(Untouched::NoHistory), |registered| {
                    patron(registered.patron.0)
                })
        }
        PatronCommand::Enrolment(command) => families::enrolment(command, output),
        PatronCommand::Details(command) => families::details(command),
        PatronCommand::Message(command) => one(E::Patron, command.patron().0),
        PatronCommand::Erasure(command) => one(E::Patron, command.patron().0),
        PatronCommand::AnswerPolicy(answer) => one(E::Patron, answer.patron.0),
        PatronCommand::KeptSearches(_) => Touched::Nothing(Untouched::PatronPrivate),
        PatronCommand::CloseAccount(close) => Touches::default()
            .id(E::Patron, close.patron.0)
            .ids(
                E::Hold,
                as_variant!(output, PatronOutput::AccountClosed)
                    .into_iter()
                    .flat_map(|closed| closed.holds.iter().map(|hold| hold.0)),
            )
            .or(Untouched::Run),
        PatronCommand::Batch(_) => as_variant!(output, PatronOutput::Batch).map_or(
            Touched::Nothing(Untouched::Run),
            |slice| {
                Touches::default()
                    .ids(E::Patron, slice.changed.iter().map(|id| id.0))
                    .or(Untouched::Run)
            },
        ),
    }
}

/// The Item read, and the hold cancelled with its patron (holds.md, item 40).
fn collected(
    collect: &crate::waiting_holds::CollectWaitingHold,
    output: &CirculationOutput,
) -> Touched {
    let done = as_variant!(output, CirculationOutput::WaitingHoldCollected);
    Touches::default()
        .ids(
            AuditEntity::Hold,
            done.and_then(|done| done.hold.map(|(hold, _)| hold.0)),
        )
        .ids(
            AuditEntity::Patron,
            done.and_then(|done| done.hold.map(|(_, patron)| patron.0)),
        )
        .barcode(&collect.barcode)
        .or(Untouched::Run)
}

/// The Item, who had it, and the hold cancelled as its patron had asked, with that patron
/// (holds.md, item 44).
fn checked_in(request: &crate::loans::CheckinRequest, output: &CirculationOutput) -> Touched {
    let done = as_variant!(output, CirculationOutput::CheckedIn);
    let cancelled = done.and_then(|done| done.cancelled_on_request.as_deref());
    let patrons = [
        done.and_then(|done| done.patron),
        cancelled.map(|cancelled| cancelled.patron),
    ];
    Touches::default()
        .barcode(&request.barcode)
        .ids(
            AuditEntity::Patron,
            patrons.into_iter().flatten().map(|p| p.0),
        )
        .maybe(
            AuditEntity::Hold,
            cancelled.map(|cancelled| cancelled.hold.0),
        )
        .maybe(
            AuditEntity::Hold,
            done.filter(|done| done.set_aside.is_some())
                .and_then(|done| done.hold.as_ref())
                .map(|hold| hold.found.hold().0),
        )
        .maybe(
            AuditEntity::InterlibraryRequest,
            done.and_then(|done| done.from_partner.as_ref())
                .map(|back| back.request.0),
        )
        .or(Untouched::Run)
}

/// The holds that took the Item of an expired one, with their patrons and Items (holds.md,
/// item 18b). The run alone touches nobody.
fn designated(output: &CirculationOutput) -> Touched {
    let CirculationOutput::HoldsDesignated { moved } = output else {
        return Touched::Nothing(Untouched::Run);
    };
    Touches::default()
        .ids(AuditEntity::Hold, moved.iter().map(|hold| hold.0))
        .or(Untouched::Run)
}

/// The Items of a shipment, or those missing when it closed.
fn shipped(output: &CirculationOutput) -> Touched {
    let CirculationOutput::Shipment { items, .. } = output else {
        return Touched::Nothing(Untouched::Run);
    };
    Touches::default()
        .ids(AuditEntity::Item, items.iter().map(|item| item.0))
        .or(Untouched::Run)
}

fn desk_branch(output: &CirculationOutput) -> Option<i64> {
    as_variant!(output, CirculationOutput::BranchDeskChanged).map(|changed| changed.branch.0)
}

fn passed_on(output: &CirculationOutput) -> Touched {
    let CirculationOutput::HoldsExpired {
        passed_on, left, ..
    } = output
    else {
        return Touched::Nothing(Untouched::Run);
    };
    Touches::default()
        .ids(AuditEntity::Hold, passed_on.iter().map(|done| done.hold.0))
        .ids(
            AuditEntity::Patron,
            passed_on.iter().map(|done| done.patron.0),
        )
        .ids(AuditEntity::Item, passed_on.iter().map(|done| done.item.0))
        // The list of what is to collect reads these (holds.md, item 26a).
        .ids(AuditEntity::Item, left.iter().map(|item| item.0))
        .or(Untouched::Run)
}

/// The holds ticked, and the patrons of those acted on (holds.md, item 36).
fn waiting_holds(
    change: &crate::waiting_holds::WaitingHoldsChange,
    output: &CirculationOutput,
) -> Touched {
    let patrons = as_variant!(output, CirculationOutput::WaitingHoldsActed)
        .map(|acted| acted.done.iter().map(|(_, patron)| patron.0).collect())
        .unwrap_or_else(Vec::new);
    Touches::default()
        .ids(AuditEntity::Hold, change.holds.iter().map(|hold| hold.0))
        .ids(AuditEntity::Patron, patrons)
        .or(Untouched::Run)
}

/// A checkout or its undo: who borrowed, the Item, the borrower's hold it filled or gave
/// back (checkout.md, item 42), and the hold of someone else that lost the Item or has it
/// again (holds.md, item 16a); and who had the Item when the checkout returned it first.
fn lent(patron: PatronId, barcode: &str, output: &CirculationOutput) -> Touched {
    let filled = as_variant!(output, CirculationOutput::CheckedOut)
        .and_then(|lent| lent.before.hold.as_ref().map(|hold| hold.id.0));
    let returned_from = as_variant!(output, CirculationOutput::CheckedOut)
        .and_then(|lent| lent.returned_from.map(|patron| patron.0));
    let back = as_variant!(output, CirculationOutput::CheckoutUndone)
        .and_then(|undone| undone.hold.map(|hold| hold.0));
    let put_back = as_variant!(output, CirculationOutput::CheckedOut)
        .and_then(|lent| lent.before.put_back.as_ref().map(|hold| hold.id.0));
    let aside_again = as_variant!(output, CirculationOutput::CheckoutUndone)
        .and_then(|undone| undone.aside_again.map(|hold| hold.0));
    Touches::default()
        .id(AuditEntity::Patron, patron.0)
        .ids(AuditEntity::Patron, returned_from)
        .barcode(barcode)
        .maybe(AuditEntity::Hold, filled.or(back))
        .ids(AuditEntity::Hold, put_back.or(aside_again))
        .or(Untouched::Run)
}

/// The course, the offering, and the Item of it that was changed.
fn course(output: &WriteOutput) -> Touched {
    use crate::courses::CourseOutput;
    let (course, offering, item) = match as_variant!(output, WriteOutput::Courses) {
        None => (None, None, None),
        Some(CourseOutput::Course(course)) => (Some(course), None, None),
        Some(
            CourseOutput::Offering(course, offering) | CourseOutput::Copied(course, offering, _),
        ) => (Some(course), Some(offering), None),
        // The course is not said to have changed for each book of a pile.
        Some(CourseOutput::Item(_, offering, item)) => (None, Some(offering), Some(item)),
        Some(CourseOutput::Entry(_, offering, _)) => (None, Some(offering), None),
        Some(CourseOutput::PutBack(item, _)) => (None, None, Some(item)),
    };
    Touches::default()
        .maybe(AuditEntity::Course, course.map(|course| course.0))
        .maybe(
            AuditEntity::CourseOffering,
            offering.map(|offering| offering.0),
        )
        .maybe(AuditEntity::Item, item.map(|item| item.0))
        .or(Untouched::Internal)
}

/// The partner library, the batch, or the request. No line of a request touches its patron: it
/// would say what they want to read (docs/specs/circulation/interlibrary-loan.md, item 29).
fn interlibrary(output: &WriteOutput) -> Touched {
    use crate::interlibrary::InterlibraryOutput;
    let output = as_variant!(output, WriteOutput::Interlibrary);
    let (requests, batches) = match output {
        Some(InterlibraryOutput::Placed(request, batches)) => (vec![*request], batches.clone()),
        Some(InterlibraryOutput::Batch(batch, requests)) => (requests.clone(), vec![*batch]),
        Some(
            InterlibraryOutput::Partner(_)
            | InterlibraryOutput::Request(_)
            | InterlibraryOutput::Heard(..)
            | InterlibraryOutput::Ours(..)
            | InterlibraryOutput::Copy(_),
        )
        | None => (Vec::new(), Vec::new()),
    };
    let (partner, request, item) = match output {
        Some(InterlibraryOutput::Partner(partner)) => (Some(partner.0), None, None),
        Some(InterlibraryOutput::Request(request) | InterlibraryOutput::Heard(request, _)) => {
            (None, Some(request.0), None)
        }
        Some(InterlibraryOutput::Ours(request, item, _)) => (None, Some(request.0), Some(item.0)),
        Some(
            InterlibraryOutput::Placed(..)
            | InterlibraryOutput::Batch(..)
            | InterlibraryOutput::Copy(_),
        )
        | None => (None, None, None),
    };
    let copy = match output {
        Some(InterlibraryOutput::Copy(copy)) => Some(copy.0),
        Some(
            InterlibraryOutput::Partner(_)
            | InterlibraryOutput::Request(_)
            | InterlibraryOutput::Heard(..)
            | InterlibraryOutput::Ours(..)
            | InterlibraryOutput::Placed(..)
            | InterlibraryOutput::Batch(..),
        )
        | None => None,
    };
    Touches::default()
        .ids(
            AuditEntity::InterlibraryRequest,
            requests.into_iter().map(|request| request.0),
        )
        .ids(
            AuditEntity::InterlibraryBatch,
            batches.into_iter().map(|batch| batch.0),
        )
        .maybe(AuditEntity::ArticleCopy, copy)
        .maybe(AuditEntity::PartnerLibrary, partner)
        .maybe(AuditEntity::InterlibraryRequest, request)
        .maybe(AuditEntity::Item, item)
        .or(Untouched::Internal)
}

/// The patron in the service, or the list of who helps. A service that ended says nothing of
/// whose it was (docs/specs/circulation/home-delivery.md, item 16).
fn home_delivery(output: &WriteOutput) -> Touched {
    use crate::home_delivery::HomeDeliveryOutput as Out;
    match as_variant!(output, WriteOutput::HomeDelivery) {
        Some(Out::Service(patron)) => one(AuditEntity::HomeDelivery, patron.0),
        Some(Out::Helps(_) | Out::HelpsNoMore { .. }) => {
            one(AuditEntity::Settings, HOME_DELIVERY_HELPERS)
        }
        Some(Out::Ended { .. }) | None => Touched::Nothing(Untouched::Internal),
    }
}

/// The connection, or the messages kept of a file.
fn edi(output: &WriteOutput) -> Touched {
    use crate::edi::EdiOutput;
    match as_variant!(output, WriteOutput::Edi) {
        Some(EdiOutput::Connection(connection)) => one(AuditEntity::EdiConnection, connection.0),
        Some(EdiOutput::OwnCodes) => one(AuditEntity::Settings, EDI_OWN_CODES),
        Some(EdiOutput::Received { kept, .. }) => Touches::default()
            .ids(
                AuditEntity::EdiMessage,
                kept.iter().map(|message| message.0),
            )
            .or(Untouched::Internal),
        Some(EdiOutput::Message(message)) => one(AuditEntity::EdiMessage, message.0),
        Some(EdiOutput::Responded {
            message, baskets, ..
        }) => Touches::default()
            .ids(AuditEntity::EdiMessage, [message.0])
            .ids(AuditEntity::Basket, baskets.iter().map(|basket| basket.0))
            .or(Untouched::Internal),
        Some(EdiOutput::GroupOrdered(made)) => Touches::default()
            .ids(AuditEntity::Basket, made.iter().map(|one| one.basket.0))
            .or(Untouched::Internal),
        Some(EdiOutput::BasketMade {
            message,
            basket,
            lines,
            records,
            made: _,
        }) => Touches::default()
            .id(AuditEntity::EdiMessage, message.0)
            .id(AuditEntity::Basket, basket.0)
            .ids(AuditEntity::OrderLine, lines.iter().map(|line| line.0))
            .ids(
                AuditEntity::Instance,
                records.iter().map(|instance| instance.0),
            )
            .or(Untouched::Internal),
        Some(EdiOutput::InvoiceMade {
            message,
            invoice,
            lines,
            copies: _,
            items,
            holds,
        }) => Touches::default()
            .id(AuditEntity::EdiMessage, message.0)
            .id(AuditEntity::Invoice, invoice.0)
            .ids(AuditEntity::OrderLine, lines.iter().map(|line| line.0))
            .ids(AuditEntity::Item, items.iter().map(|item| item.0))
            .ids(AuditEntity::Hold, holds.iter().map(|hold| hold.0))
            .or(Untouched::Internal),
        Some(EdiOutput::Ordered { basket, .. }) => one(AuditEntity::Basket, basket.0),
        None => Touched::Nothing(Untouched::Internal),
    }
}

/// The rotation and its Items; those an Item was sent from too.
fn rotation(command: &crate::rotations::RotationCommand, output: &WriteOutput) -> Touched {
    use crate::rotations::RotationOutput;
    let (rotations, items) = match as_variant!(output, WriteOutput::Rotation) {
        Some(RotationOutput::Rotation(rotation)) => (vec![*rotation], Vec::new()),
        Some(RotationOutput::Added { items, .. } | RotationOutput::Removed(items)) => {
            (command.rotation().into_iter().collect(), items.clone())
        }
        Some(RotationOutput::Kept(item)) => (command.rotation().into_iter().collect(), vec![*item]),
        Some(RotationOutput::Sent(sent)) => (
            sent.rotations.clone(),
            sent.sent.iter().chain(&sent.stayed).copied().collect(),
        ),
        None => (Vec::new(), Vec::new()),
    };
    Touches::default()
        .ids(
            AuditEntity::Rotation,
            rotations.into_iter().map(|rotation| rotation.0),
        )
        .ids(AuditEntity::Item, items.into_iter().map(|item| item.0))
        .or(Untouched::Internal)
}

/// The article, or the sale and who bought it.
fn sales(command: &crate::sales::SalesCommand, output: &WriteOutput) -> Touched {
    use crate::sales::{SalesCommand, SalesOutput};
    let (article, sale) = match as_variant!(output, WriteOutput::Sales) {
        Some(SalesOutput::Article(article)) => (Some(article.0), None),
        Some(SalesOutput::Sold { sale, again: false } | SalesOutput::Refunded(sale)) => {
            (None, Some(sale.0))
        }
        // The same form again changed nothing.
        Some(SalesOutput::Sold { again: true, .. }) | None => (None, None),
    };
    let patron = match command {
        SalesCommand::Sell(sell) if sale.is_some() => sell.patron,
        SalesCommand::Sell(_)
        | SalesCommand::Refund(_)
        | SalesCommand::AddArticle(_)
        | SalesCommand::ChangeArticle { .. } => None,
    };
    Touches::default()
        .maybe(AuditEntity::SaleArticle, article)
        .maybe(AuditEntity::Sale, sale)
        .maybe(AuditEntity::Patron, patron.map(|patron| patron.0))
        .or(Untouched::Internal)
}

/// The register, and the session of it that was opened, counted or closed.
fn cash(command: &crate::cash::CashCommand, output: &WriteOutput) -> Touched {
    use crate::cash::{CashCommand, CashOutput};
    let done = as_variant!(output, WriteOutput::Cash).copied();
    let register = match command {
        CashCommand::ChangeRegister { register, .. } | CashCommand::Open { register, .. } => {
            Some(*register)
        }
        CashCommand::AddRegister { .. } => {
            done.and_then(|done| as_variant!(done, CashOutput::Register))
        }
        CashCommand::Move { .. } | CashCommand::Count { .. } | CashCommand::Explain { .. } => None,
    };
    Touches::default()
        .maybe(
            AuditEntity::CashRegister,
            register.map(|register| register.0),
        )
        .maybe(
            AuditEntity::CashSession,
            done.and_then(CashOutput::session).map(|session| session.0),
        )
        .or(Untouched::Internal)
}

/// The Item, the patrons, and the hold of a line that an offline desk made, once applied.
fn offline(output: &WriteOutput) -> Touched {
    let line = as_variant!(output, WriteOutput::Offline)
        .and_then(|output| as_variant!(output, crate::offline::OfflineOutput::Line))
        .filter(|line| line.state == Some(crate::offline::LineState::Applied));
    let patrons = [
        line.and_then(|line| line.patron),
        line.and_then(|line| line.returned_from),
    ];
    Touches::default()
        .ids(
            AuditEntity::Patron,
            patrons.into_iter().flatten().map(|p| p.0),
        )
        .maybe(
            AuditEntity::Item,
            line.and_then(|line| line.item).map(|item| item.0),
        )
        .maybe(
            AuditEntity::Hold,
            line.and_then(|line| line.hold).map(|hold| hold.0),
        )
        .maybe(
            AuditEntity::AccountLine,
            line.and_then(|line| line.credit).map(|credit| credit.0),
        )
        .or(Untouched::Run)
}

/// The hold moved, with its patron, and the holds it passed, whose position changed too
/// (holds.md, item 58).
fn moved(change: &crate::hold_queue::HoldMove, output: &CirculationOutput) -> Touched {
    let done = as_variant!(output, CirculationOutput::HoldMoved);
    let passed = done
        .into_iter()
        .flat_map(|done| done.passed.iter().map(|hold| hold.0));
    Touches::default()
        .ids(AuditEntity::Patron, done.map(|done| done.patron.0))
        .ids(
            AuditEntity::Hold,
            std::iter::once(change.hold.0).chain(passed),
        )
        .or(Untouched::Run)
}

/// The titles, the Items and the patrons of the bookings a write touched, and what it says of
/// booking (bookings.md, item 22).
fn booked(command: &crate::bookings::BookingCommand, output: &CirculationOutput) -> Touched {
    use crate::bookings::{BookingCommand, BookingOutput};
    let done: Vec<_> = as_variant!(output, CirculationOutput::Booking)
        .into_iter()
        .flat_map(BookingOutput::touched)
        .collect();
    let (policies, item) = match command {
        BookingCommand::SetPolicies { policies, .. } => (policies.as_slice(), None),
        BookingCommand::SetItem { item, .. } => (&[][..], Some(item.0)),
        BookingCommand::Make { .. }
        | BookingCommand::Change { .. }
        | BookingCommand::Cancel { .. }
        | BookingCommand::OwnCancel { .. }
        | BookingCommand::Close { .. } => (&[][..], None),
    };
    Touches::default()
        .ids(AuditEntity::Patron, done.iter().map(|done| done.patron.0))
        .ids(
            AuditEntity::Instance,
            done.iter().map(|done| done.instance.0),
        )
        .ids(
            AuditEntity::Item,
            (done.iter().flat_map(|done| [done.item, done.had]))
                .flatten()
                .map(|item| item.0)
                .chain(item),
        )
        .ids(
            AuditEntity::CirculationPolicy,
            policies.iter().map(|policy| policy.0),
        )
        .or(Untouched::Run)
}

/// The hold of a recall and those it passed, both patrons and the Item (recall.md, item 25).
fn recalled(command: &crate::recalls::RecallCommand, output: &CirculationOutput) -> Touched {
    let done = as_variant!(output, CirculationOutput::Recalled);
    let passed = done
        .into_iter()
        .flat_map(|done| done.passed.iter().map(|hold| hold.0));
    Touches::default()
        .ids(
            AuditEntity::Patron,
            done.into_iter()
                .flat_map(|done| [done.patron.0, done.borrower.0]),
        )
        .ids(AuditEntity::Item, done.map(|done| done.item.0))
        .ids(
            AuditEntity::Hold,
            std::iter::once(command.hold().0).chain(passed),
        )
        .or(Untouched::Run)
}

/// The patron of a notice that failed or was put to go out again. A delivery that went well
/// shows in the notice center, not in the History.
/// The Items whose notes the staff marked (docs/specs/circulation/loan-notes.md, item 12).
fn marked_notes(output: &CirculationOutput) -> Touched {
    let items = if let CirculationOutput::LoanNotesMarked { items } = output {
        items.as_slice()
    } else {
        &[]
    };
    items
        .iter()
        .fold(Touches::default(), |touches, item| {
            touches.id(AuditEntity::Item, item.0)
        })
        .or(Untouched::Run)
}

fn notice(output: &CirculationOutput) -> Touched {
    let patron = if let CirculationOutput::NoticeMarked { undelivered } = output {
        *undelivered
    } else if let CirculationOutput::NoticeResent { patron } = output {
        Some(*patron)
    } else {
        None
    };
    Touches::default()
        .maybe(AuditEntity::Patron, patron.map(|patron| patron.0))
        .or(Untouched::Run)
}

/// The rules changed, and what their scope names.
fn rules(change: &RuleChange) -> Touched {
    Touches::default()
        .id(AuditEntity::CirculationRules, RULES)
        .maybe(AuditEntity::Branch, change.scope.branch.map(|b| b.0))
        .maybe(
            AuditEntity::PatronCategory,
            change.scope.category.map(|c| c.0),
        )
        .maybe(
            AuditEntity::CirculationPolicy,
            change.scope.policy.map(|p| p.0),
        )
        .or(Untouched::Run)
}

/// A change of a patron's hold: both show it.
fn own_hold(patron: PatronId, hold: HoldId) -> Touched {
    Touches::default()
        .id(AuditEntity::Patron, patron.0)
        .id(AuditEntity::Hold, hold.0)
        .or(Untouched::Run)
}

/// A request for any edition: the patron, the Work and the hold on each edition.
fn any_edition(
    asked: &crate::hold_requests::AnyEditionHold,
    output: &CirculationOutput,
) -> Touched {
    let holds = as_variant!(output, CirculationOutput::AnyEditionHeld)
        .into_iter()
        .flat_map(|held| held.holds.iter().map(|held| held.hold.0));
    Touches::default()
        .id(AuditEntity::Patron, asked.patron.0)
        .id(AuditEntity::Work, asked.work.0)
        .ids(AuditEntity::Hold, holds)
        .or(Untouched::Run)
}

#[expect(clippy::too_many_lines, reason = "one arm for each command")]
fn circulation(command: &CirculationCommand, output: &CirculationOutput) -> Touched {
    use AuditEntity as E;
    match command {
        CirculationCommand::SetRules(change) => rules(change),
        CirculationCommand::SetStartingRules { .. } => one(E::CirculationRules, RULES),
        CirculationCommand::ChangeCalendar(change) => one(E::Branch, change.branch.0),
        // Not the patrons: who had which Item is not kept here (calendar.md, item 24).
        CirculationCommand::PostponeDues(asked) => Touches::default()
            .id(E::Branch, asked.branch.0)
            .ids(
                E::Item,
                as_variant!(output, CirculationOutput::DuesPostponed)
                    .into_iter()
                    .flatten()
                    .map(|item| item.0),
            )
            .or(Untouched::Run),
        // Nor here (tasks.md, item 19a).
        CirculationCommand::GiveDueDate(asked) => one(E::Item, asked.item.0),
        CirculationCommand::Checkout(request) | CirculationCommand::CheckoutAtTerminal(request) => {
            lent(request.patron, &request.barcode, output)
        }
        CirculationCommand::UndoCheckout(request) => lent(request.patron, &request.barcode, output),
        CirculationCommand::Checkin(request) => checked_in(request, output),
        CirculationCommand::Renew(request) => {
            let patron = as_variant!(output, CirculationOutput::Renewed)
                .map(|renewed| renewed.patron.0)
                .or(request.by_patron.map(|p| p.0));
            Touches::default()
                .barcode(&request.barcode)
                .maybe(E::Patron, patron)
                .or(Untouched::Run)
        }
        // Only the patron: which loans were read is not kept (renewal.md, item 26).
        CirculationCommand::RehearseRenewals(asked) => one(E::Patron, asked.patron.0),
        CirculationCommand::Pay(payment) => accounts::paid(payment, output),
        CirculationCommand::VoidCredit(void) => accounts::voided(void, output),
        CirculationCommand::PostManual(entry) => accounts::posted((entry, None), output),
        CirculationCommand::ChargeRequest(charge) => {
            accounts::posted((&charge.entry, charge.request), output)
        }
        CirculationCommand::ReduceCharge(request) => accounts::reduced(request, output),
        CirculationCommand::UseCredits(request) => accounts::credits_used(request, output),
        CirculationCommand::SetItemStatus(change) => one(E::Item, change.item.0),
        CirculationCommand::CountPieces(asked) => one(E::Item, asked.item.0),
        CirculationCommand::Kit(command) => {
            let item = as_variant!(output, CirculationOutput::KitChanged).map(|item| item.0);
            Touches::default()
                .id(E::Item, command.kit().0)
                .maybe(E::Item, item)
                .or(Untouched::Run)
        }
        CirculationCommand::NotOnShelf(asked) => {
            let ended =
                as_variant!(output, CirculationOutput::NotOnShelf).and_then(|done| done.ended);
            Touches::default()
                .id(E::Item, asked.item.0)
                .maybe(E::Hold, ended.map(|(hold, _)| hold.0))
                .maybe(E::Patron, ended.map(|(_, patron)| patron.0))
                .or(Untouched::Run)
        }
        CirculationCommand::Discharge(command) => one(E::Patron, command.patron().0),
        CirculationCommand::DischargeClass(_) => as_variant!(
            output,
            CirculationOutput::DischargeClass
        )
        .map_or(Touched::Nothing(Untouched::Run), |slice| {
            Touches::default()
                .ids(E::Patron, slice.changed.iter().map(|id| id.0))
                .or(Untouched::Run)
        }),
        CirculationCommand::ReturnClaim(command) => {
            let (patron, item) = command.about();
            patron_and_item(patron, item)
        }
        CirculationCommand::Transfer(request) => Touches::default()
            .barcode(&request.barcode)
            .or(Untouched::Run),
        CirculationCommand::SetTransferLimits(change) => one(E::CirculationPolicy, change.policy.0),
        CirculationCommand::SetItemLimits(change) => one(E::CirculationPolicy, change.policy.0),
        CirculationCommand::SetLossCharge(change) => rules_of(Some(change.policy)),
        CirculationCommand::ChangeDeskStatus(change) => rules_of(change.policy()),
        CirculationCommand::ChangeNoRenewal(change) => rules_of(change.policy()),
        CirculationCommand::ChangeShelfRule(change) => Touches::default()
            .id(E::CirculationRules, RULES)
            .id(E::Branch, change.branch().0)
            .or(Untouched::Run),
        CirculationCommand::PlaceHold(request)
        | CirculationCommand::PlaceHoldAtTerminal(request) => {
            let hold =
                as_variant!(output, CirculationOutput::HoldPlaced).map(|placed| placed.hold.0);
            Touches::default()
                .id(E::Patron, request.patron.0)
                .barcode(&request.barcode)
                .maybe(E::Hold, hold)
                .or(Untouched::Run)
        }
        CirculationCommand::HoldAnyEdition(asked) => any_edition(asked, output),
        CirculationCommand::TakeEditionOut(removal) => own_hold(removal.patron, removal.hold),
        CirculationCommand::CancelHold(cancel) => own_hold(cancel.patron, cancel.hold),
        CirculationCommand::RequestHoldCancellation(request) => {
            own_hold(request.patron, request.hold)
        }
        CirculationCommand::ActOnWaitingHolds(change) => waiting_holds(change, output),
        CirculationCommand::CollectWaitingHold(collect) => collected(collect, output),
        CirculationCommand::MoveHold(change) => moved(change, output),
        CirculationCommand::Recall(command) => recalled(command, output),
        CirculationCommand::Booking(command) => booked(command, output),
        CirculationCommand::SetHoldAside(aside) => Touches::default()
            .id(E::Hold, aside.hold.0)
            .barcode(&aside.barcode)
            .or(Untouched::Run),
        CirculationCommand::SuspendHold(request) => own_hold(request.patron, request.hold),
        CirculationCommand::ChangeHoldPickup(change) => own_hold(change.patron, change.hold),
        CirculationCommand::LoanNote(command) => match command.audited() {
            Some((patron, item)) => patron_and_item(patron, item),
            None => marked_notes(output),
        },
        CirculationCommand::LiftRestriction { patron, .. } => one(E::Patron, patron.0),
        CirculationCommand::StaffRestriction(command) => staff_restriction(command),
        CirculationCommand::SetOverdueNoticeRule(rule) => Touches::default()
            .id(E::PatronCategory, rule.category.0)
            .maybe(E::Branch, rule.branch.map(|b| b.0))
            .or(Untouched::Run),
        CirculationCommand::MarkNotice { .. } | CirculationCommand::ResendNotice { .. } => {
            notice(output)
        }
        CirculationCommand::SetDueNotices { category, .. } => one(E::PatronCategory, category.0),
        CirculationCommand::ExpireHolds { .. } => passed_on(output),
        CirculationCommand::ItemFoundAgain(item) => one(E::Item, item.0),
        CirculationCommand::ChangeBranchGroup(change) => Touches::default()
            .ids(E::Branch, change.branches().iter().map(|branch| branch.0))
            .or(Untouched::Run),
        CirculationCommand::ChangeBranchDesk(_) => Touches::default()
            .maybe(E::Branch, desk_branch(output))
            .or(Untouched::Run),
        CirculationCommand::SetPullOrder(change) => Touches::default()
            .ids(E::Branch, change.order.iter().map(|branch| branch.0))
            .or(Untouched::Run),
        CirculationCommand::DesignateHolds { .. } => designated(output),
        CirculationCommand::Shipment(_) => shipped(output),
        CirculationCommand::CancelTransfer(_)
        | CirculationCommand::ResumeSuspendedHolds { .. }
        | CirculationCommand::FollowRequests { .. }
        | CirculationCommand::ChargeOverdues { .. }
        | CirculationCommand::MarkLongOverdue { .. }
        | CirculationCommand::ForgetReturnClaims { .. }
        | CirculationCommand::ReadTelegram { .. }
        | CirculationCommand::QueueOverdueNotices { .. }
        | CirculationCommand::QueueDueNotices { .. }
        | CirculationCommand::QueueExpiryNotices { .. }
        | CirculationCommand::QueueHoldReminders { .. }
        | CirculationCommand::MarkOverdueReport { .. }
        | CirculationCommand::MarkPassedOnReport { .. }
        | CirculationCommand::QueueAccountMessage { .. }
        | CirculationCommand::AutoRenew { .. } => Touched::Nothing(Untouched::Run),
        CirculationCommand::ChangeStatusName(_)
        | CirculationCommand::ChangePaymentMethod(_)
        | CirculationCommand::ChangeCancellationReason(_)
        | CirculationCommand::SetNoticeText { .. }
        | CirculationCommand::MigrateKohaNoticeTexts(_)
        | CirculationCommand::SetShortNoticeText { .. } => Touched::Nothing(Untouched::NoHistory),
    }
}

/// The patron and the Item of what was written about a loan.
fn patron_and_item(patron: PatronId, item: ItemId) -> Touched {
    Touches::default()
        .id(AuditEntity::Patron, patron.0)
        .id(AuditEntity::Item, item.0)
        .or(Untouched::Run)
}

/// The circulation rules, and the item policy a rule is about.
fn rules_of(policy: Option<PolicyId>) -> Touched {
    Touches::default()
        .id(AuditEntity::CirculationRules, RULES)
        .maybe(
            AuditEntity::CirculationPolicy,
            policy.map(|policy| policy.0),
        )
        .or(Untouched::Run)
}

/// A restriction placed or lifted is the patron's; the register of types has no History.
fn staff_restriction(command: &StaffRestrictionCommand) -> Touched {
    match command {
        StaffRestrictionCommand::Place(asked) => one(AuditEntity::Patron, asked.patron.0),
        StaffRestrictionCommand::Lift(lift) => one(AuditEntity::Patron, lift.patron.0),
        StaffRestrictionCommand::ChangeType(_) => Touched::Nothing(Untouched::NoHistory),
    }
}

#[cfg(test)]
mod tests;
