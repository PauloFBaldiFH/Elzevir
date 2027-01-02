// SPDX-License-Identifier: GPL-3.0-or-later
//! The trail of an entity beyond the catalog (docs/specs/catalog/history.md, section 5):
//! the logged commands that touched it, a page at a time, each described in the
//! language of the screen, and for a changed record, what each part was and became.

use std::collections::BTreeSet;

use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronFieldId;
use serde_json::Value;

use crate::accounts::AccountLineId;
use crate::audit_entities::AuditEntity;
use crate::catalog::CatalogReadError;
use crate::circulation_rules::CirculationCommand;
use crate::commands::WriteCommand;
use crate::patron_fields::SensitiveFields;
use crate::patrons::{PatronCommand, PatronFields, ReadingHistory};
use crate::reports::delivery::Outcome;
use crate::restrictions::StaffRestrictionCommand;
use crate::return_claims::{ClaimSettlement, ReturnClaimCommand};
use crate::sip_terminals::{TerminalCommand, TerminalEntry};

mod profiles;
mod records;
pub mod registers;
mod servers;
mod sign_in;

pub use profiles::{PROFILE_RECORD_KINDS, ProfilePart};
pub use records::{AGENT_HEADING_KINDS, SUBJECT_HEADING_KINDS, VENDOR_RECORD_KINDS, VendorPart};
pub use servers::{SERVER_RECORD_KINDS, ServerPart, server_changes, server_parts};
pub use sign_in::{PROVIDER_RECORD_KINDS, ProviderPart, provider_changes};

/// Lines a page of a trail shows.
pub const TRAIL_PAGE_SIZE: usize = 50;

/// The kinds of command that hold a patron's whole record, so that two of them in a row
/// say what changed.
pub const PATRON_RECORD_KINDS: [&str; 4] = [
    "patrons.add",
    "patrons.add_dependent",
    "patrons.add_alike",
    "patrons.update",
];

/// One logged command in the trail of an entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailEntry {
    /// Its place in the log, which orders the trail.
    pub seq: i64,
    /// The command kind, such as `circ.checkout`.
    pub kind: String,
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC; `None` before the log kept times.
    pub at: Option<String>,
    /// The login of the staff account; `None` without an account (the OPAC, the API, a
    /// periodic run or the command line) or when the account is gone.
    pub actor: Option<String>,
    /// Whether a patron did it on a device of their own
    /// (docs/specs/circulation/self-service.md, item 21).
    pub own_device: bool,
    /// The command, as the log keeps it.
    pub command: String,
}

impl TrailEntry {
    /// The branch the command was given at, when the log says it: the desk of a checkout, a
    /// check-in, a renewal, a transfer, a payment, a void, an Item set aside or what was done
    /// at a cash register. `None` for a
    /// command that holds no desk, one given without a desk (the OPAC, the API) and one this
    /// build does not know. It is never taken from the patron's or the Item's branch
    /// (docs/specs/catalog/history.md, section 5, item 8).
    #[must_use]
    pub fn desk(&self) -> Option<BranchId> {
        // Read by field and not as a whole command: the line of an ended loan or hold lost its
        // patron and keeps its desk (docs/specs/circulation/lgpd.md, item 36).
        let command: Value = serde_json::from_str(&self.command).ok()?;
        let family = command
            .get("Circulation")
            .or_else(|| command.get("Offline"))
            .or_else(|| command.get("Cash"))?;
        let (name, request) = family.as_object()?.iter().next()?;
        // The charge about a request to another library holds the manual charge it is.
        let request = match name.as_str() {
            "ChargeRequest" => request.get("entry")?,
            _ => request,
        };
        let field = match name.as_str() {
            "Checkout" | "Checkin" | "Renew" | "Pay" | "VoidCredit" | "PostManual"
            | "ReduceCharge" | "SetHoldAside" | "Apply" | "ChargeRequest" | "AddRegister"
            | "ChangeRegister" | "Open" | "Move" | "Count" | "Explain" => "desk",
            "Transfer" => "from",
            _ => return None,
        };
        request.get(field)?.as_i64().map(BranchId)
    }
}

/// A page of a trail, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrailPage {
    /// The commands on the page.
    pub entries: Vec<TrailEntry>,
    /// How many commands the whole trail has.
    pub total: usize,
}

/// Port: the trail of an entity. The store implements it.
pub trait TrailReader: Send + Sync {
    /// The commands that touched the entity, newest first, skipping `offset` and taking
    /// at most `limit`, with the trail's total.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn trail(
        &self,
        entity: AuditEntity,
        id: i64,
        offset: usize,
        limit: usize,
    ) -> Result<TrailPage, CatalogReadError>;

    /// The commands of any of `kinds`, whatever they touched, newest first, skipping `offset`
    /// and taking at most `limit`, with their total: the History of a register
    /// ([`registers`]).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn of_kinds(
        &self,
        kinds: &[&str],
        offset: usize,
        limit: usize,
    ) -> Result<TrailPage, CatalogReadError>;

    /// The newest command of one of `kinds` that touched the entity before `seq`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn latest_before(
        &self,
        entity: AuditEntity,
        id: i64,
        seq: i64,
        kinds: &[&str],
    ) -> Result<Option<TrailEntry>, CatalogReadError>;

    /// Whether a command in the trail of one entity also touched another: a hold's or an
    /// account line's with its patron's.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn shares(
        &self,
        entity: (AuditEntity, i64),
        with: (AuditEntity, i64),
    ) -> Result<bool, CatalogReadError>;

    /// The Item with this id, if it still exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item(&self, id: i64) -> Result<Option<TrailItem>, CatalogReadError>;

    /// How much a line of an account was of, when it still exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn account_amount(
        &self,
        line: AccountLineId,
    ) -> Result<Option<elzevir_domain::catalog::Money>, CatalogReadError>;

    /// The name of an entity of the History pages of section 8 with this id, if it still
    /// exists; `None` for any other entity.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn name(&self, entity: AuditEntity, id: i64) -> Result<Option<String>, CatalogReadError>;

    /// The records of the kinds in `entities` that commands of the staff account `actor`
    /// touched, the latest first, each once, at most `limit`; the "Recent" section of a
    /// hub page (interface §22 item 19). It reads only the account's own commands, and at
    /// most [`RECENT_COMMANDS_READ`] of them, so a long bulk task cannot slow the page.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn recent(
        &self,
        actor: crate::staff::StaffId,
        entities: &[AuditEntity],
        limit: usize,
    ) -> Result<Vec<RecentRecord>, CatalogReadError>;
}

/// The most of an account's own latest commands the "Recent" section reads.
pub const RECENT_COMMANDS_READ: usize = 1_000;

/// A record a staff account recently changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentRecord {
    /// Which kind of record.
    pub entity: AuditEntity,
    /// Its id.
    pub id: i64,
    /// When the account last changed it, `YYYY-MM-DDTHH:MM:SSZ`; `None` before the log
    /// kept times.
    pub at: Option<String>,
}

