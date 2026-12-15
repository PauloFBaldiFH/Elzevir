// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions fields of the vendor's form: addresses, ordering, payment methods and
//! other names (docs/specs/acquisitions/vendors.md, items 14 to 19).

use std::collections::BTreeMap;

use elzevir_app::vendors::PaymentMethod;
use elzevir_domain::acquisitions::amount::DecimalMark;
use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode, CurrencyState};
use elzevir_domain::acquisitions::purchasing::{Purchasing, PurchasingField};
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_web_templates::{I18n, MethodChoice, OtherNameRow, PurchasingFields, VendorCurrency};

use crate::budgets::decimal_mark;

/// The highest other-name row a form may post: twice the most other names a vendor keeps,
/// so that rows added and removed on the page still fit (item 19).
const MAX_OTHER_NAME_ROW: usize = 100;

/// Most payment methods a form may tick, twice what a vendor keeps; the command refuses
/// more than 50 with its own message (item 18).
const MAX_TICKED_METHODS: usize = 100;

/// A typed number the form could not read; the command never sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormProblem {
    /// The tax rate is not a percentage with at most two decimals below 100.
    TaxRate,
    /// The discount is not a percentage with at most four decimals below 100.
    Discount,
    /// The delivery time is not a whole number of days.
    DeliveryDays,
}

impl FormProblem {
    /// The Fluent key that explains it.
    pub(crate) const fn message_key(self) -> &'static str {
        match self {
            Self::TaxRate => "vendor-error-tax-rate",
            Self::Discount => "vendor-error-discount",
            Self::DeliveryDays => "vendor-error-delivery-days",
        }
    }

    /// The field it names, as the template marks it.
    pub(crate) const fn field(self) -> &'static str {
        match self {
            Self::TaxRate => "tax_rate",
            Self::Discount => "discount",
            Self::DeliveryDays => "delivery_days",
        }
    }
}

/// The label of a text field, for the refusal that names it.
pub(crate) const fn field_label(field: PurchasingField) -> &'static str {
    match field {
        PurchasingField::PostalAddress => "vendor-postal-address",
        PurchasingField::PhysicalAddress => "vendor-physical-address",
        PurchasingField::Phone => "vendor-phone",
        PurchasingField::Fax => "vendor-fax",
        PurchasingField::Website => "vendor-website",
        PurchasingField::AccountNumber => "vendor-account-number",
        PurchasingField::Kind => "vendor-kind",
        PurchasingField::PaymentMethod => "vendor-payment-methods",
    }
}

/// The acquisitions fields as posted, kept as typed to fill the form again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PostedPurchasing {
    postal_address: String,
    physical_address: String,
    phone: String,
    fax: String,
    website: String,
    account_number: String,
    kind: String,
    list_currency: String,
    invoice_currency: String,
    list_includes_tax: bool,
    invoice_includes_tax: bool,
    tax_rate: String,
    discount: String,
    delivery_days: String,
    payment_methods: Vec<String>,
    other_names: BTreeMap<usize, String>,
}

/// What [`PostedPurchasing::take`] made of one pair of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// The pair is one of these fields.
    Kept,
    /// The pair belongs to another part of the form.
    NotMine,
    /// No page sends this pair.
    Malformed,
}

impl PostedPurchasing {
    /// Keeps the pair `key` = `value` when it is one of these fields.
    pub(crate) fn take(&mut self, key: &str, value: String) -> Taken {
        let text = match key {
            "postal_address" => &mut self.postal_address,
            "physical_address" => &mut self.physical_address,
            "phone" => &mut self.phone,
            "fax" => &mut self.fax,
            "website" => &mut self.website,
            "account_number" => &mut self.account_number,
            "kind" => &mut self.kind,
            "list_currency" => &mut self.list_currency,
            "invoice_currency" => &mut self.invoice_currency,
            "tax_rate" => &mut self.tax_rate,
            "discount" => &mut self.discount,
            "delivery_days" => &mut self.delivery_days,
            "list_includes_tax" => {
                self.list_includes_tax = true;
                return Taken::Kept;
            }
            "invoice_includes_tax" => {
                self.invoice_includes_tax = true;
                return Taken::Kept;
            }
            "payment_method" => {
                if self.payment_methods.len() >= MAX_TICKED_METHODS {
                    return Taken::Malformed;
                }
                self.payment_methods.push(value);
                return Taken::Kept;
            }
            _ => return self.take_other_name(key, value),
        };
        *text = value;
        Taken::Kept
    }

