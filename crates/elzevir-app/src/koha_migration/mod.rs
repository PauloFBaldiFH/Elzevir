// SPDX-License-Identifier: GPL-3.0-or-later
//! The migration of branches, patron categories, patrons and their restrictions from a
//! whole Koha database dump (docs/specs/migration/koha-patrons.md). Koha's codes stay
//! at this edge: the writer keeps them in its edge tables, never in the core.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use elzevir_data::policy_choice::TextFormat;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::category_ages::{AgeRange, MAX_AGE};
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::guarantor::GuarantorView;
use elzevir_domain::language::Language;
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults, NumberKind};
use elzevir_domain::patron::{Enrolment, MAX_ENROLMENT_MONTHS, PatronCategoryId};
use elzevir_domain::self_renewal::{MAX_DAYS, MAX_QUESTIONS, MAX_TEXT, SelfRenewal};
use elzevir_domain::work_network::WorkNetwork;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::import::koha_sql::{self, DumpError};
use crate::patron_account::is_koha_hash;
use crate::patrons::{
    MAX_CARDNUMBER, PatronField, PatronFields, PatronRefusal, ReadingHistory, checked_patron,
};

mod accounts;
mod attributes;
mod baskets;
mod bookings;
mod branch_groups;
mod budgets;
mod calendar;
mod card_batches;
mod card_layouts;
mod cash;
mod circulation;
mod contents;
mod contents_html;
mod courses;
mod covers;
mod currencies;
mod desk_statuses;
mod desks;
mod differences;
mod discharges;
mod due_notices;
pub(crate) mod dump;
mod edi;
mod ended_holds;
mod guarantors;
mod harvest_servers;
mod history;
mod home_delivery;
mod interlibrary;
mod invoice_files;
mod invoices;
mod item_statuses;
mod kits;
mod label_batches;
mod label_layouts;
mod letters;
mod lists;
mod local_uses;
mod long_overdue;
mod loss_charges;
mod marks;
mod messages;
mod no_renewal;
mod notice_languages;
mod oai_sets;
mod online_collection;
mod opening_hours;
mod order_claims;
mod order_lines;
mod overdue_rules;
mod overlay_rules;
mod place_names;
pub(crate) mod policy_answers;
mod print_settings;
mod pull_order;
mod purchase_fields;
mod recalls;
mod registration;
mod rental_fees;
mod report_groups;
mod restrictions;
mod return_claims;
mod rotations;
mod rules;
mod sales;
mod search_filters;
mod serials;
mod shelf_pickup;
mod shelf_rules;
mod sign_in_providers;
mod sort_rules;
mod source_servers;
mod spelling;
mod staff;
mod suggesting;
mod suggestions;
mod tickets;
mod transfer_limits;
mod transfers;
mod uploads;
mod vendors;
mod volumes;

pub use accounts::{
    ACCOUNT_LINES_PER_COMMAND, AccountsRead, KohaAccount, KohaAccountBatch, KohaAccountLine,
    KohaAccountsMigrated, KohaOffset,
};

pub use attributes::{
    AttributesRead, KohaAttributeValue, KohaAttributesBatch, KohaAttributesMigrated, KohaFieldType,
    SETTINGS_NOT_KEPT, VALUES_PER_COMMAND, ValueLeftover,
};

pub use baskets::{
    BasketLeftOut, BasketsRead, KohaBasket, KohaBasketGroup, KohaBasketGroupRow, KohaBasketRow,
    KohaBasketsBatch,
};
pub use budgets::{
    BudgetLeftOut, BudgetsRead, FundLeftOut, KohaBudget, KohaBudgetRow, KohaBudgetsBatch, KohaFund,
    KohaFundRow,
};
pub use calendar::{
    HOLIDAYS_PER_COMMAND, HolidayLeftover, HolidayTable, KohaCalendarBatch, KohaCalendarMigrated,
    KohaHoliday, UNTITLED, holiday_name,
};
pub use online_collection::{
    KohaAgreement, KohaAgreementFile, KohaCounterFile, KohaOnline, KohaOnlineBatch, KohaOnlineLeft,
    KohaOnlineMigrated, KohaPackage, KohaPackageTitles, KohaPlatform, KohaRelation, KohaTitleTie,
    ONLINE_ROWS_PER_COMMAND,
};
pub use opening_hours::{HoursLeftover, KohaHours, hours_name};
pub use order_claims::{KohaOrderClaimRows, KohaOrderClaims, ORDER_CLAIMS_PER_COMMAND};
pub use order_lines::{
    KohaLinePrices, KohaOrderLine, KohaOrderLineRow, LineLeftOut, ORDER_LINES_PER_COMMAND,
    OrderLinesRead,
};

pub use cash::{
    CASH_UPS_PER_COMMAND, KohaCash, KohaCashMigrated, KohaCashPlace, KohaCashRegister, KohaCashUp,
};
pub use circulation::{
    CIRCULATION_PER_COMMAND, CirculationLeftover, KohaCirculationBatch, KohaCirculationMigrated,
    KohaHold, KohaHoldGroup, KohaHoldState, KohaItem, KohaLoan,
};
pub use edi::{
    EdiAccountLeft, KohaEdi, KohaEdiBatch, KohaEdiConnection, KohaEdiFile, KohaEdiFilesMigrated,
    KohaEdiMigrated, KohaMessageStands, KohaOrderRule, KohaOwnCode, MESSAGES_PER_COMMAND,
};
pub use home_delivery::{
    AT_HOME_PER_COMMAND, KohaHomeBatch, KohaHomeDelivery, KohaHomeHelper, KohaHomeMigrated,
    KohaHomePatron, KohaHomeVisit,
};
pub use rotations::{
    KohaItemLimit, KohaRotatingItem, KohaRotation, KohaRotations, KohaRotationsBatch,
    KohaRotationsMigrated, KohaStage, ROTATING_PER_COMMAND,
};
pub use sales::{
    KohaArticle, KohaSale, KohaSales, KohaSalesBatch, KohaSalesMigrated, KohaSoldItem,
    SALES_PER_COMMAND,
};

