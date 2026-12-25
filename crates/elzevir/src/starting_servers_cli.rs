// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir starting-servers`: the development command that writes the starting list of
//! servers (docs/specs/catalog/copy-cataloging.md, item 40). It opens no database.

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Args, Subcommand};
use elzevir_app::server_discovery::{
    Evidence, Published, ServerDirectory, StartingList, check, directory_pages, gather,
    read_starting_list, starting_list, write_starting_list,
};
use elzevir_app::source_servers::ServerEntry;
use elzevir_sources::WebDirectories;

use crate::draft_search::{HttpTransport, Tester};

/// The time between two requests, whether to one server or to two.
const PAUSE: Duration = Duration::from_secs(3);

/// A server with what is known of it.
type Known = (ServerEntry, Evidence);

/// `elzevir starting-servers`.
#[derive(Debug, Args)]
pub(crate) struct StartingServersArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Writes the servers that directories and lists publish and the starting list lacks.
    /// It asks none of them.
    Collect {
        /// The file to write.
        #[arg(long)]
        output: PathBuf,
        /// Files of servers as this command writes them, besides the directories.
        lists: Vec<PathBuf>,
        /// Read only the lists.
        #[arg(long)]
        offline: bool,
    },
    /// Asks each server of a file up to three searches, slowly, and writes the ones that
    /// work.
    Check {
        /// A file written by `collect`, or the starting list itself.
        candidates: PathBuf,
        /// The file to write.
        #[arg(long)]
        output: PathBuf,
        /// The day to write beside each server, as 2026-12-23.
        #[arg(long)]
        day: jiff::civil::Date,
    },
}

/// Runs the command.
pub(crate) fn run(args: StartingServersArgs) -> Result<(), String> {
    match args.action {
        Action::Collect {
            output,
            lists,
            offline,
        } => collect(&output, &lists, offline),
        Action::Check {
            candidates,
            output,
            day,
        } => check_all(&candidates, &output, day),
    }
}

fn collect(output: &Path, lists: &[PathBuf], offline: bool) -> Result<(), String> {
    let mut published = Vec::new();
    for list in lists {
        let named = |(entry, evidence): Known| Published {
            entry,
            place: evidence.published,
        };
        published.extend(read(list)?.into_iter().map(named));
    }
    if !offline {
        let web = WebDirectories::new(HttpTransport::new()?);
        for page in directory_pages() {
            match web.published_at(&page) {
                Ok(found) => {
                    println!("{page}: {}", found.len());
                    published.extend(found);
                }
                Err(why) => println!("{page}: {why:?}"),
            }
            std::thread::sleep(PAUSE);
        }
    }
    let known: Vec<ServerEntry> = entries(starting_list().map_err(|why| why.to_string())?)
        .map(|(entry, _)| entry)
        .collect();
    let found = gather(published, &known);
    println!("{} servers", found.len());
    let servers: Vec<Known> = found
        .into_iter()
        .filter_map(|one| {
            let published = one.places.into_iter().next()?;
            let checked = None;
            Some((one.entry, Evidence { published, checked }))
        })
        .collect();
    write(output, &servers)
}

fn check_all(candidates: &Path, output: &Path, day: jiff::civil::Date) -> Result<(), String> {
    // The passwords of a library have no part here.
    let nowhere = tempfile::tempdir().map_err(|error| error.to_string())?;
    let tester = Tester::new(nowhere.path())?;
    let mut usable: Vec<Known> = Vec::new();
    for (entry, evidence) in read(candidates)? {
        let verdict = check(&tester, &entry, || std::thread::sleep(PAUSE));
        println!("{}: {verdict:?}", entry.name);
        std::thread::sleep(PAUSE);
        if verdict.is_usable() {
            let name = entry.free_name(|name| usable.iter().any(|(one, _)| one.name == name));
            let evidence = Evidence {
                checked: Some(day),
                ..evidence
            };
            usable.push((ServerEntry { name, ..entry }, evidence));
        }
    }
    println!("{} servers", usable.len());
    write(output, &usable)
}

/// The servers of a file this command wrote.
fn read(list: &Path) -> Result<Vec<Known>, String> {
    let named = |why: String| format!("{}: {why}", list.display());
    let text = std::fs::read_to_string(list).map_err(|error| named(error.to_string()))?;
    let list = read_starting_list(&text).map_err(|why| named(why.to_string()))?;
    Ok(entries(list).collect())
}

fn entries(list: StartingList) -> impl Iterator<Item = Known> {
    let lines = list.read.lines.into_iter().zip(list.evidence);
    lines.filter_map(|(line, evidence)| Some((line.entry.ok()?, evidence)))
}

fn write(output: &Path, servers: &[Known]) -> Result<(), String> {
    std::fs::write(output, write_starting_list(servers))
        .map_err(|error| format!("{}: {error}", output.display()))
}
