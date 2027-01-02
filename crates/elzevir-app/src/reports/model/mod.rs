// SPDX-License-Identifier: GPL-3.0-or-later
//! What a report can read: entities, typed fields and relations, declared once
//! (docs/specs/operations/reports.md, "Report model"; ADR 0027, decision 2).
//!
//! The compiler takes every identifier of a query from here and none from the person who
//! wrote the report. The declarations are in [`entities`]; adding a field is adding one line
//! there.

mod acquisitions;
mod copies;
mod courses;
mod entities;
mod interlibrary;

use std::collections::BTreeSet;

use elzevir_data::module::Module;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::article_copies::{COPY_STATES, CopyFormat};
use elzevir_domain::catalog::{AgentKind, IdentifierKind, SubjectKind, WorkRelationKind};
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState};
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::projections::Owner;
use crate::accounts::LineKind;
use crate::holds::{HoldChannel, HoldStanding};
use crate::loans::{MovementKind, RenewalChannel};
use crate::material::{CarrierKind, ContentKind};
use crate::notice_center::NoticeState;
use crate::staff::Permission;
use crate::transfers::TransferWhy;

/// What one row of a report is, written in a definition by the name of its entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityId {
    /// `bf:Item`: one copy.
    Item,
    /// `bf:Instance`: one publication.
    Instance,
    /// `bf:Work`: one work, whatever its publications.
    Work,
    /// `bf:Hub`: what several Works are expressions of.
    Hub,
    /// `bf:Agent`: a name in the authority list, credited or not.
    Agent,
    /// What `bf:subject` leads to: a heading, in use or not.
    Subject,
    /// `bf:Contribution`: one Agent credited on one Work, in one place of its list.
    Contribution,
    /// One `bf:subject` of one Work.
    WorkSubject,
    /// One `bf:language` of the content of one Work.
    WorkLanguage,
    /// `bf:Relation`: one link from a Work to another, in the direction it is recorded.
    WorkRelation,
    /// `bf:Identifier`: one identifier of one Instance.
    Identifier,
    /// A branch of the library.
    Branch,
    /// One Item lent once, whether it came back or not.
    Loan,
    /// One checkout, return, renewal, or in-house use of an Item.
    Movement,
    /// One desk exception that was used.
    DeskException,
    /// The sign-ins to the OPAC of one day, by branch and patron category.
    OpacSignIns,
    /// One of the categories the library puts its patrons in.
    PatronCategory,
    /// A person registered at the library, anonymized or not.
    Patron,
    /// What one additional field the library defined says of one patron.
    PatronFieldValue,
    /// What a patron has in a field the library marked as sensitive data.
    PatronSensitiveValue,
    /// One hold, active or ended.
    Hold,
    /// One debit or credit of a patron's account.
    AccountLine,
    /// One travel of an Item from a branch to another.
    Transfer,
    /// One notice to a patron, whatever became of it.
    Notice,
    /// One subscription of a serial.
    Subscription,
    /// One issue of a subscription, arrived or not.
    SerialIssue,
    /// Who the library buys from.
    Vendor,
    /// A period with money to spend on acquisitions.
    Budget,
    /// A part of the money of a budget.
    Fund,
    /// One basket of orders to a vendor.
    Basket,
    /// One title of a basket, in some number of copies.
    OrderLine,
    /// One invoice of a vendor.
    Invoice,
    /// A title someone asked the library to buy.
    Suggestion,
    /// A course in one period.
    CoursePeriod,
    /// One Item set aside for one period of a course.
    CourseItem,
    /// One title of the reading list of a period.
    CourseEntry,
    /// One request between libraries.
    InterlibraryRequest,
    /// One time one partner was asked for one request.
    InterlibraryAsk,
    /// A library outside this installation.
    PartnerLibrary,
    /// One copy of an article asked of the library's own shelves.
    ArticleCopy,
}

impl EntityId {
    /// Every entity, in the order they are offered.
    pub const ALL: [Self; 40] = [
        Self::Item,
        Self::Instance,
        Self::Work,
        Self::Hub,
        Self::Agent,
        Self::Subject,
        Self::Contribution,
        Self::WorkSubject,
        Self::WorkLanguage,
        Self::WorkRelation,
        Self::Identifier,
        Self::Branch,
        Self::Loan,
        Self::Movement,
        Self::DeskException,
        Self::OpacSignIns,
        Self::PatronCategory,
        Self::Patron,
        Self::PatronFieldValue,
        Self::PatronSensitiveValue,
        Self::Hold,
        Self::AccountLine,
        Self::Transfer,
        Self::Notice,
        Self::Subscription,
        Self::SerialIssue,
        Self::Vendor,
        Self::Budget,
        Self::Fund,
        Self::Basket,
        Self::OrderLine,
        Self::Invoice,
        Self::Suggestion,
        Self::CoursePeriod,
        Self::CourseItem,
        Self::CourseEntry,
        Self::InterlibraryRequest,
        Self::InterlibraryAsk,
        Self::PartnerLibrary,
        Self::ArticleCopy,
    ];