/// The kinds of command that hold an entity's record (or heading), so that two of them
/// in a row say what changed; empty for an entity whose changes name no parts.
#[must_use]
pub fn record_kinds(entity: AuditEntity) -> &'static [&'static str] {
    match entity {
        AuditEntity::Patron => &PATRON_RECORD_KINDS,
        AuditEntity::Vendor => &VENDOR_RECORD_KINDS,
        AuditEntity::SourceServer => &SERVER_RECORD_KINDS,
        AuditEntity::SignInProvider => &PROVIDER_RECORD_KINDS,
        AuditEntity::StaffProfile => &PROFILE_RECORD_KINDS,
        AuditEntity::Agent => &AGENT_HEADING_KINDS,
        AuditEntity::Subject => &SUBJECT_HEADING_KINDS,
        _ => &[],
    }
}

/// An Item, as its History names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailItem {
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
}

/// A part of a patron's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PatronPart {
    /// The card number.
    CardNumber,
    /// The surname.
    Surname,
    /// The first name.
    FirstName,
    /// The name the person uses in place of the first name.
    PreferredName,
    /// The ID number, never shown in a trail, as the record masks it.
    IdNumber,
    /// The number another institution gave the person.
    ExternalId,
    /// The date of birth.
    DateOfBirth,
    /// The e-mail.
    Email,
    /// The second e-mail.
    SecondEmail,
    /// The phone.
    Phone,
    /// The mobile number.
    MobileNumber,
    /// The address.
    Address,
    /// The home branch.
    Branch,
    /// The category.
    Category,
    /// The day of enrolment.
    Enrolled,
    /// The end of the enrolment.
    Expires,
    /// The staff note.
    StaffNote,
    /// Whether the reading history is kept.
    ReadingHistory,
    /// The additional fields.
    AdditionalFields,
    /// The notices the patron wants, taken from the new category.
    CategoryNotices,
}

/// A part of a record whose changes the trail lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A part of a patron's record.
    Patron(PatronPart),
    /// One additional field of a patron's record, whose name the library gives.
    PatronField(PatronFieldId),
    /// A part of a vendor's record.
    Vendor(VendorPart),
    /// A part of what the library wrote about a server of other catalogs.
    Server(ServerPart),
    /// A part of what the library wrote about a provider of the institution's sign-in.
    Provider(ProviderPart),
    /// A part of a staff profile.
    Profile(ProfilePart),
}

/// What a part was and became; `values` is `None` where the trail does not show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartChange {
    /// The part.
    pub part: Part,
    /// What it was and what it became, each empty when blank.
    pub values: Option<(String, String)>,
}

/// What was done with a report that has personal data of patrons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadHow {
    /// It was opened on the screen, just run or kept before.
    Opened,
    /// It left as a file.
    Downloaded,
    /// Its result was kept.
    Kept,
    /// Its patrons were sent to a tool, by its name in the Studio.
    SentTo(String),
}

/// Whose report was opened with personal data of patrons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedReport {
    /// One of the account's own, by its number.
    Own(i64),
    /// One that a colleague shared.
    Received,
    /// Blocks in their editor, not saved yet.
    Unsaved,
}

