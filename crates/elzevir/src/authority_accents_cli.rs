// SPDX-License-Identifier: GPL-3.0-or-later
//! `join-authorities`: joins the authorities written twice because their accents came in two
//! forms (docs/specs/catalog/authority-merge.md, items 65 to 69).

use std::path::PathBuf;

use elzevir_app::authorities::AuthorityReader as _;
use elzevir_app::authority_accents::{AccentPair, AccentPlan, plan};
use elzevir_app::authority_merge::AuthorityMerge;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_store::ElzevirStore;

use crate::server_config::{ServeArgs, Settings};

/// Arguments of `join-authorities`.
#[derive(clap::Args)]
pub(crate) struct JoinAuthoritiesArgs {
    /// Configuration file of the institution.
    #[arg(long, required_unless_present = "data_dir")]
    config: Option<PathBuf>,
    /// Institution data directory.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Makes a backup and joins what the list shows; without it nothing is written.
    #[arg(long)]
    confirm: bool,
}

/// Shows what there is to join and, when confirmed, makes a backup and joins it.
pub(crate) fn run(args: JoinAuthoritiesArgs) -> Result<(), String> {
    let settings = ServeArgs::for_status(args.config, args.data_dir)
        .resolve()
        .map_err(|error| error.to_string())?;
    crate::as_owner::work(&settings.data_dir)?;
    let found = read(&open(&settings)?.store)?;
    print!("{}", listing(&found));
    if found.joins.is_empty() {
        return Ok(());
    }
    if !args.confirm {
        println!("nothing was written; add --confirm to make a backup and join them");
        return Ok(());
    }
    let (_, backup) = crate::backup_cli::of_stopped(&settings)?;
    println!("backup: {}", backup.display());
    let data = open(&settings)?;
    let mut joined = 0_usize;
    for pair in read(&data.store)?.joins {
        match join(&data.store, &pair)? {
            None => joined += 1,
            Some(why) => println!("  not joined, {why}: {}", line(&pair)),
        }
    }
    println!("joined: {joined}; each can be undone in the History of the one that stayed");
    Ok(())
}

fn open(settings: &Settings) -> Result<crate::DataDir, String> {
    let loaded = crate::config::load(&settings.data_dir)?;
    crate::open_store_with(&settings.data_dir, loaded.choices())
}

fn read(store: &ElzevirStore) -> Result<AccentPlan, String> {
    let input = store.duplicate_input().map_err(|error| error.to_string())?;
    Ok(plan(&input))
}

/// Joins one pair, or says why the library must look at it first.
fn join(store: &ElzevirStore, pair: &AccentPair) -> Result<Option<&'static str>, String> {
    let (Some(merged), Some(from_version), Some(into_version)) = (
        pair.merged(),
        version(store, pair.from.authority)?,
        version(store, pair.into.authority)?,
    ) else {
        return Ok(Some("it changed meanwhile"));
    };
    // The catalog can merge them, and shows what becomes of the two records before it does.
    let records = store.two_records(merged).map_err(|e| e.to_string())?;
    if records.is_some() {
        return Ok(Some("both have an authority record"));
    }
    let merge = CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
        pair: merged,
        from_version,
        into_version,
    }));
    let answer = store
        .submit(WriteCommand::Catalog(merge))
        .map_err(|error| error.to_string())?
        .wait();
    match answer {
        Ok(_) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn version(store: &ElzevirStore, authority: LinkedAuthority) -> Result<Option<i64>, String> {
    match authority {
        LinkedAuthority::Agent(id) => store.agent(id).map(|found| found.map(|a| a.version)),
        LinkedAuthority::Subject(id) => store.subject(id).map(|found| found.map(|s| s.version)),
    }
    .map_err(|error| error.to_string())
}

fn line(pair: &AccentPair) -> String {
    let class = match pair.into.authority {
        LinkedAuthority::Agent(_) => "name",
        LinkedAuthority::Subject(_) => "subject",
    };
    format!(
        "{class} \"{}\": works to move {}, works of the one that stays {}",
        pair.into.heading, pair.from.works, pair.into.works
    )
}

/// The list: the two headings of a pair look the same, so each line has one of them.
fn listing(found: &AccentPlan) -> String {
    use std::fmt::Write as _;
    let mut text = format!("written twice, to join: {}\n", found.joins.len());
    // Writing to a String cannot fail.
    for pair in &found.joins {
        writeln!(text, "  {}", line(pair)).unwrap_or_default();
    }
    if !found.to_review.is_empty() {
        let count = found.to_review.len();
        writeln!(
            text,
            "with another vocabulary or identifier, to look at in Authorities, Duplicates: {count}"
        )
        .unwrap_or_default();
        for pair in &found.to_review {
            writeln!(text, "  {}", line(pair)).unwrap_or_default();
        }
    }
    text
}
