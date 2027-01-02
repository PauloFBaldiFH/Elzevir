// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library runs its technical services, as it chose: the `technical` domain of the
//! choice registry, resolved once for every reader (ADR 0021, items 1, 2 and 4;
//! docs/specs/operations/policy-choices.md, item 129).

use elzevir_data::policy_choice::ChoiceKey;

use crate::acquisitions::basket::ItemsMade;
use crate::acquisitions::totals::{FundValues, PriceRounding};
use crate::overlay::{FieldGroups, OverlayRules};
use crate::player_sites::PlayerSites;
use crate::policy::{Resolved, Source, koha_boolean, saved_or_file};
use crate::serial::history::IssueCount;
use crate::subscription_copy::LeftEmpty;

/// Which columns the printed order of a basket group has
/// (docs/specs/acquisitions/orders.md, item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderColumns {
    /// The title, the ISBN, the copies, the price and the total.
    Plain,
    /// Those, with the discount, the tax rate and the total without tax, as every layout of
    /// Koha's has.
    WithTaxes,
}

impl OrderColumns {
    /// The name it is kept with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::WithTaxes => "with_taxes",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Plain, Self::WithTaxes]
            .into_iter()
            .find(|columns| columns.name() == name)
    }
}

/// Which classification gives its number to an Item that came without a call number
/// (docs/specs/catalog/items.md, item 56).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallNumberFrom {
    /// The Dewey number of the record.
    Dewey,
    /// The number of the Universal Decimal Classification.
    Udc,
    /// None: the Item stays without a call number.
    Nothing,
}

impl CallNumberFrom {
    /// The name it is kept with.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dewey => "dewey",
            Self::Udc => "udc",
            Self::Nothing => "nothing",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Dewey, Self::Udc, Self::Nothing]
            .into_iter()
            .find(|from| from.name() == name)
    }
}

/// How many days the record of a call of another system is kept when the library chose none
/// (docs/specs/operations/staff-api.md, item 29).
pub const STAFF_API_CALL_DAYS: u32 = 90;

