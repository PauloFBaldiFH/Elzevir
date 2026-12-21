// SPDX-License-Identifier: GPL-3.0-or-later
//! What stays in Koha, on the terminal of `switch-from-koha`
//! (docs/specs/migration/koha-left-behind.md, items 15 and 16; koha-cutover.md, item 11b).

use std::fmt::Write as _;

use elzevir_app::koha_left_behind::{Group, LeftBehind, LeftLine};
use elzevir_app::koha_switch_report::preview::PreviewGroup;
use elzevir_web::koha_switch::report::{group_advice, group_name, left_line};
use elzevir_web_templates::I18n;

/// The report: each group with how many lines it has, what to do about it, and its lines.
/// A group without a line says so, so that nothing is left to guess.
pub(crate) fn report(t: &I18n, left: &LeftBehind) -> String {
    let mut text = String::from("== what stays in Koha\n");
    for group in Group::ALL {
        let lines: Vec<&LeftLine> = left.group(group).collect();
        let heading = group_name(t, PreviewGroup::Left(group));
        // Writing to a String cannot fail.
        if lines.is_empty() {
            writeln!(text, "{heading}: none").unwrap_or_default();
            continue;
        }
        let advice = group_advice(t, PreviewGroup::Left(group));
        writeln!(text, "{heading} ({}): {advice}", lines.len()).unwrap_or_default();
        for line in lines {
            writeln!(text, "  {}", left_line(t, line)).unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "a test fails on error")]

    use super::*;

    #[test]
    fn an_empty_group_says_none() {
        let text = report(&I18n::english().unwrap(), &LeftBehind::default());
        assert_eq!(text.lines().count(), Group::ALL.len() + 1);
        assert!(text.contains("\nPlugins: none\n"), "{text}");
    }
}
