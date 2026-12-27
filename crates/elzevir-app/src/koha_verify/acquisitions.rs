// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice texts from Koha's letters and the acquisitions permissions of each staff
//! account (docs/specs/migration/koha-verification.md, items 31 and 32), each compared
//! with what the switch's own reading gives.

use std::collections::BTreeSet;

use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::suggestion::SuggestionDecision;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::{KohaPlan, LetterLeftOut, notice_of};
use crate::staff::Permission;

/// The notices the switch reads from Koha's letters (koha-cutover.md, item 9d).
const LETTER_NOTICES: [NoticeTextKind; 7] = [
    NoticeTextKind::Suggestion(SuggestionDecision::Accepted),
    NoticeTextKind::Suggestion(SuggestionDecision::Rejected),
    NoticeTextKind::Suggestion(SuggestionDecision::Ordered),
    NoticeTextKind::Suggestion(SuggestionDecision::Available),
    NoticeTextKind::Order,
    NoticeTextKind::OrderClaim,
    NoticeTextKind::HoldCancelled,
];

/// The permissions the acquisitions and suggestions sub-permissions of Koha give (item 32).
const ACQUISITION_PERMISSIONS: [(Permission, &str); 17] = [
    (Permission::Currencies, "currencies_manage"),
    (Permission::Vendors, "vendors_manage"),
    (Permission::Contracts, "contracts_manage"),
    (Permission::Budgets, "period_manage"),
    (Permission::Funds, "budget_manage"),
    (Permission::AllFunds, "budget_manage_all"),
    (Permission::Orders, "order_manage"),
    (Permission::AllOrders, "order_manage_all"),
    (Permission::BasketGroups, "group_manage"),
    (Permission::DeleteBaskets, "delete_baskets"),
    (Permission::ReceiveOrders, "order_receive"),
    (Permission::Gifts, "order_receive"),
    (Permission::Invoices, "edit_invoices"),
    (Permission::ReopenInvoices, "reopen_closed_invoices"),
    (Permission::MergeInvoices, "merge_invoices"),
    (Permission::DeleteInvoices, "delete_invoices"),
    (Permission::PurchaseSuggestions, "suggestions_manage"),
];

/// Compares each acquisitions row of `letter` with the notice's library text, by `id`
/// (item 31): a row that translates must be the text, unless the library had its own; a
/// row left out is explained by why; library text for a notice no row names is a
/// difference, named by the notice.
#[must_use]
pub fn notice_texts(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::NoticeTexts);
    let planned = plan.letters_plan();
    for (id, kind, text) in &planned.texts {
        let number = id.to_string();
        check.in_dump += 1;
        match found.notice_texts.get(kind) {
            None => check.differ(&number, Unexplained::Missing),
            Some(stored) if stored == text => check.arrived += 1,
            // The switch never overwrites a text, so another one is the library's own.
            Some(_) => check.explain(Cause::NoticeKept, &number),
        }
    }
    for (id, kind, language, text) in &planned.translations {
        let number = id.to_string();
        check.in_dump += 1;
        let stored = found
            .other_notice_texts
            .iter()
            .find(|(spoken, known, _)| (spoken, known) == (language, kind));
        match stored {
            Some((_, _, stored)) if stored == text => check.arrived += 1,
            Some(_) => check.explain(Cause::NoticeKept, &number),
            // The text of the library's own language is the one of every language.
            None => check.explain(Cause::Letter(LetterLeftOut::Language), &number),
        }
    }
    for letter in &planned.of_branches {
        let number = letter.id.to_string();
        check.in_dump += 1;
        let stored = found
            .branch_notice_texts
            .iter()
            .find(|(branch, spoken, known, _)| {
                (branch, *spoken, *known) == (&letter.branch, letter.language, letter.kind)
            });
        match stored {
            Some((_, _, _, stored)) if *stored == letter.text => check.arrived += 1,
            Some(_) => check.explain(Cause::NoticeKept, &number),
            None if !found.branches.contains_key(&letter.branch) => {
                check.explain(Cause::Letter(LetterLeftOut::UnknownBranch), &number);
            }
            None if letter.language.is_some() => {
                check.explain(Cause::Letter(LetterLeftOut::Language), &number);
            }
            None => check.differ(&number, Unexplained::Missing),
        }
    }
    for (id, _, _, why) in &planned.left {
        check.in_dump += 1;
        check.explain(Cause::Letter(why.clone()), &id.to_string());
    }
    let named: BTreeSet<NoticeTextKind> = plan
        .letters
        .iter()
        .filter_map(|letter| notice_of(&letter.module, &letter.code))
        .collect();
    for kind in LETTER_NOTICES {
        if found.notice_texts.contains_key(&kind) && !named.contains(&kind) {
            check.differ(kind.as_str(), Unexplained::ExtraBy("notice"));
        }
    }
    sorted(check)
}