    /// The declaration of this entity.
    #[must_use]
    pub const fn entity(self) -> &'static Entity {
        match self {
            Self::Item => &entities::ITEM,
            Self::Instance => &entities::INSTANCE,
            Self::Work => &entities::WORK,
            Self::Hub => &entities::HUB,
            Self::Agent => &entities::AGENT,
            Self::Subject => &entities::SUBJECT,
            Self::Contribution => &entities::CONTRIBUTION,
            Self::WorkSubject => &entities::WORK_SUBJECT,
            Self::WorkLanguage => &entities::WORK_LANGUAGE,
            Self::WorkRelation => &entities::WORK_RELATION,
            Self::Identifier => &entities::IDENTIFIER,
            Self::Branch => &entities::BRANCH,
            Self::Loan => &entities::LOAN,
            Self::Movement => &entities::MOVEMENT,
            Self::DeskException => &entities::DESK_EXCEPTION,
            Self::OpacSignIns => &entities::OPAC_SIGN_INS,
            Self::PatronCategory => &entities::PATRON_CATEGORY,
            Self::Patron => &entities::PATRON,
            Self::PatronFieldValue => &entities::PATRON_FIELD_VALUE,
            Self::PatronSensitiveValue => &entities::PATRON_SENSITIVE_VALUE,
            Self::Hold => &entities::HOLD,
            Self::AccountLine => &entities::ACCOUNT_LINE,
            Self::Transfer => &entities::TRANSFER,
            Self::Notice => &entities::NOTICE,
            Self::Subscription => &entities::SUBSCRIPTION,
            Self::SerialIssue => &entities::SERIAL_ISSUE,
            Self::Vendor => &acquisitions::VENDOR,
            Self::Budget => &acquisitions::BUDGET,
            Self::Fund => &acquisitions::FUND,
            Self::Basket => &acquisitions::BASKET,
            Self::OrderLine => &acquisitions::ORDER_LINE,
            Self::Invoice => &acquisitions::INVOICE,
            Self::Suggestion => &acquisitions::SUGGESTION,
            Self::CoursePeriod => &courses::COURSE_PERIOD,
            Self::CourseItem => &courses::COURSE_ITEM,
            Self::CourseEntry => &courses::COURSE_ENTRY,
            Self::InterlibraryRequest => &interlibrary::INTERLIBRARY_REQUEST,
            Self::InterlibraryAsk => &interlibrary::INTERLIBRARY_ASK,
            Self::PartnerLibrary => &interlibrary::PARTNER_LIBRARY,
            Self::ArticleCopy => &copies::ARTICLE_COPY,
        }
    }

    /// The module it belongs to: while that is off, the entity is not offered nor what leads to
    /// it, and a report that already reads it goes on working, as for a field.
    #[must_use]
    pub const fn module(self) -> Option<Module> {
        match self {
            Self::CoursePeriod | Self::CourseItem | Self::CourseEntry => {
                Some(Module::CourseReserves)
            }
            Self::InterlibraryRequest | Self::InterlibraryAsk | Self::PartnerLibrary => {
                Some(Module::InterlibraryLoan)
            }
            Self::ArticleCopy => Some(Module::ArticleCopies),
            _ => None,
        }
    }
}

/// Which rows of an entity an operator may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every row of the institution.
    Institution,
    /// Only the rows of the branches granted to the operator for reports. A row is of each
    /// branch these columns name.
    GrantedBranch(&'static [&'static str]),
    /// Each row says something of the one this relation leads to. In a list of that one,
    /// whoever reads it reads them; on their own, they are those of the rows the operator may
    /// read of its entity.
    PartOf(&'static str),
    /// Only the funds the operator may use (docs/specs/acquisitions/budgets.md, item 12). This
    /// column names the fund.
    NamedFund(&'static str),
}

/// Where the rows of an entity are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// In this table.
    Table(&'static str),
    /// In several tables, each with some of the rows, read one after the other.
    Arms(&'static [Arm]),
}

impl Stored {
    /// The one table with every row, read as it is or through expressions.
    #[must_use]
    pub const fn table(self) -> Option<&'static str> {
        match self {
            Self::Table(table) => Some(table),
            Self::Arms([arm]) => Some(arm.table),
            Self::Arms(_) => None,
        }
    }
}

/// A table with some of the rows of an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arm {
    /// The table.
    pub table: &'static str,
    /// Each column of the entity, in the same order in every arm: its name, and what it is
    /// in this table.
    pub columns: &'static [(&'static str, &'static str)],
}

impl Arm {
    /// What a column of the entity is in this table.
    #[must_use]
    pub fn column(&self, name: &str) -> Option<&'static str> {
        (self.columns.iter()).find_map(|(column, is)| (*column == name).then_some(*is))
    }
}

/// One entity as its owner declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entity {
    /// Stable name in a definition.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The domain that answers for what it exposes.
    pub owner: Owner,
    /// Which rows an operator may read.
    pub scope: Scope,
    /// What an account needs, beyond the Report Studio, to read any row: one of these, the
    /// first being the one a refusal names. Empty when it needs nothing else.
    pub needs: &'static [Permission],
    /// Where it is stored, one row per entity.
    pub stored: Stored,
    /// The integer columns that identify a row, in the order rows follow when nothing else
    /// sorts them: one, or the row it belongs to and its position there.
    pub key: &'static [&'static str],
    /// The column that is set once the row lost its personal data. From then on its personal
    /// fields have no value, whatever was left in their columns.
    pub erased: Option<&'static str>,
    /// What can be shown, filtered and sorted by.
    pub fields: &'static [Field],
    /// Entities reached without multiplying rows.
    pub relations: &'static [Relation],
    /// Entities of which one row can have many, never followed by a column.
    pub many: &'static [Many],
}