/// What a logged command did, in the words of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// The command's own sentence, by kind, naming an Item by barcode where it has one.
    Done {
        /// The command kind.
        kind: String,
        /// The barcode the command names, if any.
        barcode: Option<String>,
        /// The patron the command names, if any: an Item's History names them only where
        /// the screen may (history.md, section 6).
        patron: Option<i64>,
        /// The desk exception a checkout or a renewal went through, with its reason and
        /// note (docs/specs/circulation/desk-exceptions.md, items 14 and 17).
        exception: Option<crate::desk_exceptions::DeskException>,
        /// The due date the desk asked for in place of the loan period's (checkout.md,
        /// item 37).
        chosen_due: Option<jiff::civil::Date>,
    },
    /// An Item was checked in with another return date than the reading's
    /// (docs/specs/circulation/check-in.md, items 21 to 26).
    Returned {
        /// The barcode the command names.
        barcode: String,
        /// The date, and whether the return box, the operator or a terminal gave it.
        date: crate::loans::ReturnDate,
    },
    /// Money was taken or credited on account lines.
    Paid {
        /// A payment, a write-off, a replacement or a compensation.
        kind: elzevir_domain::account::PaymentKind,
        /// How much.
        amount: elzevir_domain::catalog::Money,
    },
    /// A discount, a refund or a manual entry changed what a patron owes
    /// (docs/specs/circulation/account.md, items 38 to 49).
    Charged {
        /// How much.
        amount: elzevir_domain::catalog::Money,
        /// Why.
        reason: String,
    },
    /// A credit was voided (docs/specs/circulation/account.md, items 28 to 33).
    Voided {
        /// The credit, whose line has the amount.
        line: AccountLineId,
        /// Whether a refund was voided with its payout.
        no_money_left: bool,
        /// Why, when it was said.
        note: String,
    },
    /// A staff profile was saved, with no earlier save in the trail to compare it with.
    ProfileSaved {
        /// What it allows.
        permissions: BTreeSet<crate::staff::Permission>,
    },
    /// What a desk did while the server was out was recorded later, from its file
    /// (docs/specs/circulation/offline.md, item 29).
    Offline {
        /// What was done.
        act: crate::offline::ActKind,
        /// The Item's barcode, empty for a payment.
        barcode: String,
        /// How much was paid, for a payment.
        amount: Option<elzevir_domain::catalog::Money>,
        /// When it was done.
        moment: jiff::Zoned,
    },
    /// The staff restricted the patron, or lifted a restriction they had placed
    /// (docs/specs/circulation/suspension.md, item 20).
    Restricted {
        /// Until when; `None` until lifted. `None` too when it was lifted.
        until: Option<jiff::civil::Date>,
        /// Why; empty once the patron is anonymized.
        reason: String,
    },
    /// A status of an Item changed, from one number to another (0 is none).
    Status {
        /// Which status.
        status: crate::item_status::StatusKind,
        /// The number it had.
        from: i64,
        /// The number it got.
        to: i64,
    },
    /// A hold moved in the queue of its title (docs/specs/circulation/holds.md, item 58).
    MovedInQueue {
        /// Which hold: the History of a hold it passed shows the line too.
        hold: i64,
        /// The position it had.
        from: u32,
        /// The position it got.
        to: u32,
        /// Why.
        reason: String,
    },
    /// A loan was asked to be returned sooner (docs/specs/circulation/recall.md, item 25).
    Recalled {
        /// Which hold: the History of a hold it passed shows the line too.
        hold: i64,
    },
    /// A loan whose due date could not be read got another
    /// (docs/specs/operations/tasks.md, item 19a).
    DueDateGiven {
        /// The day it is due.
        day: jiff::civil::Date,
    },
    /// A patron moved their own hold to another pickup branch
    /// (docs/specs/opac/patron-account.md, item 25b).
    HoldPickup {
        /// The branch chosen.
        branch: i64,
    },
    /// A choice turned on or off.
    Turned {
        /// The command kind.
        kind: String,
        /// On or off.
        on: bool,
    },
    /// The record changed: these parts, from what to what.
    Changed(Vec<PartChange>),
    /// The record changed, with no earlier record in the trail to say which parts.
    ChangedWhole,
    /// What was done at a cash register
    /// (docs/specs/circulation/cash-register.md, item 42).
    Cash(crate::cash::CashCommand),
    /// What was done to a connection with a vendor or to a message of it
    /// (docs/specs/acquisitions/edifact.md, item 35).
    Edi(crate::edi::EdiCommand),
    /// What was done to the service of books at home
    /// (docs/specs/circulation/home-delivery.md, item 16).
    HomeDelivery(crate::home_delivery::HomeDeliveryCommand),
    /// What was done to a rotation or to the Items on it
    /// (docs/specs/circulation/rotation.md, item 17).
    Rotation(crate::rotations::RotationCommand),
    /// What was done to an article the library sells, or to a sale
    /// (docs/specs/circulation/sales.md, item 22).
    Sales(crate::sales::SalesCommand),
    /// What was done to a course, to an offering, or to an Item set aside for one
    /// (docs/specs/circulation/course-reserves.md, item 22).
    Courses(crate::courses::CourseCommand),
    /// What was done to a partner library, or to a request
    /// (docs/specs/circulation/interlibrary-loan.md, items 13 and 29).
    Interlibrary(crate::interlibrary::InterlibraryCommand),
    /// What was done to an agreement, a platform, or a package
    /// (docs/specs/acquisitions/electronic-resources.md, items 14, 17 and 19).
    Online(crate::online_collection::OnlineCommand),
    /// Where the staff took Items for some days, as the History of the record words it
    /// (docs/specs/catalog/temporary-places.md, item 19).
    TemporaryPlace(crate::history::Change),
    /// A row named `name` was added or renamed (a branch, a circulation policy): the
    /// sentence of `kind` with `$name`.
    Named {
        /// The command kind, with what was done to the row after a dot.
        kind: String,
        /// The name the row got.
        name: String,
    },
    /// A row of a register of the library was added, changed or removed
    /// (docs/specs/catalog/history.md, section 11).
    Registered {
        /// What was done.
        act: registers::Act,
        /// The name of the row, where the log has it.
        name: Option<String>,
    },
    /// A staff account was given or lost a branch's circulation reports.
    Reports {
        /// The account.
        login: String,
        /// The branch's number.
        branch: i64,
        /// Given (`true`) or taken back.
        grant: bool,
    },
    /// A staff session moved to another active branch (staff-profiles.md, item 53).
    ActiveBranch {
        /// The branch's number.
        branch: i64,
    },
    /// A batch changed the patron, or its undoing gave a value back (patron-batches.md,
    /// item 15).
    Batch {
        /// The command kind.
        kind: String,
        /// The number of the batch.
        number: i64,
        /// Whether it is the undoing.
        undone: bool,
    },
    /// The branches where an account's permissions hold were set (staff-profiles.md,
    /// item 42a).
    Reach {
        /// The branches' numbers; `None` is every branch.
        branches: Option<Vec<i64>>,
    },
    /// Personal data of patrons in a report was read.
    ReadPatrons {
        /// Whose report it was.
        report: OpenedReport,
        /// The personal fields it read, by their names in the report model.
        fields: Vec<String>,
        /// What was done with it.
        how: ReadHow,
    },
    /// The result of a report was delivered to an account or a destination, or was not
    /// (docs/specs/operations/reports.md, "Delivery of a report").
    Delivered {
        /// The login of the account or the name of the destination.
        to: String,
        /// What became of it.
        outcome: Outcome,
        /// The personal fields of patrons in it, by their names in the report model.
        fields: Vec<String>,
    },
    /// Policy choices were saved (`Some`) or emptied back to the file or Koha's default
    /// (`None`), in the order the command gives them (policy-choices.md, item 21).
    Chose {
        /// The command kind.
        kind: String,
        /// Each choice and the value it got.
        choices: Vec<(
            crate::circulation_settings::ChoiceKey,
            Option<crate::circulation_settings::ChoiceValue>,
        )>,
        /// The reason the change gave, if any (item 23).
        reason: Option<String>,
    },
    /// The exception of a choice for a branch or a patron category was saved (`Some`) or
    /// removed (`None`) (policy-choices.md, item 110).
    Excepted {
        /// The choice.
        choice: crate::circulation_settings::ChoiceKey,
        /// Whom the exception is for.
        level: crate::circulation_settings::PolicyLevel,
        /// Its value.
        value: Option<crate::circulation_settings::ChoiceValue>,
        /// The reason the change gave, if any (item 23).
        reason: Option<String>,
    },
    /// The profile of a kind of library was applied or undone
    /// (docs/specs/operations/library-profiles.md, item 19).
    Profile {
        /// The profile.
        profile: crate::library_profiles::Applied,
        /// Each answer, before and after.
        changes: Vec<crate::library_profiles::ProfileChange>,
        /// The reason given; empty for the installation.
        reason: String,
    },
    /// The rules of what the public does not see were saved (docs/specs/catalog/
    /// opac-visibility.md, item 21).
    HidFromPublic {
        /// How many rules were left.
        rules: usize,
        /// Whether a record left without copies leaves the OPAC.
        hides_emptied_records: bool,
        /// How many patron categories see what the rules hide.
        exempt_categories: usize,
    },
    /// What the library expects of a record was saved (docs/specs/catalog/
    /// quality-rules.md, item 15).
    Expects {
        /// How many properties are expected from then on.
        properties: usize,
    },
    /// The default values of a new record were kept or removed (docs/specs/catalog/
    /// record-creation.md, item 45).
    RecordDefaults {
        /// The content type they are of.
        content: String,
        /// Whether they were removed.
        removed: bool,
    },
    /// A module was switched on or off (docs/specs/operations/modules.md, item 25).
    SwitchedModule {
        /// The module.
        module: Module,
        /// Whether it was left on.
        on: bool,
    },
    /// A set offered for harvest was added, changed or deleted (docs/specs/opac/oai-pmh.md,
    /// item 11i).
    HarvestSet {
        /// What was done.
        done: SetDone,
        /// Its name, as it was left.
        name: String,
        /// Its `setSpec` and its search, as they were left; `None` for one deleted.
        left: Option<(String, String)>,
    },
    /// A policy choice of the catalog was saved, or emptied back to Koha's default
    /// (policy-choices.md, item 30).
    ChoseForCatalog(crate::catalog_settings::CatalogChoice),
    /// An authority was edited in its block.
    Authority(AuthorityEdited),
    /// A relation of two authorities was written or removed, which the kind tells.
    AuthorityRelated {
        /// The heading of the one whose page it was.
        one: String,
        /// What the other is to it.
        relation: elzevir_domain::authority_relation::AuthorityRelation,
        /// The heading of the other.
        other: String,
    },
}

/// What was done to a set offered for harvest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetDone {
    /// It is new.
    Added,
    /// It is said another way.
    Changed,
    /// It is gone.
    Deleted,
}

