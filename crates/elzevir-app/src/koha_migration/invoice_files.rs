// SPDX-License-Identifier: GPL-3.0-or-later
//! The files Koha kept with invoices (`misc_files`) for the switch
//! (docs/specs/acquisitions/purchase-documents.md, items 12 and 13).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::purchase_files::{MAX_DOCUMENT_TEXT, document_name};

/// The mark of a file of an invoice, the only one that Koha's pages write.
const INVOICE_TAG: &str = "aqinvoices";

/// A file of a Koha invoice, fitted to what a document keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaInvoiceFile {
    /// `record_id`, Koha's `invoiceid`.
    pub invoice: u64,
    /// `file_name`, or the row's number when nothing of it can be kept.
    pub name: String,
    /// `file_description`, in one line.
    pub description: String,
    /// `date_uploaded`, in UTC in the dump.
    pub added_at: Option<Timestamp>,
    /// `file_content`.
    pub bytes: Vec<u8>,
}

/// The files of a dump.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaInvoiceFiles {
    /// Those of invoices, by `file_id`.
    pub files: Vec<KohaInvoiceFile>,
    /// Rows of something else, which no page of Koha writes.
    pub others: usize,
    /// Files whose bytes were not read, because all of them together pass what the switch
    /// reads.
    pub unread: usize,
}

/// Reads `misc_files` into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::InvoiceFiles)
        .map_or(&[][..], Vec::as_slice);
    let mut rows: Vec<_> = rows
        .iter()
        .filter_map(|row| Some((number(text(row, "file_id").as_deref())?, row)))
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    let found = &mut plan.invoice_files;
    for (id, row) in rows {
        let invoice = number(text(row, "record_id").as_deref());
        let (Some(invoice), Some(INVOICE_TAG)) = (invoice, text(row, "table_tag").as_deref())
        else {
            found.others += 1;
            continue;
        };
        let Some(bytes) = row
            .iter()
            .find(|(column, _)| *column == "file_content")
            .and_then(|(_, value)| value.clone())
        else {
            found.unread += 1;
            continue;
        };
        let name = document_name(&text(row, "file_name").unwrap_or_default());
        found.files.push(KohaInvoiceFile {
            invoice,
            name: if name.is_empty() {
                id.to_string()
            } else {
                name
            },
            description: one_line(&text(row, "file_description").unwrap_or_default()),
            added_at: text(row, "date_uploaded").and_then(|at| {
                let at = at.parse::<DateTime>().ok()?;
                Some(at.to_zoned(TimeZone::UTC).ok()?.timestamp())
            }),
            bytes,
        });
    }
}

/// `text` with its control characters as spaces, cut to what a description takes.
fn one_line(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.trim().chars().take(MAX_DOCUMENT_TEXT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::koha_migration::plan as read_plan;

    #[test]
    fn the_files_of_invoices_come_and_the_others_are_counted() {
        let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `misc_files` (`file_id` int, `table_tag` varchar(255), \
             `record_id` int, `file_name` varchar(255), `file_type` varchar(255), \
             `file_description` varchar(255), `file_content` longblob, \
             `date_uploaded` timestamp);\n\
             INSERT INTO `misc_files` VALUES \
             (2,'aqinvoices',7,'','text/plain',NULL,'b','2026-11-20 13:00:00'),\
             (1,'aqinvoices',7,'a/nota.pdf','application/pdf','NF\\n1','%PDF-\\0\\'x',\
             '2026-11-20 13:00:00'),\
             (3,'elsewhere',7,'c.txt','text/plain','','c','2026-11-20 13:00:00');\n\
             -- Dump completed on 2026-11-27\n";
        let plan = read_plan(
            dump.as_bytes(),
            jiff::civil::date(2026, 11, 27),
            &TimeZone::UTC,
        )
        .unwrap();
        let found = plan.invoice_files;
        assert_eq!((found.others, found.unread), (1, 0));
        let at = "2026-11-20T13:00:00Z".parse().ok();
        assert_eq!(
            found.files,
            [
                KohaInvoiceFile {
                    invoice: 7,
                    name: "nota.pdf".to_owned(),
                    description: "NF 1".to_owned(),
                    added_at: at,
                    bytes: b"%PDF-\0'x".to_vec(),
                },
                KohaInvoiceFile {
                    invoice: 7,
                    name: "2".to_owned(),
                    description: String::new(),
                    added_at: at,
                    bytes: b"b".to_vec(),
                },
            ]
        );
    }
}