impl Entity {
    /// The column relations and lists refer to. An entity with a longer key is an entry of a
    /// list, and nothing refers to it.
    #[must_use]
    pub fn identifier(&self) -> &'static str {
        self.key.first().copied().unwrap_or("id")
    }

    /// The column with the number of the patron a row is about, when it is about one: its own
    /// for the patrons themselves, whose data an anonymization erases, or the one that leads to
    /// them.
    #[must_use]
    pub fn person(&self) -> Option<&'static str> {
        if self.erased.is_some() {
            return Some(self.identifier());
        }
        (self.relations.iter()).find_map(|relation| match relation.link {
            Link::Column(column) if relation.target == EntityId::Patron => Some(column),
            _ => None,
        })
    }

    /// The field of this name, if the entity declares it.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&'static Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// The relation of this name, if the entity declares it.
    #[must_use]
    pub fn relation(&self, name: &str) -> Option<&'static Relation> {
        self.relations.iter().find(|relation| relation.name == name)
    }

    /// The link to many rows of this name, if the entity declares it.
    #[must_use]
    pub fn many(&self, name: &str) -> Option<&'static Many> {
        self.many.iter().find(|many| many.name == name)
    }
}

/// The type of a field, which decides its comparisons and how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The integer that identifies a row of the entity it belongs to.
    Identifier,
    /// A whole number: a count, or a position in a list.
    Number,
    /// Text as written. Missing and empty text are the same answer.
    Text,
    /// Text as written that says where an Item stands: it is ordered as the shelf is.
    CallNumber,
    /// A calendar day, stored as `YYYY-MM-DD`. Imported data may hold another text, which
    /// is no day.
    Date,
    /// A day and its time by the clock of the library. It is compared by its day.
    Moment,
    /// An amount in cents of the library's currency.
    Money,
    /// An amount in millionths of the library's currency, as Acquisitions keeps them. It is
    /// added up as it is, and shown and compared to the cent.
    Price,
    /// Zero is no; any other number is yes.
    YesNo,
    /// A number the library names in a list of its own.
    Coded(CodeList),
    /// A number of a list the product fixes, whose names are interface text or terms of
    /// BIBFRAME.
    Fixed(FixedList),
}

/// A list of classes the product fixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedList {
    /// `elzevir_domain::catalog::AgentKind`.
    AgentKind,
    /// `elzevir_domain::catalog::SubjectKind`.
    SubjectKind,
    /// `elzevir_domain::catalog::IdentifierKind`.
    IdentifierKind,
    /// The BIBFRAME class of each `IdentifierKind`. A number that is none of them has none.
    IdentifierClass,
    /// `elzevir_domain::catalog::WorkRelationKind`.
    WorkRelationKind,
    /// The BIBFRAME property of each `WorkRelationKind`. A number that is none of them has
    /// none.
    WorkRelationProperty,
    /// `crate::material::ContentKind`.
    ContentKind,
    /// `crate::material::CarrierKind`.
    CarrierKind,
    /// `crate::loans::MovementKind`.
    MovementKind,
    /// `crate::loans::RenewalChannel`.
    RenewalChannel,
    /// `crate::holds::HoldStanding`.
    HoldStanding,
    /// `crate::holds::HoldChannel`.
    HoldChannel,
    /// `crate::accounts::LineKind`.
    AccountLineKind,
    /// `crate::transfers::TransferWhy`.
    TransferWhy,
    /// `elzevir_domain::notice_text::NoticeTextKind`, those that go to a patron.
    NoticeKind,
    /// `elzevir_domain::notice::Transport`.
    NoticeChannel,
    /// `crate::notice_center::NoticeState`.
    NoticeState,
    /// `elzevir_domain::serial::receiving::IssueState`.
    IssueState,
    /// `elzevir_domain::acquisitions::order_line::LineStatus`.
    LineStatus,
    /// `elzevir_domain::suggestion::SuggestionStatus`.
    SuggestionStatus,
    /// `elzevir_domain::interlibrary::Direction`.
    RequestDirection,
    /// `elzevir_domain::interlibrary::RequestKind`.
    RequestKind,
    /// `elzevir_domain::interlibrary::RequestState`.
    RequestState,
    /// `elzevir_domain::article_copies::COPY_STATES`.
    CopyState,
    /// `elzevir_domain::article_copies::CopyFormat`.
    CopyFormat,
    /// The days of the week, from 0 for Sunday, as the calendar of the library numbers them.
    Weekday,
    /// The months of a year, from 1.
    MonthOfYear,
    /// The Dewey main classes, each by its first number: 0, 100, and so on to 900.
    MainClass,
}

