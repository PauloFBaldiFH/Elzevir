// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestions of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/suggestions.md, item 29).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    KohaPlan, KohaSuggestionsMigrated, SuggestionLeftover, SuggestionsRead,
};
use elzevir_app::purchase_suggestions::{SuggestionCommand, SuggestionOutput};
use elzevir_store::ElzevirStore;

/// The suggestions and the two reason lists, written in one command, after the patrons,
/// branches, staff accounts and records they name.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(KohaSuggestionsMigrated, SuggestionsRead), String> {
    let (batch, read) = plan.suggestions_batch();
    let answer = store
        .submit(WriteCommand::PurchaseSuggestions(
            SuggestionCommand::MigrateKoha(Box::new(batch)),
        ))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::PurchaseSuggestions(SuggestionOutput::KohaMigrated(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    Ok((done, read))
}

/// Why a suggestion did not come, in the report's words.
pub(crate) const fn leftover(why: SuggestionLeftover) -> &'static str {
    match why {
        SuggestionLeftover::NoTitle => "without a title",
        SuggestionLeftover::NoDate => "without a day suggested",
    }
}

/// The report: counts only, never a patron or a suggestion's text (item 29).
pub(crate) fn report(done: &KohaSuggestionsMigrated, read: &SuggestionsRead) -> String {
    let mut text = format!(
        "purchase suggestions: {} brought, {} found again from an earlier switch; {} reasons \
         added\n",
        done.suggestions, done.again, done.reasons,
    );
    let counts = [
        (
            done.patron_missing,
            "whose patron did not come, kept without one",
        ),
        (
            done.branch_missing,
            "whose branch did not come, kept without one",
        ),
        (
            done.record_missing,
            "whose record did not come, kept without one",
        ),
        (
            done.format_missing,
            "whose Koha item type has no format in the type translation",
        ),
        (
            read.custom_status,
            "with a custom SUGGEST_STATUS, brought as pending",
        ),
        (
            read.cut,
            "with a text cut to its limit or a control character taken out",
        ),
        (
            read.out_of_range,
            "with a year or quantity outside the limits, brought as none",
        ),
        (
            read.staff_missing,
            "naming a staff member whose account did not come",
        ),
        (
            read.volume,
            "with a volume description, which no field keeps",
        ),
        (
            done.fund_missing,
            "whose fund did not come, brought without one",
        ),
        (
            read.bad_price,
            "with a negative, unreadable or too large price, brought without one",
        ),
        (
            done.currency_missing,
            "whose currency has no code, priced in the active one",
        ),
        (
            done.total_too_large,
            "whose total would be too large, brought without a price",
        ),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "purchase suggestions {what}: {count}").unwrap_or_default();
        }
    }
    for (why, count) in &read.left {
        writeln!(
            text,
            "purchase suggestions left out {}: {count}",
            leftover(*why)
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_names_nobody() {
        let done = KohaSuggestionsMigrated {
            suggestions: 3,
            reasons: 2,
            patron_missing: 1,
            ..KohaSuggestionsMigrated::default()
        };
        let read = SuggestionsRead {
            left: [(SuggestionLeftover::NoTitle, 1)].into(),
            bad_price: 2,
            ..SuggestionsRead::default()
        };
        assert_eq!(
            report(&done, &read),
            "purchase suggestions: 3 brought, 0 found again from an earlier switch; 2 \
             reasons added\n\
             purchase suggestions whose patron did not come, kept without one: 1\n\
             purchase suggestions with a negative, unreadable or too large price, brought \
             without one: 2\n\
             purchase suggestions left out without a title: 1\n"
        );
    }
}
