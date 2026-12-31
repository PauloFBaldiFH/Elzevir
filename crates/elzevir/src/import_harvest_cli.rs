// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir import harvest`: the records of another repository, by OAI-PMH, as a private
//! batch (docs/specs/catalog/oai-harvesting.md, section 1).

use std::io::{Cursor, Write};
use std::thread::sleep;

use clap::Args;
use elzevir_app::import::batches::{BatchCommand, BatchReply, FormatChoice};
use elzevir_app::import::harvest::{
    Every, HarvestRequest, Harvested, LeftOut, PAUSE, first_recipe, harvest,
};
use elzevir_sources::OaiRepository;
use jiff::civil::Date;

use crate::draft_search::HttpTransport;
use crate::import_batch_cli::{Owner, execute};

/// What is asked, and of whom.
#[derive(Args)]
pub(crate) struct HarvestArgs {
    #[command(flatten)]
    owner: Owner,
    /// Address of the repository, such as `https://repository.example/oai`.
    address: String,
    /// Format to ask for, by the name the repository gives it: `marcxml`, `marc21` or
    /// `oai_dc`.
    #[arg(long, default_value = "marcxml")]
    format: String,
    /// Only the records of this set.
    #[arg(long)]
    set: Option<String>,
    /// Only the records changed since this day, as `2026-12-31`.
    #[arg(long)]
    from: Option<Date>,
    /// The repository is inside the library's own network.
    #[arg(long)]
    own_network: bool,
}

impl HarvestArgs {
    /// Asks for the records, tells what came, and makes the batch; `None` when there is
    /// nothing for one.
    pub(crate) fn run(self) -> Result<Option<BatchReply>, String> {
        let request =
            HarvestRequest::new(&self.address, &self.format, self.set.as_deref(), self.from)
                .map_err(|error| error.to_string())?;
        let repository =
            OaiRepository::new(HttpTransport::new()?, sleep).in_own_network(self.own_network);
        let harvested = harvest(&repository, &request, &mut Every(|| sleep(PAUSE)))
            .map_err(|error| error.to_string())?;
        // The batch is what goes to the standard output, for a program to read.
        report(&harvested, &mut std::io::stderr().lock()).map_err(|error| error.to_string())?;
        if harvested.brought == 0 {
            return Ok(None);
        }
        let file = Box::new(Cursor::new(harvested.marcxml.into_bytes()));
        let staged = execute(&self.owner, BatchCommand::Stage(file, None))?;
        let BatchReply::Batch(view) = staged else {
            return Ok(Some(staged));
        };
        let edit = BatchCommand::Edit(
            view.batch.id,
            view.batch.revision,
            first_recipe(),
            FormatChoice::Keep,
        );
        execute(&self.owner, edit).map(Some)
    }
}

/// Every record that came has a line here or a place in the batch.
fn report(harvested: &Harvested, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "{} records in {} pages; {} left out, {} without an identifier, {} replaced by a later copy",
        harvested.brought,
        harvested.pages,
        harvested.left_out.len(),
        harvested.unidentified,
        harvested.repeated,
    )?;
    for (identifier, reason) in &harvested.left_out {
        let reason = match reason {
            LeftOut::Deleted => "deleted in the repository",
            LeftOut::Unknown => "not MARC or Dublin Core, or larger than a record can be",
            LeftOut::NoTitle => "no title",
            LeftOut::NotText => "not text in UTF-8",
        };
        writeln!(out, "{}: {reason}", identifier.escape_debug())?;
    }
    if harvested.brought == 0 {
        writeln!(out, "Nothing to import.")?;
    }
    Ok(())
}
