// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron and patron category commands (docs/specs/circulation/patrons.md).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, InstanceId, Money};
use elzevir_domain::category_ages::{BadCategoryAges, CategoryAges, OutsideAges};
use elzevir_domain::language::Language;
use elzevir_domain::patron::{Cpf, Enrolment, MAX_ENROLMENT_MONTHS, PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::patron_form::{FormField, PatronForm};
use elzevir_domain::self_renewal::{BadSelfRenewal, SelfRenewal, SelfRenewalBlock};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;
use crate::staff::StaffId;

/// Longest category name, surname or first name.
pub const MAX_NAME: usize = 256;
/// Longest library card number (Koha: `borrowers.cardnumber`, `varchar(32)`).
pub const MAX_CARDNUMBER: usize = 32;
/// Longest external identifier, in characters (docs/specs/circulation/patrons.md, item 47).
pub const MAX_EXTERNAL_ID: usize = 64;
/// Longest e-mail address.
pub const MAX_EMAIL: usize = 254;
/// Longest phone number.
pub const MAX_PHONE: usize = 50;
/// Longest postal address.
pub const MAX_ADDRESS: usize = 512;
/// Longest internal note.
pub const MAX_NOTE: usize = 1000;

/// Every write to patrons and their categories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronCommand {
    /// Creates, changes or deletes a category.
    ChangeCategory(CategoryChange),
    /// Creates, changes or deletes an additional patron field
    /// (docs/specs/circulation/patron-attributes.md, items 1 to 7).
    ChangeField(Box<crate::patron_fields::FieldChange>),
    /// Changes the template of the desk form
    /// (docs/specs/circulation/patron-form.md, items 15 to 24).
    ChangeTemplate(Box<crate::patron_template::PatronTemplateChange>),
    /// Enrols a new patron.
    Add(Box<PatronFields>),
    /// Enrols a new patron and links the guarantor they come with, both or neither
    /// (docs/specs/circulation/guarantors.md, item 19).
    AddDependent(Box<NewDependent>),
    /// Enrols a new patron though somebody alike is on file, for the reason another system
    /// gave (docs/specs/operations/staff-api.md, item 21).
    AddAlike(Box<NewAlike>),
    /// Replaces every field of a patron.
    Update(Box<PatronUpdate>),
    /// Records that a staff member opened the patron's record; changes nothing else
    /// (interface §18.1: who saw which patron, and when).
    View(PatronId),
    /// Records that a staff member asked the assistant how the patron stands; changes
    /// nothing else (docs/specs/interface/assistant.md, section 5.6).
    Consult(PatronId),
    /// Records that a staff member ended the service of the patron, by the button or by
    /// reading the next card; changes nothing else (docs/specs/circulation/lgpd.md, item 38).
    EndService(PatronId),
    /// Records that a staff member asked to see the patron's whole CPF; changes nothing
    /// else (interface §18.4: the whole CPF only by an explicit, logged action).
    RevealCpf(PatronId),
    /// Records that a staff member asked to see the contacts the library hides; changes
    /// nothing else (docs/specs/circulation/patrons.md, item 8a).
    RevealContacts(PatronId),
    /// Records that a staff member asked to see what a patron has in a sensitive field;
    /// changes nothing else (docs/specs/circulation/patron-attributes.md, item 28).
    RevealSensitive {
        /// The patron.
        patron: PatronId,
        /// The field.
        field: elzevir_domain::patron::PatronFieldId,
    },
    /// Records that a staff member opened the reading history of a patron who keeps one;
    /// changes nothing else (docs/specs/circulation/lgpd.md, item 55).
    ViewReadingHistory(PatronId),
    /// Keeps this day as the last one the patron was active, when the library counts this
    /// activity. The audit log does not say who (docs/specs/circulation/lgpd.md, item 61).
    NoteActivity {
        /// Who was active.
        patron: PatronId,
        /// What they did.
        activity: Activity,
        /// The day in the library.
        day: Date,
    },
    /// Counts one sign-in to the OPAC on this day, for the home branch and the category of the
    /// patron. Neither the count nor the audit log says who
    /// (docs/specs/circulation/lgpd.md, item 33b).
    CountSignIn {
        /// Who signed in.
        patron: PatronId,
        /// The day in the library.
        day: Date,
    },
    /// Records that a staff member opened the list of holds waiting for pickup; changes
    /// nothing else (docs/specs/circulation/holds.md, item 30).
    ViewWaitingHolds {
        /// The pickup branch chosen; `None` for every branch.
        branch: Option<BranchId>,
        /// The patrons named on the page shown.
        patrons: Vec<PatronId>,
    },
    /// Records that a staff member opened the hold queue of a title; changes nothing else
    /// (docs/specs/circulation/holds.md, item 59).
    ViewHoldQueue {
        /// The Instance whose queue it is.
        instance: InstanceId,
        /// The patrons named on the page shown.
        patrons: Vec<PatronId>,
    },
    /// Records that another system read a page of the list of patrons; changes nothing else
    /// (docs/specs/operations/staff-api.md, item 27).
    ViewListed {
        /// The patrons on the page.
        patrons: Vec<PatronId>,
    },
    /// Records that a staff member opened the notice center; changes nothing else
    /// (docs/specs/circulation/notices.md, item 50).
    ViewNotices {
        /// The patrons named on the page shown.
        patrons: Vec<PatronId>,
    },
    /// Sets the patron's OPAC password, or takes it away (docs/specs/opac/patron-account.md,
    /// items 1 to 4). Carries only the hash, never the password.
    SetPassword {
        /// The patron.
        patron: PatronId,
        /// The Argon2id hash; `None` takes the OPAC access away.
        password_hash: Option<String>,
    },
    /// The patron, signed in to the OPAC, changes their own password after the current
    /// one was checked (docs/specs/opac/patron-account.md, items 59 to 63). Carries only
    /// the hash; no staff member acts.
    ChangeOwnPassword {
        /// The patron.
        patron: PatronId,
        /// The Argon2id hash of the new password.
        password_hash: String,
        /// The stored hash the current password matched; a hash changed since then
        /// refuses the command as stale.
        replaces: String,
    },
    /// The patron gives or takes back their consent to keep the reading history, on the
    /// OPAC (docs/specs/opac/patron-account.md). Only the loans returned afterwards follow it.
    SetReadingHistory {
        /// The patron.
        patron: PatronId,
        /// The choice.
        reading_history: ReadingHistory,
    },
    /// The patron, on the OPAC, takes their name off the returned loans, the ended holds or
    /// both that still carry it (docs/specs/opac/patron-account.md, item 74). The rows stay
    /// without the patron, as the retention period leaves them; no staff member acts.
    ///
    /// Koha: `opac-privacy.pl`, `cud-delete_record` (`old_checkouts->anonymize`,
    /// `old_holds->anonymize`).
    ForgetOwnHistory {
        /// The patron.
        patron: PatronId,
        /// What to forget.
        part: HistoryPart,
    },
    /// Replaces the notices before and on the due date the patron wants, from the staff or
    /// the patron on the OPAC (docs/specs/circulation/due-notices.md).
    SetDueNotices {
        /// The patron.
        patron: PatronId,
        /// The preferences; none is no notice.
        notices: elzevir_domain::due_notice::DueNotices,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Turns the automatic renewal of the patron's loans on or off
    /// (docs/specs/circulation/automatic-renewal.md, items 15 and 16; Koha:
    /// `borrowers.autorenew_checkouts`).
    SetAutoRenew {
        /// The patron.
        patron: PatronId,
        /// Whether the loans are renewed automatically.
        on: bool,
    },
    /// Sets the language the patron reads the library's messages in
    /// (docs/specs/circulation/notice-language.md, item 1; Koha: `borrowers.lang`).
    SetNoticeLanguage {
        /// The patron.
        patron: PatronId,
        /// The language; `None` is the library's.
        language: Option<Language>,
    },
    /// Replaces the patron's guarantors (docs/specs/circulation/guarantors.md, items 3
    /// and 4).
    SetGuarantors {
        /// The guarantee.
        patron: PatronId,
        /// Every guarantor, as it should be.
        guarantors: Vec<elzevir_domain::guarantor::Guarantor>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Replaces the library's list of relationships (guarantors.md, item 1).
    SetRelationships {
        /// The whole list, in order.
        names: Vec<String>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// What a guarantee lets their guarantors see on the OPAC, chosen by the patron there
    /// or by the staff (guarantors.md, item 13).
    SetGuarantorView {
        /// The guarantee.
        patron: PatronId,
        /// What their guarantors see.
        view: elzevir_domain::guarantor::GuarantorView,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Anonymizes the patron for good: personal data leaves the record, the reading
    /// history and the audit log; what was lent and owed stays, without a name
    /// (docs/specs/circulation/lgpd.md, items 1 to 7).
    Anonymize(PatronId),
    /// Deletes a record made by mistake, only while nothing ever happened with it
    /// (docs/specs/circulation/lgpd.md, items 40 to 47).
    Delete(PatronId),
    /// Records that a staff member took a copy of everything kept about the patron; changes
    /// nothing else (docs/specs/circulation/lgpd.md, items 8 to 11).
    Export(PatronId),
    /// Applies the library's retention periods, once a day (docs/specs/circulation/lgpd.md,
    /// items 12 to 16).
    ApplyRetention {
        /// The library's day.
        today: Date,
        /// The periods, from `elzevir.toml`.
        retention: Retention,
    },
    /// Brings branches, categories and patrons from a Koha dump
    /// (docs/specs/migration/koha-patrons.md, item 16).
    MigrateKoha(Box<crate::koha_migration::KohaBatch>),
    /// Brings Koha's current loans and holds, after the patrons
    /// (docs/specs/migration/koha-circulation.md).
    MigrateKohaCirculation(Box<crate::koha_migration::KohaCirculationBatch>),
    /// Brings Koha's patron accounts, after the loans
    /// (docs/specs/migration/koha-circulation.md).
    MigrateKohaAccounts(Box<crate::koha_migration::KohaAccountBatch>),
    /// Brings Koha's returned loans, after the accounts
    /// (docs/specs/migration/koha-circulation.md).
    MigrateKohaHistory(Box<crate::koha_migration::KohaHistoryBatch>),
    /// Brings Koha's circulation rules, after the branches, categories and policies
    /// (docs/specs/migration/koha-cutover.md, item 7a).
    MigrateKohaRules(Box<crate::koha_migration::KohaRulesBatch>),
    /// Brings part of Koha's calendar, after the branches (troca-do-koha.md, item 7b).
    MigrateKohaCalendar(Box<crate::koha_migration::KohaCalendarBatch>),
    /// Brings Koha's patron attribute types and values, after the patrons
    /// (docs/specs/circulation/patron-attributes.md, items 16 and 17).
    MigrateKohaAttributes(Box<crate::koha_migration::KohaAttributesBatch>),
    /// Brings the names of Koha's status numbers and the Items' status dates, after the
    /// catalog (docs/specs/circulation/lost-items.md, item 17).
    MigrateKohaStatuses(Box<crate::koha_migration::KohaStatusesBatch>),
    /// Brings Koha's relationships and the links of guarantees to guarantors, after the
    /// patrons (docs/specs/circulation/guarantors.md, item 15).
    MigrateKohaGuarantors(Box<crate::koha_migration::KohaGuarantorsBatch>),
    /// Imports or previews a Koha patron spreadsheet
    /// (docs/specs/circulation/patron-sheet.md).
    ImportSheet(Box<crate::patron_sheet::SheetImport>),
    /// A patron's link to choose a new password, from the OPAC
    /// (docs/specs/opac/patron-account.md, items 28 to 34).
    Recovery(crate::password_recovery::RecoveryCommand),
    /// Which person of the institution's sign-in is which patron
    /// (docs/specs/operations/institutional-login.md, section 5).
    SignInLink(crate::sign_in_providers::PatronLinkCommand),
    /// A person enrols themselves from the OPAC (docs/specs/opac/patron-account.md,
    /// items 35 to 40).
    SelfRegister(Box<crate::self_registration::SelfRegistration>),
    /// A registration that waits for its e-mail (items 41 to 44).
    RegistrationRequest(crate::self_registration::RegistrationRequest),
    /// The library was told by e-mail of `people` who registered at `branch` (item 40e of the
    /// same).
    RegistrationsTold {
        /// The branch they chose.
        branch: BranchId,
        /// How many the message said.
        people: u32,
    },
    /// Renews a patron's enrolment, replaces their card or merges a duplicate record into
    /// theirs (docs/specs/circulation/patrons.md, items 27 to 36).
    Enrolment(crate::patron_enrolment::EnrolmentCommand),
    /// A patron's request to change their own details, or the staff's answer to it
    /// (docs/specs/opac/patron-account.md, items 47 to 53).
    Details(crate::patron_details::DetailsCommand),
    /// A message about or to the patron (docs/specs/circulation/patron-messages.md).
    Message(crate::patron_messages::MessageCommand),
    /// A patron's request to erase their data, or the staff's answer to it
    /// (docs/specs/opac/patron-account.md, items 79 to 83).
    Erasure(crate::patron_erasure::ErasureCommand),
    /// The patron answers the library's privacy policy
    /// (docs/specs/opac/privacy-policy-consent.md, item 4).
    AnswerPolicy(crate::policy_answers::PolicyAnswer),
    /// What the patron does with the searches of their account
    /// (docs/specs/opac/own-searches.md, section 1a).
    KeptSearches(crate::kept_searches::KeptSearchCommand),
    /// The daily run closes the account of a patron who did not change their mind
    /// (docs/specs/opac/privacy-policy-consent.md, item 15).
    CloseAccount(crate::account_closing::CloseAccount),
    /// One slice of a change of many patrons, or of its undoing
    /// (docs/specs/circulation/patron-batches.md).
    Batch(crate::patron_batches::PatronBatchCommand),
}

/// One change to the patron categories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CategoryChange {
    /// A new category.
    Create {
        /// Its name.
        name: String,
        /// How long its patrons are enrolled for.
        enrolment: Enrolment,
    },
    /// Renames a category or changes its period; enrolled patrons keep their expiry.
    Update {
        /// The category.
        category: PatronCategoryId,
        /// Its new name.
        name: String,
        /// Its new period.
        enrolment: Enrolment,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Deletes a category no patron uses.
    Delete(PatronCategoryId),
    /// Whether the category's patrons have guarantors, and may be guarantors
    /// (docs/specs/circulation/guarantors.md, item 2).
    SetGuarantee {
        /// The category.
        category: PatronCategoryId,
        /// Whether its patrons have guarantors.
        rule: elzevir_domain::guarantor::GuaranteeRule,
        /// Whether its patrons may be guarantors.
        may_guarantee: bool,
        /// Its limits on the family's debt (item 10).
        #[serde(default)]
        limits: elzevir_domain::guarantor::GuaranteeLimits,
    },
    /// Whether the overdue Items of the category's patrons are never declared lost by the
    /// periodic run (docs/specs/circulation/account.md, item 25a).
    SetLongOverdue {
        /// The category.
        category: PatronCategoryId,
        /// Left out of the run.
        spared: bool,
    },
    /// Whether the category's patrons may pick a hold up where the title is on the shelf,
    /// whatever the library chose (docs/specs/circulation/holds.md, item 4.10).
    SetShelfPickup {
        /// The category.
        category: PatronCategoryId,
        /// They may.
        allowed: bool,
    },
    /// Whether new patrons who enrol themselves on the OPAC wait in the category; marking one
    /// unmarks the one marked before (docs/specs/opac/patron-account.md, item 35).
    SetWaiting {
        /// The category.
        category: PatronCategoryId,
        /// They wait here.
        waits: bool,
    },
    /// Whether patrons of the category suggest purchases on the OPAC
    /// (docs/specs/acquisitions/suggestions.md, item 5).
    SetSuggests {
        /// The category.
        category: PatronCategoryId,
        /// They do.
        allowed: bool,
    },
    /// Whether patrons of the category send works to the repository
    /// (docs/specs/repository/academic-output.md, item 14).
    SetSends {
        /// The category.
        category: PatronCategoryId,
        /// They do.
        allowed: bool,
    },
    /// Whether every patron of the category is told that the enrolment is about to end
    /// (docs/specs/circulation/expiry-notices.md, item 3).
    SetExpiryNotice {
        /// The category.
        category: PatronCategoryId,
        /// Told whatever the patron asked for.
        always: bool,
    },
    /// How the patrons of the category renew their own enrolment
    /// (docs/specs/circulation/self-renewal.md, items 1 to 3).
    SetSelfRenewal {
        /// The category.
        category: PatronCategoryId,
        /// The rule.
        rule: SelfRenewal,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// The ages of the category and where who grows past them goes
    /// (docs/specs/circulation/category-ages.md, items 1 to 3).
    SetAges {
        /// The category.
        category: PatronCategoryId,
        /// The ages.
        ages: CategoryAges,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
}

/// Whether the library keeps what a patron borrowed after the return.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadingHistory {
    /// Forgotten at the return: the default, without the patron's consent.
    #[default]
    NotKept,
    /// Kept, because the patron agreed.
    Kept,
}

/// Which part of their history a patron forgets (docs/specs/opac/patron-account.md,
/// item 74; Koha: the `checkouts`, `holds` and `all` choices of `opac-privacy.pl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryPart {
    /// The returned loans.
    Loans,
    /// The ended holds.
    Holds,
    /// Both.
    All,
}

impl HistoryPart {
    /// Whether the returned loans are forgotten.
    #[must_use]
    pub const fn loans(self) -> bool {
        matches!(self, Self::Loans | Self::All)
    }

    /// Whether the ended holds are forgotten.
    #[must_use]
    pub const fn holds(self) -> bool {
        matches!(self, Self::Holds | Self::All)
    }
}

/// What the library knows about a patron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronFields {
    /// Library card number, unique.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: Option<String>,
    /// The name the person uses in place of the first name, such as the social name; none
    /// when it is the first name (docs/specs/circulation/patrons.md, item 68).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_name: Option<String>,
    /// Brazilian taxpayer number, unique.
    pub cpf: Option<Cpf>,
    /// The number another institution gave the person, unique (docs/specs/circulation/patrons.md,
    /// item 47).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    /// Date of birth.
    pub date_of_birth: Option<Date>,
    /// E-mail address.
    pub email: Option<String>,
    /// Another e-mail address of the person, such as the one from work; none when it is the
    /// first (docs/specs/circulation/patrons.md, item 75).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_email: Option<String>,
    /// Phone number.
    pub phone: Option<String>,
    /// The number SMS go to (docs/specs/circulation/message-preferences.md, item 13).
    #[serde(default)]
    pub mobile_number: Option<elzevir_domain::mobile_number::MobileNumber>,
    /// Postal address.
    pub address: Option<String>,
    /// Home branch.
    pub branch: BranchId,
    /// Category.
    pub category: PatronCategoryId,
    /// Day of enrolment.
    pub enrolled: Date,
    /// Last day of the enrolment; `None` takes it from the category.
    pub expires: Option<Date>,
    /// Note only the staff sees.
    pub staff_note: Option<String>,
    /// Whether the reading history is kept.
    pub reading_history: ReadingHistory,
    /// The values of the additional fields; saving replaces those of the fields that apply
    /// to the category (docs/specs/circulation/patron-attributes.md, items 9 and 11).
    #[serde(default)]
    pub extra: Vec<crate::patron_fields::PatronExtra>,
}

impl PatronFields {
    /// The name the library calls the person by, before the surname: the preferred name, or
    /// the first name when there is none (docs/specs/circulation/patrons.md, item 69).
    #[must_use]
    pub fn called(&self) -> Option<&str> {
        self.preferred_name
            .as_deref()
            .or(self.first_name.as_deref())
    }
}

/// A new patron who is not the one alike on file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewAlike {
    /// The patron.
    pub fields: PatronFields,
    /// Why they are two people.
    pub reason: crate::system_accounts::Words,
}

/// A new patron someone on file answers for
/// (docs/specs/circulation/guarantors.md, item 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDependent {
    /// Every field of the new patron.
    pub fields: PatronFields,
    /// Who answers for them.
    pub guarantor: PatronId,
    /// From the library's list; empty when the list is.
    pub relationship: String,
}

impl PatronCommand {
    /// Whether the command changes what is sensitive, or takes the mark of a field away
    /// (docs/specs/circulation/patron-attributes.md, items 29 and 32).
    #[must_use]
    pub fn touches_sensitive(&self) -> bool {
        match self {
            Self::Update(update) => !update.sensitive.shown.is_empty(),
            Self::ChangeField(change) => matches!(
                **change,
                crate::patron_fields::FieldChange::Update { uncover: true, .. }
            ),
            _ => false,
        }
    }
}

/// New fields for a patron read at `row_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronUpdate {
    /// The patron.
    pub patron: PatronId,
    /// The version the form was read at.
    pub row_version: i64,
    /// Whether the notices the patron wants become those of `fields.category`, when the
    /// category changes (docs/specs/circulation/patrons.md, item 59).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub category_notices: bool,
    /// The day of the edit, on which a changed category or date of birth is compared to the
    /// ages of the category (docs/specs/circulation/category-ages.md, item 6); none compares
    /// nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_on: Option<Date>,
    /// The additional fields whose values are erased because someone asked. The values of a
    /// field of another category stay unless it is named here
    /// (docs/specs/circulation/patron-attributes.md, items 11 and 11a).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub erase: Vec<elzevir_domain::patron::PatronFieldId>,
    /// What this save knows of the sensitive fields: the values of any other stay
    /// (docs/specs/circulation/patron-attributes.md, item 29).
    #[serde(
        default,
        skip_serializing_if = "crate::patron_fields::SensitiveFields::is_empty"
    )]
    pub sensitive: crate::patron_fields::SensitiveFields,
    /// Every field, as it should be.
    pub fields: PatronFields,
}