    /// Keeps `other-{n}`, the other name of row `n`.
    fn take_other_name(&mut self, key: &str, value: String) -> Taken {
        let Some(number) = key.strip_prefix("other-") else {
            return Taken::NotMine;
        };
        match number.parse::<usize>() {
            Ok(number) if (1..=MAX_OTHER_NAME_ROW).contains(&number) => {
                self.other_names.insert(number, value);
                Taken::Kept
            }
            _ => Taken::Malformed,
        }
    }

    /// The fields of `purchasing`, as the form shows them.
    pub(crate) fn of(t: &I18n, purchasing: &Purchasing) -> Self {
        let mark = decimal_mark(t);
        Self {
            postal_address: purchasing.postal_address.clone(),
            physical_address: purchasing.physical_address.clone(),
            phone: purchasing.phone.clone(),
            fax: purchasing.fax.clone(),
            website: purchasing.website.clone(),
            account_number: purchasing.account_number.clone(),
            kind: purchasing.kind.clone(),
            list_currency: code_text(purchasing.list_currency.as_ref()),
            invoice_currency: code_text(purchasing.invoice_currency.as_ref()),
            list_includes_tax: purchasing.list_includes_tax,
            invoice_includes_tax: purchasing.invoice_includes_tax,
            tax_rate: purchasing
                .tax_rate
                .map(|rate| scaled_text(rate.ten_thousandths(), 2, mark))
                .unwrap_or_default(),
            discount: purchasing
                .discount
                .map(|discount| scaled_text(discount.ten_thousandths(), 4, mark))
                .unwrap_or_default(),
            delivery_days: purchasing
                .delivery_days
                .map(|days| days.to_string())
                .unwrap_or_default(),
            payment_methods: purchasing.payment_methods.clone(),
            other_names: (1..).zip(purchasing.other_names.iter().cloned()).collect(),
        }
    }

    /// The acquisitions fields the form describes, unchecked: the command checks them.
    /// Other names are sent in the rows' order, empty ones too, so that a refusal's row
    /// number is the row shown.
    ///
    /// # Errors
    /// A number the form could not read; `None` for a currency code no page sends.
    pub(crate) fn purchasing(&self, mark: DecimalMark) -> Result<Option<Purchasing>, FormProblem> {
        let tax_rate = TaxRate::parse(&self.tax_rate, mark).map_err(|_| FormProblem::TaxRate)?;
        let discount = Discount::parse(&self.discount, mark).map_err(|_| FormProblem::Discount)?;
        let delivery_days = days(&self.delivery_days)?;
        let (Ok(list_currency), Ok(invoice_currency)) =
            (code(&self.list_currency), code(&self.invoice_currency))
        else {
            return Ok(None);
        };
        Ok(Some(Purchasing {
            postal_address: self.postal_address.clone(),
            physical_address: self.physical_address.clone(),
            phone: self.phone.clone(),
            fax: self.fax.clone(),
            website: self.website.clone(),
            account_number: self.account_number.clone(),
            kind: self.kind.clone(),
            list_currency,
            invoice_currency,
            list_includes_tax: self.list_includes_tax,
            invoice_includes_tax: self.invoice_includes_tax,
            tax_rate,
            discount,
            delivery_days,
            payment_methods: self.payment_methods.clone(),
            other_names: self.other_names.values().cloned().collect(),
        }))
    }

    /// The fields for the template, with the currencies and payment methods the form
    /// offers: the registry's, plus the ones the vendor names already (items 15 and 18).
    /// `stored` is the vendor as saved, whose website the page links (item 14).
    pub(crate) fn fields(
        &self,
        currencies: &[Currency],
        methods: &[PaymentMethod],
        stored: Option<&Purchasing>,
    ) -> PurchasingFields {
        PurchasingFields {
            postal_address: self.postal_address.clone(),
            physical_address: self.physical_address.clone(),
            phone: self.phone.clone(),
            fax: self.fax.clone(),
            website: self.website.clone(),
            website_link: stored
                .filter(|purchasing| purchasing.links_website())
                .map(|purchasing| purchasing.website.trim().to_owned()),
            account_number: self.account_number.clone(),
            kind: self.kind.clone(),
            currencies: currency_choices(
                currencies,
                [self.list_currency.as_str(), self.invoice_currency.as_str()],
            ),
            list_currency: self.list_currency.clone(),
            invoice_currency: self.invoice_currency.clone(),
            list_includes_tax: self.list_includes_tax,
            invoice_includes_tax: self.invoice_includes_tax,
            tax_rate: self.tax_rate.clone(),
            discount: self.discount.clone(),
            delivery_days: self.delivery_days.clone(),
            methods: method_choices(methods, &self.payment_methods),
            other_names: with_empty_row(self.other_names.values().cloned().collect()),
            refused_field: String::new(),
        }
    }
}