/// The institution row of the domain, `technical_settings`: a column per choice, `None` where
/// the library saved nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnicalRow {
    /// `technical.acquisitions.create_items` (Koha: `AcqCreateItem`).
    pub create_items: Option<ItemsMade>,
    /// `technical.acquisitions.fund_values_include_tax` (Koha:
    /// `CalculateFundValuesIncludingTax`).
    pub fund_values_include_tax: Option<bool>,
    /// `technical.acquisitions.price_rounding` (Koha: `OrderPriceRounding`).
    pub price_rounding: Option<PriceRounding>,
    /// `technical.acquisitions.orders_from` (Koha: `AcquisitionsDefaultEmailAddress`).
    pub orders_from: Option<String>,
    /// `technical.acquisitions.orders_reply_to` (Koha: `AcquisitionsDefaultReplyTo`).
    pub orders_reply_to: Option<String>,
    /// `technical.serials.carry_notes` (Koha: `PreserveSerialNotes`).
    pub carry_notes: Option<bool>,
    /// `technical.serials.previous_issue_loanable` (Koha: `makePreviousSerialAvailable`).
    pub previous_issue_loanable: Option<bool>,
    /// `technical.serials.renewal_adds_suggestion` (Koha: `RenewSerialAddsSuggestion`).
    pub renewal_adds_suggestion: Option<bool>,
    /// `technical.serials.routing_lists` (Koha: `RoutingSerials`).
    pub routing_lists: Option<bool>,
    /// `technical.serials.routing_adds_holds` (Koha: `RoutingListAddReserves`).
    pub routing_adds_holds: Option<bool>,
    /// `technical.serials.staff_issue_count` (Koha: `StaffSerialIssueDisplayCount`).
    pub staff_issue_count: Option<IssueCount>,
    /// `technical.serials.opac_issue_count` (Koha: `OPACSerialIssueDisplayCount`).
    pub opac_issue_count: Option<IssueCount>,
    /// `technical.serials.claims_from` (Koha: `SerialsDefaultEmailAddress`).
    pub claims_from: Option<String>,
    /// `technical.serials.claims_reply_to` (Koha: `SerialsDefaultReplyTo`).
    pub claims_reply_to: Option<String>,
    /// `technical.printing.order_columns` (Koha: `OrderPdfFormat`).
    pub order_columns: Option<OrderColumns>,
    /// `technical.printing.order_text` (Koha: `1PageOrderPDFText`).
    pub order_text: Option<String>,
    /// `technical.cataloging.unique_inventory_number` (Koha: `UniqueItemFields`).
    pub unique_inventory_number: Option<bool>,
    /// `technical.cataloging.existing_headings_only` (Koha:
    /// `RequireChoosingExistingAuthority`).
    pub existing_headings_only: Option<bool>,
    /// `technical.online.online_notice_days`, which Koha does not have.
    pub online_notice_days: Option<u32>,
    /// `technical.staff_api.staff_api_call_days`, which Koha does not have.
    pub staff_api_call_days: Option<u32>,
    /// `technical.serials.copy_leaves_empty` (Koha: `SubscriptionDuplicateDroppedInput`).
    pub copy_leaves_empty: Option<LeftEmpty>,
    /// `technical.cataloging.import_protected`: the fields an import never changes.
    pub import_protected: Option<FieldGroups>,
    /// `technical.cataloging.import_fills`: the fields an import only fills in where nothing is stored.
    pub import_fills: Option<FieldGroups>,
    /// `technical.cataloging.import_joins`: the fields an import adds to, keeping what is stored.
    pub import_joins: Option<FieldGroups>,
    /// `technical.cataloging.import_keeps_missing`: the fields an import replaces and never leaves empty.
    pub import_keeps_missing: Option<FieldGroups>,
    /// `technical.cataloging.content_warning_field` (Koha: `ContentWarningField`).
    pub content_warning_field: Option<String>,
    /// `technical.cataloging.call_number_from`, which Koha does not have.
    pub call_number_from: Option<CallNumberFrom>,
    /// `technical.cataloging.koha_item_prices`: what Koha always does.
    pub koha_item_prices: Option<bool>,
    /// `technical.cataloging.field_help_address` (Koha: `MarcFieldDocURL`).
    pub field_help_address: Option<String>,
    /// `technical.cataloging.player_sites`: the library's own sites whose recordings play.
    pub player_sites: Option<PlayerSites>,
    /// `technical.cataloging.consider_heading_use` (Koha: `ConsiderHeadingUse`).
    pub consider_heading_use: Option<bool>,
    /// `technical.cataloging.show_heading_use` (Koha: `ShowHeadingUse`).
    pub show_heading_use: Option<bool>,
    /// `technical.cataloging.authority_hierarchy` (Koha: `AuthDisplayHierarchy`).
    pub authority_hierarchy: Option<bool>,
    /// `technical.cataloging.related_terms_in_search` (Koha:
    /// `IncludeSeeAlsoFromInSearches`).
    pub related_terms_in_search: Option<bool>,
    /// The version of the row, raised by each change.
    pub row_version: i64,
}

impl TechnicalRow {
    /// A row where the library saved nothing.
    pub const EMPTY: Self = Self {
        create_items: None,
        fund_values_include_tax: None,
        price_rounding: None,
        orders_from: None,
        orders_reply_to: None,
        carry_notes: None,
        previous_issue_loanable: None,
        renewal_adds_suggestion: None,
        routing_lists: None,
        routing_adds_holds: None,
        staff_issue_count: None,
        opac_issue_count: None,
        claims_from: None,
        claims_reply_to: None,
        order_columns: None,
        order_text: None,
        unique_inventory_number: None,
        existing_headings_only: None,
        online_notice_days: None,
        staff_api_call_days: None,
        copy_leaves_empty: None,
        import_protected: None,
        import_fills: None,
        import_joins: None,
        import_keeps_missing: None,
        content_warning_field: None,
        koha_item_prices: None,
        call_number_from: None,
        field_help_address: None,
        player_sites: None,
        consider_heading_use: None,
        show_heading_use: None,
        authority_hierarchy: None,
        related_terms_in_search: None,
        row_version: 0,
    };

    fn order_columns(&self) -> Resolved<OrderColumns> {
        self.saved(self.order_columns)
            .unwrap_or(as_koha(OrderColumns::WithTaxes))
    }