impl FixedList {
    /// What this value is called whatever the language: its BIBFRAME class or property or,
    /// for the content and the carrier, its name in the search index. Where a hold stands,
    /// how it came, what an account line is, and the lists of transfers and notices have words
    /// of their own. Days, months, and main classes are numbers already.
    #[must_use]
    pub fn term(self, code: u8) -> Option<&'static str> {
        match self {
            Self::AgentKind => AgentKind::from_code(code).map(AgentKind::bibframe_class),
            Self::SubjectKind => SubjectKind::from_code(code).map(SubjectKind::bibframe_class),
            Self::IdentifierKind | Self::IdentifierClass => {
                IdentifierKind::from_code(code).map(IdentifierKind::bibframe_class)
            }
            Self::WorkRelationKind | Self::WorkRelationProperty => {
                WorkRelationKind::from_code(code).map(WorkRelationKind::bibframe_property)
            }
            Self::ContentKind => (ContentKind::all().iter())
                .find(|kind| kind.code() == code)
                .map(|kind| kind.name()),
            Self::CarrierKind => (CarrierKind::all().iter())
                .find(|kind| kind.code() == code)
                .map(|kind| kind.name()),
            Self::HoldStanding => (HoldStanding::ALL.iter())
                .find(|standing| standing.code() == code)
                .map(|standing| standing.term()),
            Self::HoldChannel => (HoldChannel::ALL.iter())
                .find(|channel| channel.code() == code)
                .map(|channel| channel.term()),
            Self::AccountLineKind => (LineKind::all())
                .find(|kind| kind.number() == code)
                .map(LineKind::term),
            Self::TransferWhy => (TransferWhy::ALL.iter())
                .find(|why| why.code() == code)
                .map(|why| why.term()),
            Self::NoticeKind => (NoticeTextKind::ALL.iter())
                .find(|kind| kind.code() == code)
                .map(|kind| kind.term()),
            Self::NoticeChannel => (Transport::ALL.iter())
                .find(|channel| channel.code() == code)
                .map(|channel| channel.as_str()),
            Self::NoticeState => (NoticeState::ALL.iter())
                .find(|state| state.code() == code)
                .map(|state| state.term()),
            Self::IssueState => (IssueState::ALL.iter())
                .find(|state| state.code() == code)
                .map(|state| state.term()),
            Self::LineStatus => (LineStatus::ALL.iter())
                .find(|status| status.code() == code)
                .map(|status| status.as_str()),
            Self::SuggestionStatus => (SuggestionStatus::ALL.iter())
                .find(|status| status.code() == code)
                .map(|status| status.as_str()),
            Self::RequestDirection => (Direction::ALL.iter())
                .find(|direction| direction.code() == code)
                .map(|direction| direction.as_str()),
            Self::RequestKind => (RequestKind::ALL.iter())
                .find(|kind| kind.code() == code)
                .map(|kind| kind.as_str()),
            Self::RequestState => (RequestState::ALL.iter())
                .find(|state| state.code() == code)
                .map(|state| state.term()),
            Self::CopyState => (COPY_STATES.iter())
                .find(|state| state.code() == code)
                .map(|state| state.term()),
            Self::CopyFormat => (CopyFormat::ALL.iter())
                .find(|format| format.code() == code)
                .map(|format| format.as_str()),
            Self::MovementKind => (MovementKind::ALL.iter())
                .find(|kind| kind.code() == code)
                .map(|kind| kind.term()),
            Self::RenewalChannel => (RenewalChannel::ALL.iter())
                .find(|channel| channel.code() == code)
                .map(|channel| channel.term()),
            Self::Weekday | Self::MonthOfYear | Self::MainClass => None,
        }
    }
}

/// What a calendar day is part of, or is within it. A field of days has them all, each named
/// after a dot (`acquired_on.month`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayPart {
    /// The year, a number.
    Year,
    /// The month of its year, held as its first day.
    Month,
    /// The week, held as its first day, a Sunday.
    Week,
    /// The month whatever the year.
    MonthOfYear,
    /// The day of the month, a number.
    DayOfMonth,
    /// The day of the week.
    Weekday,
}

impl DayPart {
    /// Every part, the longest first.
    pub const ALL: [Self; 6] = [
        Self::Year,
        Self::Month,
        Self::Week,
        Self::MonthOfYear,
        Self::DayOfMonth,
        Self::Weekday,
    ];

    /// How a definition names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Week => "week",
            Self::MonthOfYear => "month_of_year",
            Self::DayOfMonth => "day_of_month",
            Self::Weekday => "weekday",
        }
    }

    /// The type of its values.
    #[must_use]
    pub const fn kind(self) -> Kind {
        match self {
            Self::Year | Self::DayOfMonth => Kind::Number,
            Self::Month | Self::Week => Kind::Date,
            Self::MonthOfYear => Kind::Fixed(FixedList::MonthOfYear),
            Self::Weekday => Kind::Fixed(FixedList::Weekday),
        }
    }

    /// The day that stands for the month or the week of this one, which is itself in the
    /// other parts.
    #[must_use]
    pub fn start(self, day: Date) -> Date {
        match self {
            Self::Month => day.first_of_month(),
            Self::Week => {
                let since = i64::from(day.weekday().to_sunday_zero_offset());
                day.saturating_sub(since.days())
            }
            Self::Year | Self::MonthOfYear | Self::DayOfMonth | Self::Weekday => day,
        }
    }
}

/// The list that names the values of a coded field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeList {
    /// The table of the list.
    pub table: &'static str,
    /// The column a coded field refers to.
    pub key: &'static str,
    /// The column with the name.
    pub label: &'static str,
    /// The column and value that pick one list out of a table that holds several.
    pub only: Option<(&'static str, Pick)>,
    /// Whether the number zero says there is no value.
    pub zero_is_missing: bool,
    /// The `GLOB` pattern a name must fit; one that does not is no value.
    pub like: Option<&'static str>,
}

/// The branches, for an answer picked by the name of the branch.
pub const BRANCHES: CodeList = CodeList {
    table: "branches",
    key: "id",
    label: "name",
    only: None,
    zero_is_missing: false,
    like: None,
};

/// The budgets, for an answer picked by the description of the budget.
pub const BUDGETS: CodeList = CodeList {
    table: "budgets",
    label: "description",
    ..BRANCHES
};

/// The value that picks one list out of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A word.
    Text(&'static str),
    /// A number the product fixes.
    Number(u8),
}

/// Who may see a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exposure {
    /// Whoever may open the entity.
    Open,
    /// Only an account with this permission as well.
    Restricted(Permission),
    /// Personal data of a patron (docs/specs/circulation/lgpd.md, item 32), only for an
    /// account with this permission as well.
    Personal(Permission),
}

impl Exposure {
    /// Whether an account that may open the entity, with these permissions, may see it.
    #[must_use]
    pub fn open_to(self, permissions: &BTreeSet<Permission>) -> bool {
        match self {
            Self::Open => true,
            Self::Restricted(needed) | Self::Personal(needed) => permissions.contains(&needed),
        }
    }
}

/// One field of an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The type of its values.
    pub kind: Kind,
    /// Where its value comes from.
    pub source: Source,
    /// Whether a row can have no value.
    pub optional: bool,
    /// Who may see it.
    pub exposure: Exposure,
    /// The module it belongs to: while that is off, the field is not offered, and a report
    /// that already uses it goes on working.
    pub module: Option<Module>,
}