/// What an edit of an authority left; each part is `None` when the edit did not touch it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorityEdited {
    /// The heading an earlier edit left, if the trail has one and this edit set another.
    pub was: Option<String>,
    /// The heading it got.
    pub became: Option<String>,
    /// Its search-only terms, none when it lost them all.
    pub terms: Option<Vec<String>>,
    /// Its own identifiers, none when it lost them all.
    pub identifiers: Option<Vec<String>>,
    /// What the library wrote of it (authorities.md, item 114).
    pub text: Option<crate::authority_page::AuthorityText>,
}

/// The line of `entry`. `earlier` is the previous command of [`record_kinds`] in the same
/// trail, for a change of the record; a command this build cannot read is described by its kind alone,
/// so a later or damaged entry still shows ("Other change" when the kind has no sentence).
/// A loan or a hold whose patron left the log is said without one.
#[must_use]
pub fn describe(entry: &TrailEntry, earlier: Option<&TrailEntry>) -> What {
    let done = |barcode: Option<&String>| What::Done {
        kind: entry.kind.clone(),
        barcode: barcode.cloned(),
        patron: None,
        exception: None,
        chosen_due: None,
    };
    if let Some(line) = ai_line(entry).or_else(|| report_line(entry)) {
        return line;
    }
    let Ok(command) = serde_json::from_str::<WriteCommand>(&entry.command) else {
        return without_patron(entry);
    };
    if let WriteCommand::Catalog(catalog) = &command
        && let Some(line) = records::authority(catalog, earlier)
    {
        return line;
    }
    match &command {
        WriteCommand::Circulation(circulation) => circulation_line(entry, circulation),
        WriteCommand::Offline(crate::offline::OfflineCommand::Apply(line)) => {
            // The store says so of the patron whose loan the checkout ended.
            if entry.kind == "offline.returned_at_checkout" {
                return done(Some(&line.barcode));
            }
            offline_line(line)
        }
        WriteCommand::Patrons(PatronCommand::SetReadingHistory {
            reading_history, ..
        }) => What::Turned {
            kind: entry.kind.clone(),
            on: *reading_history == ReadingHistory::Kept,
        },
        WriteCommand::Patrons(PatronCommand::SetAutoRenew { on, .. }) => What::Turned {
            kind: entry.kind.clone(),
            on: *on,
        },
        WriteCommand::Patrons(PatronCommand::Update(update)) => updated(update, earlier),
        WriteCommand::Patrons(PatronCommand::RevealSensitive { field, .. }) => field_alone(*field),
        WriteCommand::Patrons(PatronCommand::Batch(batch)) => batch_line(
            entry,
            batch.batch().map(|(number, undone)| (number.0, undone)),
        )
        .unwrap_or_else(|| done(None)),
        WriteCommand::Catalog(crate::catalog::CatalogCommand::CallNumbers(batch)) => batch_line(
            entry,
            batch.batch().map(|(number, undone)| (number.0, undone)),
        )
        .unwrap_or_else(|| done(None)),
        WriteCommand::Subscriptions(crate::subscriptions::SubscriptionCommand::UndoSeveral {
            batch,
            ..
        }) => What::Batch {
            kind: entry.kind.clone(),
            number: batch.0,
            undone: true,
        },
        WriteCommand::Vendors(crate::vendors::VendorCommand::Edit { vendor, .. }) => {
            records::vendor(vendor, earlier.map(|earlier| earlier.command.as_str()))
        }
        WriteCommand::SourceServers(command) => servers::line(entry, command, earlier),
        WriteCommand::SelfService(command) => named_line(entry, command.station_name()),
        WriteCommand::SignInProviders(command) => sign_in::line(entry, command, earlier),
        WriteCommand::SipTerminals(command) => {
            terminal_line(&entry.kind, command).unwrap_or_else(|| done(None))
        }
        WriteCommand::Catalog(crate::catalog::CatalogCommand::KeepNumbers(marks)) => What::Turned {
            kind: entry.kind.clone(),
            on: marks.keep,
        },
        WriteCommand::Catalog(
            crate::catalog::CatalogCommand::CreateBranch { name }
            | crate::catalog::CatalogCommand::CreatePolicy { name },
        )
        | WriteCommand::Patrons(PatronCommand::ChangeCategory(
            crate::patrons::CategoryChange::Create { name, .. }
            | crate::patrons::CategoryChange::Update { name, .. },
        )) => What::Named {
            kind: entry.kind.clone(),
            name: name.clone(),
        },
        WriteCommand::Catalog(crate::catalog::CatalogCommand::ChangeRegistry(change)) => {
            records::registry(&entry.kind, change)
        }
        WriteCommand::Catalog(crate::catalog::CatalogCommand::TemporaryPlace(command)) => {
            What::TemporaryPlace(crate::history::taken_elsewhere(command))
        }
        WriteCommand::Staff(staff) => {
            staff_line(&entry.kind, staff, earlier).unwrap_or_else(|| done(None))
        }
        WriteCommand::CirculationSettings(change) => settings(&entry.kind, change),
        command => catalog_choice(command)
            .or_else(|| of_a_module(command))
            .unwrap_or_else(|| done(None)),
    }
}

/// The line of what was done with no connection and sent afterwards.
fn offline_line(line: &crate::offline::ApplyLine) -> What {
    What::Offline {
        act: line.act,
        barcode: line.barcode.clone(),
        amount: line.amount,
        moment: line.moment.clone(),
    }
}

/// The line that names an additional field of a patron and nothing of its value.
fn field_alone(field: PatronFieldId) -> What {
    What::Changed(vec![PartChange {
        part: Part::PatronField(field),
        values: None,
    }])
}

/// The line of what was done to something that has a name, when the command says it.
fn named_line(entry: &TrailEntry, name: Option<&str>) -> What {
    name.map_or_else(
        || What::Done {
            kind: entry.kind.clone(),
            barcode: None,
            patron: None,
            exception: None,
            chosen_due: None,
        },
        |name| What::Named {
            kind: entry.kind.clone(),
            name: name.to_owned(),
        },
    )
}

/// The line of what a batch wrote or, when undone, gave back; `None` for its opening.
fn batch_line(entry: &TrailEntry, batch: Option<(i64, bool)>) -> Option<What> {
    batch.map(|(number, undone)| What::Batch {
        kind: entry.kind.clone(),
        number,
        undone,
    })
}

/// What was done in a module that words its own lines; `None` for any other command.
fn of_a_module(command: &WriteCommand) -> Option<What> {
    match command {
        WriteCommand::Cash(command) => Some(What::Cash(command.clone())),
        WriteCommand::Rotation(command) => Some(What::Rotation(command.clone())),
        WriteCommand::Edi(command) => Some(What::Edi(command.clone())),
        WriteCommand::HomeDelivery(command) => Some(What::HomeDelivery(command.clone())),
        WriteCommand::Sales(command) => Some(What::Sales(command.clone())),
        WriteCommand::Courses(command) => Some(What::Courses(command.clone())),
        WriteCommand::Interlibrary(command) => Some(What::Interlibrary(command.clone())),
        WriteCommand::Online(command) => Some(What::Online(command.clone())),
        _ => None,
    }
}