    fn call_number_from(&self) -> Resolved<CallNumberFrom> {
        self.saved(self.call_number_from)
            .unwrap_or(as_koha(CallNumberFrom::Dewey))
    }

    /// The library's own sites whose recordings play; none when nothing is saved.
    fn player_sites(&self) -> Resolved<PlayerSites> {
        self.saved(self.player_sites.clone()).unwrap_or(Resolved {
            value: PlayerSites::default(),
            source: Source::KohaDefault,
        })
    }

    /// What a copy of a subscription leaves empty, as Koha does when nothing is saved.
    fn copy_leaves_empty(&self) -> Resolved<LeftEmpty> {
        self.saved(self.copy_leaves_empty)
            .unwrap_or(as_koha(LeftEmpty::default()))
    }

    /// The value saved in `column`, with the row's version as its source.
    fn saved<T>(&self, column: Option<T>) -> Option<Resolved<T>> {
        column.map(|value| Resolved {
            value,
            source: self.source(),
        })
    }

    /// The row as the source of a value.
    const fn source(&self) -> Source {
        Source::Institution {
            row_version: self.row_version,
        }
    }

    /// The text saved in `column`, or the file's under `key`, or none.
    fn text(
        &self,
        column: Option<&String>,
        file: Option<&String>,
        key: &'static str,
    ) -> Resolved<String> {
        let (value, source) = match (column, file) {
            (Some(saved), _) => (saved.clone(), self.source()),
            (None, Some(written)) => (written.clone(), Source::File(key)),
            (None, None) => (String::new(), Source::KohaDefault),
        };
        Resolved { value, source }
    }

    /// How many days before a date of an agreement the library is warned.
    fn online_notice_days(&self) -> Resolved<u32> {
        let days = u32::from(crate::acquisitions::agreement::NOTICE_DAYS);
        self.saved(self.online_notice_days).unwrap_or(as_koha(days))
    }

    /// How many days the record of a call of another system is kept.
    fn staff_api_call_days(&self) -> Resolved<u32> {
        self.saved(self.staff_api_call_days)
            .unwrap_or(as_koha(STAFF_API_CALL_DAYS))
    }

    /// The groups of fields an import protects, fills, joins and never empties, none at first.
    fn overlay(&self) -> [Resolved<FieldGroups>; 4] {
        [
            self.import_protected,
            self.import_fills,
            self.import_joins,
            self.import_keeps_missing,
        ]
        .map(|groups| {
            self.saved(groups)
                .unwrap_or(as_koha(FieldGroups::default()))
        })
    }
}

/// The values of `elzevir.toml` that the library may save instead: `None` where the key is
/// absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TechnicalFile {
    /// `[acquisitions] create_items`.
    pub create_items: Option<ItemsMade>,
    /// `[acquisitions] fund_values_include_tax`.
    pub fund_values_include_tax: Option<bool>,
    /// `[acquisitions] price_rounding`.
    pub price_rounding: Option<PriceRounding>,
    /// `[acquisitions] orders_from`.
    pub orders_from: Option<String>,
    /// `[acquisitions] orders_reply_to`.
    pub orders_reply_to: Option<String>,
    /// `[serials] carry_notes`.
    pub carry_notes: Option<bool>,
    /// `[serials] previous_issue_loanable`.
    pub previous_issue_loanable: Option<bool>,
    /// `[serials] renewal_adds_suggestion`.
    pub renewal_adds_suggestion: Option<bool>,
    /// `[serials] routing_lists`.
    pub routing_lists: Option<bool>,
    /// `[serials] routing_adds_holds`.
    pub routing_adds_holds: Option<bool>,
    /// `[serials] staff_issue_count`.
    pub staff_issue_count: Option<IssueCount>,
    /// `[opac] serial_issue_count`.
    pub opac_issue_count: Option<IssueCount>,
    /// `[serials] claims_from`.
    pub claims_from: Option<String>,
    /// `[serials] claims_reply_to`.
    pub claims_reply_to: Option<String>,
}

