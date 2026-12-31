// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir import harvest`: the records of another repository, by OAI-PMH, as a private
//! batch (docs/specs/catalog/oai-harvesting.md, section 1).

use std::io::{Cursor, Write};
use std::thread::sleep;

use clap::Args;
use elzevir_app::import::batches::{BatchCommand, BatchReply, FormatChoice};
use elzevir_app::import::harvest::{
    Every, HarvestRequest, Harvested, LeftOut, PAUSE, authorities, first_recipe, harvest,
};
use elzevir_sources::OaiRepository;
use elzevir_store::AuthoritiesKept;
use jiff::civil::Date;

use crate::draft_search::HttpTransport;
use crate::harvest_run::authority_set;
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
    /// The repository holds authorities, and not records of documents.
    #[arg(long)]
    authorities: bool,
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
        let mut harvested = harvest(&repository, &request, &mut Every(|| sleep(PAUSE)))
            .map_err(|error| error.to_string())?;
        let files = if self.authorities {
            let known =
                AuthoritiesKept::open(&self.owner.database()).map_err(|error| error.to_string())?;
            authorities::sort(&request.host(), &mut harvested, &known)
                .map_err(|error| error.to_string())?
        } else {
            Vec::new()
        };
        // The batch is what goes to the standard output, for a program to read.
        report(&harvested, &mut std::io::stderr().lock()).map_err(|error| error.to_string())?;
        if harvested.brought == 0 {
            return Ok(None);
        }
        if self.authorities {
            return execute(&self.owner, authority_set(request.host(), files)).map(Some);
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
    if harvested.unchanged > 0 {
        writeln!(out, "{} the same as here", harvested.unchanged)?;
    }
    for changed in &harvested.changed {
        writeln!(
            out,
            "{}: changed there to \"{}\"; it stays here as it is",
            changed.numbered.identifier.escape_debug(),
            changed.heading.escape_debug(),
        )?;
    }
    for (identifier, reason) in &harvested.left_out {
        let reason = match reason {
            LeftOut::Deleted => "deleted in the repository",
            LeftOut::Unknown => "not MARC or Dublin Core, or larger than a record can be",
            LeftOut::NoTitle => "no title",
            LeftOut::NotText => "not text in UTF-8",
            LeftOut::NotAuthority => "not a MARC21 authority that can enter",
            LeftOut::SameNumber => "another record of this harvest has its number",
            LeftOut::Unresolved => "leads to an authority that neither came nor is here",
        };
        writeln!(out, "{}: {reason}", identifier.escape_debug())?;
    }
    if harvested.brought == 0 {
        writeln!(out, "Nothing to import.")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use elzevir_app::import::harvest::{ChangedThere, Numbered};

    use super::*;

    #[test]
    fn what_stays_out_is_named_with_its_reason() {
        let harvested = Harvested {
            pages: 1,
            unchanged: 2,
            left_out: vec![("oai:nomes:3".to_owned(), LeftOut::Unresolved)],
            changed: vec![ChangedThere {
                numbered: Numbered {
                    identifier: "oai:nomes:4".to_owned(),
                    number: "4".to_owned(),
                    agency: "nomes".to_owned(),
                },
                heading: "Lima, Ana Maria".to_owned(),
                said: String::new(),
            }],
            ..Harvested::default()
        };
        let mut out = Vec::new();
        report(&harvested, &mut out).unwrap();
        let said = String::from_utf8(out).unwrap();
        for line in [
            "2 the same as here",
            "oai:nomes:4: changed there to \"Lima, Ana Maria\"; it stays here as it is",
            "oai:nomes:3: leads to an authority that neither came nor is here",
            "Nothing to import.",
        ] {
            assert!(said.lines().any(|one| one == line), "{line}: {said}");
        }
    }
}