/// Where the value of a field comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// This column of the entity's table.
    Column(&'static str),
    /// Yes when this column has a value.
    Set(&'static str),
    /// The name of a person, from the columns of the surname, of the name they prefer, and of
    /// the first name that stands for it when there is none; the last two can be missing:
    /// "Surname, Name", as every list of patrons writes it.
    Name(&'static str, &'static str, &'static str),
    /// What was typed for this row, or the name of what was picked from a list.
    Answer(AnswerOf),
    /// The rows of another entity that belong to this one: how many, for a number, or
    /// whether there is any, for a yes or no.
    Rows(Rows),
    /// Yes for the row with the lowest position among those of the same parent, the first
    /// column of the key.
    First,
    /// The year in this column, which holds a date as the publication writes it.
    Year(&'static str),
    /// The Dewey main class of the call number in this column, when it begins with a class.
    MainClass(&'static str),
    /// The day, the hour, or for a [`Kind::Moment`] the day and time, in this column, which
    /// holds a moment with the offset of the library's clock when it was written.
    Clock(&'static str),
    /// The first entry of one list of this row that is of one kind.
    Entry(EntryOf),
    /// What kind of content an Instance has, by its classes and those of its Work.
    Content,
    /// What carries the content of an Instance, by its classes.
    Carrier,
    /// Whether a Work is an academic thesis: it has a `bf:dissertation`, or that genre.
    Thesis,
    /// A note of an Item.
    Note(NoteOf),
    /// Whether a loan still out was due before the day of the run, for a yes or no; or how many
    /// days after its due day it came back, or is today, for a number. Zero is on time.
    Overdue,
    /// Whether the operator has this branch among those granted for reports.
    Granted,
    /// What an order line charges its fund, or a fund was charged, as the library sums funds
    /// (docs/specs/acquisitions/budgets.md, items 17 to 19).
    Charged(Charge),
}

/// A value kept either as text or as the number of a named choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerOf {
    /// The column with the text.
    pub typed: &'static str,
    /// The column with the number of the choice.
    pub picked: &'static str,
    /// The table of the choices.
    pub table: &'static str,
    /// Its column with their names.
    pub label: &'static str,
}

/// Which part of a fund's money.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    /// Waiting on what was not received yet.
    Ordered,
    /// Received or invoiced.
    Spent,
    /// Given to the fund, and neither ordered nor spent.
    Available,
    /// What an order line costs in all, whatever its fund is charged: the price paid, or the
    /// estimate while there is none, times the copies (docs/specs/acquisitions/orders.md).
    Cost {
        /// With the tax.
        taxed: bool,
    },
}

/// The first entry of a list, in its order, with a number the product fixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryOf {
    /// The [`Many`] link that leads to the list.
    pub list: &'static str,
    /// The field of the list that must have the number.
    pub kind: &'static str,
    /// The number.
    pub is: u8,
    /// The field of the list that is read.
    pub value: &'static str,
}

/// Which of the notes of an Item (docs/specs/catalog/item-batches.md, item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteOf {
    /// The one the OPAC shows.
    Public,
    /// The one only staff see.
    Staff,
}

/// Rows of another entity that belong to a row, each counted once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows {
    /// The [`Many`] links to follow, by name, each from the entity the one before leads to.
    pub through: &'static [&'static str],
    /// The yes or no field of the last entity that a row must have as yes to count.
    pub only: Option<&'static str>,
    /// Whether the count is a fact of the row it is shown on, which whoever sees that row may
    /// know: rows count whatever their branch, and without the permission their entity needs.
    pub whole: bool,
}

impl Field {
    /// A required field anyone may see, stored in the column of the same name.
    const fn new(name: &'static str, label: &'static str, kind: Kind) -> Self {
        Self {
            name,
            label,
            kind,
            source: Source::Column(name),
            optional: false,
            exposure: Exposure::Open,
            module: None,
        }
    }

    /// Offered only while this module is on.
    const fn of_module(self, module: Module) -> Self {
        Self {
            module: Some(module),
            ..self
        }
    }

    const fn optional(self) -> Self {
        Self {
            optional: true,
            ..self
        }
    }

    /// Read from somewhere else than a column of the row. It can always be missing.
    const fn from(self, source: Source) -> Self {
        Self {
            source,
            optional: true,
            ..self
        }
    }

    /// Whether this column has a value.
    const fn set(self, column: &'static str) -> Self {
        Self {
            source: Source::Set(column),
            ..self
        }
    }

    /// Read from this column, which holds a moment.
    const fn clock(self, column: &'static str) -> Self {
        Self {
            source: Source::Clock(column),
            ..self
        }
    }

    const fn column(self, column: &'static str) -> Self {
        Self {
            source: Source::Column(column),
            ..self
        }
    }

    /// Personal data of a patron, which an anonymized one does not have.
    const fn personal(self) -> Self {
        Self {
            optional: true,
            exposure: Exposure::Personal(Permission::SeePatrons),
            ..self
        }
    }

    /// Computed from the rows reached through these links.
    const fn rows(self, through: &'static [&'static str]) -> Self {
        Self {
            source: Source::Rows(Rows {
                through,
                only: None,
                whole: false,
            }),
            ..self
        }
    }
}

/// A link to at most one row of another entity, which never multiplies rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// How a row finds the other.
    pub link: Link,
    /// The entity it leads to.
    pub target: EntityId,
    /// Whether a row can lead nowhere.
    pub optional: bool,
    /// Whether what it leads to is part of the row it starts from: whoever may read the row
    /// sees it, whatever its branch. The permission it needs is still asked.
    pub whole: bool,
}