/// The line of what the library chose for its catalog; `None` for any other command.
fn catalog_choice(command: &WriteCommand) -> Option<What> {
    match command {
        WriteCommand::OpacRules(crate::opac_rules::OpacRulesCommand::Save {
            rules,
            hide_emptied_records,
            exempt_categories,
            ..
        }) => Some(What::HidFromPublic {
            rules: rules.len(),
            hides_emptied_records: hide_emptied_records.unwrap_or(true),
            exempt_categories: exempt_categories.len(),
        }),
        WriteCommand::QualityRules(crate::quality_rules::QualityRulesCommand::Save {
            rules,
            ..
        }) => Some(What::Expects {
            properties: rules.len(),
        }),
        WriteCommand::CatalogSettings(
            crate::catalog_settings::CatalogSettingsCommand::Choose { choice, .. },
        ) => Some(What::ChoseForCatalog(*choice)),
        WriteCommand::RecordDefaults(command) => {
            use crate::record_defaults::RecordDefaultsCommand as Defaults;
            let (Defaults::Save { content, .. } | Defaults::Remove { content, .. }) = command;
            Some(What::RecordDefaults {
                content: content.clone(),
                removed: matches!(command, Defaults::Remove { .. }),
            })
        }
        WriteCommand::FormTemplates(command) => command.name().map(|name| What::Named {
            kind: command.kind().to_owned(),
            name: name.to_owned(),
        }),
        WriteCommand::OaiSets(command) => harvest_set(command),
        WriteCommand::HarvestSources(command) => command.name().map(|name| What::Named {
            kind: command.kind().to_owned(),
            name: name.to_owned(),
        }),
        WriteCommand::Modules(crate::modules::ModuleCommand::Switch { module, on, .. }) => {
            Some(What::SwitchedModule {
                module: *module,
                on: *on,
            })
        }
        _ => None,
    }
}

/// The line of a change of a self-check terminal, or of a bin, with its name; `None` for those the file
/// brought.
fn terminal_line(kind: &str, command: &TerminalCommand) -> Option<What> {
    if let TerminalCommand::SortRule(command) = command {
        return Some(What::Named {
            kind: kind.to_owned(),
            name: command.bin().trim().to_owned(),
        });
    }
    let (TerminalCommand::Add(TerminalEntry { name, .. })
    | TerminalCommand::Change {
        entry: TerminalEntry { name, .. },
        ..
    }
    | TerminalCommand::Remove { name, .. }) = command
    else {
        return None;
    };
    Some(What::Named {
        kind: kind.to_owned(),
        name: name.trim().to_owned(),
    })
}

/// The line of a change of the sets offered for harvest; `None` for what the server reads.
fn harvest_set(command: &crate::oai::OaiSetCommand) -> Option<What> {
    use crate::oai::OaiSetCommand;
    let (done, fields) = match command {
        OaiSetCommand::Add(fields) => (SetDone::Added, fields),
        OaiSetCommand::Change { fields, .. } => (SetDone::Changed, fields),
        OaiSetCommand::Delete { name, .. } => {
            return Some(What::HarvestSet {
                done: SetDone::Deleted,
                name: name.clone(),
                left: None,
            });
        }
        OaiSetCommand::Refresh(_) => return None,
    };
    Some(What::HarvestSet {
        done,
        name: fields.name.trim().to_owned(),
        left: Some((fields.spec.trim().to_owned(), fields.search.clone())),
    })
}

/// The line of an edit of a patron: what changed since `earlier`, and the notices taken from
/// the new category.
fn updated(update: &crate::patrons::PatronUpdate, earlier: Option<&TrailEntry>) -> What {
    let Some((before, sensitive)) = earlier.and_then(|earlier| record_of(&earlier.command)) else {
        return What::ChangedWhole;
    };
    let mut parts = changes(&before, &update.fields);
    // A command leaves out what stayed covered, so a difference there says nothing
    // (patron-attributes.md, item 29).
    let (was, now) = (&sensitive, &update.sensitive);
    parts.retain(|change| match &change.part {
        Part::PatronField(field) => {
            let unsaid = [&was.covered, &now.covered, &now.shown];
            !unsaid.iter().any(|fields| fields.contains(field))
        }
        _ => true,
    });
    // A value that did not come from an edit of the record is erased all the same.
    for field in update.erase.iter().chain(&now.changed) {
        let part = Part::PatronField(*field);
        if parts.iter().all(|change| change.part != part) {
            parts.push(PartChange { part, values: None });
        }
    }
    if update.category_notices {
        parts.push(PartChange {
            part: Part::Patron(PatronPart::CategoryNotices),
            values: None,
        });
    }
    What::Changed(parts)
}

/// The line of a change of a staff account or profile that says more than its kind; `None`
/// for the others.
fn staff_line(
    kind: &str,
    staff: &crate::commands::StaffCommand,
    earlier: Option<&TrailEntry>,
) -> Option<What> {
    use crate::commands::StaffCommand;
    if let Some(saved) = profiles::line(staff, earlier) {
        return Some(saved);
    }
    let plain = |kind: &str| What::Done {
        kind: kind.to_owned(),
        barcode: None,
        patron: None,
        exception: None,
        chosen_due: None,
    };
    Some(match staff {
        StaffCommand::Profile(crate::staff_profiles::ProfileCommand::SetActive {
            active, ..
        }) => What::Turned {
            kind: kind.to_owned(),
            on: *active,
        },
        StaffCommand::Profile(crate::staff_profiles::ProfileCommand::SetEmergency {
            emergency,
            ..
        }) => What::Turned {
            kind: kind.to_owned(),
            on: *emergency,
        },
        StaffCommand::Profile(crate::staff_profiles::ProfileCommand::SetReach {
            reach, ..
        }) => What::Reach {
            branches: match reach {
                crate::staff_profiles::Reach::Everywhere => None,
                crate::staff_profiles::Reach::Only(branches) => {
                    Some(branches.iter().map(|branch| branch.0).collect())
                }
            },
        },
        StaffCommand::SetReportBranch {
            login,
            branch,
            grant,
        } => What::Reports {
            login: login.clone(),
            branch: *branch,
            grant: *grant,
        },
        StaffCommand::ActiveBranch(change) => What::ActiveBranch { branch: change.to },
        StaffCommand::Link(command) => What::Named {
            kind: kind.to_owned(),
            name: command.provider()?.name.clone(),
        },
        StaffCommand::SystemAccount(command) => What::Named {
            kind: kind.to_owned(),
            name: command.key()?.to_owned(),
        },
        StaffCommand::SignedIn(signed_in) => match (&signed_in.provider, signed_in.with_code) {
            (Some(name), with_code) => What::Named {
                kind: if with_code {
                    "staff.signed_in_by_with_code"
                } else {
                    "staff.signed_in_by"
                }
                .to_owned(),
                name: name.clone(),
            },
            (None, true) => plain("staff.signed_in_with_code"),
            (None, false) => return None,
        },
        StaffCommand::SignInRefused(refused) if refused.after_proof => plain("staff.code_refused"),
        _ => return None,
    })
}

