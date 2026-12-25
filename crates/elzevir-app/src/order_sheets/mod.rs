// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheet of a basket's lines: its columns, and the models the library keeps
//! (docs/specs/acquisitions/order-sheets.md, items 1 to 9). Koha: `GetBasketAsCSV`,
//! `GetBasketGroupAsCSV` and `csv_profiles` of baskets.

use serde::{Deserialize, Serialize};

use crate::order_lines::StoredLine;

pub mod changes;
pub mod reading;
#[cfg(test)]
mod tests;

/// Most characters of a model's name, and of a heading of the library's own (item 7).
pub const MAX_SHEET_NAME: usize = 100;

/// Declares the columns with the names they are kept by.
macro_rules! columns {
    ($($(#[$doc:meta])* $variant:ident = $name:literal,)*) => {
        /// A column of an order sheet (item 3).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum SheetColumn {
            $($(#[$doc])* #[serde(rename = $name)] $variant,)*
        }

        impl SheetColumn {
            /// Every column, in the order the form lists them.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The name it is kept by, which never changes.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            /// The Fluent key of its heading.
            #[must_use]
            pub const fn message_key(self) -> &'static str {
                match self { $(Self::$variant => concat!("order-sheet-column-", $name),)* }
            }
        }
    };
}

columns! {
    /// The line's number, by which the sheet finds it again (Koha: `ordernumber`).
    Line = "line",
    /// Where the line stands.
    Status = "status",
    /// The day the line was created (Koha: `entrydate`).
    Created = "created",
    /// The record's title.
    Title = "title",
    /// The record's main contributor.
    Author = "author",
    /// The record's publisher (Koha: `publishercode`).
    Publisher = "publisher",
    /// The record's date (Koha: `publicationyear`).
    Published = "published",
    /// The record's edition.
    Edition = "edition",
    /// The record's series statement (Koha: `collectiontitle`).
    Series = "series",
    /// The record's first ISBN.
    Isbn = "isbn",
    /// Copies ordered.
    Quantity = "quantity",
    /// Copies received.
    Received = "received",
    /// The code of the fund that pays.
    Fund = "fund",
    /// The fund's name.
    FundName = "fund-name",
    /// The fund's budget.
    Budget = "budget",
    /// The currency of the list price.
    Currency = "currency",
    /// The vendor's price of one copy (Koha: `listprice`).
    ListPrice = "list-price",
    /// The discount, as a percentage.
    Discount = "discount",
    /// The tax rate, as a percentage.
    TaxRate = "tax-rate",
    /// The replacement price as typed.
    Replacement = "replacement",
    /// The unit price as typed.
    Unit = "unit",
    /// The retail price with tax (Koha: `rrp_tax_included`).
    RetailIncluded = "retail-included",
    /// The retail price without tax.
    RetailExcluded = "retail-excluded",
    /// The estimated cost of one copy with tax (Koha: `ecost_tax_included`).
    EstimatedIncluded = "estimated-included",
    /// The estimated cost of one copy without tax.
    EstimatedExcluded = "estimated-excluded",
    /// The tax on the whole line.
    TaxValue = "tax-value",
    /// What the whole line costs with tax, as the basket's page shows it.
    Total = "total",
    /// Whether the price is uncertain.
    Uncertain = "uncertain",
    /// When the copies are expected.
    Expected = "expected",
    /// The note for staff.
    Note = "note",
    /// The note for the vendor (Koha: `order_vendornote`).
    VendorNote = "vendor-note",
    /// The basket's number.
    Basket = "basket",
    /// The basket's name.
    BasketName = "basket-name",
    /// The name of the contract the basket names.
    Contract = "contract",
    /// The contract's number.
    ContractNumber = "contract-number",
    /// The branch the basket is billed to (Koha: `billingplace`).
    Billing = "billing",
    /// The branch the basket is delivered at (Koha: `deliveryplace`).
    Delivery = "delivery",
    /// The basket group's name.
    Group = "group",
    /// The branch the group is billed to.
    GroupBilling = "group-billing",
    /// Where the group is delivered.
    GroupDelivery = "group-delivery",
    /// The vendor's name.
    Vendor = "vendor",
    /// The library's account number at the vendor (Koha: `clientnumber`).
    VendorAccount = "vendor-account",
    /// The vendor's postal address.
    VendorAddress = "vendor-address",
}

impl SheetColumn {
    /// The columns of a sheet without a model: Koha's default ones and what a line needs to
    /// come back whole (item 6).
    pub const STANDARD: &'static [Self] = &[
        Self::Line,
        Self::Contract,
        Self::Created,
        Self::Isbn,
        Self::Author,
        Self::Title,
        Self::Published,
        Self::Publisher,
        Self::Series,
        Self::VendorNote,
        Self::Quantity,
        Self::ListPrice,
        Self::Currency,
        Self::Discount,
        Self::TaxRate,
        Self::RetailIncluded,
        Self::Unit,
        Self::Replacement,
        Self::Fund,
        Self::Uncertain,
        Self::Expected,
        Self::Note,
        Self::Delivery,
        Self::Billing,
    ];

    /// The column kept by `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|column| column.as_str() == name)
    }
}

