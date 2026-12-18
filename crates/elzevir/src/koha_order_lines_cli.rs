// SPDX-License-Identifier: GPL-3.0-or-later
//! The order lines of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/orders.md, item 27).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, LineLeftOut, ORDER_LINES_PER_COMMAND, OrderLinesRead};
use elzevir_app::order_lines::{LineCommand, LineMissing, LineOutput, LinesSwitched};
use elzevir_store::ElzevirStore;

/// Adds up what each command wrote.
fn add(done: &mut LinesSwitched, more: LinesSwitched) {
    done.lines += more.lines;
    done.lines_again += more.lines_again;
    done.left.extend(more.left);
    done.staff_missing += more.staff_missing;
    done.items += more.items;
    done.items_missing += more.items_missing;
    done.subscriptions += more.subscriptions;
    done.subscriptions_missing += more.subscriptions_missing;
    done.transfers += more.transfers;
    done.transfers_missing += more.transfers_missing;
    done.suggestions += more.suggestions;
}

/// The lines in Koha's order, in commands of 200, after the baskets, the records, the
/// Items, the funds, the currencies, the subscriptions and the suggestions, so a moved
/// line finds the line it replaced.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(LinesSwitched, OrderLinesRead), String> {
    let (lines, read) = plan.order_lines_batch();
    let mut done = LinesSwitched::default();
    for chunk in lines.chunks(ORDER_LINES_PER_COMMAND) {
        let answer = store
            .submit(WriteCommand::OrderLines(LineCommand::MigrateKoha(
                chunk.to_vec(),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::OrderLines(LineOutput::Switched(more)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        add(&mut done, *more);
    }
    Ok((done, read))
}

/// Why the reading left a line out, in the report's words.
pub(crate) const fn read_leftover(why: LineLeftOut) -> &'static str {
    match why {
        LineLeftOut::NoBasket => "naming no basket",
        LineLeftOut::RecordDeleted => "whose record Koha deleted",
        LineLeftOut::NoFund => "naming no fund",
        LineLeftOut::Quantity => "with a quantity that cannot be kept",
        LineLeftOut::Status => "with an unknown status",
        LineLeftOut::Price => "with a negative or unreadable price, discount or tax rate",
    }
}

/// Why the writer left a line out, in the report's words.
const fn write_leftover(why: LineMissing) -> &'static str {
    match why {
        LineMissing::Basket => "whose basket did not come",
        LineMissing::Record => "whose record did not come",
        LineMissing::Fund => "whose fund did not come",
        LineMissing::Currency => "whose currency did not come",
    }
}

/// The report: counts, and the Koha numbers of what was left out, which are the
/// library's records and not personal data.
pub(crate) fn report(done: &LinesSwitched, read: &OrderLinesRead) -> String {
    let mut text = format!(
        "order lines: {} brought, {} already here; {} Items, {} subscriptions, {} moves \
         between baskets and {} suggestions linked\n",
        done.lines,
        done.lines_again,
        done.items,
        done.subscriptions,
        done.transfers,
        done.suggestions
    );
    let counts = [
        (
            done.staff_missing + read.staff_missing,
            "order line creators without a staff account, left off",
        ),
        (
            done.items_missing,
            "order line Items that did not come or another line has, left off",
        ),
        (
            done.subscriptions_missing,
            "order line subscriptions that did not come, left off",
        ),
        (
            done.transfers_missing,
            "moves between baskets whose first line did not come, left off",
        ),
        (read.texts_cut, "order line notes and reasons cut to fit"),
        (
            read.sorted,
            "order lines with statistical fields (sort1, sort2), not kept",
        ),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    for (id, why) in &read.left {
        writeln!(text, "order line {id} left out {}", read_leftover(*why)).unwrap_or_default();
    }
    for (id, why) in &done.left {
        writeln!(text, "order line {id} left out {}", write_leftover(*why)).unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_names_what_needs_a_look() {
        let done = LinesSwitched {
            lines: 3,
            lines_again: 1,
            items: 4,
            items_missing: 1,
            left: vec![(12, LineMissing::Fund)],
            ..LinesSwitched::default()
        };
        let read = OrderLinesRead {
            left: vec![(9, LineLeftOut::RecordDeleted)],
            sorted: 2,
            ..OrderLinesRead::default()
        };
        let text = report(&done, &read);
        for line in [
            "order lines: 3 brought, 1 already here; 4 Items, 0 subscriptions, 0 moves \
             between baskets and 0 suggestions linked",
            "order line Items that did not come or another line has, left off: 1",
            "order lines with statistical fields (sort1, sort2), not kept: 2",
            "order line 9 left out whose record Koha deleted",
            "order line 12 left out whose fund did not come",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert!(!text.contains("creators"), "{text}");
    }
}
