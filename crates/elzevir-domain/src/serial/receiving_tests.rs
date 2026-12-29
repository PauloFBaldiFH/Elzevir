// SPDX-License-Identifier: GPL-3.0-or-later
use jiff::civil::{Date, date};
use proptest::prelude::*;

use super::*;
use crate::serial::frequency::FrequencyRule;
use crate::serial::numbering::FactoryPattern;

fn lists(received: &str, missing: &str) -> HistoryLists {
    HistoryLists {
        received: received.to_owned(),
        missing: missing.to_owned(),
    }
}

fn monthly(first: Date, irregular: &[i64], skip_numbers: bool) -> Schedule {
    Schedule {
        rule: FrequencyRule::from_koha(Some("month"), 1, 1).unwrap(),
        first_issue: first,
        irregular: irregular.iter().copied().collect(),
        skip_numbers,
    }
}

fn standing(published: Option<Date>, values: [i64; 3]) -> Standing {
    Standing {
        published,
        in_unit: Count::ONE,
        values,
        inner: [0; 3],
    }
}

fn edit(number: &str, published: Option<Date>, state: IssueState) -> IssueEdit {
    IssueEdit {
        number: number.to_owned(),
        planned: published,
        published,
        published_on: None,
        note: None,
        state,
    }
}

const ARRIVED: IssueState = IssueState::Arrived;
const EXPECTED: IssueState = IssueState::Expected;
const LATE: IssueState = IssueState::Late;
const MISSING: IssueState = IssueState::Missing(Missing::Plain);

#[test]
fn koha_handle_seqno_cases() {
    // t/Serials/ModSerialStatus.t
    let list = "2017 (No. 8); 2017 (No. 9); 2017 (No. 10)".to_owned();
    assert_eq!(add_entry(list.clone(), "2017 (No. 8)"), list, "Not added 8");
    assert_eq!(add_entry(list.clone(), "2017 (No. 9)"), list, "Not added 9");
    assert_eq!(
        add_entry(list.clone(), "2017 (No. 10)"),
        list,
        "Not added 10"
    );
    assert_eq!(
        add_entry(list.clone(), "2017 (No. 11)"),
        format!("{list}; 2017 (No. 11)"),
        "Added 11"
    );
    assert_eq!(
        add_entry(list.clone(), "{1}"),
        format!("{list}; {{1}}"),
        "Added {{1}}"
    );
    assert_eq!(remove_entries(&list, "2017 (No. 7)"), list, "Not removed 7");
    assert!(
        !remove_entries(&list, "2017 (No. 10)").contains("(No. 10)"),
        "Removed 10"
    );
    assert!(has_entry(&list, "2017 (No. 8)"), "Found 8");
    assert!(!has_entry(&list, "2017 (No. 11)"), "Not found 11");
}

#[test]
fn removing_keeps_the_separator_after_the_first_entry_as_koha() {
    assert_eq!(remove_entries("1; 2; 3", "2"), "1; 3");
    assert_eq!(remove_entries("1; 2; 3", "1"), "; 2; 3");
    assert_eq!(remove_entries("1; not issued 2; 3", "2"), "1; 3");
    assert_eq!(remove_entries("2;2", "2"), "");
    assert_eq!(
        remove_entries("12; 2 ", "2"),
        "12; 2 ",
        "an entry is compared whole"
    );
}

#[test]
fn an_arrival_goes_on_the_received_list_once() {
    let after = lists("", "").after_change("1", EXPECTED, ARRIVED);
    assert_eq!(after, lists("1", ""));
    let again = after.after_change("1", ARRIVED, ARRIVED);
    assert_eq!(again, lists("1", ""));
    let next = again.after_change("2", EXPECTED, ARRIVED);
    assert_eq!(next, lists("1; 2", ""));
}

#[test]
fn leaving_arrived_keeps_the_number_on_the_received_list() {
    // Koha adds, never removes, when an issue leaves "arrived" (item 9.1).
    let after = lists("1; 2", "").after_change("2", ARRIVED, MISSING);
    assert_eq!(after, lists("1; 2", "2"));
}

