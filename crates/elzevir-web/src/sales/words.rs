// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the sales, and of what was refused.

use elzevir_app::sales::{
    Article, ArticleChange, ArticleDetails, ArticleId, SalesCommand, SalesRefusal,
};
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{I18n, Notice};

use crate::circulation::{money, refused};

/// The price of an article, or that it is asked at the sale.
pub(super) fn price(t: &I18n, price: Money) -> String {
    if price.0 == 0 {
        t.get("articles-price-asked")
    } else {
        money(t, price)
    }
}

/// Why a command was refused: the fact, the value, and the next step.
pub(super) fn said(t: &I18n, refusal: &SalesRefusal, articles: &[Article]) -> Notice {
    let named = |id: ArticleId| {
        let found = articles.iter().find(|one| one.id == id);
        found.map_or_else(|| id.0.to_string(), |one| one.details.name.clone())
    };
    refused(match refusal {
        SalesRefusal::BadName => t.get("sales-refused-bad-name"),
        SalesRefusal::NameTaken => t.get("sales-refused-name-taken"),
        SalesRefusal::BadPrice => t.get("sales-refused-bad-price"),
        SalesRefusal::TooManyArticles => t.get("sales-refused-too-many-articles"),
        SalesRefusal::UnknownArticle => t.get("sales-refused-unknown-article"),
        SalesRefusal::UnknownBranch => t.get("cash-refused-unknown-branch"),
        SalesRefusal::Stale => t.get("sales-refused-stale"),
        SalesRefusal::NothingSold => t.get("sales-refused-nothing"),
        SalesRefusal::TooManyLines => t.get("sales-refused-too-many-lines"),
        SalesRefusal::Quantity => t.get("sales-refused-quantity"),
        SalesRefusal::NoPrice(article) => {
            t.get_with("sales-refused-no-price", "name", &named(*article))
        }
        SalesRefusal::NotSoldHere(name) => t.get_with("sales-refused-not-here", "name", name),
        SalesRefusal::PriceChanged { name, price: now } => t.get_texts(
            "sales-refused-price-changed",
            &[("name", name), ("price", &price(t, *now))],
        ),
        SalesRefusal::UnknownMethod => t.get("sales-refused-unknown-method"),
        SalesRefusal::MethodMissing => t.get("sales-refused-method-missing"),
        SalesRefusal::Cash(refusal) => return crate::cash::needs_register(t, *refusal),
        SalesRefusal::UnknownPatron => t.get("sales-refused-unknown-patron"),
        SalesRefusal::UnknownSale => t.get("sales-refused-unknown-sale"),
        SalesRefusal::NotPositive => t.get("cash-refused-not-positive"),
        SalesRefusal::MoreThanPaid { most } => {
            t.get_with("sales-refused-more-than-paid", "most", &money(t, *most))
        }
        SalesRefusal::Reason => t.get("cash-refused-reason"),
    })
}

/// What a command did, for the History (item 22).
pub(crate) fn logged(t: &I18n, command: &SalesCommand) -> String {
    let details = |key: &str, details: &ArticleDetails| {
        let price = price(t, details.price);
        t.get_texts(key, &[("name", details.name.trim()), ("price", &price)])
    };
    match command {
        SalesCommand::AddArticle(added) => details("trail-article-added", added),
        SalesCommand::ChangeArticle { change, .. } => match change {
            ArticleChange::Details(changed) => details("trail-article-changed", changed),
            ArticleChange::Archived(true) => t.get("trail-cash-archived"),
            ArticleChange::Archived(false) => t.get("trail-cash-restored"),
        },
        SalesCommand::Sell(sell) => {
            let total = sell.total().unwrap_or(Money(0));
            t.get_with("trail-sale-made", "amount", &money(t, total))
        }
        SalesCommand::Refund(back) => t.get_texts(
            "trail-sale-refunded",
            &[
                ("amount", &money(t, back.amount)),
                ("reason", back.reason.trim()),
            ],
        ),
    }
}