/// The policy of the technical services in force, each value with its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnicalPolicy {
    create_items: Resolved<ItemsMade>,
    fund_values_include_tax: Resolved<bool>,
    price_rounding: Resolved<PriceRounding>,
    orders_from: Resolved<String>,
    orders_reply_to: Resolved<String>,
    carry_notes: Resolved<bool>,
    previous_issue_loanable: Resolved<bool>,
    renewal_adds_suggestion: Resolved<bool>,
    routing_lists: Resolved<bool>,
    routing_adds_holds: Resolved<bool>,
    staff_issue_count: Resolved<IssueCount>,
    opac_issue_count: Resolved<IssueCount>,
    claims_from: Resolved<String>,
    claims_reply_to: Resolved<String>,
    order_columns: Resolved<OrderColumns>,
    order_text: Resolved<String>,
    unique_inventory_number: Resolved<bool>,
    existing_headings_only: Resolved<bool>,
    online_notice_days: Resolved<u32>,
    staff_api_call_days: Resolved<u32>,
    copy_leaves_empty: Resolved<LeftEmpty>,
    /// Protected, filled, joined and never emptied, in this order.
    overlay: [Resolved<FieldGroups>; 4],
    content_warning_field: Resolved<String>,
    koha_item_prices: Resolved<bool>,
    call_number_from: Resolved<CallNumberFrom>,
    field_help_address: Resolved<String>,
    player_sites: Resolved<PlayerSites>,
    consider_heading_use: Resolved<bool>,
    show_heading_use: Resolved<bool>,
    authority_hierarchy: Resolved<bool>,
    related_terms_in_search: Resolved<bool>,
}

/// The value Koha starts with, where neither the library nor its file says another.
const fn as_koha<T>(value: T) -> Resolved<T>
where
    T: Copy,
{
    Resolved {
        value,
        source: Source::KohaDefault,
    }
}

impl TechnicalPolicy {
    /// The first value that is set: the row's, the file's, then Koha's default.
    #[must_use]
    pub fn resolve(file: &TechnicalFile, row: &TechnicalRow) -> Self {
        let off = as_koha(false);
        Self {
            create_items: saved_or_file(
                row.saved(row.create_items),
                file.create_items,
                "[acquisitions] create_items",
                ItemsMade::Ordering,
            ),
            fund_values_include_tax: saved_or_file(
                row.saved(row.fund_values_include_tax),
                file.fund_values_include_tax,
                "[acquisitions] fund_values_include_tax",
                koha_boolean(ChoiceKey::FundValuesIncludeTax),
            ),
            price_rounding: saved_or_file(
                row.saved(row.price_rounding),
                file.price_rounding,
                "[acquisitions] price_rounding",
                PriceRounding::Exact,
            ),
            orders_from: row.text(
                row.orders_from.as_ref(),
                file.orders_from.as_ref(),
                "[acquisitions] orders_from",
            ),
            orders_reply_to: row.text(
                row.orders_reply_to.as_ref(),
                file.orders_reply_to.as_ref(),
                "[acquisitions] orders_reply_to",
            ),
            carry_notes: saved_or_file(
                row.saved(row.carry_notes),
                file.carry_notes,
                "[serials] carry_notes",
                koha_boolean(ChoiceKey::CarryNotes),
            ),
            previous_issue_loanable: saved_or_file(
                row.saved(row.previous_issue_loanable),
                file.previous_issue_loanable,
                "[serials] previous_issue_loanable",
                koha_boolean(ChoiceKey::PreviousIssueLoanable),
            ),
            renewal_adds_suggestion: saved_or_file(
                row.saved(row.renewal_adds_suggestion),
                file.renewal_adds_suggestion,
                "[serials] renewal_adds_suggestion",
                koha_boolean(ChoiceKey::RenewalAddsSuggestion),
            ),
            routing_lists: saved_or_file(
                row.saved(row.routing_lists),
                file.routing_lists,
                "[serials] routing_lists",
                koha_boolean(ChoiceKey::RoutingLists),
            ),
            routing_adds_holds: saved_or_file(
                row.saved(row.routing_adds_holds),
                file.routing_adds_holds,
                "[serials] routing_adds_holds",
                koha_boolean(ChoiceKey::RoutingAddsHolds),
            ),
            staff_issue_count: saved_or_file(
                row.saved(row.staff_issue_count),
                file.staff_issue_count,
                "[serials] staff_issue_count",
                IssueCount::DEFAULT,
            ),
            opac_issue_count: saved_or_file(
                row.saved(row.opac_issue_count),
                file.opac_issue_count,
                "[opac] serial_issue_count",
                IssueCount::DEFAULT,
            ),
            claims_from: row.text(
                row.claims_from.as_ref(),
                file.claims_from.as_ref(),
                "[serials] claims_from",
            ),
            claims_reply_to: row.text(
                row.claims_reply_to.as_ref(),
                file.claims_reply_to.as_ref(),
                "[serials] claims_reply_to",
            ),
            order_columns: row.order_columns(),
            // No key of the file holds these texts.
            content_warning_field: row.text(row.content_warning_field.as_ref(), None, ""),
            koha_item_prices: row.saved(row.koha_item_prices).unwrap_or(off),
            call_number_from: row.call_number_from(),
            field_help_address: row.text(row.field_help_address.as_ref(), None, ""),
            player_sites: row.player_sites(),
            order_text: row.text(row.order_text.as_ref(), None, ""),
            unique_inventory_number: row.saved(row.unique_inventory_number).unwrap_or(off),
            consider_heading_use: row.saved(row.consider_heading_use).unwrap_or(off),
            show_heading_use: row.saved(row.show_heading_use).unwrap_or(off),
            authority_hierarchy: row.saved(row.authority_hierarchy).unwrap_or(off),
            related_terms_in_search: row.saved(row.related_terms_in_search).unwrap_or(off),
            existing_headings_only: row.saved(row.existing_headings_only).unwrap_or(off),
            online_notice_days: row.online_notice_days(),
            copy_leaves_empty: row.copy_leaves_empty(),
            staff_api_call_days: row.staff_api_call_days(),
            overlay: row.overlay(),
        }
    }

