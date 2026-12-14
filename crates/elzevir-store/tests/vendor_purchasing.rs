// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions fields of vendors through the writer (docs/specs/acquisitions/vendors.md,
//! items 14 to 20, tests 18 to 20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::currencies::{CurrencyChangeRefusal, CurrencyCommand};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{
    VendorChangeRefusal, VendorCommand, VendorId, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::amount::DecimalMark;
use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode, CurrencyState, ExchangeRate};
use elzevir_domain::acquisitions::purchasing::{OtherNameProblem, Purchasing, PurchasingRefusal};
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::vendor::{Contact, ContactProblem, Vendor, VendorRefusal};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "compras".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([
                Permission::StaffInterface,
                Permission::Vendors,
                Permission::Currencies,
            ]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    for (text, state) in [
        ("BRL", CurrencyState::Active),
        ("USD", CurrencyState::Offered),
        ("EUR", CurrencyState::Offered),
    ] {
        let currency = Currency {
            code: code(text),
            symbol: text.to_owned(),
            symbol_first: true,
            symbol_space: true,
            rate: ExchangeRate::parse("1").unwrap(),
            state,
        };
        store
            .submit_as(
                staff.0,
                WriteCommand::Currencies(CurrencyCommand::Add(currency)),
            )
            .unwrap()
            .wait()
            .unwrap();
    }
    (store, staff)
}

fn code(text: &str) -> CurrencyCode {
    CurrencyCode::parse(text).unwrap()
}

fn archive(store: &ElzevirStore, staff: StaffId, text: &str) {
    let currency = Currency {
        code: code(text),
        symbol: text.to_owned(),
        symbol_first: true,
        symbol_space: true,
        rate: ExchangeRate::parse("1").unwrap(),
        state: CurrencyState::Archived,
    };
    store
        .submit_as(
            staff.0,
            WriteCommand::Currencies(CurrencyCommand::Edit(currency)),
        )
        .unwrap()
        .wait()
        .unwrap();
}

fn full() -> Vendor {
    Vendor {
        name: "Distribuidora Fictícia de Livros".to_owned(),
        active: true,
        notes: String::new(),
        contacts: vec![Contact {
            name: "Pedidos".to_owned(),
            email: "pedidos@example.org".to_owned(),
            fax: "(11) 5555-0199".to_owned(),
            orders: true,
            acquisitions_claims: true,
            acquisitions_primary: true,
            ..Contact::default()
        }],
        purchasing: Purchasing {
            postal_address: "Caixa Postal 100\nCidade Exemplo".to_owned(),
            physical_address: "Rua Exemplo, 1\nCentro".to_owned(),
            phone: "(11) 5555-0100".to_owned(),
            fax: "(11) 5555-0101".to_owned(),
            website: "https://distribuidora.example.org".to_owned(),
            account_number: "C-123".to_owned(),
            kind: "Distribuidora".to_owned(),
            list_currency: Some(code("USD")),
            invoice_currency: Some(code("BRL")),
            list_includes_tax: false,
            invoice_includes_tax: true,
            tax_rate: TaxRate::parse("12,5", DecimalMark::Comma).unwrap(),
            discount: Discount::parse("7.5", DecimalMark::Point).unwrap(),
            delivery_days: Some(30),
            payment_methods: vec!["Boleto".to_owned(), "Cartão".to_owned()],
            other_names: vec![
                "Livraria do Centro".to_owned(),
                "DFL".to_owned(),
                "Distribuidora Sul".to_owned(),
            ],
        },
    }
}

fn saved(result: Result<VendorOutput, VendorsError>) -> (VendorId, i64) {
    match result {
        Ok(VendorOutput::Saved { id, row_version }) => (id, row_version),
        other => panic!("expected a saved vendor, got {other:?}"),
    }
}

