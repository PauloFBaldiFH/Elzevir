// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{CheckResult, Messages};
pub(crate) fn check(messages: &Messages, result: CheckResult) -> String {
    messages.get(match result {
        CheckResult::Ok => "panel-component-ok",
        CheckResult::Failed => "panel-component-failed",
        CheckResult::NotRun => "panel-check-not-run",
        CheckResult::Unknown => "panel-check-unknown",
    })
}