/// How a row of an entity finds its one row of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// This column of the entity's table holds the target's key.
    Column(&'static str),
    /// Many rows of another table lead to the target, and only the first counts.
    First(FirstOf),
}

/// The first row, in order, of a table that joins two entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstOf {
    /// The table that joins them.
    pub table: &'static str,
    /// Its column with the key of the entity the relation starts from.
    pub from: &'static str,
    /// Its column with the key of the target.
    pub to: &'static str,
    /// Its yes or no column a row must have as yes to count.
    pub flag: &'static str,
    /// Its column that says which row comes first, unique for each `from`.
    pub order: &'static str,
}

/// A link to any number of rows of another entity. It enters a report as "has some", as "has
/// none", or as a count, so it never multiplies rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Many {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The entity it leads to.
    pub target: EntityId,
    /// The column of the target's table that holds the key of this entity.
    pub column: &'static str,
}

/// Whether what an entity is charged is asked of a fund, or of a line that is charged to one.
#[cfg(test)]
fn charged_to_a_fund(entity: &Entity, charge: Charge) -> bool {
    match entity.stored.table() {
        Some("order_lines") => charge != Charge::Available,
        Some("funds") => !matches!(charge, Charge::Cost { .. }),
        _ => false,
    }
}

/// What is wrong with a declaration, for the tests that hold the model together.
#[cfg(test)]
fn flaws(entity: &Entity) -> Vec<String> {
    use elzevir_data::personal_data::PERSONAL_TABLES;

    let personal_column = |table: &str, column: &str| {
        PERSONAL_TABLES
            .iter()
            .any(|declared| declared.table == table && declared.personal.contains(&column))
    };
    let personal_of = |column: &'static str| match entity.stored {
        Stored::Table(table) => personal_column(table, column),
        // What a column is in an arm can read other tables, which it names.
        Stored::Arms(arms) => arms.iter().any(|arm| {
            let is = arm.column(column).unwrap_or_default();
            let words = || is.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            words().any(|word| {
                let mut read = words().chain([arm.table]);
                read.any(|table| personal_column(table, word))
            })
        }),
    };
    let stored_in = |table| entity.stored == Stored::Table(table);
    let mut flaws = names_flaws(entity);
    for field in entity.fields {
        let personal = match field.source {
            Source::Column(column) | Source::Year(column) | Source::MainClass(column) => {
                personal_of(column)
            }
            Source::Clock(column) => {
                if !matches!(field.kind, Kind::Date | Kind::Moment | Kind::Number) {
                    flaws.push(format!("{} is nothing of a moment", field.name));
                }
                personal_of(column)
            }
            Source::Set(column) => {
                if field.kind != Kind::YesNo {
                    flaws.push(format!("{} is no yes or no", field.name));
                }
                personal_of(column)
            }
            Source::Name(surname, preferred, first) => {
                if field.kind != Kind::Text {
                    flaws.push(format!("{} is no name", field.name));
                }
                personal_of(surname) || personal_of(preferred) || personal_of(first)
            }
            Source::Answer(answer) => {
                if field.kind != Kind::Text {
                    flaws.push(format!("{} is no text", field.name));
                }
                personal_of(answer.typed) || personal_column(answer.table, answer.label)
            }
            Source::Rows(_) | Source::First | Source::Entry(_) => {
                flaws.extend(list_flaw(entity, field));
                false
            }
            Source::Content | Source::Carrier | Source::Thesis | Source::Granted => {
                flaws.extend(place_flaw(entity, field));
                false
            }
            Source::Overdue => {
                if !of_a_loan(entity) || !matches!(field.kind, Kind::Number | Kind::YesNo) {
                    flaws.push(format!("{} is not of a loan", field.name));
                }
                false
            }
            Source::Charged(charge) => {
                if !charged_to_a_fund(entity, charge) || field.kind != Kind::Price {
                    flaws.push(format!("{} is charged to no fund", field.name));
                }
                false
            }
            Source::Note(_) => {
                if !stored_in("items") || field.kind != Kind::Text {
                    flaws.push(format!("{} is not a note of an Item", field.name));
                }
                false
            }
        };
        flaws.extend(exposure_flaw(field, personal));
        if let Kind::Coded(list) = field.kind
            && personal_column(list.table, list.label)
        {
            flaws.push(format!("{} is named by personal data", field.name));
        }
    }
    flaws
}

/// What is wrong with a field that only the rows of one table have.
#[cfg(test)]
fn place_flaw(entity: &Entity, field: &Field) -> Option<String> {
    let (table, kind, place) = match field.source {
        Source::Content => (
            "instances",
            Kind::Fixed(FixedList::ContentKind),
            "an Instance",
        ),
        Source::Carrier => (
            "instances",
            Kind::Fixed(FixedList::CarrierKind),
            "an Instance",
        ),
        Source::Thesis => ("works", Kind::YesNo, "a Work"),
        _ => ("branches", Kind::YesNo, "a branch"),
    };
    (entity.stored != Stored::Table(table) || field.kind != kind)
        .then(|| format!("{} is not of {place}", field.name))
}

/// What is wrong with a field worked out from the rows of a list.
#[cfg(test)]
fn list_flaw(entity: &Entity, field: &Field) -> Option<String> {
    let (holds, wrong) = match field.source {
        Source::Rows(rows) => (
            matches!(field.kind, Kind::Number | Kind::YesNo) && reaches(entity, rows),
            "counts nothing",
        ),
        Source::First => (
            field.kind == Kind::YesNo && entity.key.len() == 2,
            "has no position to be first in",
        ),
        Source::Entry(entry) => {
            let list = (entity.many(entry.list)).map(|many| many.target.entity());
            let found = list.is_some_and(|list| {
                let kept_as = (list.field(entry.value)).map(|field| field.kind);
                list.field(entry.kind).is_some() && kept_as == Some(field.kind)
            });
            (found, "is in no list")
        }
        _ => return None,
    };
    (!holds).then(|| format!("{} {wrong}", field.name))
}