fn refusal(result: Result<VendorOutput, VendorsError>) -> VendorChangeRefusal {
    match result {
        Err(VendorsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Test 18.
#[test]
fn every_acquisitions_field_is_kept_and_saving_replaces_the_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, version) = saved(store.change(staff, VendorCommand::Add(full())));
    let read = store.vendor(id).unwrap().unwrap();
    assert_eq!(read.vendor, full());
    assert_eq!(
        read.vendor.purchasing.tax_rate.unwrap().ten_thousandths(),
        1_250
    );
    assert_eq!(
        read.vendor.purchasing.discount.unwrap().ten_thousandths(),
        75_000
    );

    let mut fewer = full();
    fewer.purchasing.other_names.clear();
    fewer.purchasing.payment_methods = vec!["Pix".to_owned()];
    fewer.purchasing.list_currency = None;
    saved(store.change(
        staff,
        VendorCommand::Edit {
            id,
            row_version: version,
            vendor: fewer.clone(),
        },
    ));
    let read = store.vendor(id).unwrap().unwrap();
    assert_eq!(read.vendor, fewer);
    assert!(read.vendor.purchasing.other_names.is_empty());
}

/// Test 19.
#[test]
fn the_rules_of_the_acquisitions_fields_are_refused_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let with = |change: fn(&mut Vendor)| {
        let mut vendor = full();
        change(&mut vendor);
        refusal(store.change(staff, VendorCommand::Add(vendor)))
    };
    assert_eq!(
        with(|vendor| vendor.purchasing.delivery_days = Some(1_000)),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(
            PurchasingRefusal::DeliveryTooLong
        ))
    );
    assert_eq!(
        with(|vendor| vendor.purchasing.other_names =
            vec!["DISTRIBUIDORA FICTICIA DE LIVROS".into()]),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::OtherName {
            row: 1,
            problem: OtherNameProblem::SameAsName
        }))
    );
    assert_eq!(
        with(|vendor| vendor.contacts.push(vendor.contacts[0].clone())),
        VendorChangeRefusal::Invalid(VendorRefusal::Contact {
            row: 2,
            problem: ContactProblem::SecondAcquisitionsPrimary
        })
    );
    assert_eq!(
        with(|vendor| vendor.contacts[0].email.clear()),
        VendorChangeRefusal::Invalid(VendorRefusal::Contact {
            row: 1,
            problem: ContactProblem::AcquisitionsWithoutEmail
        })
    );
    assert_eq!(
        with(|vendor| vendor.purchasing.list_currency = Some(code("JPY"))),
        VendorChangeRefusal::UnknownCurrency(code("JPY"))
    );
    assert!(store.vendors().unwrap().is_empty(), "nothing was written");
}

/// Test 19: an archived currency is kept by the vendor that names it, and refused to any
/// other.
#[test]
fn an_archived_currency_stays_only_where_it_was_named() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, version) = saved(store.change(staff, VendorCommand::Add(full())));
    archive(&store, staff, "USD");
    let (_, version) = saved(store.change(
        staff,
        VendorCommand::Edit {
            id,
            row_version: version,
            vendor: full(),
        },
    ));
    let mut invoice = full();
    invoice.purchasing.invoice_currency = Some(code("USD"));
    saved(store.change(
        staff,
        VendorCommand::Edit {
            id,
            row_version: version,
            vendor: invoice,
        },
    ));
    let mut other = full();
    other.name = "Outra Distribuidora".to_owned();
    assert_eq!(
        refusal(store.change(staff, VendorCommand::Add(other))),
        VendorChangeRefusal::ArchivedCurrency(code("USD"))
    );
}

/// Test 20: a currency a vendor names cannot be deleted.
#[test]
fn a_currency_a_vendor_names_is_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let mut vendor = full();
    vendor.purchasing.list_currency = None;
    vendor.purchasing.invoice_currency = Some(code("EUR"));
    saved(store.change(staff, VendorCommand::Add(vendor)));
    let delete = |text: &str| {
        store
            .submit_as(
                staff.0,
                WriteCommand::Currencies(CurrencyCommand::Delete(code(text))),
            )
            .unwrap()
            .wait()
    };
    let refused = delete("EUR").unwrap_err().to_string();
    assert!(
        refused.contains(&CurrencyChangeRefusal::InUse(code("EUR")).to_string()),
        "{refused}"
    );
    delete("USD").unwrap();
}
