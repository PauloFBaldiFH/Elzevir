// SPDX-License-Identifier: GPL-3.0-or-later
//! What each use of a package cost (docs/specs/acquisitions/electronic-resources.md, section
//! 10): the invoice divided by the uses, what is refused, and the invoice that stays.

use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput, Invoices as _,
    InvoicesError,
};
use elzevir_app::online_collection::costs::{
    CostCommand, CostRefusal, CostedTitles, LeftOver, PackageCost,
};
use elzevir_app::online_collection::packages::{PackageCommand, PackageDetails, PackageId};
use elzevir_app::online_collection::{
    OnlineCollection as _, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput, Vendors as _};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::cost_per_use::PaidMonths;
use elzevir_domain::acquisitions::counter::Month;
use elzevir_domain::acquisitions::invoice::InvoiceDraft;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_domain::acquisitions::vendor::Vendor;

use super::Library;

const YEAR: PaidMonths = months(2025, 1, 12);

const fn months(year: i16, from: i8, to: i8) -> PaidMonths {
    PaidMonths {
        from: Month { year, month: from },
        to: Month { year, month: to },
    }
}

fn reais(amount: i64) -> Amount {
    Amount::from_millionths(amount * 1_000_000).unwrap()
}

impl Library {
    fn vendor(&self, name: &str) -> VendorId {
        let vendor = Vendor {
            name: name.to_owned(),
            active: true,
            notes: String::new(),
            contacts: Vec::new(),
            purchasing: Purchasing::new_vendor(),
        };
        match self.store.change(self.staff, VendorCommand::Add(vendor)) {
            Ok(VendorOutput::Saved { id, .. }) => id,
            other => panic!("expected a vendor, got {other:?}"),
        }
    }

    /// An invoice of `vendor` that charges only its shipping cost.
    fn invoice(&self, vendor: VendorId, number: &str, charged: i64) -> InvoiceId {
        let header = InvoiceHeader {
            invoice: InvoiceDraft {
                number: number.to_owned(),
                shipped_on: None,
                billed_on: None,
                shipping: Some(reais(charged)),
            },
            shipping_fund: None,
        };
        let add = InvoiceCommand::Add { vendor, header };
        match self.store.change_invoices(self.staff, add) {
            Ok(InvoiceOutput::Saved { id, .. }) => id,
            other => panic!("expected an invoice, got {other:?}"),
        }
    }