/// What is wrong with who may see a field, which holds personal data or not.
#[cfg(test)]
fn exposure_flaw(field: &Field, personal: bool) -> Option<String> {
    use super::projections::permission_sees_patrons;

    let wrong = match field.exposure {
        Exposure::Personal(_) if !personal => "is not a declared personal column",
        Exposure::Personal(grant) if !permission_sees_patrons(grant) => {
            "needs a permission that sees patrons"
        }
        Exposure::Open | Exposure::Restricted(_) if personal => "shows personal data unmarked",
        _ => return None,
    };
    Some(format!("{} {wrong}", field.name))
}

/// Whether the rows have what says that a loan is late.
#[cfg(test)]
fn of_a_loan(entity: &Entity) -> bool {
    let Stored::Arms(arms) = entity.stored else {
        return false;
    };
    let mut needed = ["open", "due", "returned_at"].iter();
    needed.all(|column| arms.iter().all(|arm| arm.column(column).is_some()))
}

/// What is wrong with the names of a declaration, and with how its rows are kept.
#[cfg(test)]
fn names_flaws(entity: &Entity) -> Vec<String> {
    use elzevir_data::personal_data::{Anonymized, PERSONAL_TABLES};

    let word =
        |name: &str| !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let mut flaws = Vec::new();
    let names: Vec<_> = (entity.fields.iter().map(|field| field.name))
        .chain(entity.relations.iter().map(|relation| relation.name))
        .chain(entity.many.iter().map(|many| many.name))
        .collect();
    for (at, name) in names.iter().enumerate() {
        if names.iter().take(at).any(|earlier| earlier == name) {
            flaws.push(format!("{name} is declared twice"));
        }
        // A tag of an exchange format has digits; a name of the model never does.
        if !word(name) {
            flaws.push(format!("{name} is not a plain word"));
        }
    }
    if let Stored::Arms([first, others @ ..]) = entity.stored {
        let names = |arm: &Arm| {
            arm.columns
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
        };
        for arm in others {
            if names(arm) != names(first) {
                flaws.push(format!("{} has other columns", arm.table));
            }
        }
    }
    let personal = |field: &Field| matches!(field.exposure, Exposure::Personal(_));
    // Rows deleted with the anonymization leave nothing to be hidden.
    let deleted = (PERSONAL_TABLES.iter()).any(|table| {
        entity.stored == Stored::Table(table.table)
            && matches!(table.anonymized, Anonymized::Deleted)
    });
    if entity.erased.is_none() && !deleted && entity.fields.iter().any(personal) {
        flaws.push(format!("{} never loses its personal data", entity.name));
    }
    if entity.person().is_none() && entity.fields.iter().any(personal) {
        flaws.push(format!("{} does not say whose data it has", entity.name));
    }
    if entity.scope != Scope::Institution && entity.needs.is_empty() {
        flaws.push(format!("{} asks for no permission", entity.name));
    }
    if let Scope::PartOf(whole) = entity.scope {
        // Its rows are found by a column, and are of a table with a scope of its own.
        let whole = entity.relation(whole);
        let found = whole.is_some_and(|whole| {
            matches!(whole.link, Link::Column(_))
                && matches!(whole.target.entity().scope, Scope::GrantedBranch(_))
                && matches!(whole.target.entity().stored, Stored::Table(_))
        });
        if !found {
            flaws.push(format!("{} is part of nothing", entity.name));
        }
    }
    flaws
}