/// A currency's code as its select posts it; empty for none.
fn code_text(code: Option<&CurrencyCode>) -> String {
    code.map(|code| code.as_str().to_owned())
        .unwrap_or_default()
}

/// A value no page sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Forged;

/// The currency of a select: none when empty.
///
/// # Errors
/// [`Forged`] for a code no page sends.
fn code(text: &str) -> Result<Option<CurrencyCode>, Forged> {
    if text.is_empty() {
        Ok(None)
    } else {
        CurrencyCode::parse(text).map(Some).map_err(|_| Forged)
    }
}

/// The delivery time typed: none when empty; a number above what a `u16` holds is kept at
/// its largest, so that the command refuses it as too long.
fn days(text: &str) -> Result<Option<u16>, FormProblem> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(FormProblem::DeliveryDays);
    }
    Ok(Some(text.parse::<u16>().unwrap_or(u16::MAX)))
}

/// `value` with `places` decimal places as a field shows it, trailing zeros dropped:
/// 1,250 with 2 places is `12.5`.
pub(crate) fn scaled_text(value: i64, places: u32, mark: DecimalMark) -> String {
    let scale = 10_i64.pow(places);
    let decimal = match mark {
        DecimalMark::Comma => ',',
        DecimalMark::Point => '.',
    };
    let width = usize::try_from(places).unwrap_or(0);
    let fraction = format!("{:0width$}", value % scale);
    match fraction.trim_end_matches('0') {
        "" => (value / scale).to_string(),
        kept => format!("{}{decimal}{kept}", value / scale),
    }
}

/// The currencies offered: the active and offered ones, and an archived one only when the
/// form names it (item 15). A named code the registry no longer has is offered too, so
/// the select keeps it and the command names it.
fn currency_choices(currencies: &[Currency], named: [&str; 2]) -> Vec<VendorCurrency> {
    let mut choices: Vec<VendorCurrency> = currencies
        .iter()
        .filter(|currency| {
            currency.state != CurrencyState::Archived || named.contains(&currency.code.as_str())
        })
        .map(|currency| VendorCurrency {
            code: currency.code.as_str().to_owned(),
            active: currency.state == CurrencyState::Active,
            archived: currency.state == CurrencyState::Archived,
        })
        .collect();
    for code in named {
        if !code.is_empty() && !choices.iter().any(|choice| choice.code == code) {
            choices.push(VendorCurrency {
                code: code.to_owned(),
                active: false,
                archived: false,
            });
        }
    }
    choices
}

/// The payment methods offered as checkboxes: the library's list, then the ones the vendor
/// names that are not on it, ticked where the vendor names them (item 18). Names compare
/// without regard to case, as the list keeps them.
fn method_choices(methods: &[PaymentMethod], ticked: &[String]) -> Vec<MethodChoice> {
    let named = |name: &str| {
        let wanted = name.to_lowercase();
        ticked.iter().find(|tick| tick.to_lowercase() == wanted)
    };
    let mut choices: Vec<MethodChoice> = methods
        .iter()
        .map(|method| MethodChoice {
            // A vendor keeps the name as it chose it.
            name: named(&method.name).map_or_else(|| method.name.clone(), Clone::clone),
            ticked: named(&method.name).is_some(),
        })
        .collect();
    for name in ticked {
        let wanted = name.to_lowercase();
        if !choices
            .iter()
            .any(|choice| choice.name.to_lowercase() == wanted)
        {
            choices.push(MethodChoice {
                name: name.clone(),
                ticked: true,
            });
        }
    }
    choices
}