pub use bookings::{KohaBooking, KohaBookingEnd, KohaBookings};
pub use branch_groups::KohaBranchGroup;
pub use card_batches::{
    CardBatchesRead, KohaCardBatch, KohaCardBatchOutcome, KohaCardBatchWritten,
};
pub use card_layouts::{
    CardImageLeftOut, CardLayoutLeftOut, CardLayoutLeftOutRow, CardLayoutsRead, ImageLeftOut,
    ImageLeftOutRow, ImagesRead, KohaCardDesign, KohaCardLayoutRow, KohaImage, KohaImageRow,
};
pub use contents::{
    ContentLeftover, ContentsRead, KohaContent, KohaContentRow, KohaContentText, KohaContentsBatch,
    KohaContentsMigrated, KohaRestrictedPage, KohaTranslation, NO_RESULTS, RESTRICTED_PAGE,
    UNTITLED_CHARS, no_results_block, restricted_page,
};
pub use contents_html::{HtmlDropped, KohaHtml, MAX_HTML_DEPTH, html_to_markdown};
pub use courses::{KohaCourse, KohaCourseEntry, KohaCourseItem, KohaCourseMigrated, KohaCourses};
pub use covers::{
    CoverLeftover, CoversRead, KohaCover, KohaCoverRow, KohaCoversBatch, KohaCoversMigrated,
    KohaCoversShown,
};
pub use currencies::{
    CurrenciesRead, CurrencyLeftover, KohaCurrenciesBatch, KohaCurrenciesMigrated, KohaCurrency,
    KohaCurrencyRow,
};
pub use desk_statuses::KohaDeskStatus;
pub use desks::KohaDesk;
pub use differences::{Differences, SummedType};
pub use discharges::KohaDischarge;
pub use due_notices::DueNoticesRead;
use dump::{KohaTables, Row, Table};
pub use dump::{LEFT_OUT_COLUMNS, MAX_KOHA_ROWS};
pub use ended_holds::{KohaEndedHold, KohaHoldEnd};
pub use guarantors::{
    GuarantorsRead, KohaGuarantee, KohaGuarantorsBatch, KohaGuarantorsMigrated, KohaLink,
    KohaOutsideGuarantor, LINKS_PER_COMMAND, LinkLeftover,
};
pub use harvest_servers::HarvestServersRead;
pub use history::{KohaHistoryBatch, KohaHistoryMigrated, KohaReturnedLoan, RETURNED_PER_COMMAND};
pub use interlibrary::{
    KohaAsker, KohaCopy, KohaInterlibrary, KohaInterlibraryBatch, KohaRequest, KohaRequestBatch,
    KohaRequestComment, KohaRequestsMigrated, KohaTerms, REQUESTS_PER_COMMAND,
};
pub use invoice_files::{KohaInvoiceFile, KohaInvoiceFiles};
pub use invoices::{
    InvoiceLeftOut, InvoicesRead, KohaAdjustmentRow, KohaInvoice, KohaInvoiceAdjustment,
    KohaInvoiceRow, KohaInvoiceRows, KohaInvoicesBatch, KohaReceipt, KohaReceiptRow,
    RECEIPTS_PER_COMMAND, ReceiptsRead,
};
pub use item_statuses::{
    KohaStatusDates, KohaStatusName, KohaStatusesBatch, KohaStatusesMigrated,
    STATUS_DATES_PER_COMMAND, numbered_label,
};
pub use kits::{KohaKitItem, KohaKits};
pub use label_batches::{KohaBatchOutcome, KohaBatchWritten, KohaLabelBatch, LabelBatchesRead};
pub use label_layouts::{
    KohaDesign, KohaLayoutRow, KohaSplitSources, LayoutLeftOut, LayoutLeftOutRow, LayoutsRead,
    SplitRead, koha_token_part, routine_split,
};
pub(crate) use letters::is_read as reads_letters_of;
pub use letters::{BranchLetter, KohaLetter, LetterLeftOut, LettersPlan, notice_of};
pub use lists::{
    KohaList, KohaListBrought, KohaListEntry, KohaListOwner, KohaListShare, KohaListWritten,
    ListsRead,
};
pub use local_uses::KohaLocalUse;
pub use loss_charges::KohaLossCharge;
pub use marks::PatronMark;
pub use messages::KohaMessage;
pub use no_renewal::{KohaNoRenewal, KohaNoRenewalField};
pub use oai_sets::{KohaOaiSet, KohaSetRule, OaiSetLeftover, OaiSetsPlan};
pub use overdue_rules::{KohaOverdueRule, OverdueLeftover, OverdueRulesRead};
pub(crate) use overlay_rules::comes as overlay_rule_comes;
pub use policy_answers::KohaPolicyAnswer;
pub use print_settings::{
    KohaAdjustment, KohaPrintBatch, KohaProfileRow, KohaSheet, KohaTemplateRow, KohaUnit, LeftOut,
    LeftOutRow, PrintSettingsRead, profile_column, template_column,
};
pub use purchase_fields::{KohaPurchaseField, koha_field_place};
pub use recalls::{KohaRecall, KohaRecalls};
pub use rental_fees::KohaRentalCalendar;
use restrictions::RestrictionTypes;
pub use return_claims::KohaClaim;
pub use rules::{
    KohaRule, KohaRulesBatch, KohaRulesMigrated, RuleLeftover, checked as checked_rule,
};
pub use search_filters::{
    KohaSearchFilter, PlannedSearch, SearchFilterLeftover, SearchFiltersPlan,
};
pub use serials::issues::{
    IssueLeftOut, IssuesRead, KohaHistoryExtras, KohaHistoryRow, KohaIssue, KohaIssues,
    KohaSerialItemRow, KohaSerialRow,
};
pub use serials::subscriptions::{
    KohaAlert, KohaAlertRow, KohaHistoryCells, KohaRouting, KohaRoutingPlace, KohaRoutingRow,
    KohaSubscription, KohaSubscriptionRow, SubscriptionLeftOut, SubscriptionsRead, routing_order,
};
pub use serials::{
    FrequencyTarget, KohaFrequency, KohaFrequencyRow, KohaPattern, KohaPatternRow,
    KohaSerialsBatch, KohaSerialsMigrated, NamedRow, PatternTarget, SerialsRead,
};
pub use shelf_rules::{
    KohaItemPassing, KohaItemTaken, KohaPlaceGiven, KohaPlaceHad, KohaShelfRule,
};
pub use sign_in_providers::{ProviderLeftOut, ProviderNote, SignInProvidersRead};
pub use sort_rules::{KohaSortRule, KohaTest};
pub use source_servers::{
    KohaServer, ServerLeftOut, ServerNote, SourceServersRead, koha_server, koha_servers,
};
pub use staff::{KohaStaff, KohaStaffBatch, KohaStaffMigrated, StaffLeftover, koha_permissions};
pub use suggestions::{
    KohaMark, KohaSuggestion, KohaSuggestionCost, KohaSuggestionRow, KohaSuggestionsBatch,
    KohaSuggestionsMigrated, SuggestionLeftover, SuggestionsRead,
};
pub use tickets::{KohaTicket, KohaTickets, KohaTicketsMigrated};
pub use transfer_limits::{KohaTransferLimit, TransferLimitsLeft};
pub use transfers::{KohaTransfer, TransferLeftover};
pub use uploads::{
    KohaUpload, PlannedDeposit, PlannedUpload, UploadLeftover, UploadsPlan, media_type,
    upload_addresses, upload_hash, without_addresses,
};
pub use vendors::{
    ContractsRead, KohaAliasRow, KohaContactRow, KohaContract, KohaContractRow, KohaPurchasingRow,
    KohaVendor, KohaVendorExtras, KohaVendorRow, KohaVendorsBatch, PurchasingRead, VendorsRead,
};
pub use volumes::{KohaItemVolume, KohaVolumes, KohaVolumesBrought};

/// Most patrons in one write command (item 16).
pub const PATRONS_PER_COMMAND: usize = 500;

/// Months given to a category without a valid period (item 6).
const DEFAULT_MONTHS: u16 = 12;

/// A Koha branch (`branches`), by its code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBranch {
    /// `branchcode`.
    pub code: String,
    /// `branchname`, or the code when empty.
    pub name: String,
    /// The address lines, joined.
    pub address: Option<String>,
    /// `branchphone`.
    pub phone: Option<String>,
    /// `branchemail`.
    pub email: Option<String>,
    /// `branchillemail`, when it is one address.
    #[serde(default)]
    pub requests_email: Option<String>,
    /// `branchurl`.
    pub url: Option<String>,
    /// `branchip`, written as the Elzevir writes a network; none when it cannot be read as
    /// addresses.
    #[serde(default)]
    pub network: Option<String>,
    /// Listed in `PatronSelfRegistrationLibraryList`, while Koha took registrations.
    #[serde(default)]
    pub registration_offered: bool,
    /// `public`: whether the OPAC shows it; none in a Koha that does not say.
    pub public: Option<bool>,
    /// `pickup_location`: whether holds are picked up there; none in a Koha that does not say.
    #[serde(default)]
    pub pickup: Option<bool>,
}

/// A Koha patron category (`categories`), by its code.
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per Koha column, each read on its own"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCategory {
    /// `categorycode`.
    pub code: String,
    /// `description`, or the code when empty.
    pub name: String,
    /// The period of enrolment.
    pub enrolment: Enrolment,
    /// The notices before and on the due date its new patrons start from
    /// (due-notices.md, item 16).
    pub due_notices: DueNotices,
    /// Its guarantee rules and limits (guarantors.md, item 15); left out of the record
    /// when they are the default.
    #[serde(default, skip_serializing_if = "KohaGuarantee::is_default")]
    pub guarantee: KohaGuarantee,
    /// `enforce_expiry_notice`: every patron is told that the enrolment is about to end
    /// (expiry-notices.md, item 9); left out of the record when off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expiry_notice: bool,
    /// How its patrons renew their own enrolment (self-renewal.md, item 12); left out of the
    /// record when Koha does not offer it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_renewal: Option<SelfRenewal>,
    /// `dateofbirthrequired` and `upperagelimit`, when Koha has one of them and they are in
    /// order (docs/specs/circulation/category-ages.md, item 22).
    pub ages: Option<AgeRange>,
    /// Its patrons' overdue Items are never declared lost by the periodic run (account.md,
    /// item 25a); left out of the record when they are, as in a new Koha.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub long_overdue_spared: bool,
    /// Its patrons may pick a hold up where the title is on the shelf (holds.md, item 4.10);
    /// left out of the record when not, as in a new Koha.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shelf_pickup_allowed: bool,
    /// `noissuescharge`: the debt above which its patrons do not borrow, in place of the
    /// library's limit (docs/specs/operations/policy-choices.md, item 113); left out of the
    /// record when Koha has none, or zero, which leaves the preference to decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout_debt_limit: Option<Money>,
    /// `PatronSelfRegistrationDefaultCategory`, while Koha took registrations.
    #[serde(default)]
    pub registration_waits: bool,
    /// Listed in `suggestionPatronCategoryExceptions`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suggestions_refused: bool,
}

