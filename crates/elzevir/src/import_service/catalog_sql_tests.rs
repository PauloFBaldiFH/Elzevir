// SPDX-License-Identifier: GPL-3.0-or-later
//! A partial SQL dump with tables outside the catalog needs mixed-source access (B-04).

use std::io::Cursor;
use std::path::Path;

use elzevir_app::import::batches::{BatchCommand, BatchError, BatchReply, FormatChoice};
use elzevir_app::import::edits::Recipe;
use elzevir_app::import_detection::ImportFormat;

use super::execute;

/// Fictional values; the patron table sits beside a catalog table.
const MIXED: &str = "INSERT INTO borrower_attributes (note) VALUES ('SYNTHETIC_PRIVATE');\n\
                     INSERT INTO biblio_metadata (metadata,biblionumber) VALUES ('<record/>',1);";
/// A patron table declared with no rows still names patron data the batch would hold.
const EMPTY_PATRON_TABLE: &str = "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
                     INSERT INTO biblio_metadata (metadata,biblionumber) VALUES ('<record/>',1);";
const CATALOG: &str = "INSERT INTO biblio_metadata (metadata,biblionumber) VALUES ('<record/>',1);";

fn stage(
    data: &Path,
    source: &str,
    format: Option<ImportFormat>,
    mixed_access: bool,
) -> Result<String, BatchError> {
    let input = Box::new(Cursor::new(source.as_bytes().to_vec()));
    match execute(
        data,
        1,
        None,
        mixed_access,
        BatchCommand::Stage(input, format),
    )? {
        BatchReply::Batch(view) => Ok(view.batch.id),
        _ => Err(BatchError::Unavailable("unexpected reply".into())),
    }
}

fn staged_batches(data: &Path) -> usize {
    std::fs::read_dir(data.join("imports")).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .count()
    })
}

fn refused<T>(result: Result<T, BatchError>) {
    match result {
        Err(BatchError::Invalid(message)) => {
            assert!(message.contains("outside the catalog"), "{message}");
            assert!(!message.contains("SYNTHETIC_PRIVATE"), "{message}");
        }
        Err(other) => panic!("expected the catalog table refusal, got {other}"),
        Ok(_) => panic!("expected the catalog table refusal, got success"),
    }
}

#[test]
fn staging_needs_mixed_access_for_tables_outside_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    refused(stage(data, MIXED, None, false));
    // The explicit reader choice takes the same path.
    refused(stage(data, MIXED, Some(ImportFormat::KohaSqlDump), false));
    refused(stage(data, EMPTY_PATRON_TABLE, None, false));
    // A dump the scan cannot read is refused too, rather than kept unchecked.
    refused(stage(
        data,
        "INSERT INTO biblio_metadata VALUES (",
        None,
        false,
    ));
    assert_eq!(staged_batches(data), 0);
    assert!(stage(data, CATALOG, None, false).is_ok());
    assert!(stage(data, MIXED, None, true).is_ok());
    assert!(stage(data, EMPTY_PATRON_TABLE, None, true).is_ok());
    assert_eq!(staged_batches(data), 3);
}

#[test]
fn switching_a_staged_file_to_the_sql_reader_checks_its_tables() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    // The declarations fall outside the detection sample, so the file stages as a table.
    let padded = format!("# {}\n{MIXED}", "x".repeat(8192));
    let id = stage(data, &padded, Some(ImportFormat::Delimited), false).unwrap();
    let edit =
        |format| BatchCommand::Edit(id.clone(), 1, Recipe::default(), FormatChoice::Use(format));
    refused(execute(
        data,
        1,
        None,
        false,
        edit(ImportFormat::KohaSqlDump),
    ));
    assert!(execute(data, 1, None, true, edit(ImportFormat::KohaSqlDump)).is_ok());
}