/// How long the library keeps a patron's history and an expired patron
/// (docs/specs/circulation/lgpd.md, item 12); each period is off when `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retention {
    /// Days after which a returned loan or an ended hold loses its patron, even one who
    /// keeps a reading history (Koha: `batch_anonymise.pl --days`).
    pub reading_history_days: Option<u32>,
    /// Days after the enrolment expired after which the patron is anonymized (Koha:
    /// `PatronAnonymizeDelay`).
    pub anonymize_expired_days: Option<u32>,
    /// Patrons who enrolled themselves and still wait in their category
    /// (docs/specs/opac/patron-account.md, item 45).
    #[serde(default)]
    pub waiting: Option<WaitingPatrons>,
    /// Whether registration requests past their time are deleted (item 44).
    #[serde(default)]
    pub registration_requests: bool,
    /// Days after their last status change after which purchase suggestions that are no
    /// longer pending are deleted (docs/specs/acquisitions/suggestions.md, item 28; Koha:
    /// `PurgeSuggestionsOlderThan`).
    #[serde(default)]
    pub suggestions_days: Option<u32>,
    /// Days after which a person who is a donor and not a patron loses their data
    /// (docs/specs/acquisitions/gifts.md, item 11).
    #[serde(default)]
    pub donor_days: Option<u32>,
}

