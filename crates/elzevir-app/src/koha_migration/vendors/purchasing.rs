// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's acquisitions columns of a vendor, its aliases and payment methods, fitted to the
//! rules of items 14 to 19 (docs/specs/acquisitions/vendors.md, item 25).
//!
//! As item 13 does for the registry's fields, what Koha allows and the Elzevir does not is
//! fitted, never refused, and counted.

use std::collections::BTreeMap;

use elzevir_domain::acquisitions::amount::{DecimalMark, parse_scaled};
use elzevir_domain::acquisitions::purchasing::{
    MAX_ADDRESS, MAX_DELIVERY_DAYS, MAX_OTHER_NAME, MAX_OTHER_NAMES, MAX_PAYMENT_METHOD,
    MAX_PAYMENT_METHODS, MAX_SHORT_TEXT, MAX_WEBSITE, Purchasing, other_name_key,
};
use elzevir_domain::acquisitions::rate::{Discount, MAX_DISCOUNT, MAX_TAX_RATE, TaxRate};

use super::super::dump::{Row, Table};
use super::super::{KohaPlan, number, text};
use super::cut;

/// The authorised values category of the vendors' types.
const VENDOR_TYPE: &str = "VENDOR_TYPE";

/// The authorised values category of the payment methods.
const PAYMENT_METHOD: &str = "VENDOR_PAYMENT_METHOD";

/// Places Koha keeps in `tax_rate` (`decimal(6,4)`) and `discount` (`float(6,4)`).
const RATE_PLACES: u32 = 4;

/// The acquisitions columns of an `aqbooksellers` row, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per Koha column, each read on its own"
)]
pub struct KohaPurchasingRow {
    /// `postal`.
    pub postal: Option<String>,
    /// `address1` to `address4`, the empty ones left out.
    pub addresses: Vec<String>,
    /// `phone`.
    pub phone: Option<String>,
    /// `fax`.
    pub fax: Option<String>,
    /// `url`.
    pub url: Option<String>,
    /// `accountnumber`.
    pub account_number: Option<String>,
    /// `type`, a `VENDOR_TYPE` code or free text.
    pub kind: Option<String>,
    /// `listprice`, a currency's name.
    pub list_price: Option<String>,
    /// `invoiceprice`, a currency's name.
    pub invoice_price: Option<String>,
    /// `listincgst` is 1.
    pub list_includes_tax: bool,
    /// `invoiceincgst` is 1.
    pub invoice_includes_tax: bool,
    /// `tax_rate`, as written.
    pub tax_rate: Option<String>,
    /// `discount`, as written.
    pub discount: Option<String>,
    /// `deliverytime`, as written.
    pub delivery_time: Option<String>,
    /// `payment_method`, codes between `|`.
    pub payment_method: Option<String>,
    /// Whether `gstreg` is set; counted, not brought.
    pub gstreg: bool,
    /// Whether `external_id` is set; counted, not brought.
    pub external_id: bool,
}

/// A row of `aqbookseller_aliases`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaAliasRow {
    /// `vendor_alias_id`, Koha's key and the aliases' order.
    pub id: u64,
    /// `vendor_id`, its vendor.
    pub vendor: u64,
    /// `alias`.
    pub alias: Option<String>,
}

/// What the switch reads beside the vendors and their contacts (item 25).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaVendorExtras {
    /// The rows of `aqbookseller_aliases`, by Koha number.
    pub aliases: Vec<KohaAliasRow>,
    /// The `VENDOR_TYPE` values: code to description.
    pub types: BTreeMap<String, String>,
    /// The `VENDOR_PAYMENT_METHOD` values: code to description.
    pub payment_methods: BTreeMap<String, String>,
    /// The rows of `aqcontract`, by Koha number (item 25.6).
    pub contracts: Vec<super::KohaContractRow>,
}