/// What restricted a migrated patron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaRestrictionKind {
    /// A late return.
    Suspension,
    /// An overdue notice.
    Overdues,
    /// A notice that did not reach the patron.
    FailedNotice,
    /// The staff, or a Koha process Elzevir has no rule for (item 14).
    Manual {
        /// The name of its type, when it had one other than Koha's `MANUAL`.
        type_name: Option<String>,
        /// Koha's comment, which the staff and the patron read.
        comment: Option<String>,
    },
    /// A mark of the patron's record that stopped every loan ([`KohaPlan::word_marks`]).
    Marked(PatronMark),
}

/// A restriction of a migrated patron: one of each rule, and every one the staff placed
/// (items 14 and 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRestriction {
    /// Its kind.
    pub kind: KohaRestrictionKind,
    /// Its last day; `None` until the staff lift it.
    pub expires: Option<Date>,
    /// When the earliest Koha restriction it joins was created, in the library's zone.
    pub created_at: String,
    /// Whether it is Koha's `DISCHARGE`, which the last statement of the patron placed
    /// (docs/specs/circulation/discharge.md, item 25a).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discharge: bool,
}

/// A Koha patron, ready for the writer: every field already follows the Elzevir's rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPatron {
    /// `borrowernumber`, kept at the edge for the migration of loans.
    pub borrowernumber: u64,
    /// `branchcode`.
    pub branch: String,
    /// `categorycode`.
    pub category: String,
    /// Library card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: Option<String>,
    /// The name the person uses, when Koha has another than the first name (patrons.md, item 74).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_name: Option<String>,
    /// Date of birth.
    pub date_of_birth: Option<Date>,
    /// E-mail address.
    pub email: Option<String>,
    /// `emailpro`, the second address (patrons.md, item 81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_email: Option<String>,
    /// Phone number.
    pub phone: Option<String>,
    /// `smsalertnumber`, completed with the library's country and area code; one that
    /// makes no number does not come (message-preferences.md, item 14).
    pub mobile_number: Option<MobileNumber>,
    /// Postal address.
    pub address: Option<String>,
    /// Day of enrolment.
    pub enrolled: Date,
    /// Last day of the enrolment; `None` takes it from the category.
    pub expires: Option<Date>,
    /// Note only the staff sees.
    pub staff_note: Option<String>,
    /// Whether the reading history is kept.
    pub reading_history: ReadingHistory,
    /// The restrictions still holding.
    pub restrictions: Vec<KohaRestriction>,
    /// What the staff wrote about and to the patron (patron-messages.md, item 8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<KohaMessage>,
    /// The statements that they owed nothing, and the request for one, in Koha's order
    /// (discharge.md, item 25).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discharges: Vec<KohaDischarge>,
    /// The answer to the privacy policy (privacy-policy-consent.md, item 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_answer: Option<KohaPolicyAnswer>,
    /// The notices before and on the due date, in place of the category's
    /// (due-notices.md, item 16).
    pub due_notices: DueNotices,
    /// Koha's bcrypt hash of the OPAC password, kept until the patron signs in (item 12).
    pub password_hash: Option<String>,
    /// Whether the staff set that password and the patron has not changed it (item 12b).
    #[serde(default)]
    pub password_set_by_staff: bool,
    /// `autorenew_checkouts`: whether the loans are renewed automatically
    /// (automatic-renewal.md, item 18).
    pub auto_renew: bool,
    /// `lang`, while `TranslateNotices` was on: the language of the messages the patron
    /// chose (docs/specs/opac/language.md, item 26).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_language: Option<Language>,
    /// The day of `lastseen`, the last one Koha saw the patron active (lgpd.md, item 65).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active: Option<Date>,
    /// What the patron lets their guarantors see (guarantors.md, item 15).
    #[serde(default, skip_serializing_if = "is_default_view")]
    pub guarantor_view: GuarantorView,
    /// The guarantor outside the library, when the category has guarantors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside_guarantor: Option<KohaOutsideGuarantor>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` passes a reference"
)]
fn is_default_view(view: &GuarantorView) -> bool {
    *view == GuarantorView::default()
}

impl KohaPatron {
    /// The patron's fields, at the branch and category the writer found for the codes.
    #[must_use]
    pub fn fields(&self, branch: BranchId, category: PatronCategoryId) -> PatronFields {
        PatronFields {
            cardnumber: self.cardnumber.clone(),
            surname: self.surname.clone(),
            first_name: self.first_name.clone(),
            preferred_name: self.preferred_name.clone(),
            external_id: None,
            cpf: None,
            date_of_birth: self.date_of_birth,
            email: self.email.clone(),
            second_email: self.second_email.clone(),
            phone: self.phone.clone(),
            mobile_number: self.mobile_number.clone(),
            address: self.address.clone(),
            branch,
            category,
            enrolled: self.enrolled,
            expires: self.expires,
            staff_note: self.staff_note.clone(),
            reading_history: self.reading_history,
            extra: Vec::new(),
        }
    }

    fn clear(&mut self, field: PatronField) -> bool {
        match field {
            PatronField::FirstName => self.first_name = None,
            PatronField::PreferredName => self.preferred_name = None,
            PatronField::DateOfBirth => self.date_of_birth = None,
            PatronField::Email => self.email = None,
            PatronField::SecondEmail => self.second_email = None,
            PatronField::Phone => self.phone = None,
            PatronField::MobileNumber => self.mobile_number = None,
            PatronField::Address => self.address = None,
            PatronField::Expires => self.expires = None,
            PatronField::StaffNote => self.staff_note = None,
            PatronField::Cardnumber
            | PatronField::Surname
            | PatronField::Cpf
            | PatronField::ExternalId => return false,
        }
        true
    }
}

/// One write: the branches and categories (on the first) and a share of the patrons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBatch {
    /// Branches to create or update.
    pub branches: Vec<KohaBranch>,
    /// Categories to link or create.
    pub categories: Vec<KohaCategory>,
    /// The restriction types the library made, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restriction_types: Vec<String>,
    /// The methods payments are received in, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub payment_methods: Vec<String>,
    /// Those of them that are cash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cash_methods: Vec<String>,
    /// Patrons to add.
    pub patrons: Vec<KohaPatron>,
}

/// What one write did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaMigrated {
    /// Branches created.
    pub branches_created: usize,
    /// Branches that had the code and took Koha's data.
    pub branches_updated: usize,
    /// Categories created.
    pub categories_created: usize,
    /// Categories found by name.
    pub categories_linked: usize,
    /// Patrons added.
    pub patrons_added: usize,
    /// Patrons a former run already added.
    pub already_migrated: usize,
    /// Restrictions added.
    pub restrictions: usize,
    /// Messages about and to the patrons added.
    pub messages: usize,
    /// Statements that a patron owed nothing, and requests for one.
    pub discharges: usize,
    /// Restriction types added to the register; one it already had is not counted.
    pub restriction_types: usize,
    /// Answers to the privacy policy added.
    pub policy_answers: usize,
    /// Payment methods added to the register; one it already had is not counted.
    pub payment_methods: usize,
    /// OPAC passwords brought, also to patrons a former run added without one.
    pub passwords: usize,
    /// Patrons left out because another patron has the card number.
    pub cardnumber_taken: Vec<u64>,
}

impl KohaMigrated {
    /// Adds what another write did.
    pub fn add(&mut self, other: Self) {
        self.branches_created += other.branches_created;
        self.branches_updated += other.branches_updated;
        self.categories_created += other.categories_created;
        self.categories_linked += other.categories_linked;
        self.patrons_added += other.patrons_added;
        self.already_migrated += other.already_migrated;
        self.restrictions += other.restrictions;
        self.messages += other.messages;
        self.discharges += other.discharges;
        self.restriction_types += other.restriction_types;
        self.policy_answers += other.policy_answers;
        self.payment_methods += other.payment_methods;
        self.passwords += other.passwords;
        self.cardnumber_taken.extend(other.cardnumber_taken);
    }
}

/// Why a Koha patron does not come (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Leftover {
    /// No `borrowernumber`, or not a positive number.
    NoNumber,
    /// No card number, or one longer than the Elzevir keeps.
    Cardnumber,
    /// Neither surname nor first name, or a name longer than the Elzevir keeps.
    Name,
    /// A `branchcode` the dump's `branches` lacks.
    UnknownBranch,
    /// A `categorycode` the dump's `categories` lacks.
    UnknownCategory,
}