/// The kind of file of a sheet (item 5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetFormat {
    /// Excel.
    #[default]
    Xlsx,
    /// `OpenDocument`.
    Ods,
    /// Text separated by semicolons.
    Semicolon,
    /// Text separated by commas.
    Comma,
    /// Text separated by tabs.
    Tab,
}

impl SheetFormat {
    /// Every kind, in the order offered.
    pub const ALL: [Self; 5] = [
        Self::Xlsx,
        Self::Ods,
        Self::Semicolon,
        Self::Comma,
        Self::Tab,
    ];

    /// The name it is kept by.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Xlsx => "xlsx",
            Self::Ods => "ods",
            Self::Semicolon => "semicolon",
            Self::Comma => "comma",
            Self::Tab => "tab",
        }
    }

    /// The kind kept by `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.as_str() == name)
    }
}

/// A column of a model, with the library's own heading if it has one (item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelColumn {
    /// The column.
    pub column: SheetColumn,
    /// The library's heading; `None` takes the interface's.
    pub heading: Option<String>,
}

/// A column model as the library filled it in (item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetModel {
    /// Its name.
    pub name: String,
    /// The kind of file it starts with.
    pub format: SheetFormat,
    /// Its columns, in order.
    pub columns: Vec<ModelColumn>,
}

/// A model of the library's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SheetModelId(pub i64);

/// A model as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSheetModel {
    /// Which model.
    pub id: SheetModelId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// The model.
    pub model: SheetModel,
}

/// A change to the library's models (item 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SheetModelChange {
    /// A new model.
    Add(SheetModel),
    /// Another content for a model.
    Edit {
        /// The model.
        id: SheetModelId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        model: SheetModel,
    },
    /// The model is deleted.
    Delete {
        /// The model.
        id: SheetModelId,
        /// The version the person read.
        row_version: i64,
    },
}

/// Why a change to the models was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SheetModelRefusal {
    /// The name is empty, too long or has a control character.
    #[error("the model's name does not fit")]
    BadName,
    /// Another model has this name, compared without case.
    #[error("another model has this name")]
    NameTaken,
    /// The model has no column.
    #[error("the model has no column")]
    NoColumns,
    /// A column stands twice in the model.
    #[error("a column is there twice")]
    RepeatedColumn(SheetColumn),
    /// The column's position is not a whole number of 1 or more.
    #[error("a position is not a number")]
    BadPosition(SheetColumn),
    /// The column's heading is too long or has a control character.
    #[error("a heading does not fit")]
    BadHeading(SheetColumn),
    /// The column's heading is also another one's.
    #[error("two columns have the same heading")]
    RepeatedHeading(SheetColumn),
    /// No model has this number.
    #[error("there is no such model")]
    Unknown,
    /// Someone changed the model since it was read.
    #[error("the model changed since it was read")]
    Stale,
}