/// How long a self-registered patron may wait in the waiting category
/// (docs/specs/opac/patron-account.md, item 45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingPatrons {
    /// The waiting category.
    pub category: PatronCategoryId,
    /// Days after the enrolment after which a patron still in it is anonymized.
    pub days: u32,
}

/// What a run of the retention periods did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionApplied {
    /// Whether it ran: it runs once a day, and a later run on the same day does nothing.
    pub ran: bool,
    /// Whether patrons are left to anonymize today: the same command goes on with them
    /// (docs/specs/circulation/lgpd.md, item 15).
    pub more: bool,
    /// Returned loans and ended holds that lost their patron, and names of who returned an
    /// Item last that went (docs/specs/circulation/lgpd.md, item 58).
    pub history: usize,
    /// Lines of the audit log about ended loans and holds that lost their patron
    /// (docs/specs/circulation/lgpd.md, items 35 to 39).
    pub log_lines: usize,
    /// Patrons anonymized.
    pub anonymized: usize,
    /// Expired patrons left as they are, for a loan, a hold or a debt.
    pub kept: usize,
    /// Waiting patrons anonymized (docs/specs/opac/patron-account.md, item 45); the
    /// ones kept count in `kept`.
    pub waiting: usize,
    /// Purchase suggestions deleted (docs/specs/acquisitions/suggestions.md, item 28).
    pub suggestions: usize,
    /// Donors whose data was erased (docs/specs/acquisitions/gifts.md, item 11).
    pub donors: usize,
    /// Results of reports deleted at the end of their validity
    /// (docs/specs/operations/reports.md, "Kept results", item 5).
    pub report_results: usize,
}

/// What a patron command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatronOutput {
    /// The category created or changed; `None` after a delete.
    CategoryChanged(Option<PatronCategoryId>),
    /// The field created or changed; `None` after a delete.
    FieldChanged(Option<elzevir_domain::patron::PatronFieldId>),
    /// The template of the desk form changed.
    TemplateChanged,
    /// The new patron.
    Added(PatronId),
    /// The patron changed.
    Updated(PatronId),
    /// The opening of the record was logged.
    Viewed(PatronId),
    /// The sign-in to the OPAC was counted.
    SignInCounted,
    /// The day the patron was active was noted, or the library does not count it.
    ActivityNoted,
    /// The opening of the list of holds waiting for pickup was logged.
    WaitingHoldsViewed,
    /// The opening of a title's hold queue was recorded.
    HoldQueueViewed,
    /// The opening of the notice center was logged.
    NoticesViewed,
    /// The reading of a page of the list was recorded.
    ListedViewed,
    /// The patron's OPAC password was set or taken away.
    PasswordSet(PatronId),
    /// The patron's choice about the reading history was recorded.
    ReadingHistorySet(PatronId),
    /// The patron's notices before and on the due date were set.
    DueNoticesSet(PatronId),
    /// The patron's automatic renewal was turned on or off.
    AutoRenewSet(PatronId),
    /// The language of the patron's messages was set.
    NoticeLanguageSet(PatronId),
    /// The patron was anonymized.
    Anonymized(PatronId),
    /// The record made by mistake was deleted; the number is not used again.
    Deleted(PatronId),
    /// The export of the patron's data was logged.
    Exported(PatronId),
    /// The patron's guarantors were replaced.
    GuarantorsSet(PatronId),
    /// What a guarantee lets their guarantors see was recorded.
    GuarantorViewSet(PatronId),
    /// The list of relationships was replaced.
    RelationshipsSet,
    /// What a run of the retention periods did.
    RetentionApplied(RetentionApplied),
    /// The patron's own history forgotten: how many returned loans and ended holds lost
    /// the patron (docs/specs/opac/patron-account.md, item 74).
    HistoryForgotten {
        /// Returned loans.
        loans: usize,
        /// Ended holds.
        holds: usize,
    },
    /// What a write of the Koha migration did.
    KohaMigrated(crate::koha_migration::KohaMigrated),
    /// What a write of Koha's loans and holds did.
    KohaCirculationMigrated(crate::koha_migration::KohaCirculationMigrated),
    /// What a write of Koha's accounts did.
    KohaAccountsMigrated(crate::koha_migration::KohaAccountsMigrated),
    /// What a write of Koha's returned loans did.
    KohaHistoryMigrated(crate::koha_migration::KohaHistoryMigrated),
    /// What a write of Koha's circulation rules did.
    KohaRulesMigrated(crate::koha_migration::KohaRulesMigrated),
    /// What a write of Koha's calendar did.
    KohaCalendarMigrated(crate::koha_migration::KohaCalendarMigrated),
    /// What a write of Koha's patron attributes did.
    KohaAttributesMigrated(crate::koha_migration::KohaAttributesMigrated),
    /// What a write of Koha's status names and dates did.
    KohaStatusesMigrated(crate::koha_migration::KohaStatusesMigrated),
    /// What a write of Koha's guarantors did.
    KohaGuarantorsMigrated(crate::koha_migration::KohaGuarantorsMigrated),
    /// What a Koha patron spreadsheet did, line by line.
    SheetImported(crate::patron_sheet::SheetReport),
    /// What a password recovery write did.
    Recovery(crate::password_recovery::RecoveryOutput),
    /// The patron who was linked at the institution's sign-in, or unlinked.
    SignInLink(PatronId),
    /// The patron who enrolled themselves.
    SelfRegistered(crate::self_registration::Registered),
    /// A registration request was kept or taken back.
    RegistrationRequestDone,
    /// The library is not told again of who registered.
    RegistrationsTold,
    /// What a renewal of the enrolment, a new card or a merge did.
    Enrolment(crate::patron_enrolment::EnrolmentOutput),
    /// What a request to change details, or the answer to it, did.
    Details(crate::patron_details::DetailsOutput),
    /// A message was written or ended, for this patron.
    Message(PatronId),
    /// What a request to erase data did, or declining it; carrying one out answers as
    /// [`Self::Anonymized`].
    Erasure(crate::patron_erasure::ErasureOutput),
    /// The answer to the privacy policy is kept; `false` when it was the same as before.
    PolicyAnswered(bool),
    /// The searches of the patron's account changed.
    KeptSearchesChanged(PatronId),
    /// The account was closed.
    AccountClosed(crate::account_closing::AccountClosed),
    /// What one slice of a batch did.
    Batch(crate::patron_batches::BatchSlice),
}