/// What fitting the acquisitions columns fitted or left out, by count (item 25).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurchasingRead {
    /// Addresses, phones, faxes, websites, account numbers and types cut to their limit.
    pub texts_cut: usize,
    /// Tax rates the rules of item 16 do not hold, left empty.
    pub tax_rates_left: usize,
    /// Negative discounts, or ones item 16 does not hold, left empty.
    pub discounts_left: usize,
    /// Delivery times outside 0 to 999 days, left empty.
    pub delivery_left: usize,
    /// Payment method codes without a `VENDOR_PAYMENT_METHOD` value, come as written.
    pub methods_unknown: usize,
    /// Payment methods cut to 100 characters.
    pub methods_cut: usize,
    /// Payment methods after a vendor's 50th, left off.
    pub methods_over: usize,
    /// Aliases empty, equal to the name or to an earlier alias, left off.
    pub aliases_left: usize,
    /// Aliases cut to 200 characters.
    pub aliases_cut: usize,
    /// Aliases after a vendor's 50th, left off.
    pub aliases_over: usize,
    /// Aliases whose vendor is not in the dump.
    pub aliases_orphan: usize,
    /// Vendors with `gstreg` set, not brought.
    pub gstreg: usize,
    /// Vendors with an `external_id`, not brought.
    pub external_ids: usize,
}

/// The acquisitions columns of an `aqbooksellers` row.
pub(super) fn purchasing_row(row: &Row) -> KohaPurchasingRow {
    let set = |column| text(row, column).is_some_and(|value| value != "0");
    KohaPurchasingRow {
        postal: text(row, "postal"),
        addresses: ["address1", "address2", "address3", "address4"]
            .into_iter()
            .filter_map(|column| text(row, column))
            .collect(),
        phone: text(row, "phone"),
        fax: text(row, "fax"),
        url: text(row, "url"),
        account_number: text(row, "accountnumber"),
        kind: text(row, "type"),
        list_price: text(row, "listprice"),
        invoice_price: text(row, "invoiceprice"),
        list_includes_tax: text(row, "listincgst").is_some_and(|value| value == "1"),
        invoice_includes_tax: text(row, "invoiceincgst").is_some_and(|value| value == "1"),
        tax_rate: text(row, "tax_rate"),
        discount: text(row, "discount"),
        delivery_time: text(row, "deliverytime"),
        payment_method: text(row, "payment_method"),
        gstreg: set("gstreg"),
        external_id: text(row, "external_id").is_some(),
    }
}

/// Reads `aqbookseller_aliases` and the vendors' authorised values into the plan.
pub(super) fn read_extras(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let extras = &mut plan.vendor_extras;
    extras.aliases = rows(Table::VendorAliases)
        .iter()
        .filter_map(|row| {
            Some(KohaAliasRow {
                id: number(text(row, "vendor_alias_id").as_deref())?,
                vendor: number(text(row, "vendor_id").as_deref())?,
                alias: text(row, "alias"),
            })
        })
        .collect();
    extras.aliases.sort_by_key(|row| row.id);
    for row in rows(Table::AuthorisedValues) {
        let category = text(row, "category");
        let values = match category.as_deref() {
            Some(VENDOR_TYPE) => &mut extras.types,
            Some(PAYMENT_METHOD) => &mut extras.payment_methods,
            _ => continue,
        };
        if let Some(code) = text(row, "authorised_value") {
            let description = text(row, "lib").unwrap_or_else(|| code.clone());
            values.insert(code, description);
        }
    }
}

/// A Koha rate with four places, when it is a number from 0 to `max`.
fn rate(text: &str, max: i64) -> Option<i64> {
    parse_scaled(text, RATE_PLACES, DecimalMark::Point, max).ok()
}