/// `names` as rows numbered from 1, followed by one empty row unless the last is empty, so
/// the form works without scripts (item 19).
fn with_empty_row(names: Vec<String>) -> Vec<OtherNameRow> {
    let mut rows: Vec<OtherNameRow> = (1..)
        .zip(names)
        .map(|(number, name)| OtherNameRow {
            number,
            name,
            error: None,
        })
        .collect();
    if rows.last().is_none_or(|row| !row.name.trim().is_empty()) {
        rows.push(OtherNameRow {
            number: rows.len() + 1,
            name: String::new(),
            error: None,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_shown_with_their_decimals_and_read_back() {
        assert_eq!(scaled_text(1_250, 2, DecimalMark::Comma), "12,5");
        assert_eq!(scaled_text(1_200, 2, DecimalMark::Point), "12");
        assert_eq!(scaled_text(5, 2, DecimalMark::Point), "0.05");
        assert_eq!(scaled_text(123_456, 4, DecimalMark::Comma), "12,3456");
        assert_eq!(scaled_text(0, 4, DecimalMark::Comma), "0");
        let mut posted = PostedPurchasing::default();
        for (key, value) in [
            ("tax_rate", "12,5"),
            ("discount", "7,25"),
            ("delivery_days", "30"),
        ] {
            assert_eq!(posted.take(key, value.to_owned()), Taken::Kept);
        }
        let purchasing = posted.purchasing(DecimalMark::Comma).unwrap().unwrap();
        assert_eq!(purchasing.tax_rate.unwrap().ten_thousandths(), 1_250);
        assert_eq!(purchasing.discount.unwrap().ten_thousandths(), 72_500);
        assert_eq!(purchasing.delivery_days, Some(30));
    }

    #[test]
    fn numbers_the_form_cannot_read_name_their_field() {
        let problem = |key: &str, value: &str| {
            let mut posted = PostedPurchasing::default();
            posted.take(key, value.to_owned());
            posted.purchasing(DecimalMark::Comma).err()
        };
        assert_eq!(problem("tax_rate", "100"), Some(FormProblem::TaxRate));
        assert_eq!(problem("tax_rate", "1,234"), Some(FormProblem::TaxRate));
        assert_eq!(problem("discount", "-5"), Some(FormProblem::Discount));
        assert_eq!(problem("discount", "100"), Some(FormProblem::Discount));
        assert_eq!(
            problem("delivery_days", "dez"),
            Some(FormProblem::DeliveryDays)
        );
        assert_eq!(
            problem("delivery_days", "99999999"),
            None,
            "the command refuses it"
        );
        assert_eq!(problem("tax_rate", "99,99"), None);
    }

    #[test]
    fn rows_and_codes_no_page_sends_are_malformed() {
        let mut posted = PostedPurchasing::default();
        assert_eq!(posted.take("other-0", String::new()), Taken::Malformed);
        assert_eq!(posted.take("other-101", String::new()), Taken::Malformed);
        assert_eq!(posted.take("other-x", String::new()), Taken::Malformed);
        assert_eq!(posted.take("outro", String::new()), Taken::NotMine);
        assert_eq!(posted.take("other-3", "B".to_owned()), Taken::Kept);
        assert_eq!(posted.take("other-1", "A".to_owned()), Taken::Kept);
        posted.take("list_currency", "dollar".to_owned());
        assert_eq!(posted.purchasing(DecimalMark::Point), Ok(None));
        posted.take("list_currency", "USD".to_owned());
        let purchasing = posted.purchasing(DecimalMark::Point).unwrap().unwrap();
        assert_eq!(purchasing.other_names, ["A", "B"]);
        assert_eq!(purchasing.list_currency.unwrap().as_str(), "USD");
        assert!(
            !purchasing.list_includes_tax,
            "an unticked box posts nothing"
        );
    }

    #[test]
    fn methods_offer_the_list_and_keep_the_vendors_names() {
        let list = [
            PaymentMethod {
                id: elzevir_app::vendors::PaymentMethodId(1),
                name: "Boleto".to_owned(),
            },
            PaymentMethod {
                id: elzevir_app::vendors::PaymentMethodId(2),
                name: "Pix".to_owned(),
            },
        ];
        let choices = method_choices(&list, &["PIX".to_owned(), "Cheque".to_owned()]);
        let shown: Vec<_> = choices
            .iter()
            .map(|choice| (choice.name.as_str(), choice.ticked))
            .collect();
        assert_eq!(shown, [("Boleto", false), ("PIX", true), ("Cheque", true)]);
    }

    #[test]
    fn other_names_end_with_one_empty_row() {
        let rows = with_empty_row(vec!["A".to_owned()]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].number, 2);
        assert_eq!(
            with_empty_row(vec!["A".to_owned(), " ".to_owned()]).len(),
            2
        );
        assert_eq!(with_empty_row(Vec::new()).len(), 1);
    }
}
