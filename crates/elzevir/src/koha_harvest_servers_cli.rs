// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories to harvest of `switch-from-koha`
//! (docs/specs/catalog/oai-harvesting.md, items 21 to 21c).

use std::fmt::Write as _;

use elzevir_app::harvest_sources::{
    HarvestSourceCommand, HarvestSourceError, HarvestSourceFields, HarvestSourceRefusal,
    HarvestSources as _, Holds, MAX_SOURCE_NAME,
};
use elzevir_app::koha_migration::{HarvestServersRead, KohaPlan};
use elzevir_store::ElzevirStore;

/// What the step did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct HarvestServersDone {
    /// How many entered.
    brought: usize,
    /// The ones with the name of another, and the name each has now.
    renamed: Vec<(String, String)>,
    /// The ones the list already had.
    listed: Vec<String>,
    /// The ones Elzevir refuses, and why.
    refused: Vec<(String, HarvestSourceRefusal)>,
}

/// What two repositories that are the same one have equal.
fn asked(fields: &HarvestSourceFields) -> (&str, &str, Option<&str>, Holds) {
    (
        &fields.address,
        &fields.format,
        fields.set.as_deref(),
        fields.holds,
    )
}

/// The repositories, after those the list already has.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<HarvestServersDone, String> {
    let mut done = HarvestServersDone::default();
    if plan.harvest_servers.sources.is_empty() {
        return Ok(done);
    }
    let kept = store.harvest_sources().map_err(|e| e.to_string())?;
    for fields in &plan.harvest_servers.sources {
        let name = fields.name.clone();
        if kept.iter().any(|kept| asked(&kept.fields) == asked(fields)) {
            done.listed.push(name);
            continue;
        }
        match add(store, fields)? {
            Ok(entered) => {
                done.brought += 1;
                if entered != name {
                    done.renamed.push((name, entered));
                }
            }
            Err(refusal) => done.refused.push((name, refusal)),
        }
    }
    Ok(done)
}

/// Adds one, with a number after its name while another has the same: the name it got.
fn add(
    store: &ElzevirStore,
    fields: &HarvestSourceFields,
) -> Result<Result<String, HarvestSourceRefusal>, String> {
    let mut named = fields.clone();
    let mut count = 1_usize;
    loop {
        match store.change_harvest(None, HarvestSourceCommand::Add(named.clone())) {
            Ok(_) => return Ok(Ok(named.name)),
            // The list has a limit, so the numbers end.
            Err(HarvestSourceError::Refused(HarvestSourceRefusal::NameTaken)) => {
                count += 1;
                let number = format!(" ({count})");
                let room = MAX_SOURCE_NAME.saturating_sub(number.chars().count());
                let base: String = fields.name.chars().take(room).collect();
                named.name = format!("{}{number}", base.trim_end());
            }
            Err(HarvestSourceError::Refused(refusal)) => return Ok(Err(refusal)),
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// The report: counts, and the names of the repositories that need attention, which are the
/// library's settings.
pub(crate) fn report(read: &HarvestServersRead, done: &HarvestServersDone) -> String {
    let mut text = format!(
        "repositories to harvest (OAI-PMH): {} brought, all of them paused\n",
        done.brought
    );
    // Writing to a String cannot fail.
    let mut say = |line: std::fmt::Arguments<'_>| writeln!(text, "{line}").unwrap_or_default();
    if done.brought > 0 {
        say(format_args!(
            "look at each under Catalog > Import records > repositories, and turn it on: the first \
             harvest asks for everything, so choose the rule of the ISBN or ISSN in its batch, or \
             what came in Koha may enter twice"
        ));
    }
    if !read.transformed.is_empty() {
        say(format_args!(
            "repositories that had an XSLT over their records, which has no equivalent: Dublin Core \
             is converted here, so check a record of each: {}",
            read.transformed.join("; ")
        ));
    }
    for (name, new) in &done.renamed {
        say(format_args!(
            "repository with the name of another, now \"{new}\": {name}"
        ));
    }
    if !done.listed.is_empty() {
        say(format_args!(
            "repositories not brought again, already in the list: {}",
            done.listed.join("; ")
        ));
    }
    let authorities: Vec<&str> = read
        .sources
        .iter()
        .filter(|source| source.holds == Holds::Authorities)
        .map(|source| source.name.as_str())
        .collect();
    if !authorities.is_empty() {
        say(format_args!(
            "repositories of authorities: Koha does not say which of its authorities came from \
             them, so what the first harvest brings enters beside the ones already here; look at \
             the likely duplicate authorities afterwards: {}",
            authorities.join("; ")
        ));
    }
    for (name, why) in read.left.iter().chain(&done.refused) {
        say(format_args!("repository left out because {why}: {name}"));
    }
    if read.report_left {
        say(format_args!(
            "the address of the report of the harvests is not one e-mail address, so it did not \
             come: write it on the page of each repository"
        ));
    }
    text
}