/// Koha's `smsalertnumber`, by how each came (message-preferences.md, item 14).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MobileNumbersRead {
    /// Already complete.
    pub complete: usize,
    /// Completed or corrected.
    pub corrected: usize,
    /// Brazilian landlines, kept.
    pub landlines: usize,
    /// No number could be made of them: not brought.
    pub invalid: usize,
}

impl MobileNumbersRead {
    /// The number `raw` makes with `defaults`, counted.
    fn read(&mut self, raw: &str, defaults: &NumberDefaults) -> Option<MobileNumber> {
        let Ok((number, kind)) = MobileNumber::read(raw, defaults) else {
            self.invalid += 1;
            return None;
        };
        *match kind {
            NumberKind::Complete => &mut self.complete,
            NumberKind::Corrected => &mut self.corrected,
            NumberKind::Landline => &mut self.landlines,
        } += 1;
        Some(number)
    }
}

/// What the migration reads and changes, before the writes (item 17).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaPlan {
    /// The branches.
    pub branches: Vec<KohaBranch>,
    /// The categories.
    pub categories: Vec<KohaCategory>,
    /// The patrons that come.
    pub patrons: Vec<KohaPatron>,
    /// Patrons that do not come, by `borrowernumber` (0 when it had none).
    pub left: Vec<(u64, Leftover)>,
    /// For each field, how many patrons had it emptied for breaking a rule.
    pub cleared: BTreeMap<PatronFieldName, usize>,
    /// Categories given the default period.
    pub default_periods: usize,
    /// Patrons with staff permissions in Koha.
    pub staff: usize,
    /// The staff accounts and their profiles (staff-profiles.md, items 16 to 20).
    pub staff_accounts: KohaStaffBatch,
    /// Koha staff left out, by why.
    pub staff_left: BTreeMap<StaffLeftover, usize>,
    /// Restrictions that already ended, not brought.
    pub ended_restrictions: usize,
    /// Messages not brought: without a text, a type or a day, or of a patron that does not
    /// come.
    pub messages_left: usize,
    /// Rows of `discharges` not brought: with no moment, of a patron that does not come, or a
    /// request beside another one or on a closed record (discharge.md, item 25).
    pub discharges_left: usize,
    /// The restriction types the library made (item 14a).
    pub restriction_types: Vec<String>,
    /// The payment methods, the `PAYMENT_TYPE` authorised values (koha-circulation.md,
    /// item 10a).
    pub payment_methods: Vec<String>,
    /// Those Koha treats as cash.
    pub cash_methods: Vec<String>,
    /// The types of credit Koha numbered (`account_credit_types.credit_number_enabled`);
    /// `None` when the dump does not say.
    pub numbered_credits: Option<Vec<elzevir_domain::account::CreditType>>,
    /// The types of debt Koha lent in spite of (`account_debit_types.restricts_checkouts`
    /// off), among those this version knows (account.md, item 8a).
    pub debts_not_counted: Vec<elzevir_domain::account::DebitType>,
    /// What Koha's overlay rules say of an import (record-matching.md, item 25); `None` when
    /// the dump has no table of them.
    pub overlay_rules: Option<elzevir_domain::overlay::OverlayRules>,
    /// The cash registers and their cash-ups (cash-register.md, items 44 and 45).
    pub cash: KohaCash,
    /// The rotations of Items among branches, and the limits of Items by branch
    /// (rotation.md, items 25 and 26).
    pub rotations: KohaRotations,
    /// Who gets books at home (home-delivery.md, items 18 to 20).
    pub home_delivery: KohaHomeDelivery,
    /// The accounts of EDIFACT with vendors (edifact.md, items 100 to 106).
    pub edi: KohaEdi,
    /// What the point of sale sold, and what it has to sell (sales.md, items 23 to 25).
    pub sales: KohaSales,
    /// The interlibrary loans (interlibrary-loan.md, items 85 to 92).
    pub interlibrary: KohaInterlibrary,
    /// The electronic resources (electronic-resources.md, section 11).
    pub online: KohaOnline,
    /// The course reserves (course-reserves.md, items 28 to 30).
    pub courses: KohaCourses,
    /// Comments of restrictions longer than a reason may be, cut.
    pub cut_comments: usize,
    /// Passwords in a format older than bcrypt, not brought.
    pub old_passwords: usize,
    /// Patrons whose account Koha had locked: they come without the password (koha-patrons.md,
    /// item 12c).
    pub locked_patrons: usize,
    /// How many of them come with each mark that stopped their loans.
    pub marked: BTreeMap<PatronMark, usize>,
    /// The patrons' `smsalertnumber`, by how they came (message-preferences.md, item 14).
    pub mobile_numbers: MobileNumbersRead,
    /// For each column of `borrowers` not kept, how many patrons had it filled.
    pub left_out: Vec<(&'static str, usize)>,
    /// The current loans.
    pub loans: Vec<KohaLoan>,
    /// The current holds, each Instance's queue in Koha's order.
    pub holds: Vec<KohaHold>,
    /// The groups of holds that any one of them meets.
    pub hold_groups: Vec<KohaHoldGroup>,
    /// Loans the dump does not describe well enough, by `issue_id`.
    pub loans_left: Vec<(u64, CirculationLeftover)>,
    /// Holds the dump does not describe well enough, by `reserve_id`.
    pub holds_left: Vec<(u64, CirculationLeftover)>,
    /// Suspended holds, which come suspended.
    pub suspended_holds: usize,
    /// Holds whose patrons asked to cancel them, which come with the request.
    pub holds_with_cancellation_request: usize,
    /// Requests to cancel a hold that already had an earlier one, which stay behind.
    pub repeated_cancellation_requests: usize,
    /// Queued holds with an end date, which comes without it.
    pub holds_with_end: usize,
    /// The patrons' accounts, by `borrowernumber`.
    pub accounts: Vec<KohaAccount>,
    /// What reading the accounts left out or changed.
    pub accounts_read: AccountsRead,
    /// The returned loans, oldest first.
    pub returned: Vec<KohaReturnedLoan>,
    /// Returned loans the dump does not describe well enough, by `issue_id`.
    pub returned_left: Vec<(u64, CirculationLeftover)>,
    /// The ended holds, by `reserve_id` (koha-circulation.md, item 18).
    pub ended_holds: Vec<KohaEndedHold>,
    /// Ended holds the dump does not describe well enough, by `reserve_id`.
    pub ended_holds_left: Vec<(u64, CirculationLeftover)>,
    /// The recalls (koha-circulation.md, items 24 to 29).
    pub recalls: KohaRecalls,
    /// The bookings and what may be booked (items 30 to 34).
    pub bookings: KohaBookings,
    /// The Items kept in others (items 35 to 37).
    pub kits: KohaKits,
    /// The groups of Items (volume-holds.md, item 16).
    pub volumes: KohaVolumes,
    /// The names of the `HOLD_CANCELLATION` values (item 20).
    pub cancellation_reasons: Vec<String>,
    /// `HOLD_CANCELLATION` values left out: a name repeated or too long.
    pub cancellation_reasons_left: usize,
    /// The in-house uses, by Item, branch and moment (koha-circulation.md, item 22).
    pub local_uses: Vec<KohaLocalUse>,
    /// `localuse` rows without an Item, branch or moment.
    pub local_uses_left: usize,
    /// Uses the Items count (`items.localuse`) beyond their rows, which do not come.
    pub local_uses_undated: u64,
    /// Circulation rules that come, by `id` (troca-do-koha.md, item 7a).
    pub rules: Vec<KohaRule>,
    /// Circulation rules left out, by `id`.
    pub rules_left: Vec<(u64, RuleLeftover)>,
    /// Fees without a circulation rule id that cannot be represented in cents.
    pub oversized_fees: Vec<KohaRule>,
    /// The fine values of a library that charges no fines, by `id` (koha-cutover.md, item
    /// 7c).
    pub fines_off: Vec<KohaRule>,
    /// The rules that take the place of a preference, for any scope and without an `id`.
    pub rules_of_preferences: Vec<KohaRule>,
    /// The rules made of the enrolment fees of the categories, without an `id` (item 7f).
    pub rules_of_categories: Vec<KohaRule>,
    /// The rules made of the fees of the item types, without an `id` (item 7e).
    pub rules_of_item_types: Vec<KohaRule>,
    /// Whether the fees by day or by hour of the item types count the closed days.
    pub rental_calendar: KohaRentalCalendar,
    /// The overdue notice rules that come, by `overduerules_id` (koha-cutover.md, item 7d).
    pub overdue_rules: Vec<KohaOverdueRule>,
    /// What reading the overdue notice rules left out or changed.
    pub overdue_read: OverdueRulesRead,
    /// The codes written in another way than their table writes them, but for those of the
    /// Items, which the catalog counts (koha-cutover.md, item 4a).
    pub respelled: crate::koha_spelling::Respelled,
    /// What the Elzevir does not do as Koha did, with how many (koha-cutover.md, item 11c).
    pub differences: Differences,
    /// The library's day the dump was read on, whose overdue notices are Koha's.
    pub read_on: Option<Date>,
    /// Calendar entries that come, weekly and annual first (troca-do-koha.md, item 7b).
    pub holidays: Vec<KohaHoliday>,
    /// Calendar rows left out, by table and `id`.
    pub holidays_left: Vec<(HolidayTable, u64, HolidayLeftover)>,
    /// The opening hours that come, by branch and weekday (koha-cutover.md, item 7b.1).
    pub hours: Vec<KohaHours>,
    /// The weekdays whose opening hours are left out, by name.
    pub hours_left: Vec<(String, HoursLeftover)>,
    /// The patron attribute types (patron-attributes.md, item 16).
    pub attribute_types: Vec<KohaFieldType>,
    /// The `code` of the type the library named as the external identifier
    /// ([`KohaPlan::choose_external_id`]).
    pub external_id_type: Option<String>,
    /// The values the patrons hold.
    pub attribute_values: Vec<KohaAttributeValue>,
    /// What reading the attributes left out or changed.
    pub attributes_read: AttributesRead,
    /// The active currency, cut to the three letters SIP2 sends in `BH`
    /// (patron-attributes.md, item 20).
    pub sip2_currency: Option<String>,
    /// What reading the notices before and on the due date left out (due-notices.md,
    /// item 16).
    pub due_notices_read: DueNoticesRead,
    /// Loans whose `auto_renew_error` the Elzevir does not have, which come without a
    /// result (automatic-renewal.md, item 19).
    pub auto_renew_results_left: usize,
    /// The names of the status numbers (lost-items.md, item 17).
    pub status_names: Vec<KohaStatusName>,
    /// The names of the shelving locations and collections (koha-cutover.md, item 8a).
    pub place_names: Vec<crate::codes::NamedCode>,
    /// Locations and collections without a name, or with a code or name too long.
    pub place_names_left: usize,
    /// Authorised values of the status categories left out: outside 1 to 99, or unnamed.
    pub status_names_left: usize,
    /// When the Items took their statuses.
    pub status_dates: Vec<KohaStatusDates>,
    /// The branch transfer limits (transfers.md, item 14).
    pub transfer_limits: Vec<KohaTransferLimit>,
    /// The groups of branches (branch-groups.md, item 19).
    pub branch_groups: Vec<KohaBranchGroup>,
    /// Groups with no branch, which do not come.
    pub branch_groups_empty: usize,
    /// Groups under another one that say nothing of their own, which do not come.
    pub branch_groups_levels: usize,
    /// The desks inside the branches (branch-desks.md, item 16).
    pub desks: Vec<KohaDesk>,
    /// Desks with no name, which do not come.
    pub desks_left: usize,
    /// Desks of a Koha with `UseCirculationDesks` off, which do not come.
    pub desks_off: usize,
    /// What the item types say of their lost items (lost-items.md, item 4a).
    pub loss_charges: Vec<KohaLossCharge>,
    /// The status an item gets at the desk (lost-items.md, item 2a).
    pub desk_statuses: Vec<KohaDeskStatus>,
    /// What an item has when its loan is not renewed (renewal.md, item 9b).
    pub no_renewals: Vec<KohaNoRenewal>,
    /// Lines of that list for a column not known here, or that could not be read.
    pub no_renewals_left: usize,
    /// Where an item is kept once it passes the desk (lost-items.md, item 2b).
    pub shelf_rules: Vec<KohaShelfRule>,
    /// Lines of those rules that could not be read or that move nothing.
    pub shelf_rules_left: usize,
    /// The bins of the sorters (sip2.md, item 52).
    pub sort_rules: Vec<KohaSortRule>,
    /// Lines of those rules that could not be read or ask for what is not known here.
    pub sort_rules_left: usize,
    /// The items in a location they only pass through.
    pub items_in_passing: Vec<KohaItemPassing>,
    /// The items somebody took to another location (temporary-places.md, section 4).
    pub items_taken: Vec<KohaItemTaken>,
    /// The statuses below zero whose items fill no hold (holds.md, item 13).
    pub statuses_without_holds: Vec<i64>,
    /// The statuses whose items are read at the library (search-and-record.md, item 4a).
    pub statuses_read_here: Vec<i64>,
    /// Lines of those rules that could not be read or that change nothing.
    pub desk_statuses_left: usize,
    /// Item types with a default replacement cost that Koha does not use.
    pub replacement_costs_off: usize,
    /// The branches that Koha asks for the copy of a hold, by code and in their order.
    pub pull_order: Vec<String>,
    /// Limit rows left out, by why.
    pub transfer_limits_left: BTreeMap<TransferLimitsLeft, usize>,
    /// The open transfers that come, one per Item (transfers.md, item 17).
    pub transfers: Vec<KohaTransfer>,
    /// Open transfers left out, by `branchtransfer_id`.
    pub transfers_left: Vec<(u64, TransferLeftover)>,
    /// The open return claims that come (return-claims.md, item 30).
    pub claims: Vec<KohaClaim>,
    /// Open return claims left out, by `return_claims.id`.
    pub claims_left: Vec<(u64, CirculationLeftover)>,
    /// Notes of claims longer than Elzevir keeps, cut.
    pub claim_notes_cut: usize,
    /// Koha's list of relationships (guarantors.md, item 15).
    pub relationships: Vec<String>,
    /// The links of guarantees to guarantors that come.
    pub links: Vec<KohaLink>,
    /// What reading the guarantors left out.
    pub guarantors_read: GuarantorsRead,
    /// The news, pages and HTML blocks, with their HTML (news-and-pages.md, item 20).
    pub contents: Vec<KohaContentRow>,
    /// The local covers, with their images (covers.md, item 14).
    pub covers: Vec<KohaCoverRow>,
    /// Whether Koha showed its local covers (covers.md, item 17).
    pub covers_shown: KohaCoversShown,
    /// The serial frequencies (frequencies-and-patterns.md, item 21).
    pub serial_frequencies: Vec<KohaFrequencyRow>,
    /// The numbering patterns (frequencies-and-patterns.md, item 21).
    pub serial_patterns: Vec<KohaPatternRow>,
    /// The serial subscriptions (subscriptions.md, item 25).
    pub subscriptions: Vec<KohaSubscriptionRow>,
    /// The patrons' new-issue alert requests (history-and-alerts.md, item 30).
    pub serial_alerts: Vec<KohaAlertRow>,
    /// The patrons of the routing lists (docs/specs/serials/routing-lists.md, item 20).
    pub routing_lists: Vec<KohaRoutingRow>,
    /// The issues of the subscriptions (receiving.md, item 24).
    pub serials: Vec<KohaSerialRow>,
    /// The links of Items to issues (receiving.md, item 24.3).
    pub serial_items: Vec<KohaSerialItemRow>,
    /// The received and missing lists (receiving.md, item 24.4).
    pub subscription_histories: Vec<KohaHistoryRow>,
    /// The purchase suggestions, by `suggestionid` (suggestions.md, item 29).
    pub suggestions: Vec<KohaSuggestionRow>,
    /// The catalog concerns (record-reports.md, item 19).
    pub tickets: KohaTickets,
    /// The rows of `currency` (budgets.md, item 7).
    pub currencies: Vec<KohaCurrencyRow>,
    /// The rows of `aqbudgetperiods`, by Koha number (budgets.md, item 22).
    pub budgets: Vec<KohaBudgetRow>,
    /// The rows of `aqbudgets`, by Koha number.
    pub funds: Vec<KohaFundRow>,
    /// The rows of `aqbudgets_planning`, only counted.
    pub fund_planning: usize,
    /// The rows of `aqbooksellers`, by Koha number (vendors.md, item 13).
    pub vendors: Vec<KohaVendorRow>,
    /// The rows of `aqcontacts`, by Koha number.
    pub vendor_contacts: Vec<KohaContactRow>,
    /// The rows of `aqbasket`, by Koha number (orders.md, item 27).
    pub baskets: Vec<KohaBasketRow>,
    /// The rows of `aqbasketgroups`, by Koha number.
    pub basket_groups: Vec<KohaBasketGroupRow>,
    /// The rows of `aqorders` with their Items and transfers, by Koha number.
    pub order_lines: Vec<KohaOrderLineRow>,
    /// The rows of `aqorders_claims`, by line (late-orders.md, item 15).
    pub order_claims: KohaOrderClaimRows,
    /// The vendors' aliases and the authorised values they name (vendors.md, item 25).
    pub vendor_extras: KohaVendorExtras,
    /// The rows of `aqinvoices` and `aqinvoice_adjustments` (receiving.md, item 21).
    pub invoices: KohaInvoiceRows,
    /// The files of invoices (purchase-documents.md, item 12).
    pub invoice_files: KohaInvoiceFiles,
    /// The additional fields of baskets and invoices (purchase-fields.md, item 16).
    pub purchase_fields: Vec<KohaPurchaseField>,
    /// The lists that come, by Koha number (lists.md, items 30 to 35).
    pub lists: Vec<KohaList>,
    /// What reading the lists fitted or left out (lists.md, item 36).
    pub lists_read: ListsRead,
    /// The rows of `creator_templates`, by Koha number (labels.md, item 27).
    pub print_templates: Vec<KohaTemplateRow>,
    /// The rows of `printers_profile`, by Koha number.
    pub print_profiles: Vec<KohaProfileRow>,
    /// The `Labels` rows of `creator_layouts`, by Koha number (labels.md, item 50).
    pub label_layouts: Vec<KohaLayoutRow>,
    /// What decides how Koha splits call numbers on labels (labels.md, item 77).
    pub split_sources: KohaSplitSources,
    /// The `Patroncards` rows of `creator_layouts`, by Koha number (patron-cards.md,
    /// item 29).
    pub card_layouts: Vec<KohaCardLayoutRow>,
    /// The rows of `creator_images`, by Koha number (patron-cards.md, item 28).
    pub library_images: Vec<KohaImageRow>,
    /// The label batches that come, by Koha number (labels.md, items 67 and 68).
    pub label_batches: Vec<KohaLabelBatch>,
    /// What reading `creator_batches` found (item 68).
    pub label_batches_read: LabelBatchesRead,
    /// The card batches that come, by Koha number (patron-cards.md, item 47).
    pub card_batches: Vec<KohaCardBatch>,
    /// What reading the card rows of `creator_batches` found.
    pub card_batches_read: CardBatchesRead,
    /// The `OPAC_SUG` authorised values, the reader reasons (suggestions.md, item 13).
    pub suggestion_reader_reasons: Vec<String>,
    /// The `SUGGEST` authorised values, the staff reasons.
    pub suggestion_staff_reasons: Vec<String>,
    /// The uploaded files (deposit.md, item 28).
    pub uploads: Vec<KohaUpload>,
    /// The search filters (advanced-search.md, item 57).
    pub search_filters: Vec<KohaSearchFilter>,
    /// The groups and subgroups of Koha's saved reports, by name.
    pub report_groups: Vec<crate::reports::institution::Shelf>,
    /// Those without a name, or in a group that is not there.
    pub report_groups_left: usize,
    /// The OAI-PMH sets (oai-pmh.md, item 11j).
    pub oai_sets: Vec<KohaOaiSet>,
    /// The repositories to harvest (oai-harvesting.md, item 21).
    pub harvest_servers: HarvestServersRead,
    /// The servers records are copied from (copy-cataloging.md, item 9).
    pub source_servers: SourceServersRead,
    /// The providers of the institution's sign-in (institutional-login.md, section 8).
    pub sign_in_providers: SignInProvidersRead,
    /// The acquisitions modules' letters (koha-cutover.md, item 9d).
    pub letters: Vec<KohaLetter>,
    /// `TranslateNotices` was on: the letters of a language and the patrons' choices had
    /// effect (docs/specs/opac/language.md, items 26 and 27).
    pub notices_by_language: bool,
}