/// The personal fields of patrons that a logged command names.
fn patron_fields(command: &Value) -> Vec<String> {
    (command.get("patron_fields"))
        .and_then(|fields| serde_json::from_value(fields.clone()).ok())
        .unwrap_or_default()
}

/// The line of a report that read personal data of patrons
/// (docs/specs/operations/reports.md, "Patrons in a report"). Any other run is a line of its
/// kind.
fn report_line(entry: &TrailEntry) -> Option<What> {
    // These two name the report, which may have another title now or be gone.
    if matches!(&*entry.kind, "reports.give" | "reports.remove") {
        let command = serde_json::from_str::<Value>(&entry.command).ok()?;
        return Some(What::Named {
            kind: entry.kind.clone(),
            name: command.get("name")?.as_str()?.to_owned(),
        });
    }
    if matches!(
        &*entry.kind,
        "reports.new_key"
            | "reports.delete_key"
            | "reports.schedule"
            | "reports.change_schedule"
            | "reports.delete_destination"
    ) {
        let command = serde_json::from_str::<Value>(&entry.command).ok()?;
        return Some(What::Named {
            kind: entry.kind.clone(),
            name: command.get("name")?.as_str()?.to_owned(),
        });
    }
    // Whether it is marked for personal data is told by the sentence.
    if matches!(
        &*entry.kind,
        "reports.new_destination" | "reports.change_destination"
    ) {
        let command = serde_json::from_str::<Value>(&entry.command).ok()?;
        let personal = command.get("personal")?.as_bool()?;
        return Some(What::Named {
            kind: format!("{}{}", entry.kind, if personal { "_personal" } else { "" }),
            name: command.get("name")?.as_str()?.to_owned(),
        });
    }
    if matches!(&*entry.kind, "reports.deliver" | "reports.not_delivered") {
        let command = serde_json::from_str::<Value>(&entry.command).ok()?;
        return Some(What::Delivered {
            to: command.get("to")?.as_str()?.to_owned(),
            outcome: Outcome::of_code(command.get("outcome")?.as_str()?)?,
            fields: patron_fields(&command),
        });
    }
    if matches!(&*entry.kind, "reports.keep" | "reports.delete_result") {
        let command = serde_json::from_str::<Value>(&entry.command).ok()?;
        let report = command.get("report_id")?.as_i64()?;
        let fields = patron_fields(&command);
        return Some(if fields.is_empty() {
            What::Named {
                kind: entry.kind.clone(),
                name: report.to_string(),
            }
        } else {
            What::ReadPatrons {
                report: OpenedReport::Own(report),
                fields,
                how: ReadHow::Kept,
            }
        });
    }
    if entry.kind != "reports.run" {
        return None;
    }
    let run = serde_json::from_str::<crate::reports::studio::Run>(&entry.command).ok()?;
    (!run.patron_fields.is_empty()).then(|| What::ReadPatrons {
        report: match run.saved {
            Some(saved) => OpenedReport::Own(saved.report_id),
            None if run.unsaved => OpenedReport::Unsaved,
            None => OpenedReport::Received,
        },
        fields: run.patron_fields,
        how: match run.sent_to {
            Some(tool) => ReadHow::SentTo(tool),
            None if run.download.is_some() => ReadHow::Downloaded,
            None => ReadHow::Opened,
        },
    })
}

/// The line of a change of the AI Center, which names the provider, the models or the
/// functions. These commands are written and never read back as commands.
fn ai_line(entry: &TrailEntry) -> Option<What> {
    let part = entry.kind.strip_prefix("ai.")?;
    let command = serde_json::from_str::<Value>(&entry.command).ok()?;
    let change = if let Some(own) = part.strip_prefix("own_").filter(|own| *own != "keys") {
        command.get("OwnAi")?.get("change")?.get(own)?
    } else {
        command.get("AiCenter")?.get("change")?.get(part)?
    };
    let text = |field: &str| change.get(field).and_then(Value::as_str);
    let on = |field: &str| change.get(field).and_then(Value::as_bool) == Some(true);
    let name = match part {
        "connect" => text("provider")?.to_owned(),
        "tested" | "own_model" | "own_tested" => text("model")?.to_owned(),
        "own_key_saved" => change
            .get("connection")?
            .get("provider")?
            .as_str()?
            .to_owned(),
        "own_keys" | "patrons" => {
            return Some(What::Turned {
                kind: entry.kind.clone(),
                on: change.as_bool()?,
            });
        }
        "models" => ["conversation", "photos", "suggestions"]
            .into_iter()
            .filter_map(text)
            .collect::<Vec<_>>()
            .join(" · "),
        "functions" => {
            let which = match (on("conversation"), on("photos"), on("suggestions")) {
                (false, false, _) => "none",
                (false, true, false) => "photos",
                (false, true, true) => "photos_suggestions",
                (true, false, _) => "conversation",
                (true, true, false) => "conversation_photos",
                (true, true, true) => "conversation_photos_suggestions",
            };
            return Some(What::Done {
                kind: format!("{}.{which}", entry.kind),
                barcode: None,
                patron: None,
                exception: None,
                chosen_due: None,
            });
        }
        _ => return None,
    };
    Some(What::Named {
        kind: entry.kind.clone(),
        name,
    })
}

/// A moment to the minute, as a line shows it: a terminal sends its own clock's time with
/// every check-in, which is another return date only when it differs by more than that.
fn minute(at: &jiff::Zoned) -> i64 {
    at.timestamp().as_second().div_euclid(60)
}

/// The links of a patron at the institution's sign-in.
const PATRON_SIGN_IN_KINDS: [&str; 4] = [
    "patrons.link_sign_in",
    "patrons.register_by_sign_in",
    "patrons.bring_by_sign_in",
    "patrons.unlink_sign_in",
];

/// Which part of the record the institution's sign-in brought, after a dot; nothing for the
/// commands that bring none (institutional-login.md, item 44).
fn brought(command: &Value) -> &'static str {
    let fields = command.get("fields").and_then(Value::as_array);
    let Some(fields) = fields.filter(|fields| !fields.is_empty()) else {
        return "";
    };
    let email = fields.iter().any(|field| field == "email");
    match (email, fields.len()) {
        (true, 1) => ".email",
        (true, _) => ".both",
        (false, _) => ".names",
    }
}