/// A field of the patron form, to name the one refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronField {
    /// Card number.
    Cardnumber,
    /// Surname.
    Surname,
    /// First name.
    FirstName,
    /// The name the person uses in place of the first name.
    PreferredName,
    /// CPF, when the typed text is not one.
    Cpf,
    /// The number another institution gave the person, when too long or not plain text.
    ExternalId,
    /// Date of birth.
    DateOfBirth,
    /// E-mail address.
    Email,
    /// The second e-mail address.
    SecondEmail,
    /// Phone number.
    Phone,
    /// Mobile number, when the typed text makes none
    /// (docs/specs/circulation/message-preferences.md, item 22).
    MobileNumber,
    /// Postal address.
    Address,
    /// Expiry date.
    Expires,
    /// Internal note.
    StaffNote,
}

impl PatronField {
    /// The field of the record that `field` of the library's form is.
    #[must_use]
    pub const fn of_form(field: FormField) -> Self {
        match field {
            FormField::FirstName => Self::FirstName,
            FormField::PreferredName => Self::PreferredName,
            FormField::Cpf => Self::Cpf,
            FormField::ExternalId => Self::ExternalId,
            FormField::DateOfBirth => Self::DateOfBirth,
            FormField::Email => Self::Email,
            FormField::SecondEmail => Self::SecondEmail,
            FormField::Phone => Self::Phone,
            FormField::Address => Self::Address,
            FormField::StaffNote => Self::StaffNote,
        }
    }
}

/// The fields the portal asks a person who registers (docs/specs/opac/patron-account.md,
/// item 36): a required field that is not one of them waits for the desk.
pub const PORTAL_FIELDS: [FormField; 6] = [
    FormField::FirstName,
    FormField::PreferredName,
    FormField::DateOfBirth,
    FormField::Email,
    FormField::Phone,
    FormField::Address,
];

/// Refuses a record without a field the library requires, among those `asked`
/// (docs/specs/circulation/patron-form.md, items 3 to 7).
///
/// Koha: `BorrowerMandatoryField` in `members/memberentry.pl`, which only the browser checks.
///
/// # Errors
///
/// [`PatronRefusal::RequiredField`] naming the first one, in the order of the form.
pub fn check_form(
    fields: &PatronFields,
    form: PatronForm,
    asked: &[FormField],
) -> Result<(), PatronRefusal> {
    let filled = |field| !asked.contains(&field) || holds(fields, field);
    match form.missing(filled) {
        Some(field) => Err(PatronRefusal::RequiredField(PatronField::of_form(field))),
        None => Ok(()),
    }
}

/// Whether the record has something in `field`.
#[must_use]
pub fn holds(fields: &PatronFields, field: FormField) -> bool {
    let text = |value: Option<&str>| value.is_some_and(|value| !value.trim().is_empty());
    match field {
        FormField::FirstName => text(fields.first_name.as_deref()),
        FormField::PreferredName => text(fields.preferred_name.as_deref()),
        FormField::Cpf => fields.cpf.is_some(),
        FormField::ExternalId => text(fields.external_id.as_deref()),
        FormField::DateOfBirth => fields.date_of_birth.is_some(),
        FormField::Email => text(fields.email.as_deref()),
        FormField::SecondEmail => text(fields.second_email.as_deref()),
        FormField::Phone => text(fields.phone.as_deref()),
        FormField::Address => text(fields.address.as_deref()),
        FormField::StaffNote => text(fields.staff_note.as_deref()),
    }
}

/// Empties `field` of the record (docs/specs/circulation/patron-form.md, item 29).
pub fn erase(fields: &mut PatronFields, field: FormField) {
    match field {
        FormField::FirstName => fields.first_name = None,
        FormField::PreferredName => fields.preferred_name = None,
        FormField::Cpf => fields.cpf = None,
        FormField::ExternalId => fields.external_id = None,
        FormField::DateOfBirth => fields.date_of_birth = None,
        FormField::Email => fields.email = None,
        FormField::SecondEmail => fields.second_email = None,
        FormField::Phone => fields.phone = None,
        FormField::Address => fields.address = None,
        FormField::StaffNote => fields.staff_note = None,
    }
}

/// Fluent key of why the template of the desk form was refused.
const fn template_key(
    problem: elzevir_domain::patron_template::PatronTemplateProblem,
) -> &'static str {
    use elzevir_domain::patron_template::PatronTemplateProblem as P;
    match problem {
        P::Sections => "patron-template-error-sections",
        P::SectionName => "patron-template-error-section-name",
        P::Label(_) => "patron-template-error-label",
        P::Help(_) => "patron-template-error-help",
        P::Starting(_) => "patron-template-error-starting",
        P::Demand(_) => "patron-template-error-demand",
        P::Twice(_) => "patron-template-error-twice",
    }
}