/// Compares the acquisitions permissions of each staff account the switch brings with the
/// account of the same login, by the Koha patron's `borrowernumber` (item 32).
#[must_use]
pub fn acquisition_permissions(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::AcquisitionPermissions);
    for account in &plan.staff_accounts.accounts {
        let number = account.borrowernumber.to_string();
        check.in_dump += 1;
        let Some(stored) = found.staff_permissions.get(&account.login) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        for (permission, code) in ACQUISITION_PERMISSIONS {
            if stored.contains(&permission) != account.permissions.contains(&permission) {
                check.differ(&number, Unexplained::Field(code));
            }
        }
    }
    sorted(check)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::notice_text::NoticeText;

    use super::*;
    use crate::koha_migration::KohaLetter;

    fn letter(id: u64, module: &str, code: &str, title: &str) -> KohaLetter {
        KohaLetter {
            id,
            module: module.to_owned(),
            code: code.to_owned(),
            branch: String::new(),
            html: false,
            title: title.to_owned(),
            content: "Corpo.".to_owned(),
            transport: "email".to_owned(),
            language: "default".to_owned(),
        }
    }

    fn text(subject: &str) -> NoticeText {
        NoticeText {
            subject: subject.to_owned(),
            body: "Corpo.".to_owned(),
        }
    }

    #[test]
    fn each_letter_is_the_text_the_library_s_own_or_left_out_with_why() {
        let plan = KohaPlan {
            letters: vec![
                letter(1, "suggestions", "ACCEPTED", "Aceita"),
                letter(2, "orderacquisition", "ACQORDER", "Pedido"),
                letter(3, "claimacquisition", "ACQCLAIM", "Atraso"),
                letter(
                    4,
                    "suggestions",
                    "REJECTED",
                    "Escreva a [% branch.branchfax %]",
                ),
            ],
            ..KohaPlan::default()
        };
        let accepted = NoticeTextKind::Suggestion(SuggestionDecision::Accepted);
        let mut found = Footprint::default();
        found.notice_texts.insert(accepted, text("Aceita"));
        found
            .notice_texts
            .insert(NoticeTextKind::Order, text("Nosso pedido"));
        // Library text for a notice no letter of the dump names.
        found.notice_texts.insert(
            NoticeTextKind::Suggestion(SuggestionDecision::Available),
            text("Chegou"),
        );
        // Not a letter's notice: never compared.
        found
            .notice_texts
            .insert(NoticeTextKind::Hold, text("Reserva"));
        let check = notice_texts(&plan, &found);
        assert_eq!((check.in_dump, check.arrived), (4, 1));
        assert_eq!(
            check.explained.into_iter().collect::<Vec<_>>(),
            [
                (
                    Cause::Letter(LetterLeftOut::Markup("[% branch.branchfax %]".to_owned())),
                    vec!["4".to_owned()]
                ),
                (Cause::NoticeKept, vec!["2".to_owned()]),
            ]
        );
        let available = NoticeTextKind::Suggestion(SuggestionDecision::Available);
        assert_eq!(
            check.unexplained,
            [
                ("3".to_owned(), Unexplained::Missing),
                (
                    available.as_str().to_owned(),
                    Unexplained::ExtraBy("notice")
                ),
            ]
        );
    }
}