/// The line of a command this build cannot read: its kind, and the Item, the desk
/// exception and the chosen due date of a circulation command, which stay when an ended
/// loan or hold loses its patron (docs/specs/circulation/lgpd.md, item 36).
fn without_patron(entry: &TrailEntry) -> What {
    let command = serde_json::from_str::<Value>(&entry.command).unwrap_or_default();
    // The log keeps whether the patron accepted, and nothing else of the answer
    // (privacy-policy-consent.md, item 11).
    if entry.kind == "patrons.answer_policy"
        && let Some(on) = command.get("accepted").and_then(Value::as_bool)
    {
        return What::Turned {
            kind: entry.kind.clone(),
            on,
        };
    }
    // The log keeps the name of the provider, and nothing of the person there
    // (institutional-login.md, item 31).
    if PATRON_SIGN_IN_KINDS.contains(&entry.kind.as_str())
        && let Some(name) = command.get("provider").and_then(Value::as_str)
    {
        return What::Named {
            kind: format!("{}{}", entry.kind, brought(&command)),
            name: name.to_owned(),
        };
    }
    let request = command
        .get("Circulation")
        .and_then(Value::as_object)
        .and_then(|circulation| circulation.values().next());
    let field = |name| request.and_then(|request| request.get(name));
    What::Done {
        kind: entry.kind.clone(),
        barcode: field("barcode").and_then(Value::as_str).map(str::to_owned),
        patron: None,
        // One that cannot be read is left out, as any other part of such a command.
        exception: field("exception")
            .or_else(|| field("reason"))
            .and_then(|exception| serde_json::from_value(exception.clone()).ok()),
        // An on-site loan ends today whatever the field said.
        chosen_due: field("chosen_due")
            .filter(|_| field("on_site").and_then(Value::as_bool) != Some(true))
            .and_then(|day| serde_json::from_value(day.clone()).ok()),
    }
}

/// The line of a count of the pieces of a kit (docs/specs/circulation/kits.md, item 12).
fn counted(kind: &str, missing: u64) -> What {
    let after = if missing == 0 { "" } else { ".missing" };
    What::Named {
        kind: format!("{kind}{after}"),
        name: missing.to_string(),
    }
}

/// The line of a claim of return that was settled, by how it was.
fn settled(kind: &str, how: &ClaimSettlement) -> What {
    let how = match how {
        ClaimSettlement::Lost { .. } => "lost",
        ClaimSettlement::Withdrawn => "withdrawn",
        ClaimSettlement::BroughtByPatron => "brought",
    };
    What::Named {
        kind: format!("{kind}.{how}"),
        name: String::new(),
    }
}

/// The line of a circulation command: who borrowed, renewed or held which Item, a payment, or
/// a change of Item status. Kept apart from [`describe`] so each stays one screen long.
fn circulation_line(entry: &TrailEntry, circulation: &CirculationCommand) -> What {
    use crate::desk_exceptions::DeskException;
    let named = |barcode: Option<&String>, patron: Option<i64>| What::Done {
        kind: entry.kind.clone(),
        barcode: barcode.cloned(),
        patron,
        exception: None,
        chosen_due: None,
    };
    let done = |barcode: Option<&String>| named(barcode, None);
    let with = |barcode: &str, patron: Option<i64>, exception: Option<&DeskException>| What::Done {
        kind: entry.kind.clone(),
        barcode: Some(barcode.to_owned()),
        patron,
        exception: exception.cloned(),
        chosen_due: None,
    };
    match circulation {
        CirculationCommand::Checkout(request) | CirculationCommand::CheckoutAtTerminal(request) => {
            What::Done {
                kind: entry.kind.clone(),
                barcode: Some(request.barcode.clone()),
                patron: Some(request.patron.0),
                exception: request.exception.clone(),
                // An on-site loan ends today whatever the field said.
                chosen_due: request.chosen_due.filter(|_| !request.on_site),
            }
        }
        CirculationCommand::UndoCheckout(request) => with(
            &request.barcode,
            Some(request.patron.0),
            Some(&request.reason),
        ),
        CirculationCommand::Checkin(request) => match &request.returned {
            Some(date) if minute(date.moment()) != minute(&request.at) => What::Returned {
                barcode: request.barcode.clone(),
                date: date.clone(),
            },
            _ => done(Some(&request.barcode)),
        },
        CirculationCommand::Renew(request) => with(
            &request.barcode,
            request.by_patron.map(|p| p.0),
            request.exception.as_ref(),
        ),
        CirculationCommand::PlaceHold(request)
        | CirculationCommand::PlaceHoldAtTerminal(request) => with(
            &request.barcode,
            Some(request.patron.0),
            request.exception.as_ref(),
        ),
        CirculationCommand::HoldAnyEdition(asked) => named(None, Some(asked.patron.0)),
        CirculationCommand::Pay(payment) => What::Paid {
            kind: payment.kind,
            amount: payment.amount,
        },
        CirculationCommand::Recall(crate::recalls::RecallCommand::Ask(asked)) => {
            What::Recalled { hold: asked.hold.0 }
        }
        CirculationCommand::MoveHold(change) => What::MovedInQueue {
            hold: change.hold.0,
            from: change.from,
            to: change.to,
            reason: change.reason.trim().to_owned(),
        },
        CirculationCommand::LoanNote(crate::loan_notes::LoanNoteCommand::Mark { seen, .. }) => {
            What::Turned {
                kind: entry.kind.clone(),
                on: *seen,
            }
        }
        CirculationCommand::GiveDueDate(asked) => What::DueDateGiven { day: asked.day },
        CirculationCommand::ChangeHoldPickup(change) => What::HoldPickup {
            branch: change.pickup.0,
        },
        CirculationCommand::StaffRestriction(StaffRestrictionCommand::Place(asked)) => {
            What::Restricted {
                until: asked.until,
                reason: asked.reason.clone(),
            }
        }
        CirculationCommand::StaffRestriction(StaffRestrictionCommand::Lift(lift)) => {
            What::Restricted {
                until: None,
                reason: lift.reason.clone(),
            }
        }
        CirculationCommand::ReturnClaim(ReturnClaimCommand::Settle(asked)) => {
            settled(&entry.kind, &asked.how)
        }
        CirculationCommand::CountPieces(asked) => counted(&entry.kind, asked.missing()),
        CirculationCommand::SetItemStatus(change) => What::Status {
            status: change.kind,
            from: change.from,
            to: change.to,
        },
        command => debt_line(command).unwrap_or_else(|| done(None)),
    }
}

/// The line of what changed a debt besides a payment: how much and why.
fn debt_line(circulation: &CirculationCommand) -> Option<What> {
    Some(match circulation {
        CirculationCommand::VoidCredit(void) => What::Voided {
            line: void.line,
            no_money_left: void.no_money_left,
            note: void.note.clone().unwrap_or_default(),
        },
        CirculationCommand::ReduceCharge(asked) => What::Charged {
            amount: asked.amount,
            reason: asked.reason.trim().to_owned(),
        },
        CirculationCommand::PostManual(manual)
        | CirculationCommand::ChargeRequest(crate::accounts::RequestCharge {
            entry: manual, ..
        }) => What::Charged {
            amount: manual.amount,
            reason: manual.reason.trim().to_owned(),
        },
        _ => return None,
    })
}