/// A patron field, ordered for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PatronFieldName(pub &'static str);

impl KohaPlan {
    /// The writes, at most [`PATRONS_PER_COMMAND`] patrons each; the first carries the
    /// branches and categories, and there is always one.
    #[must_use]
    pub fn batches(&self) -> Vec<KohaBatch> {
        let mut chunks = self.patrons.chunks(PATRONS_PER_COMMAND);
        let mut batches = vec![KohaBatch {
            branches: self.branches.clone(),
            categories: self.categories.clone(),
            restriction_types: self.restriction_types.clone(),
            payment_methods: self.payment_methods.clone(),
            cash_methods: self.cash_methods.clone(),
            patrons: chunks.next().map(<[_]>::to_vec).unwrap_or_default(),
        }];
        batches.extend(chunks.map(|patrons| KohaBatch {
            branches: Vec::new(),
            categories: Vec::new(),
            restriction_types: Vec::new(),
            payment_methods: Vec::new(),
            cash_methods: Vec::new(),
            patrons: patrons.to_vec(),
        }));
        batches
    }
}

/// An amount Koha wrote with up to six decimals, in millionths; none when unreadable.
pub(crate) fn koha_millionths(text: &str) -> Option<i64> {
    budgets::millionths(text, i64::MAX)
}