#[test]
fn a_missing_issue_that_arrives_leaves_the_missing_list() {
    let missing = lists("1", "").after_change("2", EXPECTED, MISSING);
    assert_eq!(missing, lists("1", "2"));
    let late = missing.clone().after_change("2", MISSING, LATE);
    assert_eq!(late, lists("1", ""));
    let found = missing.after_change("2", MISSING, ARRIVED);
    assert_eq!(found, lists("1; 2", ""));
}

#[test]
fn every_missing_reason_goes_on_the_missing_list() {
    for reason in [
        Missing::Plain,
        Missing::NeverReceived,
        Missing::SoldOut,
        Missing::Damaged,
        Missing::Lost,
    ] {
        let after = lists("", "").after_change("5", EXPECTED, IssueState::Missing(reason));
        assert_eq!(after.missing, "5", "{reason:?}");
    }
}

#[test]
fn not_issued_is_marked_and_marked_again_as_in_koha() {
    let once = lists("", "1").after_change("2", EXPECTED, IssueState::NotIssued);
    assert_eq!(once.missing, "1; not issued 2");
    // Koha's check looks for the bare number, so a second mark adds a second entry.
    let twice = once.after_change("2", IssueState::NotIssued, IssueState::NotIssued);
    assert_eq!(twice.missing, "1; not issued 2; not issued 2");
    // A number already missing is not marked.
    let missing = lists("", "3").after_change("3", MISSING, IssueState::NotIssued);
    assert_eq!(missing.missing, "3");
}

#[test]
fn shelf_states_and_claims_change_no_list_but_claims_clear_missing() {
    let base = lists("1", "2");
    for state in [
        IssueState::Circulating,
        IssueState::OutForBinding,
        IssueState::Bound,
        IssueState::Stopped,
    ] {
        assert_eq!(
            base.clone().after_change("2", MISSING, state),
            base,
            "{state:?}"
        );
    }
    assert_eq!(
        base.after_change("2", MISSING, IssueState::Claimed),
        lists("1", "")
    );
}

#[test]
fn an_unexpected_issue_follows_koha_index_test() {
    let arrived = lists("", "").after_new_issue("7", ARRIVED);
    assert_eq!(arrived, lists("7", ""));
    // Found after the first character: not added again.
    let after = lists("6; 7", "").after_new_issue("7", ARRIVED);
    assert_eq!(after.received, "6; 7");
    // Found only at the very start: Koha adds it again.
    let start = lists("7; 8", "").after_new_issue("7", ARRIVED);
    assert_eq!(start.received, "7; 8; 7");
    // A substring counts as found, as `index` does.
    let inside = lists("17", "").after_new_issue("7", ARRIVED);
    assert_eq!(inside.received, "17");
    let missing = lists("", "").after_new_issue("9", MISSING);
    assert_eq!(missing, lists("", "9"));
    let late = lists("", "").after_new_issue("9", LATE);
    assert_eq!(late, lists("", ""));
}

#[test]
fn deleting_removes_the_first_whole_word_and_keeps_separators() {
    let deleted = lists("1; 2; 3", "2").after_delete("2");
    assert_eq!(deleted, lists("1; ; 3", ""));
    assert_eq!(lists("11; 1", "").after_delete("1").received, "11; ");
    assert_eq!(
        lists("No. 1; No. 2", "").after_delete("No. 2").received,
        "No. 1; "
    );
    assert_eq!(lists("1; 1", "").after_delete("1").received, "; 1");
    assert_eq!(lists("12", "").after_delete("1").received, "12");
}

#[test]
fn states_keep_koha_codes_and_names() {
    for state in IssueState::ALL {
        assert_eq!(IssueState::from_name(state.as_str()), Some(state));
        assert_eq!(
            IssueState::from_koha_code(i64::from(state.koha_code())),
            Some(state)
        );
    }
    assert_eq!(IssueState::from_koha_code(6), None, "6 deletes the issue");
    assert_eq!(IssueState::from_koha_code(9), None);
}

#[test]
fn shelf_states_are_not_offered_for_the_expected_issue() {
    for state in [
        IssueState::Circulating,
        IssueState::OutForBinding,
        IssueState::Bound,
    ] {
        assert!(!state.offered_from(EXPECTED));
        assert!(state.offered_from(ARRIVED));
    }
    assert!(ARRIVED.offered_from(EXPECTED));
}