    fn pay(&self, command: CostCommand) -> Result<PackageId, CostRefusal> {
        match self
            .store
            .change_online(self.staff, OnlineCommand::Cost(command))
        {
            Ok(OnlineOutput::Cost(package)) => Ok(package),
            Err(OnlineError::Refused(OnlineRefusal::Cost(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn paid_by(
        &self,
        (invoice, number): (InvoiceId, &str),
        amount: Option<Amount>,
        months: PaidMonths,
    ) -> Result<PackageId, CostRefusal> {
        self.pay(CostCommand::Add {
            package: self.package,
            invoice,
            number: number.to_owned(),
            amount,
            months,
            rounding: PriceRounding::Exact,
        })
    }

    fn cost(&self) -> PackageCost {
        self.store.package_cost(self.package).unwrap().unwrap()
    }

    /// Puts the package on a platform and with a vendor, both new.
    fn on_a_platform(&self) -> (PackageDetails, VendorId) {
        let kept = self.store.package(self.package).unwrap().unwrap();
        let details = PackageDetails {
            platform: Some(self.platform()),
            vendor: Some(self.vendor("Editora Fictícia")),
            ..kept.details
        };
        let command = PackageCommand::Change {
            id: self.package,
            row_version: kept.row_version,
            details: details.clone(),
        };
        self.store
            .change_online(self.staff, OnlineCommand::Package(command))
            .unwrap();
        let vendor = details.vendor.unwrap();
        (details, vendor)
    }
}

/// Year, months, cents paid, uses, and cents for each.
fn years(cost: &PackageCost) -> Vec<(i16, usize, i128, u64, Option<i128>)> {
    cost.years()
        .into_iter()
        .map(|one| {
            let each = one.each.map(Balance::cents);
            (one.year, one.months, one.paid.cents(), one.uses, each)
        })
        .collect()
}

#[test]
fn the_cost_of_each_use_is_the_invoice_divided_by_the_uses_of_the_titles_of_the_package() {
    let library = Library::new();
    let (details, vendor) = library.on_a_platform();
    let platform = details.platform.unwrap();
    let rows = "Revista Alfa\t1234-5679\tUnique_Item_Requests\t10\t20\n\
                Revista Beta\t2434-561X\tUnique_Item_Requests\t5\t0\n\
                Revista Alfa\t1234-5679\tTotal_Item_Requests\t90\t90\n";
    let load = library.report(platform, "Jan-2025\tFeb-2025", rows);
    library.put_to_use(load);
    let invoice = library.invoice(vendor, "NF 1", 1_200);
    library.paid_by((invoice, "NF 1"), None, YEAR).unwrap();

    // The only package of the platform, without a list: all of the platform.
    let cost = library.cost();
    assert_eq!(cost.titles, CostedTitles::WholePlatform);
    assert_eq!(cost.payments[0].amount, reais(1_200));
    assert_eq!(years(&cost), [(2025, 2, 20_000, 35, Some(571))]);

    // With a list, only its titles, by the number however it was written.
    let list = library.read("lista.txt", "Revista Alfa\t\t12345679\t2001\t\t\ta\n");
    library.apply(list, super::TODAY, false).unwrap();
    let cost = library.cost();
    assert_eq!(cost.titles, CostedTitles::Listed);
    assert_eq!(years(&cost), [(2025, 2, 20_000, 30, Some(667))]);

    // Taken out, nothing was paid, and the invoice is free again.
    let payment = cost.payments[0].id;
    let remove = |number: &str| CostCommand::Remove {
        package: library.package,
        payment,
        number: number.to_owned(),
    };
    assert_eq!(
        library.pay(remove("NF 2")),
        Err(CostRefusal::UnknownPayment)
    );
    library.pay(remove("NF 1")).unwrap();
    assert_eq!(years(&library.cost()), [(2025, 2, 0, 30, Some(0))]);
}

#[test]
fn an_invoice_pays_for_no_more_than_it_charges_and_only_for_its_vendor() {
    let library = Library::new();
    let no_vendor = library.invoice(library.vendor("Outra Editora"), "X", 10);
    let (_, vendor) = library.on_a_platform();
    assert_eq!(
        library.paid_by((no_vendor, "X"), None, YEAR),
        Err(CostRefusal::OtherVendor)
    );
    let invoice = library.invoice(vendor, "NF 7", 100);
    assert_eq!(
        library.paid_by((invoice, "NF 8"), None, YEAR),
        Err(CostRefusal::UnknownInvoice)
    );
    assert_eq!(
        library.paid_by((invoice, "NF 7"), None, months(2025, 3, 2)),
        Err(CostRefusal::BadMonths)
    );
    assert_eq!(
        library.paid_by((invoice, "NF 7"), Some(reais(101)), YEAR),
        Err(CostRefusal::OverInvoice(LeftOver(100_000_000)))
    );
    library
        .paid_by((invoice, "NF 7"), Some(reais(60)), YEAR)
        .unwrap();
    assert_eq!(
        library.paid_by((invoice, "NF 7"), None, YEAR),
        Err(CostRefusal::Twice)
    );

    // It is not deleted, and merged into another it takes the payment along.
    let version = |id| library.store.invoice(id).unwrap().unwrap().row_version;
    let delete = InvoiceCommand::Delete {
        id: invoice,
        row_version: version(invoice),
    };
    assert_eq!(
        library.store.change_invoices(library.staff, delete),
        Err(InvoicesError::Refused(InvoiceChangeRefusal::PaysPackages(
            1
        )))
    );
    let stays = library.invoice(vendor, "NF 9", 40);
    let merge = InvoiceCommand::Merge {
        id: stays,
        row_version: version(stays),
        header: InvoiceHeader {
            invoice: InvoiceDraft {
                number: "NF 9".to_owned(),
                shipping: Some(reais(140)),
                ..InvoiceDraft::default()
            },
            shipping_fund: None,
        },
        others: vec![(invoice, version(invoice))],
    };
    library.store.change_invoices(library.staff, merge).unwrap();
    let payments = library.cost().payments;
    assert_eq!(payments.len(), 1);
    assert_eq!(payments[0].invoice, stays);
    assert_eq!(payments[0].number, "NF 9");
    assert_eq!(payments[0].amount, reais(60));
}