/// Why a patron command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum PatronRefusal {
    /// A field is empty when required, too long or malformed.
    #[error("the field {0:?} is not valid")]
    BadField(PatronField),
    /// A field the library requires is empty (docs/specs/circulation/patron-form.md).
    #[error("the library requires the field {0:?}")]
    RequiredField(PatronField),
    /// The category name is empty or too long, or its period out of range.
    #[error("the category is not valid")]
    BadCategory,
    /// Another category has this name.
    #[error("another category has this name")]
    CategoryNameTaken,
    /// The category has patrons, so it stays.
    #[error("the category has patrons")]
    CategoryInUse,
    /// Another patron has this card number.
    #[error("another patron has this card number")]
    CardnumberTaken,
    /// The card number has not the length the library chose
    /// (docs/specs/circulation/patrons.md, item 54).
    #[error("the card number has not the length of the library's")]
    CardnumberLength,
    /// The person is older than the library registers
    /// (docs/specs/circulation/patrons.md, item 64).
    #[error("the person is older than the library registers")]
    AboveAgeLimit,
    /// The person is older than the library registers on the portal (item 65).
    #[error("the person is older than the library registers on the portal")]
    AbovePortalAgeLimit,
    /// The person's age is not one of the category's
    /// (docs/specs/circulation/category-ages.md, items 5, 6 and 8).
    #[error("the age is not one of the category's")]
    OutsideCategoryAges(OutsideAges),
    /// The same on the portal, where the person chooses no category (item 8).
    #[error("the age is not one the portal takes")]
    OutsidePortalAges(OutsideAges),
    /// The ages of a category cannot be kept (item 2).
    #[error("the ages of the category are not valid: {0}")]
    BadCategoryAges(BadCategoryAges),
    /// Another patron has this CPF.
    #[error("another patron has this CPF")]
    CpfTaken,
    /// Another patron has this external identifier (docs/specs/circulation/patrons.md, item 47).
    #[error("another patron has this external identifier")]
    ExternalIdTaken,
    /// The lengths or the days of a field's format leave no value
    /// (docs/specs/circulation/patron-attributes.md, item 21).
    #[error("the format of the field takes no value")]
    BadFieldFormat,
    /// A sensitive field does not say what the library needs it for, or says too much.
    #[error("the field of sensitive data does not say what it is needed for")]
    BadFieldPurpose,
    /// A field stops being sensitive, and who changed it did not say that its values may
    /// show.
    #[error("the field holds sensitive data, and nobody said that it may show")]
    FieldStaysSensitive,
    /// No such category.
    #[error("no such patron category")]
    UnknownCategory,
    /// No such branch.
    #[error("no such branch")]
    UnknownBranch,
    /// No such patron.
    #[error("no such patron")]
    UnknownPatron,
    /// The patron is of a branch whose patrons the staff account does not see
    /// (docs/specs/operations/staff-profiles.md, item 42b).
    #[error("this staff account does not see the patrons of branch {}", .0.0)]
    OtherBranch(BranchId),
    /// The template of the desk form cannot be kept as written
    /// (docs/specs/circulation/patron-form.md, items 18 to 24).
    #[error(transparent)]
    Template(#[from] elzevir_domain::patron_template::PatronTemplateProblem),
    /// The patron changed since the form was read.
    #[error("the patron changed since it was read")]
    Stale,
    /// Someone else changed the part a form edits since the form was opened: a category, or
    /// the notices or guarantors of a patron.
    #[error("someone else changed it since it was read")]
    FormStale,
    /// The patron still has Items on loan (Koha: `anonymize` refuses with issues).
    #[error("the patron still has Items on loan")]
    HasLoans,
    /// The patron still has holds.
    #[error("the patron still has holds")]
    HasHolds,
    /// Something happened with the record, so it is not deleted; the first kind found
    /// (docs/specs/circulation/lgpd.md, item 41).
    #[error("the record has movement: {0:?}")]
    HasMovement(elzevir_data::personal_data::Movement),
    /// The field's name is empty or too long.
    #[error("the field name is not valid")]
    BadFieldName,
    /// Another field has this name.
    #[error("another field has this name")]
    FieldNameTaken,
    /// The list has no option, too many, or an empty, long or repeated label.
    #[error("the field options are not valid")]
    BadFieldOptions,
    /// Patrons hold values, so the field keeps its kind.
    #[error("patrons hold values, so the kind stays")]
    FieldKindInUse,
    /// A patron holds two values, so the field stays repeatable.
    #[error("a patron holds two values of this field")]
    FieldHasRepeats,
    /// Two patrons share a value, so the field cannot become unique.
    #[error("two patrons share a value of this field")]
    FieldHasShared,
    /// A patron holds an option that the change removes.
    #[error("a patron holds an option that would be removed")]
    FieldOptionInUse,
    /// Patrons hold values for the field, so it stays.
    #[error("patrons hold values for this field")]
    FieldInUse,
    /// Card designs print the field, so it stays printed on cards and is not deleted
    /// (patron-cards.md, item 15).
    #[error("{designs} card designs print this field")]
    FieldPrintedOnCards {
        /// How many card designs print it.
        designs: u32,
    },
    /// No such field, or an option of another field.
    #[error("no such patron field")]
    UnknownField,
    /// Days before the due date outside 1 to 30.
    #[error("the days before the due date are 1 to 30")]
    DueNoticeDays,
    /// A digest of the checkout or check-in message, which has none.
    #[error("the checkout and check-in messages have no digest")]
    DueNoticeDigest,
    /// The guarantors break a rule (docs/specs/circulation/guarantors.md, item 4).
    #[error("{0}")]
    Guarantors(elzevir_domain::guarantor::GuarantorRefusal),
    /// The values of an additional field break its rule.
    #[error("the values of a patron field are not valid: {1:?}")]
    BadExtra(
        elzevir_domain::patron::PatronFieldId,
        crate::patron_fields::ExtraProblem,
    ),
    /// A patron on file has the name and date of birth of the person enrolling
    /// (docs/specs/opac/patron-account.md, item 37).
    #[error("a patron with these details may already exist")]
    PossibleDuplicate,
    /// A patron on file has the e-mail address of the person enrolling (item 37a).
    #[error("a patron with this e-mail address already exists")]
    EmailTaken,
    /// No card number is left to give (item 38).
    #[error("no card number is left")]
    NoCardnumber,
    /// The registration's link is unknown, used or past its time (item 43).
    #[error("the registration link no longer works")]
    RegistrationGone,
    /// The new card number is the patron's own (item 29).
    #[error("the patron already has this card number")]
    SameCardnumber,
    /// No patron on file has or had the card number typed to merge (item 35).
    #[error("no patron has or had this card number")]
    NoCardholder,
    /// The card number typed to merge is the record's own (item 35).
    #[error("the record cannot merge with itself")]
    MergeWithItself,
    /// The patron has no request to change their details, or to erase their data, that
    /// waits (docs/specs/opac/patron-account.md, items 51, 81 and 82).
    #[error("no request of the patron waits")]
    NoDetailRequest,
    /// A message without text, or over [`crate::patron_messages::MAX_TEXT`].
    #[error("a message has from 1 to 2000 characters")]
    MessageText,
    /// No such message of this patron.
    #[error("no such message")]
    UnknownMessage,
    /// Someone ended the message before.
    #[error("the message already ended")]
    MessageEnded,
    /// The patron is no longer in the category new patrons wait in
    /// (docs/specs/opac/patron-account.md, item 40c).
    #[error("the registration no longer waits")]
    RegistrationNotWaiting,
    /// The patron cannot renew their own enrolment now
    /// (docs/specs/circulation/self-renewal.md, item 4).
    #[error("the patron cannot renew their own enrolment: {0:?}")]
    OwnRenewal(SelfRenewalBlock),
    /// The rule of the renewal by the patron has a value over its limit (item 2 there).
    #[error("the renewal by the patron is not valid: {0}")]
    BadSelfRenewal(BadSelfRenewal),
    /// The reason for declining to erase a patron's data is empty or too long (item 82).
    #[error("declining needs a reason that fits")]
    BadErasureAnswer,
    /// A slice of a batch without patrons, or with more than
    /// [`crate::patron_batches::SLICE`].
    #[error("a slice of a batch has from 1 to 500 patrons")]
    BatchSize,
    /// No such batch of patrons.
    #[error("no such batch")]
    UnknownBatch,
    /// The batch ended, or began to be undone, so it takes no more patrons.
    #[error("the batch takes no more patrons")]
    BatchEnded,
    /// The batch was undone before (docs/specs/circulation/patron-batches.md, item 18).
    #[error("the batch was already undone")]
    BatchUndone,
}

impl PatronRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadField(PatronField::Cardnumber) => "patron-error-cardnumber",
            Self::BadField(PatronField::Surname) => "patron-error-surname",
            Self::BadField(PatronField::FirstName) => "patron-error-first-name",
            Self::BadField(PatronField::PreferredName) => "patron-error-preferred-name",
            Self::BadField(PatronField::Cpf) => "patron-error-cpf",
            Self::BadField(PatronField::ExternalId) => "patron-error-external-id",
            Self::BadField(PatronField::DateOfBirth) => "patron-error-date-of-birth",
            Self::BadField(PatronField::Email) => "patron-error-email",
            Self::BadField(PatronField::SecondEmail) => "patron-error-second-email",
            Self::BadField(PatronField::Phone) => "patron-error-phone",
            Self::BadField(PatronField::MobileNumber) => "patron-error-mobile-number",
            Self::BadField(PatronField::Address) => "patron-error-address",
            Self::BadField(PatronField::Expires) => "patron-error-expires",
            Self::BadField(PatronField::StaffNote) => "patron-error-staff-note",
            Self::RequiredField(PatronField::FirstName) => "patron-required-first-name",
            Self::RequiredField(PatronField::Cpf) => "patron-required-cpf",
            Self::RequiredField(PatronField::ExternalId) => "patron-required-external-id",
            Self::RequiredField(PatronField::DateOfBirth) => "patron-required-date-of-birth",
            Self::RequiredField(PatronField::Email) => "patron-required-email",
            Self::RequiredField(PatronField::SecondEmail) => "patron-required-second-email",
            Self::RequiredField(PatronField::Phone) => "patron-required-phone",
            Self::RequiredField(PatronField::Address) => "patron-required-address",
            Self::RequiredField(PatronField::StaffNote) => "patron-required-staff-note",
            // The rest is not for the library to require, so no check names it.
            Self::RequiredField(_) => "patron-required-other",
            Self::BadCategory => "patron-error-category",
            Self::CategoryNameTaken => "patron-error-category-taken",
            Self::CategoryInUse => "patron-error-category-in-use",
            Self::CardnumberTaken => "patron-error-cardnumber-taken",
            Self::CardnumberLength => "patron-error-cardnumber-length",
            Self::AboveAgeLimit => "patron-error-age-limit",
            Self::AbovePortalAgeLimit => "opac-registration-age-limit",
            Self::OutsideCategoryAges(_) => "category-ages-error-outside",
            Self::OutsidePortalAges(_) => "opac-category-ages-error-outside",
            Self::BadCategoryAges(BadCategoryAges::Age) => "category-ages-error-age",
            Self::BadCategoryAges(BadCategoryAges::Order) => "category-ages-error-order",
            Self::BadCategoryAges(BadCategoryAges::NextWithoutLimit) => {
                "category-ages-error-no-limit"
            }
            Self::BadCategoryAges(BadCategoryAges::Next) => "category-ages-error-next",
            Self::CpfTaken => "patron-error-cpf-taken",
            Self::ExternalIdTaken => "patron-error-external-id-taken",
            Self::UnknownCategory => "patron-error-unknown-category",
            Self::UnknownBranch => "patron-error-unknown-branch",
            Self::UnknownPatron => "patron-error-unknown",
            Self::OtherBranch(_) => "patron-error-other-branch",
            Self::Template(problem) => template_key(problem),
            Self::Stale => "patron-error-stale",
            Self::FormStale => "form-stale",
            Self::HasLoans => "patron-error-has-loans",
            Self::HasHolds => "patron-error-has-holds",
            Self::HasMovement(_) => "patron-error-has-movement",
            Self::BadFieldName => "patron-field-error-name",
            Self::FieldNameTaken => "patron-field-error-name-taken",
            Self::BadFieldFormat => "patron-field-error-format",
            Self::BadFieldPurpose => "patron-field-error-purpose",
            Self::FieldStaysSensitive => "patron-field-error-stays-sensitive",
            Self::BadFieldOptions => "patron-field-error-options",
            Self::FieldKindInUse => "patron-field-error-kind-in-use",
            Self::FieldHasRepeats => "patron-field-error-repeats",
            Self::FieldHasShared => "patron-field-error-shared",
            Self::FieldOptionInUse => "patron-field-error-option-in-use",
            Self::FieldInUse => "patron-field-error-in-use",
            Self::FieldPrintedOnCards { .. } => "patron-field-error-printed-on-cards",
            Self::UnknownField => "patron-field-error-unknown",
            Self::DueNoticeDays => "due-notices-error-days",
            Self::DueNoticeDigest => "due-notices-error-digest",
            Self::BadExtra(_, problem) => problem.message_key(),
            Self::Guarantors(refusal) => crate::guarantors::message_key(refusal),
            Self::PossibleDuplicate => "opac-registration-duplicate",
            Self::EmailTaken => "opac-registration-email-taken",
            Self::NoCardnumber => "opac-registration-no-cardnumber",
            Self::RegistrationGone => "opac-registration-gone",
            Self::SameCardnumber => "patron-error-same-cardnumber",
            Self::NoCardholder => "patron-error-no-cardholder",
            Self::MergeWithItself => "patron-error-merge-itself",
            Self::NoDetailRequest => "patron-error-no-detail-request",
            Self::MessageText => "patron-error-message-text",
            Self::UnknownMessage => "patron-error-unknown-message",
            Self::MessageEnded => "patron-error-message-ended",
            Self::RegistrationNotWaiting => "patron-error-registration-not-waiting",
            Self::OwnRenewal(block) => crate::self_renewal::message_key(block),
            Self::BadSelfRenewal(BadSelfRenewal::Days) => "self-renewal-error-days",
            Self::BadSelfRenewal(BadSelfRenewal::Debt) => "self-renewal-error-debt",
            Self::BadSelfRenewal(BadSelfRenewal::Text) => "self-renewal-error-text",
            Self::BadErasureAnswer => "patron-error-erasure-answer",
            Self::BatchSize => "patron-error-batch-size",
            Self::UnknownBatch => "patron-error-unknown-batch",
            Self::BatchEnded => "patron-error-batch-ended",
            Self::BatchUndone => "patron-error-batch-undone",
        }
    }
}