/// [`plan_with`] for a Brazilian library without a default area code.
///
/// # Errors
/// As [`plan_with`].
pub fn plan(input: impl BufRead, today: Date, zone: &TimeZone) -> Result<KohaPlan, DumpError> {
    plan_with(input, today, zone, &NumberDefaults::default())
}

/// Reads a whole Koha database dump and turns its four tables into what the writer adds,
/// as of `today` in the library's `zone`; mobile numbers are completed with `numbers`.
///
/// # Errors
/// A located, value-free grammar, budget or table failure; nothing is written then.
pub fn plan_with(
    input: impl BufRead,
    today: Date,
    zone: &TimeZone,
    numbers: &NumberDefaults,
) -> Result<KohaPlan, DumpError> {
    let mut tables = koha_sql::read(input, KohaTables::default())?;
    let respelled = spelling::correct(&mut tables.rows);
    let rows = |table| tables.rows.get(&table).map_or(&[][..], Vec::as_slice);
    let mut plan = KohaPlan {
        read_on: Some(today),
        respelled,
        branches: rows(Table::Branches).iter().filter_map(branch).collect(),
        left_out: LEFT_OUT_COLUMNS
            .iter()
            .filter_map(|column| Some((*column, *tables.left_out.get(column)?)))
            .collect(),
        ..KohaPlan::default()
    };
    for row in rows(Table::Categories) {
        if let Some((category, default)) = category(row) {
            plan.default_periods += usize::from(default);
            plan.categories.push(category);
        }
    }
    let expiring = expiring_categories(rows(Table::Categories));
    let types = RestrictionTypes::read(rows(Table::RestrictionTypes));
    plan.restriction_types.clone_from(&types.made);
    let mut restrictions =
        restrictions::read(rows(Table::Debarments), &types, today, zone, &mut plan);
    let (mut messages, unreadable) = messages::read(&tables.rows);
    plan.messages_left = unreadable;
    let (mut discharges, unreadable) = discharges::read(rows(Table::Discharges), zone);
    plan.discharges_left = unreadable;
    let mut policy_answers = policy_answers::read(rows(Table::PolicyAnswers), zone);
    let marks = marks::Marks::read(&tables.rows, today, zone);
    for row in rows(Table::Borrowers) {
        plan.staff += usize::from(number(text(row, "flags").as_deref()).is_some());
        let (bcrypt, old) = password_hash(row);
        match patron(row, today, &plan).and_then(|mut patron| {
            let cleared = clean(&mut patron).map_err(|why| (patron.borrowernumber, why))?;
            Ok((patron, cleared))
        }) {
            Ok((mut patron, cleared)) => {
                for field in cleared {
                    *plan.cleared.entry(PatronFieldName(field)).or_default() += 1;
                }
                patron.restrictions = restrictions
                    .remove(&patron.borrowernumber)
                    .unwrap_or_default();
                patron.restrictions.extend(marks.restrictions(row));
                patron.messages = messages.remove(&patron.borrowernumber).unwrap_or_default();
                if let Some(rows) = discharges.remove(&patron.borrowernumber) {
                    plan.discharges_left += discharges::give(&mut patron, rows, today, zone);
                }
                patron.policy_answer = policy_answers.remove(&patron.borrowernumber);
                let locked = marks.locked(row);
                plan.locked_patrons += usize::from(locked);
                patron.password_hash = bcrypt.filter(|_| !locked);
                patron.password_set_by_staff =
                    !expiring.contains(&patron.category) && password_ended(row, today);
                patron.mobile_number = text(row, "smsalertnumber")
                    .and_then(|raw| plan.mobile_numbers.read(&raw, numbers));
                plan.old_passwords += usize::from(old.is_some());
                plan.patrons.push(patron);
            }
            Err(left) => plan.left.push(left),
        }
    }
    plan.messages_left += messages.values().map(Vec::len).sum::<usize>();
    plan.discharges_left += discharges.values().map(Vec::len).sum::<usize>();
    circulation::read(&tables.rows, zone, &mut plan);
    accounts::read(&tables.rows, zone, &mut plan);
    history::read(&tables.rows, zone, &mut plan);
    ended_holds_and_recalls(&tables.rows, (today, zone), &mut plan);
    local_uses::read(&tables.rows, zone, &mut plan);
    circulation_rules(&tables.rows, today, &mut plan);
    differences::read(&tables.rows, today, &mut plan);
    staff::read(&tables.rows, &marks, &mut plan);
    // After the accounts and the staff, which they name; the lines of the sales go to the
    // cash registers too.
    sales::read(&tables.rows, zone, &mut plan);
    cash::read(&tables.rows, zone, &mut plan);
    modules(&tables.rows, today, &mut plan);
    contents::read(&tables.rows, &mut plan);
    covers::read(&tables.rows, &mut plan);
    uploads::read(&tables.rows, &mut plan);
    serials(&tables.rows, &mut plan);
    suggestions::read(&tables.rows, &mut plan);
    plan.tickets = tickets::read(&tables.rows);
    acquisitions(&tables.rows, &mut plan);
    lists::read(&tables.rows, zone, &mut plan);
    labels_and_cards(&tables.rows, &mut plan);
    kept_searches(&tables.rows, &mut plan);
    report_groups::read(&tables.rows, &mut plan);
    outside_servers(&tables.rows, &mut plan);
    letters::read(&tables.rows, &mut plan);
    notice_languages::read(&tables.rows, &mut plan);
    desk(&tables.rows, zone, &mut plan);
    attributes::read(&tables.rows, &mut plan);
    due_notices::read(&tables.rows, &mut plan);
    plan.sip2_currency = attributes::active_currency(&tables.rows);
    items(&tables.rows, (today, zone), &mut plan);
    guarantors::read(&tables.rows, &mut plan);
    long_overdue::read(&tables.rows, &mut plan);
    shelf_pickup::read(&tables.rows, &mut plan);
    opac_categories(&tables.rows, &mut plan);
    Ok(plan)
}