/// Whether the links of a count exist and end where its condition is a yes or no.
#[cfg(test)]
fn reaches(entity: &Entity, rows: Rows) -> bool {
    let mut names = rows.through.iter();
    let last = names
        .next()
        .and_then(|name| entity.many(name))
        .and_then(|first| names.try_fold(first, |many, name| many.target.entity().many(name)));
    last.is_some_and(|last| {
        let last = last.target.entity();
        if let Stored::Arms(arms) = last.stored {
            // Each table is counted whole or not at all.
            let decided = |only| {
                let is = |arm: &Arm| matches!(arm.column(only), Some("0" | "1"));
                arms.iter().all(is)
            };
            return rows.whole && rows.only.is_none_or(decided);
        }
        rows.only
            .is_none_or(|only| (last.field(only)).is_some_and(|field| field.kind == Kind::YesNo))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declaration_of_the_model_holds() {
        for id in EntityId::ALL {
            let entity = id.entity();
            assert_eq!(flaws(entity), Vec::<String>::new(), "{}", entity.name);
            assert_eq!(serde_json::to_value(id).unwrap(), entity.name);
        }
    }

    #[test]
    fn the_values_of_a_list_have_terms_of_their_own() {
        let fields = EntityId::ALL.into_iter().flat_map(|id| id.entity().fields);
        for field in fields {
            // Several kinds of identifier are of one BIBFRAME class.
            let (Kind::Fixed(list), false) = (field.kind, field.name.ends_with("class")) else {
                continue;
            };
            let mut terms: Vec<_> = (0..=u8::MAX).filter_map(|code| list.term(code)).collect();
            let count = terms.len();
            terms.sort_unstable();
            terms.dedup();
            assert_eq!(terms.len(), count, "{}", field.name);
            assert!(
                terms.iter().all(|term| !term.contains(['_', ' '])),
                "{terms:?}"
            );
        }
    }

    #[test]
    fn a_wrong_declaration_is_found() {
        // The test above is only as good as `flaws`: each mistake it guards against is made
        // here on a made-up entity over the patrons table.
        const WRONG: Entity = Entity {
            name: "patron",
            label: "",
            owner: Owner::Patrons,
            scope: Scope::GrantedBranch(&["branch_id"]),
            needs: &[],
            stored: Stored::Table("patrons"),
            key: &["id"],
            erased: None,
            fields: &[
                Field::new("surname", "", Kind::Text),
                Field::new("name", "", Kind::Date).from(Source::Name(
                    "surname",
                    "preferred_name",
                    "first_name",
                )),
                Field::new("gone", "", Kind::Date).set("anonymized_at"),
                Field {
                    exposure: Exposure::Personal(Permission::Cataloguing),
                    ..Field::new("email", "", Kind::Text)
                },
                Field {
                    exposure: Exposure::Personal(Permission::SeePatrons),
                    ..Field::new("enrolled", "", Kind::Date)
                },
                Field {
                    exposure: Exposure::Personal(Permission::SeePatrons),
                    ..Field::new("phone", "", Kind::Text)
                },
                Field::new("enrolled", "", Kind::Date),
                Field::new("tag_100", "", Kind::Date).column("expires"),
                Field::new("items", "", Kind::Number).rows(&["loans"]),
                Field {
                    source: Source::First,
                    ..Field::new("first", "", Kind::YesNo)
                },
                Field::new("isbn", "", Kind::Text).from(Source::Entry(EntryOf {
                    list: "identifiers",
                    kind: "kind",
                    is: 1,
                    value: "value",
                })),
                Field::new("content", "", Kind::Text).from(Source::Content),
                Field::new("note", "", Kind::Number).from(Source::Note(NoteOf::Staff)),
                Field::new("answer", "", Kind::Date).from(Source::Answer(AnswerOf {
                    typed: "enrolled",
                    picked: "category_id",
                    table: "patron_categories",
                    label: "name",
                })),
                Field::new("late", "", Kind::Number).from(Source::Overdue),
                Field::new("spent", "", Kind::Price).from(Source::Charged(Charge::Spent)),
                Field::new("hour", "", Kind::Text).clock("enrolled"),
                Field {
                    source: Source::Granted,
                    ..Field::new("mine", "", Kind::YesNo)
                },
                Field::new("thesis", "", Kind::YesNo).from(Source::Thesis),
            ],
            relations: &[],
            many: &[],
        };
        assert_eq!(
            flaws(&WRONG),
            [
                "enrolled is declared twice",
                "tag_100 is not a plain word",
                "patron never loses its personal data",
                "patron does not say whose data it has",
                "patron asks for no permission",
                "surname shows personal data unmarked",
                "name is no name",
                "name shows personal data unmarked",
                "gone is no yes or no",
                "email needs a permission that sees patrons",
                "enrolled is not a declared personal column",
                "items counts nothing",
                "first has no position to be first in",
                "isbn is in no list",
                "content is not of an Instance",
                "note is not a note of an Item",
                "answer is no text",
                "late is not of a loan",
                "spent is charged to no fund",
                "hour is nothing of a moment",
                "mine is not of a branch",
                "thesis is not of a Work",
            ]
        );
    }

    #[test]
    fn an_entity_in_two_tables_is_the_same_in_both() {
        const HALVES: &[Arm] = &[
            Arm {
                table: "patrons",
                columns: &[("id", "id"), ("name", "upper(surname)")],
            },
            Arm {
                table: "loans",
                columns: &[("id", "id")],
            },
        ];
        const NAME: &[Field] = &[Field::new("name", "", Kind::Text)];
        let half = Entity {
            stored: Stored::Arms(HALVES),
            fields: NAME,
            ..*EntityId::Loan.entity()
        };
        let lost = Entity {
            scope: Scope::PartOf("loan"),
            ..*EntityId::PatronFieldValue.entity()
        };
        assert_eq!(flaws(&lost), ["patron_field_value is part of nothing"]);
        assert_eq!(
            flaws(&half),
            [
                "loans has other columns",
                "name shows personal data unmarked"
            ]
        );
    }

    #[test]
    fn catalog_entities_have_a_bibframe_name_and_are_open_to_the_institution() {
        use elzevir_data::bibframe::{classes, properties};

        for id in EntityId::ALL {
            let entity = id.entity();
            let open = entity.scope == Scope::Institution && entity.needs.is_empty();
            let of_catalog = matches!(entity.owner, Owner::Catalog | Owner::Institution);
            // Its name is on every order, invoice, and subscription.
            let vendor = entity.name == "vendor";
            assert_eq!(open, of_catalog || vendor, "{}", entity.name);
            // The rows of a Work's lists say whose list it is.
            let term = entity.name.trim_start_matches("work_");
            let class = |name: &str| name.to_lowercase() == term;
            let named = classes().iter().any(|term| class(term.name))
                // A subject may be of any class, so the ontology only has the property.
                || properties().iter().any(|term| class(term.name));
            assert_eq!(named, entity.owner == Owner::Catalog, "{}", entity.name);
        }
    }

    #[test]
    fn an_item_leads_to_its_work_without_multiplying_rows() {
        let instance = EntityId::Item.entity().relation("instance").unwrap();
        let work = instance.target.entity().relation("work").unwrap();
        assert_eq!(work.target, EntityId::Work);
        assert!(work.target.entity().field("title").is_some());
        assert!(EntityId::Item.entity().field("title").is_none());
        assert!(EntityId::Work.entity().relation("instances").is_none());
        assert!(EntityId::Work.entity().many("instances").is_some());
        let agent = work.target.entity().relation("primary_agent").unwrap();
        assert!(matches!(agent.link, Link::First(_)) && agent.optional);
    }
}