/// The category change as stored: the name trimmed, a zero limit dropped.
///
/// # Errors
///
/// [`PatronRefusal::BadCategory`] for an empty or long name, a period of 0 or more
/// than [`MAX_ENROLMENT_MONTHS`] months, or a negative limit.
pub fn checked_category(change: CategoryChange) -> Result<CategoryChange, PatronRefusal> {
    let valid = |name: String, enrolment: Enrolment| {
        let name = required(&name, MAX_NAME).ok_or(PatronRefusal::BadCategory)?;
        if let Enrolment::Months(months) = enrolment
            && !(1..=MAX_ENROLMENT_MONTHS).contains(&months)
        {
            return Err(PatronRefusal::BadCategory);
        }
        Ok((name, enrolment))
    };
    Ok(match change {
        CategoryChange::Create { name, enrolment } => {
            let (name, enrolment) = valid(name, enrolment)?;
            CategoryChange::Create { name, enrolment }
        }
        CategoryChange::Update {
            category,
            name,
            enrolment,
            read,
        } => {
            let (name, enrolment) = valid(name, enrolment)?;
            CategoryChange::Update {
                category,
                name,
                enrolment,
                read,
            }
        }
        CategoryChange::Delete(category) => CategoryChange::Delete(category),
        change @ (CategoryChange::SetExpiryNotice { .. }
        | CategoryChange::SetLongOverdue { .. }
        | CategoryChange::SetShelfPickup { .. }
        | CategoryChange::SetWaiting { .. }
        | CategoryChange::SetSuggests { .. }
        | CategoryChange::SetSends { .. }) => change,
        CategoryChange::SetSelfRenewal {
            category,
            rule,
            read,
        } => CategoryChange::SetSelfRenewal {
            category,
            rule: rule.checked().map_err(PatronRefusal::BadSelfRenewal)?,
            read,
        },
        CategoryChange::SetAges {
            category,
            ages,
            read,
        } => CategoryChange::SetAges {
            category,
            ages: ages
                .checked(category)
                .map_err(PatronRefusal::BadCategoryAges)?,
            read,
        },
        CategoryChange::SetGuarantee {
            category,
            rule,
            may_guarantee,
            limits,
        } => {
            // A zero limit is off, as Koha's `||` falls through a category's zero.
            let limit = |limit: Option<Money>| match limit {
                Some(Money(cents)) if cents < 0 => Err(PatronRefusal::BadCategory),
                Some(Money(0)) | None => Ok(None),
                limit => Ok(limit),
            };
            CategoryChange::SetGuarantee {
                category,
                rule,
                may_guarantee,
                limits: elzevir_domain::guarantor::GuaranteeLimits {
                    guarantees: limit(limits.guarantees)?,
                    family: limit(limits.family)?,
                },
            }
        }
    })
}

/// The patron fields as stored: texts trimmed, empty optional ones dropped.
///
/// # Errors
///
/// [`PatronRefusal::BadField`] naming the first field that breaks its rule.
pub fn checked_patron(fields: PatronFields) -> Result<PatronFields, PatronRefusal> {
    let bad = PatronRefusal::BadField;
    let cardnumber =
        required(&fields.cardnumber, MAX_CARDNUMBER).ok_or(bad(PatronField::Cardnumber))?;
    let surname = required(&fields.surname, MAX_NAME).ok_or(bad(PatronField::Surname))?;
    let first_name = optional(fields.first_name.as_deref(), MAX_NAME)
        .map_err(|()| bad(PatronField::FirstName))?;
    // Koha: `Koha::Patron::store` copies the first name when there is no other; here there
    // is none, so correcting the first name never leaves an old copy in use.
    let preferred_name = optional(fields.preferred_name.as_deref(), MAX_NAME)
        .map_err(|()| bad(PatronField::PreferredName))?
        .filter(|name| Some(name) != first_name.as_ref());
    let external_id = checked_external_id(fields.external_id.as_deref())?;
    let email = checked_email(fields.email.as_deref()).map_err(|()| bad(PatronField::Email))?;
    // One address typed twice is one address (patrons.md, item 75).
    let second_email = checked_email(fields.second_email.as_deref())
        .map_err(|()| bad(PatronField::SecondEmail))?
        .filter(|second| {
            email
                .as_ref()
                .is_none_or(|first| first.to_lowercase() != second.to_lowercase())
        });
    if fields
        .date_of_birth
        .is_some_and(|born| born > fields.enrolled)
    {
        return Err(bad(PatronField::DateOfBirth));
    }
    if fields.expires.is_some_and(|day| day < fields.enrolled) {
        return Err(bad(PatronField::Expires));
    }
    Ok(PatronFields {
        cardnumber,
        surname,
        first_name,
        preferred_name,
        external_id,
        email,
        second_email,
        phone: optional(fields.phone.as_deref(), MAX_PHONE)
            .map_err(|()| bad(PatronField::Phone))?,
        address: optional(fields.address.as_deref(), MAX_ADDRESS)
            .map_err(|()| bad(PatronField::Address))?,
        staff_note: optional(fields.staff_note.as_deref(), MAX_NOTE)
            .map_err(|()| bad(PatronField::StaffNote))?,
        ..fields
    })
}

/// An e-mail address as stored, trimmed, and none when empty; an error when it is too
/// long or has no `@` between two texts.
pub(crate) fn checked_email(email: Option<&str>) -> Result<Option<String>, ()> {
    let email = optional(email, MAX_EMAIL)?;
    let whole = email.as_deref().is_none_or(|email| {
        email
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
    });
    whole.then_some(email).ok_or(())
}

/// The external identifier as stored: trimmed, and none when empty.
///
/// # Errors
///
/// [`PatronRefusal::BadField`] when it is longer than [`MAX_EXTERNAL_ID`] or has a control character.
pub fn checked_external_id(text: Option<&str>) -> Result<Option<String>, PatronRefusal> {
    let bad = PatronRefusal::BadField(PatronField::ExternalId);
    match optional(text, MAX_EXTERNAL_ID) {
        Ok(Some(id)) if id.chars().any(char::is_control) => Err(bad),
        kept => kept.map_err(|()| bad),
    }
}

/// Most patrons a search returns.
pub const MAX_SEARCH_ROWS: usize = 50;
/// Fewest characters a search by name needs.
pub const MIN_NAME_SEARCH: usize = 2;