impl SheetModelRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "order-sheet-error-name",
            Self::NameTaken => "order-sheet-error-name-taken",
            Self::NoColumns => "order-sheet-error-no-columns",
            Self::RepeatedColumn(_) => "order-sheet-error-repeated-column",
            Self::BadPosition(_) => "order-sheet-error-position",
            Self::BadHeading(_) => "order-sheet-error-heading",
            Self::RepeatedHeading(_) => "order-sheet-error-repeated-heading",
            Self::Unknown => "order-sheet-error-unknown",
            Self::Stale => "order-sheet-error-stale",
        }
    }

    /// The column it is about, if any.
    #[must_use]
    pub const fn column(self) -> Option<SheetColumn> {
        match self {
            Self::RepeatedColumn(column)
            | Self::BadPosition(column)
            | Self::BadHeading(column)
            | Self::RepeatedHeading(column) => Some(column),
            _ => None,
        }
    }
}

/// `text` trimmed, when it fits a name or a heading.
fn short(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text.chars().count() <= MAX_SHEET_NAME
        && !text.chars().any(char::is_control))
    .then(|| text.to_owned())
}

impl SheetModel {
    /// The model with its texts trimmed (item 7).
    ///
    /// # Errors
    /// The first [`SheetModelRefusal`] found, in the form's order.
    pub fn checked(self) -> Result<Self, SheetModelRefusal> {
        let name = short(&self.name).ok_or(SheetModelRefusal::BadName)?;
        if self.columns.is_empty() {
            return Err(SheetModelRefusal::NoColumns);
        }
        let mut columns: Vec<ModelColumn> = Vec::with_capacity(self.columns.len());
        for ModelColumn { column, heading } in self.columns {
            if columns.iter().any(|kept| kept.column == column) {
                return Err(SheetModelRefusal::RepeatedColumn(column));
            }
            let heading = match heading.as_deref().map(str::trim) {
                None | Some("") => None,
                Some(text) => Some(short(text).ok_or(SheetModelRefusal::BadHeading(column))?),
            };
            columns.push(ModelColumn { column, heading });
        }
        Ok(Self {
            name,
            format: self.format,
            columns,
        })
    }

    /// The headings, with `written` giving the interface's heading of a column.
    pub fn headings(&self, written: impl Fn(SheetColumn) -> String) -> Vec<String> {
        self.columns
            .iter()
            .map(|chosen| {
                chosen
                    .heading
                    .clone()
                    .unwrap_or_else(|| written(chosen.column))
            })
            .collect()
    }

    /// The first column whose heading another column already has, without regard to case,
    /// with `written` giving the interface's headings (item 7).
    pub fn repeated_heading(&self, written: impl Fn(SheetColumn) -> String) -> Option<SheetColumn> {
        let mut seen = std::collections::BTreeSet::new();
        self.headings(written)
            .iter()
            .zip(&self.columns)
            .find(|(heading, _)| !seen.insert(heading.to_lowercase()))
            .map(|(_, chosen)| chosen.column)
    }
}

/// What a sheet says of a line's record (item 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetRecord {
    /// The main contributor.
    pub author: Option<String>,
    /// The publisher.
    pub publisher: Option<String>,
    /// The date, as written.
    pub published: Option<String>,
    /// The edition.
    pub edition: Option<String>,
    /// The series statement.
    pub series: Option<String>,
    /// The first ISBN.
    pub isbn: Option<String>,
}

/// A line as a sheet writes it, with what it reads besides the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetLine {
    /// The line.
    pub line: StoredLine,
    /// Its record.
    pub record: SheetRecord,
    /// The name of its fund.
    pub fund_name: String,
    /// The budget of its fund.
    pub budget: String,
}
