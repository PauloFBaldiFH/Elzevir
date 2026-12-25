// SPDX-License-Identifier: GPL-3.0-or-later
//! The entries of the acceptance corpus as the ready reports that answer them
//! (docs/specs/operations/report-acceptance-corpus.md).

use elzevir_app::reports::ready::Ready;
use serde_json::Value;

/// The definition of the ready report with this name.
pub(super) fn ready(name: &str) -> Value {
    serde_json::from_str(Ready::by_name(name).unwrap().definition).unwrap()
}
