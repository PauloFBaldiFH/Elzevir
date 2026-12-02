# Circulation state machine

> Status: task 1.12 (v0). Based on Koha 26.05.05. First version of the pure `transition()` function (doc 03, §3.5), with only what is needed to run due date and fine scenarios.

## 1. Behavior

1. An item is either **available** or **checked out**, with its due instant.
2. The events are **checkout**, **renewal**, and **check-in**, each with the instant at which it occurs.
3. Checking out an available item makes it checked out, with the [due date](due-date.md) calculated without seconds.
4. Renewing a checked-out item starts the new period (`renewalperiod`, or `issuelength` if empty) from the current due date or from the instant of renewal, according to `ManualRenewalPeriodBase` (`date_due` or `now`).
5. Checking in a checked-out item makes it available. With `CalculateFinesOnReturn`, the transition includes the [fine](fines.md) calculated from the due date to check-in. Without the preference, it includes no fine.
6. Rejections: checkout of an unavailable item, renewal or check-in of an item that is not checked out, or a due date that cannot be calculated because no day is open.
7. The function is pure: the same state, event, and context always yield the same result. Rules and preferences are resolved before they are passed in.

## 2. Origin in Koha

- `C4::Circulation::AddIssue`, `AddRenewal`, and `AddReturn` (`reference/koha/C4/Circulation.pm`), covering due dates and fines only.

## 3. Parity

`exigida` for due date and fine outputs. Scenarios are in [due dates](due-date.md) and [fines](fines.md).

## 4. Edge cases

1. Renewing a loan that has yet to expire with base `now`: the period starts at the instant of renewal.
2. Checking in without `CalculateFinesOnReturn`: no fine, even if overdue.
3. Checking out an item already checked out: rejected.

## 5. Deviations

None.

## 6. Out of scope (v0)

- Holds, transfers, lost or withdrawn items, checkout and renewal limits, patron blocks, and debts each have their own task.
