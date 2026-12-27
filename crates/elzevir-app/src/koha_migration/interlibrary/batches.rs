// SPDX-License-Identifier: GPL-3.0-or-later
//! `illbatches`, the batches of requests of Koha
//! (docs/specs/circulation/interlibrary-loan.md, item 109).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::super::dump::{Row, Table};
use super::super::{number, text};
use super::{KohaInterlibrary, fitted};
use crate::interlibrary::batches::{MAX_BATCH_NAME_CHARS, MAX_BATCH_NOTE_CHARS};

/// The status of a batch nobody touched, which is not said.
const NEW: &str = "NEW";

/// A batch of requests of Koha, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRequestBatch {
    /// `ill_batch_id`, which it keeps.
    pub number: i64,
    /// `name`; may be empty, or of another batch here.
    pub name: String,
    /// `library_id`, and then the branches of its requests: it is of the first that came.
    pub branches: Vec<String>,
    /// The status, when somebody gave it one.
    pub note: String,
}

/// The number of a row of `illbatches`.
pub(super) fn number_of(row: &Row) -> Option<i64> {
    number(text(row, "ill_batch_id").as_deref()).and_then(|id| i64::try_from(id).ok())
}

/// Reads the batches, after the requests.
///
/// Koha: `Koha::ILL::Batch`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, read: &mut KohaInterlibrary) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let statuses: BTreeMap<String, String> = rows(Table::RequestBatchStatuses)
        .iter()
        .filter_map(|row| Some((text(row, "code")?, text(row, "name")?)))
        .collect();
    let mut branches: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for request in &read.requests {
        if let Some(batch) = request.batch {
            let of = branches.entry(batch).or_default();
            if !of.contains(&request.branch) {
                of.push(request.branch.clone());
            }
        }
    }
    for row in rows(Table::RequestBatches) {
        let Some(id) = number_of(row) else {
            continue;
        };
        let of_requests = branches.remove(&id);
        read.batches_of_nobody +=
            usize::from(of_requests.is_none() && text(row, "patron_id").is_some());
        let mut at: Vec<String> = text(row, "library_id").into_iter().collect();
        at.extend(of_requests.unwrap_or_default());
        let status = text(row, "status_code").filter(|code| code != NEW);
        let note = status.map_or_else(String::new, |code| {
            format!("Koha: {}", statuses.get(&code).unwrap_or(&code))
        });
        let name = text(row, "name").unwrap_or_default();
        read.in_batches.push(KohaRequestBatch {
            number: id,
            name: fitted(&name, MAX_BATCH_NAME_CHARS, false, &mut read.cut),
            branches: at,
            note: fitted(&note, MAX_BATCH_NOTE_CHARS, false, &mut read.cut),
        });
    }
}
