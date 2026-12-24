// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir import-patron-sheet`: patrons from a Koha patron spreadsheet, previewed unless
//! `--confirm` (docs/specs/circulation/patron-sheet.md).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_sheet::{
    ExpiryUpdate, GuarantorLeft, LineOutcome, Matchpoint, SheetImport, SheetOptions, SheetRead,
    SheetReport, read,
};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_app::staff::hash_password;

use crate::open_store_with;

/// `elzevir import-patron-sheet`.
#[derive(Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a command-line switch of Koha's `import_patrons.pl`"
)]
pub(crate) struct PatronSheetArgs {
    /// Institution data directory.
    #[arg(long)]
    data_dir: PathBuf,
    /// How a line finds its patron: `cardnumber`, `external_id`, or the Koha code or name of a unique
    /// additional field.
    #[arg(long)]
    matchpoint: String,
    /// A value for an empty or missing column, as `COLUMN=VALUE`; repeatable.
    #[arg(long = "default", value_parser = column_value)]
    defaults: Vec<(String, String)>,
    /// A line that matches a patron replaces the columns the file has.
    #[arg(long)]
    overwrite: bool,
    /// A line that matches also replaces the OPAC password.
    #[arg(long)]
    overwrite_passwords: bool,
    /// A Koha column a matched patron keeps; repeatable.
    #[arg(long = "preserve-field")]
    preserve: Vec<String>,
    /// The file's additional fields replace only the fields it names.
    #[arg(long)]
    preserve_extended_attributes: bool,
    /// Sets the expiry from the category, from the enrolment.
    #[arg(long)]
    update_expiration: bool,
    /// With `--update-expiration`, from today.
    #[arg(long, conflicts_with = "expiration_from_existing")]
    expiration_from_today: bool,
    /// With `--update-expiration`, from a matched patron's current expiry.
    #[arg(long)]
    expiration_from_existing: bool,
    /// Writes; without it the import is a preview that writes nothing.
    #[arg(long)]
    confirm: bool,
    /// The CSV file.
    file: PathBuf,
}

fn column_value(text: &str) -> Result<(String, String), String> {
    let (column, value) = text
        .split_once('=')
        .ok_or_else(|| "expected COLUMN=VALUE".to_owned())?;
    Ok((column.trim().to_owned(), value.trim().to_owned()))
}

/// Reads, checks, writes (or previews) and prints the report.
pub(crate) fn run(args: &PatronSheetArgs) -> Result<(), String> {
    let loaded = crate::config::load(&args.data_dir)?;
    let data = open_store_with(&args.data_dir, loaded.choices())?;
    let at = jiff::Timestamp::now().to_zoned(loaded.time_zone.clone());
    let defaults: BTreeMap<String, String> = args.defaults.iter().cloned().collect();
    let file = File::open(&args.file).map_err(|e| format!("{}: {e}", args.file.display()))?;
    let mut sheet = read(BufReader::new(file), &defaults, &loaded.numbers)
        .map_err(|e| format!("{}: {e}", args.file.display()))?;
    for line in &mut sheet.lines {
        line.hash_password(hash_password)
            .map_err(|e| e.to_string())?;
    }
    let expiry = match (
        args.update_expiration,
        args.expiration_from_today,
        args.expiration_from_existing,
    ) {
        (false, _, _) => ExpiryUpdate::Kept,
        (true, true, _) => ExpiryUpdate::FromToday,
        (true, false, true) => ExpiryUpdate::FromExisting,
        (true, false, false) => ExpiryUpdate::FromEnrolment,
    };
    let matchpoint = if args.matchpoint == "cardnumber" {
        Matchpoint::Cardnumber
    } else {
        Matchpoint::Field(args.matchpoint.clone())
    };
    let import = SheetImport {
        options: SheetOptions {
            matchpoint,
            overwrite: args.overwrite,
            overwrite_passwords: args.overwrite_passwords,
            preserve: args.preserve.clone(),
            preserve_fields: args.preserve_extended_attributes,
            expiry,
        },
        lines: std::mem::take(&mut sheet.lines),
        refused: std::mem::take(&mut sheet.refused),
        at,
        confirm: args.confirm,
    };
    let answer = data
        .store
        .submit(WriteCommand::Patrons(PatronCommand::ImportSheet(Box::new(
            import,
        ))))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::Patrons(PatronOutput::SheetImported(done)) = answer else {
        return Err("unexpected answer from the store".to_owned());
    };
    print!("{}", report(&sheet, &done));
    Ok(())
}

/// The report: Koha's totals, then each line by number and key, never a value (item 14).
pub(crate) fn report(sheet: &SheetRead, done: &SheetReport) -> String {
    let (imported, overwritten, already, invalid) = done.totals();
    let mut lines = vec![
        if done.written {
            "patron sheet: written".to_owned()
        } else {
            "patron sheet: preview, nothing written (add --confirm to write)".to_owned()
        },
        format!(
            "imported {imported}, overwritten {overwritten}, already in the library {already}, invalid {invalid}, total {}",
            done.lines.len()
        ),
    ];
    for (number, outcome) in &done.lines {
        if let LineOutcome::Refused(why) = outcome {
            let (key, column) = why.key();
            lines.push(format!("  line {number}: {key} {column}"));
        }
    }
    for (number, why) in &done.guarantors_left {
        let why = match why {
            GuarantorLeft::Unknown => "no such patron",
            GuarantorLeft::Refused => "refused by the guarantor rules",
        };
        lines.push(format!("  line {number}: guarantor left out, {why}"));
    }
    if done.restrictions > 0 {
        lines.push(format!("restrictions added: {}", done.restrictions));
    }
    if !sheet.not_kept.is_empty() {
        lines.push("columns not kept (lines with a value):".to_owned());
        for (column, count) in &sheet.not_kept {
            lines.push(format!("  {column}: {count}"));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