/// The statuses of the Items, the kits and the rotations they are in and the names of their places.
fn items(
    tables: &BTreeMap<Table, Vec<Row>>,
    (today, zone): (Date, &TimeZone),
    plan: &mut KohaPlan,
) {
    item_statuses::read(tables, zone, plan);
    kits::read(tables, today, plan);
    rotations::read(tables, plan);
    home_delivery::read(tables, plan);
    edi::read(tables, plan);
    place_names::read(tables, plan);
}

/// The holds that ended and, after them, the recalls: one that ended is one more hold. Then
/// the bookings.
fn ended_holds_and_recalls(
    tables: &BTreeMap<Table, Vec<Row>>,
    (today, zone): (Date, &TimeZone),
    plan: &mut KohaPlan,
) {
    ended_holds::read(tables, zone, plan);
    recalls::read(tables, zone, plan);
    bookings::read(tables, (today, zone), plan);
}

/// The patron's password hash that still works, or the old one Koha would renew.
fn password_hash(row: &Row) -> (Option<String>, Option<String>) {
    match text(row, "password").filter(|hash| hash != "!") {
        Some(hash) if is_koha_hash(&hash) => (Some(hash), None),
        other => (None, other),
    }
}

/// What the desk follows besides the loans, and the days and hours it opens.
fn desk(rows: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    transfers::read(rows, zone, plan);
    return_claims::read(rows, zone, plan);
    calendar::read(rows, plan);
    opening_hours::read(rows, plan);
}

/// The tables of the serials module. The issues name the subscriptions.
fn serials(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    serials::read(rows, plan);
    serials::subscriptions::read(rows, plan);
    serials::subscriptions::alerts::read(rows, plan);
    serials::subscriptions::routing::read(rows, plan);
    serials::issues::read(rows, plan);
}

/// The tables of the acquisitions module. The orders name the vendors and the funds.
fn acquisitions(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    currencies::read(rows, plan);
    budgets::read(rows, plan);
    vendors::read(rows, plan);
    invoices::read(rows, plan);
    baskets::read(rows, plan);
    order_lines::read(rows, plan);
    order_claims::read(rows, plan);
}

/// What the OPAC asks of a patron category: the one who enrols there waits in, and those that
/// suggest purchases.
fn opac_categories(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    registration::read(rows, plan);
    suggesting::read(rows, plan);
}

/// The searches the library keeps: the filters of the OPAC and the sets for harvest; and the
/// repositories it harvests.
fn kept_searches(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    search_filters::read(rows, plan);
    plan.overlay_rules = rows
        .get(&Table::OverlayRules)
        .map(|rows| overlay_rules::read(rows));
    oai_sets::read(rows, plan);
    harvest_servers::read(rows, plan);
}

/// The servers of others the library talks to: where records are copied from, and where the
/// people of its institution sign in.
fn outside_servers(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    source_servers::read(rows, plan);
    sign_in_providers::read(rows, plan);
}

/// Reads what the modules that are off in a new library keep. After the staff, for a partner
/// library with an account stays among the patrons.
fn modules(tables: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    courses::read(tables, today, plan);
    interlibrary::read(tables, plan);
    online_collection::read(tables, plan);
}

/// The layouts and batches of the labels and the patron cards, and how they are printed.
fn labels_and_cards(rows: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    print_settings::read(rows, plan);
    label_layouts::read(rows, plan);
    card_layouts::read(rows, plan);
    label_batches::read(rows, plan);
    card_batches::read(rows, plan);
}

/// The rules of circulation, and what stands beside them.
fn circulation_rules(rows: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    rules::read(rows, plan);
    overdue_rules::read(rows, plan);
    transfer_limits::read(rows, plan);
    branch_groups::read(rows, plan);
    desks::read(rows, plan);
    volumes::read(rows, plan);
    pull_order::read(rows, plan);
    loss_charges::read(rows, plan);
    rental_fees::read(rows, plan);
    desk_statuses::read(rows, plan);
    shelf_rules::read(rows, today, plan);
    sort_rules::read(rows, plan);
    no_renewal::read(rows, plan);
}

