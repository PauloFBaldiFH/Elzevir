// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library sells at the desk, each sale, and the money given back of one
//! (docs/specs/circulation/sales.md).

use elzevir_app::reports::{MoneyLine, Period, ReportReader as _};
use elzevir_app::sales::{
    ArticleChange, ArticleDetails, ArticleId, GiveBack, SALES_PAGE_SIZE, Sale, SaleId, SaleItem,
    SalesCommand, SalesDesk as _, SalesOutput, SalesRefusal, Sell,
};

use super::*;

fn switch_sales(store: &ElzevirStore, on: bool) -> Result<(), ModuleError> {
    let state = |state: &ModuleState| state.module == Module::Sales;
    let row_version = (store.modules().unwrap().into_iter().find(state))
        .unwrap()
        .row_version;
    let command = ModuleCommand::Switch {
        module: Module::Sales,
        on,
        row_version,
    };
    store.change_module(StaffId(0), command)
}

/// The library with the module on, a bag of 12.50, a used book whose price is asked, and its
/// register open with nothing.
struct Shop {
    library: Library,
    bag: ArticleId,
    book: ArticleId,
    session: CashSessionId,
}

fn shop() -> Shop {
    let library = library();
    switch_sales(&library.store, true).unwrap();
    let session = library.open(0).unwrap();
    let mut shop = Shop {
        library,
        bag: ArticleId(0),
        book: ArticleId(0),
        session,
    };
    shop.bag = shop.add("Sacola", 1_250, &[]).unwrap();
    shop.book = shop.add("Livro usado", 0, &[]).unwrap();
    shop
}

fn item(article: ArticleId, quantity: u32, unit: i64, shown: i64) -> SaleItem {
    SaleItem {
        article,
        quantity,
        unit: Money(unit),
        shown: Money(shown),
    }
}