    /// Koha's defaults, with nothing saved.
    #[must_use]
    pub fn koha_defaults() -> Self {
        Self::resolve(&TechnicalFile::default(), &TechnicalRow::EMPTY)
    }

    /// When the Items of a basket that names no moment are made (Koha: `AcqCreateItem`,
    /// on ordering; docs/specs/acquisitions/orders.md, item 3).
    #[must_use]
    pub const fn create_items(&self) -> Resolved<ItemsMade> {
        self.create_items
    }

    /// Whether funds sum prices with tax (Koha: `CalculateFundValuesIncludingTax`, yes;
    /// docs/specs/acquisitions/budgets.md, item 19).
    #[must_use]
    pub const fn fund_values_include_tax(&self) -> Resolved<bool> {
        self.fund_values_include_tax
    }

    /// How unit prices are rounded (Koha: `OrderPriceRounding`, not at all).
    #[must_use]
    pub const fn price_rounding(&self) -> Resolved<PriceRounding> {
        self.price_rounding
    }

    /// Both, as the sums take them.
    #[must_use]
    pub const fn fund_values(&self) -> FundValues {
        FundValues {
            include_tax: self.fund_values_include_tax.value,
            rounding: self.price_rounding.value,
        }
    }

    /// The sender of orders to vendors, empty for the library's own (Koha:
    /// `AcquisitionsDefaultEmailAddress`; docs/specs/acquisitions/orders.md, item 8).
    #[must_use]
    pub const fn orders_from(&self) -> &Resolved<String> {
        &self.orders_from
    }

    /// Where vendors answer orders, empty for the library's own (Koha:
    /// `AcquisitionsDefaultReplyTo`).
    #[must_use]
    pub const fn orders_reply_to(&self) -> &Resolved<String> {
        &self.orders_reply_to
    }

    /// Whether the next expected issue takes the note of the one before it (Koha: `PreserveSerialNotes`;
    /// docs/specs/serials/receiving.md, item 20).
    #[must_use]
    pub const fn carry_notes(&self) -> Resolved<bool> {
        self.carry_notes
    }

    /// Whether receiving an issue makes the issue before it loanable (Koha: `makePreviousSerialAvailable`;
    /// docs/specs/serials/receiving.md, item 23).
    #[must_use]
    pub const fn previous_issue_loanable(&self) -> Resolved<bool> {
        self.previous_issue_loanable
    }

    /// Whether renewing a subscription adds a purchase suggestion (Koha: `RenewSerialAddsSuggestion`;
    /// docs/specs/serials/renewal-and-expiry.md, item 10).
    #[must_use]
    pub const fn renewal_adds_suggestion(&self) -> Resolved<bool> {
        self.renewal_adds_suggestion
    }