/// A patron as the record shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patron {
    /// The patron.
    pub id: PatronId,
    /// Version to send back with an edit.
    pub row_version: i64,
    /// Every field, with the expiry filled in.
    pub fields: PatronFields,
    /// Name of the home branch.
    pub branch_name: String,
    /// Name of the category.
    pub category_name: String,
    /// Whether the patron has an OPAC password.
    pub has_password: bool,
    /// The values of the additional fields, by field name, as the record shows them.
    pub extra_lines: Vec<crate::patron_fields::ExtraLine>,
    /// The sensitive fields with a value, which `fields` leaves out
    /// (docs/specs/circulation/patron-attributes.md, item 28).
    pub covered: Vec<elzevir_domain::patron::PatronFieldId>,
    /// Where the notices go, by the library's choice between the two e-mail addresses
    /// (docs/specs/circulation/patrons.md, item 76).
    pub notice_email: Option<String>,
    /// The patron's guarantors and guarantees (docs/specs/circulation/guarantors.md).
    pub guarantors: crate::guarantors::Guarantors,
    /// The notices before and on the due date the patron wants
    /// (docs/specs/circulation/due-notices.md).
    pub due_notices: elzevir_domain::due_notice::DueNotices,
    /// Whether the patron's loans are renewed automatically
    /// (docs/specs/circulation/automatic-renewal.md, item 2).
    pub auto_renew: bool,
    /// The language the patron asked the library's messages in; `None` is the library's
    /// (docs/specs/circulation/notice-language.md, item 1).
    pub notice_language: Option<Language>,
    /// The last day the patron was active, by what the library counts; `None` while it
    /// counts nothing (docs/specs/circulation/lgpd.md, item 62).
    pub last_active: Option<Date>,
}

/// The mark of what the form of a patron's notices shows
/// (docs/specs/circulation/due-notices.md).
#[must_use]
pub fn notices_mark(
    notices: &elzevir_domain::due_notice::DueNotices,
    language: Option<Language>,
) -> ReadMark {
    ReadMark::of(&(notices, language))
}

/// Shortest OPAC password (docs/specs/opac/patron-account.md, item 3).
pub const MIN_PASSWORD_CHARS: usize = 8;

/// Longest OPAC password; bounds the work of hashing.
pub const MAX_PASSWORD_CHARS: usize = 128;

/// Why a patron's OPAC password is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasswordRefusal {
    /// Shorter than [`MIN_PASSWORD_CHARS`].
    #[error("the password is too short")]
    TooShort,
    /// Longer than [`MAX_PASSWORD_CHARS`].
    #[error("the password is too long")]
    TooLong,
    /// The same as the card number or the CPF.
    #[error("the password repeats the card number or the CPF")]
    Guessable,
}

/// Checks a new OPAC password for the patron with `fields` (spec, item 3).
///
/// # Errors
/// [`PasswordRefusal`] with the rule it breaks.
pub fn check_password(password: &str, fields: &PatronFields) -> Result<(), PasswordRefusal> {
    check_password_of(password, &fields.cardnumber, fields.cpf.as_ref())
}

/// [`check_password`] for the patron with this card number and CPF.
///
/// # Errors
/// [`PasswordRefusal`] when the password breaks the rule.
pub fn check_password_of(
    password: &str,
    cardnumber: &str,
    cpf: Option<&Cpf>,
) -> Result<(), PasswordRefusal> {
    let length = password.chars().count();
    if length < MIN_PASSWORD_CHARS {
        return Err(PasswordRefusal::TooShort);
    }
    if length > MAX_PASSWORD_CHARS {
        return Err(PasswordRefusal::TooLong);
    }
    let digits: String = password.chars().filter(char::is_ascii_digit).collect();
    let same_cpf = cpf.is_some_and(|cpf| digits.len() == password.len() && digits == cpf.digits());
    if password == cardnumber || same_cpf {
        return Err(PasswordRefusal::Guessable);
    }
    Ok(())
}

/// One page of a patron search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PatronPage {
    /// The patrons of the page, at most [`MAX_SEARCH_ROWS`].
    pub rows: Vec<PatronRow>,
    /// How many patrons the search found in all.
    pub total: u64,
}

/// One line of a patron search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronRow {
    /// The patron.
    pub id: PatronId,
    /// Library card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// The name the library calls the person by: the preferred name, or the first name.
    pub first_name: Option<String>,
    /// The first name of who has a preferred name.
    pub other_first_name: Option<String>,
    /// Name of the category.
    pub category_name: String,
    /// Last day of the enrolment.
    pub expires: Date,
    /// Name of the patron's home branch.
    pub branch_name: String,
    /// When each open loan is due.
    pub loans_due: Vec<Zoned>,
    /// Open holds.
    pub holds: u32,
    /// Holds set aside, waiting for the patron.
    pub holds_waiting: u32,
    /// Day of the enrolment.
    pub enrolled: Date,
    /// Whether returns are kept in the reading history.
    pub reading_history: ReadingHistory,
    /// What the patron owes.
    pub owed: Money,
}

/// A patron category with how many patrons it has.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one box of the category that staff tick on its own"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronCategory {
    /// The category.
    pub id: PatronCategoryId,
    /// Its name.
    pub name: String,
    /// Its period.
    pub enrolment: Enrolment,
    /// How many patrons are in it.
    pub patrons: u64,
    /// Whether its patrons have guarantors.
    pub guarantee: elzevir_domain::guarantor::GuaranteeRule,
    /// Whether its patrons may be guarantors.
    pub may_guarantee: bool,
    /// Its limits on the family's debt.
    pub limits: elzevir_domain::guarantor::GuaranteeLimits,
    /// Whether every patron is told that the enrolment is about to end.
    pub expiry_notice: bool,
    /// How its patrons renew their own enrolment.
    pub self_renewal: SelfRenewal,
    /// Its ages, and where who grows past them goes.
    pub ages: CategoryAges,
    /// What enrolling and renewing cost, when they do
    /// (docs/specs/circulation/enrolment-fee.md).
    pub fee: Option<Money>,
    /// Whether the periodic run never declares its patrons' overdue Items lost.
    pub long_overdue_spared: bool,
    /// Whether its patrons may pick a hold up where the title is on the shelf, whatever the
    /// library chose.
    pub shelf_pickup_allowed: bool,
    /// Whether new patrons who enrol themselves on the OPAC wait here
    /// (docs/specs/opac/patron-account.md, item 35).
    pub registration_waits: bool,
    /// Whether patrons of the category suggest purchases on the OPAC; `None` where the
    /// library marked nothing and the server's file decides
    /// (docs/specs/acquisitions/suggestions.md, item 5).
    pub may_suggest: Option<bool>,
    /// Whether they send works to the repository
    /// (docs/specs/repository/academic-output.md, item 14).
    pub sends_works: bool,
}

impl PatronCategory {
    /// The mark of what the form of the list of categories shows. The ages and the renewal
    /// have a form and a mark of their own, and the fee is set elsewhere.
    #[must_use]
    pub fn mark(&self) -> ReadMark {
        ReadMark::of(&(
            (&self.name, self.enrolment),
            (self.guarantee, self.may_guarantee, self.limits),
            (self.expiry_notice, self.long_overdue_spared),
            (self.shelf_pickup_allowed, self.registration_waits),
            (self.may_suggest, self.sends_works),
        ))
    }
}

/// What a patron search looks for: a card number, a CPF or an external identifier exactly,
/// and the words of a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronQuery {
    /// The text trimmed, compared whole to the card number and to the external identifier.
    pub cardnumber: String,
    /// The CPF, when the text is one.
    pub cpf: Option<Cpf>,
    /// The text to find inside names, when it is long enough.
    pub name: Option<String>,
}

impl PatronQuery {
    /// Reads what was typed; `None` when nothing was.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Some(Self {
            cardnumber: text.to_owned(),
            cpf: Cpf::parse(text).ok(),
            name: (text.chars().count() >= MIN_NAME_SEARCH).then(|| text.to_owned()),
        })
    }
}

/// A patron suggested while someone types a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronSuggestion {
    /// The patron.
    pub id: PatronId,
    /// Library card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// The name the library calls the person by.
    pub first_name: Option<String>,
    /// Name of the category.
    pub category_name: String,
    /// Name of the patron's home branch, in a library with more than one.
    pub branch_name: Option<String>,
}

/// Why the patron desk could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatronDeskError {
    /// The command was refused.
    #[error(transparent)]
    Refused(#[from] PatronRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("patrons unavailable: {0}")]
    Unavailable(String),
}

/// What the staff screens read and write about patrons. The web layer reaches patrons only
/// through this port.
pub trait PatronDesk: Send + Sync {
    /// Runs one command as `actor`.
    ///
    /// # Errors
    ///
    /// [`PatronDeskError::Refused`] with the refusal, or why storage failed.
    fn apply(
        &self,
        actor: StaffId,
        command: PatronCommand,
    ) -> Result<PatronOutput, PatronDeskError>;

    /// One patron.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn patron(&self, id: PatronId) -> Result<Option<Patron>, PatronDeskError>;