impl Shop {
    fn sales(&self, command: SalesCommand) -> Result<SalesOutput, SalesRefusal> {
        match submit(&self.library.store, WriteCommand::Sales(command)) {
            Ok(WriteOutput::Sales(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Sales(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn add(&self, name: &str, cents: i64, at: &[BranchId]) -> Result<ArticleId, SalesRefusal> {
        let details = ArticleDetails {
            name: name.to_owned(),
            price: Money(cents),
            branches: at.to_vec(),
        };
        match self.sales(SalesCommand::AddArticle(details))? {
            SalesOutput::Article(article) => Ok(article),
            other => panic!("{other:?}"),
        }
    }

    fn change(&self, article: ArticleId, change: ArticleChange) -> Result<(), SalesRefusal> {
        let all = self.library.store.articles().unwrap();
        let row_version = all
            .iter()
            .find(|one| one.id == article)
            .unwrap()
            .row_version;
        self.sales(SalesCommand::ChangeArticle {
            article,
            row_version,
            change,
        })
        .map(|_| ())
    }

    fn asked(&self, items: Vec<SaleItem>, form: u32) -> Sell {
        Sell {
            desk: self.library.central,
            register: Some(self.library.register),
            method: Some(self.library.cash),
            patron: None,
            items,
            at: now(),
            send: send(form),
        }
    }

    fn sell(&self, asked: Sell) -> Result<SaleId, SalesRefusal> {
        match self.sales(SalesCommand::Sell(asked))? {
            SalesOutput::Sold { sale, .. } => Ok(sale),
            other => panic!("{other:?}"),
        }
    }

    fn sale(&self, sale: SaleId) -> Sale {
        self.library.store.sale(sale).unwrap().unwrap()
    }

    fn back(&self, sale: SaleId, at: usize, cents: i64, form: u32) -> GiveBack {
        GiveBack {
            desk: self.library.central,
            register: Some(self.library.register),
            method: Some(self.library.cash),
            sale,
            line: self.sale(sale).items.get(at).unwrap().line,
            amount: Money(cents),
            reason: " Veio rasgado ".to_owned(),
            at: now(),
            send: send(form),
        }
    }
}

/// The acceptance proof of the card (doc 03, `W7-03`).
#[test]
fn three_articles_sold_to_nobody_are_in_the_takings_and_one_is_given_back() {
    let shop = shop();
    let pen = shop.add("Caneta", 7, &[]).unwrap();
    let before = shop.library.store.account(shop.library.patron).unwrap();
    let sale = shop
        .sell(shop.asked(
            vec![
                item(shop.bag, 2, 1_250, 1_250),
                item(shop.book, 1, 400, 0),
                item(pen, 3, 7, 7),
            ],
            1,
        ))
        .unwrap();
    let sold = shop.sale(sale);
    assert_eq!(sold.total(), Money(2_921));
    assert_eq!(sold.patron, None);
    assert_eq!(sold.method.as_deref(), Some("Dinheiro"));
    let names: Vec<_> = (sold.items.iter())
        .map(|one| (one.name.as_str(), one.quantity, one.amount.0))
        .collect();
    assert_eq!(
        names,
        [
            ("Sacola", 2, 2_500),
            ("Livro usado", 1, 400),
            ("Caneta", 3, 21)
        ]
    );
    let taken = shop.library.session(shop.session);
    assert_eq!(taken.takings.len(), 1);
    assert_eq!(taken.takings[0].received, Money(2_921));
    // Every charge is paid, and nobody's account has any of it.
    assert_eq!(
        shop.library.read::<i64>(
            "SELECT sum(abs(outstanding)) FROM account_lines WHERE sale_id IS NOT NULL"
        ),
        0
    );
    assert_eq!(
        shop.library.store.account(shop.library.patron).unwrap(),
        before
    );

    shop.sales(SalesCommand::Refund(shop.back(sale, 1, 400, 2)))
        .unwrap();
    let after = shop.sale(sale);
    assert_eq!(after.refunded(), Money(400));
    assert_eq!(after.items[1].refundable(), Money(0));
    assert_eq!(after.items[0].refundable(), Money(2_500));
    let taken = shop.library.session(shop.session);
    assert_eq!(total(&taken), 2_521);
    assert_eq!(
        shop.library.count(shop.session, 2_521, 0),
        Ok(Money(0)),
        "the drawer has what was sold less what was given back"
    );
    let day = Period::new(now().date(), now().date()).unwrap();
    let paid: Vec<_> = (shop.library.store.payments(day).unwrap().into_iter())
        .map(|line| (line.what, line.entries, line.amount))
        .collect();
    assert_eq!(
        paid,
        [
            (MoneyLine::Received("Dinheiro".to_owned()), 1, Money(2_921)),
            (MoneyLine::HandedBack, 1, Money(400)),
        ],
        "the payments of the day have the sale and what was given back of it"
    );
}

#[test]
fn a_form_sent_twice_sells_once_and_gives_back_once() {
    let shop = shop();
    let asked = || shop.asked(vec![item(shop.bag, 1, 1_250, 1_250)], 1);
    let sale = shop.sell(asked()).unwrap();
    assert_eq!(
        shop.sales(SalesCommand::Sell(asked())),
        Ok(SalesOutput::Sold { sale, again: true })
    );
    for _ in 0..2 {
        shop.sales(SalesCommand::Refund(shop.back(sale, 0, 250, 2)))
            .unwrap();
    }
    assert_eq!(shop.sale(sale).refunded(), Money(250));
    let page = (shop.library.store)
        .sales(shop.library.central, None, 0)
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(
        (
            page.rows[0].articles,
            page.rows[0].total,
            page.rows[0].refunded
        ),
        (1, Money(1_250), Money(250))
    );
}

#[test]
fn a_sale_says_what_keeps_it_from_being_made_and_writes_nothing() {
    let shop = shop();
    let here = shop.add("Mapa", 300, &[shop.library.annex]).unwrap();
    let bag = || vec![item(shop.bag, 1, 1_250, 1_250)];
    let refusals = [
        (shop.asked(vec![], 1), SalesRefusal::NothingSold),
        (
            shop.asked(vec![item(shop.book, 1, 0, 0)], 1),
            SalesRefusal::NoPrice(shop.book),
        ),
        (
            shop.asked(vec![item(shop.bag, 1, 1_000, 1_000)], 1),
            SalesRefusal::PriceChanged {
                name: "Sacola".to_owned(),
                price: Money(1_250),
            },
        ),
        (
            shop.asked(vec![item(here, 1, 300, 300)], 1),
            SalesRefusal::NotSoldHere("Mapa".to_owned()),
        ),
        (
            shop.asked(vec![item(ArticleId(99), 1, 1, 1)], 1),
            SalesRefusal::UnknownArticle,
        ),
        (
            Sell {
                method: Some(PaymentMethodId(99)),
                ..shop.asked(bag(), 1)
            },
            SalesRefusal::UnknownMethod,
        ),
        (
            Sell {
                patron: Some(PatronId(99)),
                ..shop.asked(bag(), 1)
            },
            SalesRefusal::UnknownPatron,
        ),
    ];
    for (asked, why) in refusals {
        assert_eq!(shop.sell(asked), Err(why));
    }
    shop.library.count(shop.session, 0, 0).unwrap();
    assert_eq!(
        shop.sell(shop.asked(bag(), 1)),
        Err(SalesRefusal::Cash(NoCashSession::NotOpen))
    );
    assert_eq!(shop.library.read::<i64>("SELECT count(*) FROM sales"), 0);
    assert_eq!(
        shop.library
            .read::<i64>("SELECT count(*) FROM account_lines WHERE sale_id IS NOT NULL"),
        0
    );
    // A price changed for this sale alone is not one that changed meanwhile.
    shop.library.open(0).unwrap();
    let less = shop.asked(vec![item(shop.bag, 1, 1_000, 1_250)], 2);
    let sale = shop.sell(less).unwrap();
    assert_eq!(shop.sale(sale).total(), Money(1_000));
}

#[test]
fn a_known_buyer_has_the_sale_in_the_account_and_owes_nothing_more() {
    let shop = shop();
    let owed = |lines: &[elzevir_app::accounts::AccountLine]| -> i64 {
        lines.iter().map(|line| line.outstanding.0).sum()
    };
    let before = shop.library.store.account(shop.library.patron).unwrap();
    let sale = shop
        .sell(Sell {
            patron: Some(shop.library.patron),
            ..shop.asked(vec![item(shop.bag, 1, 1_250, 1_250)], 1)
        })
        .unwrap();
    assert_eq!(shop.sale(sale).patron, Some(shop.library.patron));
    let after = shop.library.store.account(shop.library.patron).unwrap();
    assert_eq!(after.len(), before.len() + 2);
    assert_eq!(owed(&after), owed(&before));
    let named = after.iter().find(|line| {
        line.reason
            .as_deref()
            .is_some_and(|what| what.contains("Sacola"))
    });
    assert!(named.is_some(), "{after:?}");
    // The payment of a sale is given back, never voided (item 19).
    let credit: i64 = shop
        .library
        .read("SELECT id FROM account_lines WHERE credit_type = 'PURCHASE'");
    assert_eq!(
        shop.library.void(AccountLineId(credit)),
        Err(VoidRefusal::NotACredit)
    );
}

#[test]
fn money_is_given_back_of_what_was_paid_and_no_more() {
    let shop = shop();
    let sale = shop
        .sell(shop.asked(vec![item(shop.bag, 2, 1_250, 1_250)], 1))
        .unwrap();
    let refund = |back: GiveBack| shop.sales(SalesCommand::Refund(back)).map(|_| ());
    refund(shop.back(sale, 0, 1_000, 2)).unwrap();
    assert_eq!(
        refund(shop.back(sale, 0, 1_501, 3)),
        Err(SalesRefusal::MoreThanPaid { most: Money(1_500) })
    );
    assert_eq!(
        refund(shop.back(sale, 0, 0, 3)),
        Err(SalesRefusal::NotPositive)
    );
    assert_eq!(
        refund(GiveBack {
            reason: "  ".to_owned(),
            ..shop.back(sale, 0, 1, 3)
        }),
        Err(SalesRefusal::Reason)
    );
    // The charge of a patron is not one of a sale, nor is a sale of another branch's desk.
    assert_eq!(
        refund(GiveBack {
            line: AccountLineId(1),
            ..shop.back(sale, 0, 1, 3)
        }),
        Err(SalesRefusal::UnknownSale)
    );
    assert_eq!(
        refund(GiveBack {
            desk: shop.library.annex,
            ..shop.back(sale, 0, 1, 3)
        }),
        Err(SalesRefusal::UnknownSale)
    );
    assert_eq!(shop.sale(sale).refunded(), Money(1_000));
}

#[test]
fn an_article_has_one_name_in_use_and_comes_back_from_the_archive() {
    let shop = shop();
    assert_eq!(shop.add(" sacola ", 1, &[]), Err(SalesRefusal::NameTaken));
    assert_eq!(shop.add("Sácola", 1, &[]), Err(SalesRefusal::NameTaken));
    shop.change(shop.bag, ArticleChange::Archived(true))
        .unwrap();
    assert_eq!(
        shop.sell(shop.asked(vec![item(shop.bag, 1, 1_250, 1_250)], 1)),
        Err(SalesRefusal::NotSoldHere("Sacola".to_owned()))
    );
    let other = shop.add("Sacola", 900, &[shop.library.central]).unwrap();
    assert_eq!(
        shop.change(shop.bag, ArticleChange::Archived(false)),
        Err(SalesRefusal::NameTaken)
    );
    shop.change(other, ArticleChange::Archived(true)).unwrap();
    shop.change(shop.bag, ArticleChange::Archived(false))
        .unwrap();
    assert_eq!(
        shop.sales(SalesCommand::ChangeArticle {
            article: shop.bag,
            row_version: 1,
            change: ArticleChange::Archived(true),
        }),
        Err(SalesRefusal::Stale)
    );
    assert_eq!(
        shop.add("Selo", 1, &[BranchId(99)]),
        Err(SalesRefusal::UnknownBranch)
    );
    let named: Vec<_> = (shop.library.store.articles().unwrap().into_iter())
        .map(|one| (one.details.name, one.archived, one.branch_names))
        .collect();
    assert_eq!(
        named,
        [
            ("Livro usado".to_owned(), false, vec![]),
            ("Sacola".to_owned(), false, vec![]),
            ("Sacola".to_owned(), true, vec!["Central".to_owned()]),
        ]
    );
}

#[test]
fn the_shop_needs_the_registers_and_each_says_so() {
    let library = library();
    switch(&library.store, false).unwrap();
    assert_eq!(
        switch_sales(&library.store, true),
        Err(ModuleError::Refused(ModuleRefusal::SalesNeedCash))
    );
    switch(&library.store, true).unwrap();
    switch_sales(&library.store, true).unwrap();
    assert_eq!(
        switch(&library.store, false),
        Err(ModuleError::Refused(ModuleRefusal::CashHoldsSales))
    );
    switch_sales(&library.store, false).unwrap();
    switch(&library.store, false).unwrap();
}

#[test]
fn a_line_of_nobody_is_of_a_sale_or_is_not_written() {
    let shop = shop();
    let file = rusqlite::Connection::open(shop.library.dir.path().join("elzevir.db")).unwrap();
    let write = |sale: &str| {
        file.execute(
            &format!(
                "INSERT INTO account_lines (debit_type, amount, outstanding, created_at,
                                            updated_at, sale_id)
                 VALUES ('SALE', 1, 1, 'x', 'x', {sale})"
            ),
            [],
        )
    };
    assert!(write("NULL").is_err());
}

#[test]
fn the_list_has_the_sales_of_a_day_in_pages() {
    let shop = shop();
    for form in 1..=u32::try_from(SALES_PAGE_SIZE).unwrap() + 1 {
        shop.sell(shop.asked(vec![item(shop.bag, 1, 1_250, 1_250)], form))
            .unwrap();
    }
    let page = |day, offset| {
        let read = shop.library.store.sales(shop.library.central, day, offset);
        let read = read.unwrap();
        (read.total, read.rows.len())
    };
    let today = Some(now().date());
    assert_eq!(page(today, 0), (SALES_PAGE_SIZE + 1, SALES_PAGE_SIZE));
    assert_eq!(page(today, SALES_PAGE_SIZE), (SALES_PAGE_SIZE + 1, 1));
    assert_eq!(page(Some(date(2026, 12, 6)), 0), (0, 0));
}