    /// Whether staff and patrons see routing lists (Koha: `RoutingSerials`;
    /// docs/specs/serials/routing-lists.md, item 7).
    #[must_use]
    pub const fn routing_lists(&self) -> Resolved<bool> {
        self.routing_lists
    }

    /// Whether printing a routing slip places holds in the list's order (Koha: `RoutingListAddReserves`;
    /// docs/specs/serials/routing-lists.md, item 14).
    #[must_use]
    pub const fn routing_adds_holds(&self) -> Resolved<bool> {
        self.routing_adds_holds
    }

    /// How many latest issues the staff record shows (Koha: `StaffSerialIssueDisplayCount`;
    /// docs/specs/serials/history-and-alerts.md, item 5).
    #[must_use]
    pub const fn staff_issue_count(&self) -> Resolved<IssueCount> {
        self.staff_issue_count
    }

    /// How many latest issues the OPAC record shows (Koha: `OPACSerialIssueDisplayCount`;
    /// docs/specs/serials/history-and-alerts.md, item 5).
    #[must_use]
    pub const fn opac_issue_count(&self) -> Resolved<IssueCount> {
        self.opac_issue_count
    }

    /// The sender of claims to vendors, empty for the library's own (Koha: `SerialsDefaultEmailAddress`;
    /// docs/specs/serials/late-issues.md, item 18).
    #[must_use]
    pub const fn claims_from(&self) -> &Resolved<String> {
        &self.claims_from
    }

    /// Where vendors answer claims, empty for the library's own (Koha: `SerialsDefaultReplyTo`;
    /// docs/specs/serials/late-issues.md, item 18).
    #[must_use]
    pub const fn claims_reply_to(&self) -> &Resolved<String> {
        &self.claims_reply_to
    }

    /// Which columns the printed order of a basket group has (Koha: `OrderPdfFormat`;
    /// docs/specs/acquisitions/orders.md, item 9).
    #[must_use]
    pub const fn order_columns(&self) -> Resolved<OrderColumns> {
        self.order_columns
    }

    /// The library's own text above the tables of the printed order, empty for none (Koha:
    /// `1PageOrderPDFText`).
    #[must_use]
    pub const fn order_text(&self) -> &Resolved<String> {
        &self.order_text
    }

    /// Whether the forms and the linking of headings leave out the authorities whose record
    /// says another use (docs/specs/catalog/authorities.md, items 82 and 83).
    #[must_use]
    pub const fn consider_heading_use(&self) -> Resolved<bool> {
        self.consider_heading_use
    }

    /// Whether the suggestions and the list of authorities say what each heading is for
    /// (item 84 of the same).
    #[must_use]
    pub const fn show_heading_use(&self) -> Resolved<bool> {
        self.show_heading_use
    }

    /// Whether an authority shows the tree of its broader and narrower terms
    /// (docs/specs/catalog/authorities.md, items 78 and 79).
    #[must_use]
    pub const fn authority_hierarchy(&self) -> Resolved<bool> {
        self.authority_hierarchy
    }

    /// Whether a search also finds a record by the terms its authorities lead to
    /// (docs/specs/catalog/authorities.md, item 80).
    #[must_use]
    pub const fn related_terms_in_search(&self) -> Resolved<bool> {
        self.related_terms_in_search
    }

    /// The MARC field where the library's files keep content warnings, empty for the
    /// format's own alone (docs/specs/catalog/marc21-mapping.md).
    #[must_use]
    pub const fn content_warning_field(&self) -> &Resolved<String> {
        &self.content_warning_field
    }

    /// Which classification gives its number to an Item that came without a call number
    /// (docs/specs/catalog/items.md, item 56).
    #[must_use]
    pub const fn call_number_from(&self) -> Resolved<CallNumberFrom> {
        self.call_number_from
    }

    /// Whether an import keeps an Item's prices and their day as Koha does
    /// (docs/specs/catalog/items.md, item 54a).
    #[must_use]
    pub const fn koha_item_prices(&self) -> Resolved<bool> {
        self.koha_item_prices
    }