#[test]
fn a_change_is_refused_with_every_reason() {
    let mut bad = edit(" ", None, IssueState::Bound);
    bad.note = Some("n".repeat(MAX_NOTE_CHARS + 1));
    bad.published_on = Some("p".repeat(MAX_PUBLISHED_ON_CHARS + 1));
    assert_eq!(
        bad.refusals(EXPECTED, true),
        [
            ChangeRefusal::BadNumber,
            ChangeRefusal::PublishedOnTooLong,
            ChangeRefusal::NoteTooLong,
            ChangeRefusal::StateNotOffered,
            ChangeRefusal::NoPublishedDate,
        ]
    );
    let long = edit(&"9".repeat(MAX_NUMBER_CHARS + 1), None, ARRIVED);
    assert_eq!(long.refusals(LATE, true), [ChangeRefusal::BadNumber]);
}

#[test]
fn only_the_expected_issue_with_dates_needs_its_published_date() {
    let undated = edit("1", None, ARRIVED);
    assert!(
        undated.refusals(LATE, true).is_empty(),
        "not the expected one"
    );
    assert!(
        undated.refusals(EXPECTED, false).is_empty(),
        "irregular frequency"
    );
    assert!(
        edit("1", None, EXPECTED)
            .refusals(EXPECTED, true)
            .is_empty()
    );
}

#[test]
fn the_next_issue_comes_only_when_the_expected_one_leaves() {
    assert!(makes_next(EXPECTED, ARRIVED, false));
    assert!(makes_next(EXPECTED, MISSING, false));
    assert!(!makes_next(EXPECTED, ARRIVED, true), "another is expected");
    assert!(!makes_next(EXPECTED, EXPECTED, false));
    assert!(!makes_next(LATE, ARRIVED, false));
}

#[test]
fn the_next_issue_counts_from_the_new_date_and_the_standing_counters() {
    let pattern = FactoryPattern::Number.pattern();
    let schedule = monthly(date(2027, 1, 15), &[], false);
    // The issue arrived dated 20 January; the counters stand at 1 whatever was typed.
    let next = next_expected(
        &schedule,
        &pattern,
        standing(Some(date(2027, 1, 20)), [1, 0, 0]),
        0,
    );
    assert_eq!(next.published, Some(date(2027, 2, 20)));
    assert_eq!(next.values, [2, 0, 0]);
}

#[test]
fn skipped_issues_move_the_number_but_not_the_date() {
    let pattern = FactoryPattern::Number.pattern();
    let schedule = monthly(date(2027, 1, 15), &[], false);
    let next = next_expected(
        &schedule,
        &pattern,
        standing(Some(date(2027, 1, 15)), [1, 0, 0]),
        2,
    );
    assert_eq!(next.published, Some(date(2027, 2, 15)));
    assert_eq!(next.values, [4, 0, 0]);
}

#[test]
fn irregular_positions_skip_dates_and_skipped_numbers_add_up() {
    let pattern = FactoryPattern::Number.pattern();
    let schedule = monthly(date(2027, 1, 15), &[2, 3], true);
    let next = next_expected(
        &schedule,
        &pattern,
        standing(Some(date(2027, 1, 15)), [1, 0, 0]),
        1,
    );
    assert_eq!(next.published, Some(date(2027, 4, 15)));
    // One step, two irregular positions skipped, one issue skipped by staff.
    assert_eq!(next.values, [5, 0, 0]);
}

#[test]
fn an_irregular_frequency_or_an_undated_issue_moves_only_the_number() {
    let pattern = FactoryPattern::Number.pattern();
    let irregular = Schedule {
        rule: FrequencyRule::Irregular,
        ..monthly(date(2027, 1, 15), &[], false)
    };
    let next = next_expected(
        &irregular,
        &pattern,
        standing(Some(date(2027, 1, 15)), [3, 0, 0]),
        0,
    );
    assert_eq!((next.published, next.values), (None, [4, 0, 0]));
    let undated = next_expected(
        &monthly(date(2027, 1, 15), &[], false),
        &pattern,
        standing(None, [3, 0, 0]),
        0,
    );
    assert_eq!((undated.published, undated.values), (None, [4, 0, 0]));
}