/// The line of a change of the circulation choices: the choices and values it saved, or
/// the exception reason it added, renamed or retired.
fn settings(kind: &str, change: &crate::circulation_settings::CirculationSettingsCommand) -> What {
    use crate::circulation_settings::CirculationSettingsCommand as C;
    let excepted = |choice: &crate::circulation_settings::Choice, level, value| What::Excepted {
        choice: choice.0,
        level,
        value,
        reason: change.reason().map(str::to_owned),
    };
    match change {
        C::ExceptionReason(reason) => What::Named {
            kind: kind.to_owned(),
            name: reason.name().trim().to_owned(),
        },
        C::SaveException {
            choice,
            level,
            value,
            ..
        } => excepted(choice, *level, Some(value.clone())),
        C::RemoveException { choice, level, .. } => excepted(choice, *level, None),
        crate::circulation_settings::CirculationSettingsCommand::ApplyProfile {
            profile,
            changes,
            reason,
            ..
        }
        | crate::circulation_settings::CirculationSettingsCommand::UndoProfile {
            profile,
            changes,
            reason,
            ..
        } => What::Profile {
            profile: *profile,
            changes: changes.clone(),
            reason: reason.clone(),
        },
        _ => What::Chose {
            kind: kind.to_owned(),
            choices: chosen(change),
            reason: change.reason().map(str::to_owned),
        },
    }
}

/// The choices a change of the circulation choices touched, with the values they got.
fn chosen(
    change: &crate::circulation_settings::CirculationSettingsCommand,
) -> Vec<(
    crate::circulation_settings::ChoiceKey,
    Option<crate::circulation_settings::ChoiceValue>,
)> {
    use crate::circulation_settings::{Choice, CirculationSettingsCommand as C};
    match change {
        C::Save {
            choice: Choice(key),
            value,
            ..
        } => vec![(*key, Some(value.clone()))],
        C::Reset {
            choice: Choice(key),
            ..
        } => vec![(*key, None)],
        C::MigrateKoha { values } | C::TakeFile { values, .. } => values
            .iter()
            .map(|(Choice(key), value)| (*key, Some(value.clone())))
            .collect(),
        C::SaveException { .. }
        | C::RemoveException { .. }
        | C::ExceptionReason(_)
        | C::ApplyProfile { .. }
        | C::UndoProfile { .. } => Vec::new(),
    }
}

/// The whole record a logged enrolment or change holds.
fn record_of(command: &str) -> Option<(PatronFields, SensitiveFields)> {
    match serde_json::from_str::<WriteCommand>(command).ok()? {
        WriteCommand::Patrons(PatronCommand::Add(fields)) => {
            Some((*fields, SensitiveFields::default()))
        }
        WriteCommand::Patrons(PatronCommand::AddDependent(new)) => {
            Some((new.fields, SensitiveFields::default()))
        }
        WriteCommand::Patrons(PatronCommand::AddAlike(new)) => {
            Some((new.fields, SensitiveFields::default()))
        }
        WriteCommand::Patrons(PatronCommand::Update(update)) => {
            Some((update.fields, update.sensitive))
        }
        _ => None,
    }
}

/// The parts that differ between two records, in the order of the form. The ID number,
/// the branch, the category, the reading history and each additional field are named
/// without their values: the record masks the first, the reading history is a choice the
/// patron's consent governs, the branch and the category are ids the log does not resolve to
/// names, and what the library keeps in a field of its own may be sensitive.
#[must_use]
pub fn changes(before: &PatronFields, after: &PatronFields) -> Vec<PartChange> {
    use PatronPart as P;
    use erased::Shown;
    let mut parts = Vec::new();
    let mut shown = |part, was: String, became: String| {
        if was != became {
            parts.push(PartChange {
                part: Part::Patron(part),
                values: Some((was, became)),
            });
        }
    };
    shown(
        P::CardNumber,
        before.cardnumber.shown(),
        after.cardnumber.shown(),
    );
    shown(P::Surname, before.surname.shown(), after.surname.shown());
    shown(
        P::FirstName,
        before.first_name.shown(),
        after.first_name.shown(),
    );
    shown(
        P::PreferredName,
        before.preferred_name.shown(),
        after.preferred_name.shown(),
    );
    let id_number = (P::IdNumber, json(&before.cpf) != json(&after.cpf));
    shown(
        P::ExternalId,
        before.external_id.shown(),
        after.external_id.shown(),
    );
    shown(
        P::DateOfBirth,
        before.date_of_birth.shown(),
        after.date_of_birth.shown(),
    );
    shown(P::Email, before.email.shown(), after.email.shown());
    shown(
        P::SecondEmail,
        before.second_email.shown(),
        after.second_email.shown(),
    );
    shown(P::Phone, before.phone.shown(), after.phone.shown());
    shown(
        P::MobileNumber,
        json_text(&before.mobile_number),
        json_text(&after.mobile_number),
    );
    shown(P::Address, before.address.shown(), after.address.shown());
    shown(P::Enrolled, before.enrolled.shown(), after.enrolled.shown());
    shown(P::Expires, before.expires.shown(), after.expires.shown());
    shown(
        P::StaffNote,
        before.staff_note.shown(),
        after.staff_note.shown(),
    );
    let unshown = [
        id_number,
        (P::Branch, before.branch != after.branch),
        (P::Category, before.category != after.category),
        (
            P::ReadingHistory,
            before.reading_history != after.reading_history,
        ),
    ];
    parts.extend(
        unshown
            .into_iter()
            .filter(|(_, changed)| *changed)
            .map(|(part, _)| PartChange {
                part: Part::Patron(part),
                values: None,
            }),
    );
    parts.extend(
        changed_fields(before, after)
            .into_iter()
            .map(|field| PartChange {
                part: Part::PatronField(field),
                values: None,
            }),
    );
    parts.sort_by_key(|change| match change.part {
        Part::Patron(part) => part as u8,
        Part::PatronField(_) => P::AdditionalFields as u8,
        Part::Vendor(part) => part as u8,
        Part::Server(part) => part as u8,
        Part::Provider(part) => part as u8,
        // A profile's changes are never among a patron's.
        Part::Profile(_) => 0,
    });
    parts
}

/// The additional fields whose values differ between two records.
fn changed_fields(before: &PatronFields, after: &PatronFields) -> BTreeSet<PatronFieldId> {
    let of = |record: &PatronFields, field: PatronFieldId| {
        let values = record.extra.iter().filter(|extra| extra.field == field);
        values.map(json).collect::<Vec<_>>()
    };
    before
        .extra
        .iter()
        .chain(&after.extra)
        .map(|extra| extra.field)
        .filter(|field| of(before, *field) != of(after, *field))
        .collect()
}

/// A value's JSON text without quotes, for a value whose JSON is its text.
fn json_text<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value).unwrap_or(Value::Null) {
        Value::Null => String::new(),
        Value::String(text) => text,
        other => other.to_string(),
    }
}

/// A value as JSON text: enough to compare, never shown.
fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .unwrap_or(Value::Null)
        .to_string()
}

/// Values shown as text, blank when absent.
mod erased {
    use std::fmt::Display;

    /// A value with a text for the screen.
    pub(super) trait Shown {
        /// The text; empty when the value is absent.
        fn shown(&self) -> String;
    }

    impl Shown for String {
        fn shown(&self) -> String {
            self.clone()
        }
    }

    impl Shown for jiff::civil::Date {
        fn shown(&self) -> String {
            self.to_string()
        }
    }

    impl<T: Display> Shown for Option<T> {
        fn shown(&self) -> String {
            self.as_ref().map(ToString::to_string).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests;