    /// The address of the help for the fields of the catalog's forms, empty for the
    /// ontology's own pages (docs/specs/catalog/editing.md, item 70).
    #[must_use]
    pub const fn field_help_address(&self) -> &Resolved<String> {
        &self.field_help_address
    }

    /// The library's own sites whose recordings play on the record, none at first
    /// (docs/specs/repository/deposit.md, "Audio and video on the record", item 6).
    #[must_use]
    pub const fn player_sites(&self) -> &Resolved<PlayerSites> {
        &self.player_sites
    }

    /// How many days before a date of an agreement about electronic resources the library is
    /// warned (docs/specs/acquisitions/electronic-resources.md, item 13).
    #[must_use]
    pub const fn online_notice_days(&self) -> Resolved<u32> {
        self.online_notice_days
    }

    /// How many days the record of what another system called is kept
    /// (docs/specs/operations/staff-api.md, item 29).
    #[must_use]
    pub const fn staff_api_call_days(&self) -> Resolved<u32> {
        self.staff_api_call_days
    }

    /// The fields that the copy of a subscription leaves empty.
    #[must_use]
    pub const fn copy_leaves_empty(&self) -> Resolved<LeftEmpty> {
        self.copy_leaves_empty
    }

    /// What an import that replaces a record does to each group of fields
    /// (docs/specs/catalog/record-matching.md, items 18 to 25).
    #[must_use]
    pub fn overlay_rules(&self) -> OverlayRules {
        let [protected, fills, joins, keeps_missing] = self.overlay.map(|groups| groups.value);
        OverlayRules {
            protected,
            fills,
            joins,
            keeps_missing,
        }
    }

    /// The four answers behind [`Self::overlay_rules`]: protected, filled, joined and never
    /// emptied.
    #[must_use]
    pub const fn overlay_answers(&self) -> [Resolved<FieldGroups>; 4] {
        self.overlay
    }

    /// Whether no two Items have the same inventory number (Koha: `UniqueItemFields`;
    /// docs/specs/catalog/quality-rules.md, item 34).
    #[must_use]
    pub const fn unique_inventory_number(&self) -> Resolved<bool> {
        self.unique_inventory_number
    }

    /// Whether who catalogs only chooses headings the catalog has (Koha:
    /// `RequireChoosingExistingAuthority`; docs/specs/catalog/quality-rules.md, item 37).
    #[must_use]
    pub const fn existing_headings_only(&self) -> Resolved<bool> {
        self.existing_headings_only
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_wins_over_the_file_and_the_file_over_koha() {
        let koha = TechnicalPolicy::koha_defaults();
        assert!(koha.carry_notes().value && koha.routing_lists().value);
        assert!(!koha.previous_issue_loanable().value && !koha.routing_adds_holds().value);
        assert_eq!(koha.opac_issue_count().value.get(), 3);
        assert_eq!(koha.fund_values(), FundValues::default());
        assert_eq!(koha.create_items().source, Source::KohaDefault);
        let file = TechnicalFile {
            create_items: Some(ItemsMade::Receiving),
            orders_from: Some("Compras <compras@example.org>".to_owned()),
            ..TechnicalFile::default()
        };
        let of_file = TechnicalPolicy::resolve(&file, &TechnicalRow::EMPTY);
        assert_eq!(of_file.create_items().value, ItemsMade::Receiving);
        assert_eq!(
            of_file.orders_from().source,
            Source::File("[acquisitions] orders_from")
        );
        let row = TechnicalRow {
            create_items: Some(ItemsMade::Cataloguing),
            price_rounding: Some(PriceRounding::NearestCent),
            orders_from: Some(String::new()),
            row_version: 4,
            ..TechnicalRow::EMPTY
        };
        let saved = TechnicalPolicy::resolve(&file, &row);
        assert_eq!(saved.create_items().value, ItemsMade::Cataloguing);
        assert_eq!(saved.fund_values().rounding, PriceRounding::NearestCent);
        // An empty text saved is the library's own address, whatever the file says.
        assert!(saved.orders_from().value.is_empty());
        assert_eq!(
            saved.orders_from().source,
            Source::Institution { row_version: 4 }
        );
        assert!(ItemsMade::from_name("cataloguing").is_some());
        assert_eq!(
            PriceRounding::from_name("exact").unwrap(),
            PriceRounding::Exact
        );
    }
}