proptest! {
    #[test]
    fn adding_then_removing_leaves_no_entry(
        numbers in proptest::collection::vec("[0-9A-Za-z. ()]{1,8}", 0..6),
        number in "[0-9A-Za-z.]{1,8}",
    ) {
        let list = numbers.join("; ");
        let added = add_entry(list, &number);
        prop_assert!(has_entry(&added, &number));
        let removed = remove_entries(&added, &number);
        prop_assert!(!has_entry(&removed, &number));
    }
}

#[test]
fn an_issue_is_late_from_the_last_day_of_its_grace() {
    let planned = date(2027, 3, 10);
    assert!(!is_late(planned, 5, date(2027, 3, 14)));
    assert!(is_late(planned, 5, date(2027, 3, 15)));
    assert!(is_late(planned, 5, date(2027, 4, 1)));
    // Without grace, the planned day itself.
    assert!(!is_late(planned, 0, date(2027, 3, 9)));
    assert!(is_late(planned, 0, planned));
    // Across a month and a year.
    assert!(is_late(date(2027, 12, 20), 365, date(2028, 12, 19)));
    assert!(!is_late(date(2027, 12, 20), 365, date(2028, 12, 18)));
}

#[test]
fn late_claimed_missing_and_due_expected_issues_can_be_claimed() {
    let today = date(2027, 3, 10);
    for state in [
        IssueState::Late,
        IssueState::Claimed,
        IssueState::Missing(Missing::Plain),
        IssueState::Missing(Missing::NeverReceived),
        IssueState::Missing(Missing::SoldOut),
        IssueState::Missing(Missing::Damaged),
        IssueState::Missing(Missing::Lost),
    ] {
        assert!(is_claimable(state, None, today), "{state:?}");
    }
    // An expected issue from its planned day on, as Koha's `planneddate < now()`.
    assert!(is_claimable(IssueState::Expected, Some(today), today));
    assert!(is_claimable(
        IssueState::Expected,
        Some(date(2027, 1, 1)),
        today
    ));
    assert!(!is_claimable(
        IssueState::Expected,
        Some(date(2027, 3, 11)),
        today
    ));
    assert!(!is_claimable(IssueState::Expected, None, today));
    for state in [
        IssueState::Arrived,
        IssueState::Circulating,
        IssueState::OutForBinding,
        IssueState::Bound,
        IssueState::NotIssued,
        IssueState::Stopped,
    ] {
        assert!(
            !is_claimable(state, Some(date(2027, 1, 1)), today),
            "{state:?}"
        );
    }
}

/// Audit of rules, ACQ-8 (item 9.6): what the library has is what is here now.
#[test]
fn an_issue_lost_after_it_arrived_is_no_longer_held() {
    const LATE: IssueState = IssueState::Late;
    const LOST: IssueState = IssueState::Missing(Missing::Lost);
    let received = "No. 0; No. 1; No. 2; No. 3";
    let held = |issues: &[(&str, IssueState)]| still_held(received, issues.iter().copied());
    // Nothing is known of "No. 0", from before the system.
    assert_eq!(held(&[]), received);
    assert_eq!(
        held(&[
            ("No. 1", IssueState::Bound),
            ("No. 2", LOST),
            ("No. 3", LATE)
        ]),
        "No. 0; No. 1"
    );
    // Another copy of the same number is here.
    assert_eq!(
        held(&[("No. 2", LOST), ("No. 2", IssueState::Arrived)]),
        received
    );
    assert_eq!(still_held("; No. 1;", []), "No. 1");
    assert_eq!(still_held("No. 1", [("No. 1", LOST)]), "");
}

/// Audit of rules, ACQ-8 (item 9.7).
#[test]
fn a_corrected_number_takes_the_old_one_s_place() {
    let after = lists("No. 1; No. 3; No. 5", "No. 2").renumbered("No. 3", "No. 3/4");
    assert_eq!(after, lists("No. 1; No. 3/4; No. 5", "No. 2"));
    // The new number is there already: nothing is written twice.
    let known = lists("No. 1; No. 3", "").renumbered("No. 1", "No. 3");
    assert_eq!(known, lists("No. 1; No. 3", ""));
}