/// The cell `column` as trimmed text; `None` when NULL, empty or not UTF-8.
fn text(row: &Row, column: &str) -> Option<String> {
    let value = row.iter().find(|(name, _)| *name == column)?.1.as_deref()?;
    let value = std::str::from_utf8(value).ok()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// A positive whole number.
fn number(value: Option<&str>) -> Option<u64> {
    value?.parse().ok().filter(|number| *number > 0)
}

/// A date; `0000-00-00` and anything else not a date is none (item 9).
fn date(value: Option<&str>) -> Option<Date> {
    value?.get(..10)?.parse().ok()
}

/// The filled parts, joined by commas.
fn joined(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn branch(row: &Row) -> Option<KohaBranch> {
    let code = text(row, "branchcode")?;
    Some(KohaBranch {
        name: text(row, "branchname").unwrap_or_else(|| code.clone()),
        address: joined(
            [
                "branchaddress1",
                "branchaddress2",
                "branchaddress3",
                "branchcity",
                "branchstate",
                "branchzip",
                "branchcountry",
            ]
            .map(|column| text(row, column)),
        ),
        phone: text(row, "branchphone"),
        email: text(row, "branchemail"),
        requests_email: text(row, "branchillemail")
            .and_then(|typed| crate::circulation_settings::text_value(TextFormat::Email, &typed))
            .filter(|email| !email.is_empty()),
        url: text(row, "branchurl"),
        network: text(row, "branchip")
            .and_then(|typed| WorkNetwork::parse(&typed).ok().flatten())
            .map(|network| network.to_string()),
        registration_offered: false,
        public: text(row, "public").map(|value| value != "0"),
        pickup: text(row, "pickup_location").map(|value| value != "0"),
        code,
    })
}

/// The name a Koha category gets: its description, or its code without one, cut to the
/// longest name; names are unique and short in the Elzevir (leitores, item 1).
pub(crate) fn category_name(description: Option<String>, code: &str) -> String {
    description
        .unwrap_or_else(|| code.to_owned())
        .chars()
        .take(crate::patrons::MAX_NAME)
        .collect()
}

/// The failure text the form of Koha's categories fills in by itself.
const KOHA_SELF_RENEWAL_FAILURE: &str = "Your self-renewal can't be processed at this time. Please visit your library to complete your renewal.";

/// How the patrons of the category renew their own enrolment, when Koha offers it
/// (self-renewal.md, item 12). A value over a limit of the rule is cut to it.
fn self_renewal(row: &Row) -> Option<SelfRenewal> {
    if text(row, "self_renewal_enabled").as_deref() != Some("1") {
        return None;
    }
    let days = |column| {
        text(row, column)
            .and_then(|days| days.parse::<i64>().ok())
            .map(|days| u32::try_from(days).unwrap_or(0).min(MAX_DAYS))
    };
    let cut = |text: &str| text.trim().chars().take(MAX_TEXT).collect::<String>();
    SelfRenewal {
        offered: true,
        days_before: days("self_renewal_availability_start"),
        days_after: days("self_renewal_if_expired").unwrap_or(0),
        debt: text(row, "self_renewal_fines_block")
            .and_then(|amount| amount.parse::<i64>().ok())
            .and_then(|units| units.checked_mul(100))
            .filter(|cents| *cents > 0)
            .map(Money),
        questions: text(row, "self_renewal_information_message")
            .unwrap_or_default()
            .split('|')
            .map(cut)
            .filter(|question| !question.is_empty())
            .take(MAX_QUESTIONS)
            .collect(),
        refusal: text(row, "self_renewal_failure_message")
            .filter(|text| text.trim() != KOHA_SELF_RENEWAL_FAILURE)
            .map(|text| cut(&text))
            .unwrap_or_default(),
    }
    .checked()
    .ok()
}

/// The ages of the category, when Koha has them. Koha takes any number and any order; an age
/// over the greatest one Elzevir names limits nobody.
fn category_ages(row: &Row) -> Option<AgeRange> {
    let age = |column| {
        text(row, column)
            .and_then(|age| age.parse::<u32>().ok())
            .filter(|age| (1..=MAX_AGE).contains(age))
    };
    let range = AgeRange {
        from: age("dateofbirthrequired"),
        to: age("upperagelimit"),
    };
    let ordered = range.from.zip(range.to).is_none_or(|(from, to)| from <= to);
    (!range.is_open() && ordered).then_some(range)
}

/// The category, and whether it took the default period.
fn category(row: &Row) -> Option<(KohaCategory, bool)> {
    let code = text(row, "categorycode")?;
    let months = text(row, "enrolmentperiod")
        .and_then(|months| months.parse::<u16>().ok())
        .filter(|months| (1..=MAX_ENROLMENT_MONTHS).contains(months));
    let until = date(text(row, "enrolmentperioddate").as_deref());
    let (enrolment, default) = match (months, until) {
        (Some(months), _) => (Enrolment::Months(months), false),
        (None, Some(day)) => (Enrolment::Until(day), false),
        (None, None) => (Enrolment::Months(DEFAULT_MONTHS), true),
    };
    Some((
        KohaCategory {
            name: category_name(text(row, "description"), &code),
            code,
            enrolment,
            due_notices: DueNotices::default(),
            guarantee: KohaGuarantee::default(),
            expiry_notice: text(row, "enforce_expiry_notice").as_deref() == Some("1"),
            self_renewal: self_renewal(row),
            ages: category_ages(row),
            long_overdue_spared: false,
            shelf_pickup_allowed: false,
            checkout_debt_limit: guarantors::limit(row, "noissuescharge", None),
            registration_waits: false,
            suggestions_refused: false,
        },
        default,
    ))
}

/// Whether the patron has to choose another password from `today` on.
fn password_ended(row: &Row, today: Date) -> bool {
    date(text(row, "password_expiration_date").as_deref()).is_some_and(|day| day <= today)
}

/// The categories where passwords expire by themselves, so that the day of one says nothing
/// about who set it (item 12b).
fn expiring_categories(rows: &[Row]) -> BTreeSet<String> {
    rows.iter()
        .filter(|row| {
            number(text(row, "password_expiry_days").as_deref()).is_some_and(|days| days > 0)
        })
        .filter_map(|row| text(row, "categorycode"))
        .collect()
}

/// The patron as Koha has it, or why it does not come (item 11).
fn patron(row: &Row, today: Date, plan: &KohaPlan) -> Result<KohaPatron, (u64, Leftover)> {
    let borrowernumber =
        number(text(row, "borrowernumber").as_deref()).ok_or((0, Leftover::NoNumber))?;
    let left = |why| (borrowernumber, why);
    let cardnumber = text(row, "cardnumber")
        .filter(|card| card.chars().count() <= MAX_CARDNUMBER)
        .ok_or(left(Leftover::Cardnumber))?;
    let mut first_name = text(row, "firstname");
    let surname = match text(row, "surname") {
        Some(surname) => surname,
        None => first_name.take().ok_or(left(Leftover::Name))?,
    };
    // Koha keeps a copy of the first name when the person has no other.
    let preferred_name = text(row, "preferred_name")
        .filter(|name| Some(name) != first_name.as_ref() && *name != surname);
    let branch = text(row, "branchcode")
        .filter(|code| plan.branches.iter().any(|branch| branch.code == *code))
        .ok_or(left(Leftover::UnknownBranch))?;
    let category = text(row, "categorycode")
        .filter(|code| {
            plan.categories
                .iter()
                .any(|category| category.code == *code)
        })
        .ok_or(left(Leftover::UnknownCategory))?;
    let street = joined([text(row, "streettype"), text(row, "address")])
        .map(|street| street.replace(", ", " "));
    Ok(KohaPatron {
        borrowernumber,
        branch,
        category,
        cardnumber,
        surname,
        first_name,
        preferred_name,
        date_of_birth: date(text(row, "dateofbirth").as_deref()),
        email: text(row, "email"),
        second_email: text(row, "emailpro"),
        phone: text(row, "phone")
            .or_else(|| text(row, "mobile"))
            .or_else(|| text(row, "phonepro")),
        // Read by `plan_with`, which has the library's country and area code.
        mobile_number: None,
        address: joined([
            street,
            text(row, "streetnumber"),
            text(row, "address2"),
            text(row, "city"),
            text(row, "state"),
            text(row, "zipcode"),
            text(row, "country"),
        ]),
        enrolled: date(text(row, "dateenrolled").as_deref()).unwrap_or(today),
        expires: date(text(row, "dateexpiry").as_deref()),
        staff_note: text(row, "borrowernotes"),
        // Koha: 0 is "forever", the patron's own choice; 1, the default, and 2 are not.
        reading_history: if text(row, "privacy").as_deref() == Some("0") {
            ReadingHistory::Kept
        } else {
            ReadingHistory::NotKept
        },
        restrictions: Vec::new(),
        messages: Vec::new(),
        discharges: Vec::new(),
        policy_answer: None,
        due_notices: DueNotices::default(),
        password_hash: None,
        password_set_by_staff: false,
        // Koha's column is on by default.
        auto_renew: text(row, "autorenew_checkouts").as_deref() != Some("0"),
        notice_language: None,
        last_active: text(row, "lastseen").and_then(|seen| date(seen.get(..10))),
        guarantor_view: GuarantorView::default(),
        outside_guarantor: None,
    })
}

/// Empties each optional field that breaks a rule, and names them (item 10); a card
/// number or surname that breaks one leaves the patron out (item 11).
fn clean(patron: &mut KohaPatron) -> Result<Vec<&'static str>, Leftover> {
    let mut cleared = Vec::new();
    // The branch and category are the writer's to find; the check does not read them.
    while let Err(PatronRefusal::BadField(field)) =
        checked_patron(patron.fields(BranchId(0), PatronCategoryId(0)))
    {
        if !patron.clear(field) {
            return Err(if field == PatronField::Surname {
                Leftover::Name
            } else {
                Leftover::Cardnumber
            });
        }
        cleared.push(field_name(field));
    }
    Ok(cleared)
}

const fn field_name(field: PatronField) -> &'static str {
    match field {
        PatronField::Cardnumber => "cardnumber",
        PatronField::Surname => "surname",
        PatronField::FirstName => "first_name",
        PatronField::PreferredName => "preferred_name",
        PatronField::Cpf => "cpf",
        PatronField::ExternalId => "external_id",
        PatronField::DateOfBirth => "date_of_birth",
        PatronField::Email => "email",
        PatronField::SecondEmail => "emailpro",
        PatronField::Phone => "phone",
        PatronField::MobileNumber => "mobile_number",
        PatronField::Address => "address",
        PatronField::Expires => "expires",
        PatronField::StaffNote => "staff_note",
    }
}