impl KohaVendorExtras {
    /// The acquisitions fields of vendor `name` from its row and `aliases`, fitted to
    /// items 14 to 19; the currencies stay with the writer, which knows the ones the
    /// currency switch kept (item 25.2).
    pub(super) fn purchasing(
        &self,
        name: &str,
        koha: &KohaPurchasingRow,
        aliases: &[&KohaAliasRow],
        read: &mut PurchasingRead,
    ) -> Purchasing {
        let mut short =
            |value: Option<&str>, most| cut(value.unwrap_or_default(), most, &mut read.texts_cut);
        let kind = koha
            .kind
            .as_ref()
            .map(|code| self.types.get(code).unwrap_or(code).as_str());
        let mut purchasing = Purchasing {
            postal_address: short(koha.postal.as_deref(), MAX_ADDRESS),
            physical_address: short(Some(&koha.addresses.join("\n")), MAX_ADDRESS),
            phone: short(koha.phone.as_deref(), MAX_SHORT_TEXT),
            fax: short(koha.fax.as_deref(), MAX_SHORT_TEXT),
            website: short(koha.url.as_deref(), MAX_WEBSITE),
            account_number: short(koha.account_number.as_deref(), MAX_SHORT_TEXT),
            kind: short(kind, MAX_SHORT_TEXT),
            list_currency: None,
            invoice_currency: None,
            list_includes_tax: koha.list_includes_tax,
            invoice_includes_tax: koha.invoice_includes_tax,
            tax_rate: None,
            discount: None,
            delivery_days: None,
            payment_methods: Vec::new(),
            other_names: Vec::new(),
        };
        if let Some(text) = &koha.tax_rate {
            purchasing.tax_rate = rate(text, MAX_TAX_RATE)
                .and_then(|value| TaxRate::from_ten_thousandths(value).ok());
            read.tax_rates_left += usize::from(purchasing.tax_rate.is_none());
        }
        if let Some(text) = &koha.discount {
            purchasing.discount = rate(text, MAX_DISCOUNT)
                .and_then(|value| Discount::from_ten_thousandths(value).ok());
            read.discounts_left += usize::from(purchasing.discount.is_none());
        }
        if let Some(text) = &koha.delivery_time {
            purchasing.delivery_days = text
                .parse::<u16>()
                .ok()
                .filter(|days| *days <= MAX_DELIVERY_DAYS);
            read.delivery_left += usize::from(purchasing.delivery_days.is_none());
        }
        purchasing.payment_methods = self.payment_methods(koha, read);
        purchasing.other_names = other_names(name, aliases, read);
        read.gstreg += usize::from(koha.gstreg);
        read.external_ids += usize::from(koha.external_id);
        purchasing
    }

    /// The descriptions of the vendor's payment method codes, each once (item 25.3).
    fn payment_methods(&self, koha: &KohaPurchasingRow, read: &mut PurchasingRead) -> Vec<String> {
        let mut methods: Vec<String> = Vec::new();
        let codes = koha
            .payment_method
            .as_deref()
            .unwrap_or_default()
            .split('|');
        for code in codes.map(str::trim).filter(|code| !code.is_empty()) {
            let name = self.payment_methods.get(code).map_or_else(
                || {
                    read.methods_unknown += 1;
                    code
                },
                String::as_str,
            );
            let name = cut(name, MAX_PAYMENT_METHOD, &mut read.methods_cut);
            if methods
                .iter()
                .any(|kept| kept.to_lowercase() == name.to_lowercase())
            {
                continue;
            }
            if methods.len() == MAX_PAYMENT_METHODS {
                read.methods_over += 1;
            } else {
                methods.push(name);
            }
        }
        methods
    }
}

/// A vendor's aliases in Koha's order, fitted to item 19 (item 25.4).
fn other_names(name: &str, aliases: &[&KohaAliasRow], read: &mut PurchasingRead) -> Vec<String> {
    let mut seen = vec![other_name_key(name)];
    let mut names = Vec::new();
    for row in aliases {
        let alias = cut(
            row.alias.as_deref().unwrap_or_default(),
            MAX_OTHER_NAME,
            &mut read.aliases_cut,
        );
        let key = other_name_key(&alias);
        if key.is_empty() || seen.contains(&key) {
            read.aliases_left += 1;
        } else if names.len() == MAX_OTHER_NAMES {
            read.aliases_over += 1;
        } else {
            seen.push(key);
            names.push(alias);
        }
    }
    names
}