    /// The home branch of the patron, when `actor` does not see the patrons of that branch
    /// (docs/specs/operations/staff-profiles.md, item 42b); `None` for a patron they see and
    /// for one that does not exist.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn out_of_sight(
        &self,
        actor: StaffId,
        id: PatronId,
    ) -> Result<Option<BranchId>, PatronDeskError>;

    /// Those of `patrons` whom `actor` does not see, each with their home branch, for a list
    /// that has them among others (docs/specs/operations/staff-profiles.md, item 42c).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn elsewhere(
        &self,
        actor: StaffId,
        patrons: &[PatronId],
    ) -> Result<BTreeMap<PatronId, BranchId>, PatronDeskError>;

    /// The first page of [`PatronDesk::search_page`].
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn search(
        &self,
        actor: StaffId,
        query: &PatronQuery,
    ) -> Result<Vec<PatronRow>, PatronDeskError> {
        self.search_page(actor, query, 0).map(|page| page.rows)
    }

    /// The patrons whose card number, former card number or CPF is the query; only when
    /// none is, those with every typed word at the beginning of a word of their name or
    /// searchable additional fields; only when none is, those who have the text inside one
    /// of these. By surname, at most [`MAX_SEARCH_ROWS`] after skipping `offset`, with the
    /// total found (docs/specs/circulation/patrons.md, items 10 and 52). Only patrons that
    /// `actor` sees are found and counted, and nothing says that others exist
    /// (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn search_page(
        &self,
        actor: StaffId,
        query: &PatronQuery,
        offset: usize,
    ) -> Result<PatronPage, PatronDeskError>;

    /// Up to `limit` patrons with every word of `text` at the beginning of a word of their
    /// name, by surname. Only the text index answers, so it costs the same whether or not
    /// anybody is found (docs/specs/interface/bar-suggestions.md, item 16). Only patrons that
    /// `actor` sees are suggested (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn suggest(
        &self,
        actor: StaffId,
        text: &str,
        limit: usize,
    ) -> Result<Vec<PatronSuggestion>, PatronDeskError>;

    /// Everything kept about the patron, as one JSON document
    /// (docs/specs/circulation/lgpd.md, item 9); `None` when there is no such patron.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn export(&self, id: PatronId) -> Result<Option<serde_json::Value>, PatronDeskError>;

    /// What the library or the person did with the record, each kind once; none means it
    /// may be deleted as made by mistake (docs/specs/circulation/lgpd.md, item 41).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn movement(
        &self,
        id: PatronId,
    ) -> Result<Vec<elzevir_data::personal_data::Movement>, PatronDeskError>;

    /// Every category, by name.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn categories(&self) -> Result<Vec<PatronCategory>, PatronDeskError>;

    /// Every additional field, by name, with its options in order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn fields(&self) -> Result<Vec<crate::patron_fields::PatronFieldLine>, PatronDeskError>;

    /// What the patron has in the sensitive fields, for who may see it and asked
    /// ([`PatronCommand::RevealSensitive`]).
    ///
    /// # Errors
    ///
    /// [`PatronDeskError::Unavailable`] when the database does not answer.
    fn sensitive_values(
        &self,
        patron: PatronId,
    ) -> Result<Vec<crate::patron_fields::PatronExtra>, PatronDeskError>;

    /// How many patrons hold a value outside the format of each additional field; only the
    /// fields with any (docs/specs/circulation/patron-attributes.md, item 23).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn values_outside_format(
        &self,
    ) -> Result<Vec<(elzevir_domain::patron::PatronFieldId, u64)>, PatronDeskError>;

    /// The template of the desk form of `category`, its own or the Standard one, with every
    /// field; the Standard one without a category
    /// (docs/specs/circulation/patron-form.md, items 15 to 30).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn form_template(
        &self,
        category: Option<PatronCategoryId>,
    ) -> Result<crate::patron_template::KeptPatronTemplate, PatronDeskError>;

    /// The categories that have a template of their own (item 25).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn categories_with_template(&self) -> Result<Vec<PatronCategoryId>, PatronDeskError>;

    /// The patron's guarantors and guarantees
    /// (docs/specs/circulation/guarantors.md, item 6).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn guarantors(&self, id: PatronId) -> Result<crate::guarantors::Guarantors, PatronDeskError>;

    /// The library's list of relationships, in order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn relationships(&self) -> Result<Vec<String>, PatronDeskError>;

    /// The patrons on file, not anonymized, who may be the person typed at the desk, by
    /// surname (docs/specs/circulation/patrons.md, item 18c): at most
    /// [`MAX_DUPLICATES`], with how many there are in all. Only those `actor` sees.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn possible_duplicates(
        &self,
        actor: StaffId,
        typed: &TypedPerson,
    ) -> Result<PossibleDuplicates, PatronDeskError>;
}

/// Most possible duplicates listed on the form (patrons.md, item 18c).
pub const MAX_DUPLICATES: usize = 10;

/// What was typed at the desk that the duplicate rule compares (patrons.md, item 18c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedPerson {
    /// Surname.
    pub surname: String,
    /// Given name; `None` when not typed.
    pub first_name: Option<String>,
    /// Date of birth; `None` when not typed.
    pub date_of_birth: Option<Date>,
}

/// A patron on file who may be the person typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PossibleDuplicate {
    /// The patron.
    pub id: PatronId,
    /// Card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// Given name.
    pub first_name: Option<String>,
    /// Date of birth.
    pub date_of_birth: Option<Date>,
}

/// The possible duplicates of a person typed at the desk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PossibleDuplicates {
    /// The first [`MAX_DUPLICATES`], by surname, given name and card number.
    pub patrons: Vec<PossibleDuplicate>,
    /// How many there are in all.
    pub total: usize,
}

/// `text` trimmed, when it is not empty and fits in `max` characters.
fn required(text: &str, max: usize) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty() && trimmed.chars().count() <= max).then(|| trimmed.to_owned())
}

/// `text` trimmed, `None` when empty; `Err` when longer than `max` characters.
fn optional(text: Option<&str>, max: usize) -> Result<Option<String>, ()> {
    match text.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) if text.chars().count() > max => Err(()),
        Some(text) => Ok(Some(text.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn fields() -> PatronFields {
        PatronFields {
            cardnumber: " 000123 ".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("  ".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: Some(date(2010, 5, 1)),
            email: Some(" ana@example.org ".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch: BranchId(1),
            category: PatronCategoryId(1),
            enrolled: date(2026, 11, 19),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::default(),
            extra: Vec::new(),
        }
    }

    #[test]
    fn texts_are_trimmed_and_empty_ones_dropped() {
        let checked = checked_patron(fields()).unwrap();
        assert_eq!(checked.cardnumber, "000123");
        assert_eq!(checked.first_name, None);
        assert_eq!(checked.email.as_deref(), Some("ana@example.org"));
        assert_eq!(checked.reading_history, ReadingHistory::NotKept);
    }

    #[test]
    fn each_broken_rule_names_its_field() {
        let refused = |change: fn(&mut PatronFields)| {
            let mut fields = fields();
            change(&mut fields);
            checked_patron(fields).unwrap_err()
        };
        let bad = PatronRefusal::BadField;
        assert_eq!(
            refused(|f| f.cardnumber = " ".to_owned()),
            bad(PatronField::Cardnumber)
        );
        assert_eq!(
            refused(|f| f.cardnumber = "1".repeat(33)),
            bad(PatronField::Cardnumber)
        );
        assert_eq!(
            refused(|f| f.surname = String::new()),
            bad(PatronField::Surname)
        );
        assert_eq!(
            refused(|f| f.email = Some("ana@".to_owned())),
            bad(PatronField::Email)
        );
        assert_eq!(
            refused(|f| f.date_of_birth = Some(date(2026, 11, 20))),
            bad(PatronField::DateOfBirth)
        );
        assert_eq!(
            refused(|f| f.expires = Some(date(2026, 11, 18))),
            bad(PatronField::Expires)
        );
        assert_eq!(
            refused(|f| f.staff_note = Some("x".repeat(1001))),
            bad(PatronField::StaffNote)
        );
    }

    #[test]
    fn a_query_finds_a_cpf_and_names_of_two_characters_or_more() {
        assert_eq!(PatronQuery::parse("  "), None);
        let short = PatronQuery::parse("7").unwrap();
        assert_eq!(short.name, None);
        assert_eq!(short.cardnumber, "7");
        let cpf = PatronQuery::parse(" 529.982.247-25 ").unwrap();
        assert_eq!(
            cpf.cpf.map(|cpf| cpf.digits().to_owned()).as_deref(),
            Some("52998224725")
        );
        assert_eq!(PatronQuery::parse("Silva").unwrap().cpf, None);
    }

    #[test]
    fn a_category_needs_a_name_and_a_period_in_range() {
        let create = |name: &str, enrolment| {
            checked_category(CategoryChange::Create {
                name: name.to_owned(),
                enrolment,
            })
        };
        assert_eq!(
            create(" Estudante ", Enrolment::Months(12)),
            Ok(CategoryChange::Create {
                name: "Estudante".to_owned(),
                enrolment: Enrolment::Months(12),
            })
        );
        assert_eq!(
            create("", Enrolment::Months(12)),
            Err(PatronRefusal::BadCategory)
        );
        assert_eq!(
            create("Estudante", Enrolment::Months(0)),
            Err(PatronRefusal::BadCategory)
        );
        assert_eq!(
            create("Estudante", Enrolment::Months(1000)),
            Err(PatronRefusal::BadCategory)
        );
    }

    #[test]
    fn a_password_is_long_enough_and_not_the_card_or_the_cpf() {
        let mut fields = fields();
        fields.cardnumber = "12345678".to_owned();
        fields.cpf = Some(Cpf::parse("529.982.247-25").unwrap());
        assert_eq!(
            check_password("1234567", &fields),
            Err(PasswordRefusal::TooShort)
        );
        assert_eq!(
            check_password(&"a".repeat(MAX_PASSWORD_CHARS + 1), &fields),
            Err(PasswordRefusal::TooLong)
        );
        assert!(check_password(&"á".repeat(MAX_PASSWORD_CHARS), &fields).is_ok());
        assert_eq!(
            check_password("12345678", &fields),
            Err(PasswordRefusal::Guessable)
        );
        assert_eq!(
            check_password("52998224725", &fields),
            Err(PasswordRefusal::Guessable)
        );
        // The CPF inside a longer password is fine.
        assert!(check_password("cpf52998224725", &fields).is_ok());
        assert!(check_password("leitura-segura", &fields).is_ok());
    }
}
