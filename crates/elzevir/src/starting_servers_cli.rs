// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir starting-servers`: the development command that writes the starting list of
//! servers (docs/specs/catalog/copy-cataloging.md, item 40). It opens no database.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use clap::{Args, Subcommand};
use elzevir_app::server_discovery::{
    Asked, Evidence, MOST_MISSED, Published, Refreshed, ServerDirectory, StartingList, Verdict,
    check, directory_pages, gather, read_starting_list, refresh, server_key, starting_list,
    write_starting_list,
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
    /// Asks the servers of the starting list and some candidates, and writes the list as it
    /// comes out: the round of each month.
    Refresh {
        /// The starting list, which is written again.
        list: PathBuf,
        /// A file written by `collect`: the servers that may enter.
        #[arg(long)]
        candidates: Option<PathBuf>,
        /// The part of the candidates to ask this time, as 2/6.
        #[arg(long, default_value = "1/1")]
        part: Part,
        /// The day of the round, as 2026-12-23.
        #[arg(long)]
        day: jiff::civil::Date,
        /// Where to write what changed, in Markdown.
        #[arg(long)]
        report: PathBuf,
    },
}

/// One part of a list, as "2/6": the second of six.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Part {
    nth: usize,
    of: usize,
}

impl Part {
    fn holds(self, at: usize) -> bool {
        at.checked_rem(self.of) == self.nth.checked_sub(1)
    }
}

impl FromStr for Part {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        text.split_once('/')
            .and_then(|(nth, of)| Some((nth.parse().ok()?, of.parse().ok()?)))
            .filter(|(nth, of)| (1..=*of).contains(nth))
            .map(|(nth, of)| Self { nth, of })
            .ok_or_else(|| format!("{text}: a part is written as 2/6"))
    }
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
        Action::Refresh {
            list,
            candidates,
            part,
            day,
            report,
        } => {
            let known = read(&list)?;
            let candidates = match candidates {
                Some(file) => read(&file)?,
                None => Vec::new(),
            };
            let candidates = this_time(candidates, &known, part);
            let new = refresh(day, ask(known)?, ask(candidates)?).map_err(|why| why.to_string())?;
            write(&list, &new.servers)?;
            std::fs::write(&report, reported(&new))
                .map_err(|error| format!("{}: {error}", report.display()))
        }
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
            let evidence = Evidence {
                published,
                checked: None,
                added: None,
                missed: Vec::new(),
            };
            Some((one.entry, evidence))
        })
        .collect();
    write(output, &servers)
}

/// The candidates of `part` that the list does not have.
fn this_time(candidates: Vec<Known>, list: &[Known], part: Part) -> Vec<Known> {
    let known: BTreeSet<String> = list.iter().map(|(entry, _)| server_key(entry)).collect();
    candidates
        .into_iter()
        .enumerate()
        .filter(|(at, (entry, _))| part.holds(*at) && !known.contains(&server_key(entry)))
        .map(|(_, one)| one)
        .collect()
}

/// Asks each of `servers`, one at a time.
fn ask(servers: Vec<Known>) -> Result<Vec<Asked>, String> {
    // The passwords of a library have no part here.
    let nowhere = tempfile::tempdir().map_err(|error| error.to_string())?;
    let tester = Tester::new(nowhere.path())?;
    let asked = servers.into_iter().map(|(entry, evidence)| {
        let verdict = check(&tester, &entry, || std::thread::sleep(PAUSE));
        println!("{}: {verdict:?}", entry.name);
        std::thread::sleep(PAUSE);
        Asked {
            entry,
            evidence,
            verdict,
        }
    });
    Ok(asked.collect())
}

fn check_all(candidates: &Path, output: &Path, day: jiff::civil::Date) -> Result<(), String> {
    let new = refresh(day, Vec::new(), ask(read(candidates)?)?).map_err(|why| why.to_string())?;
    println!("{} servers", new.servers.len());
    write(output, &new.servers)
}

/// What a round changed, for whoever reviews it.
fn reported(new: &Refreshed) -> String {
    let mut lines = vec![format!(
        "{} servers in the list: {} entered, {} left, {} did not answer and stay for now.",
        new.servers.len(),
        new.entered.len(),
        new.left.len(),
        new.missed.len(),
    )];
    let mut part = |title: &str, names: Vec<String>| {
        if !names.is_empty() {
            lines.push(format!("\n## {title}\n"));
            lines.extend(names.into_iter().map(|name| format!("- {name}")));
        }
    };
    let with_reason = |servers: &[Asked]| -> Vec<String> {
        // A refusal has the words of the server, which stay inside the code marks.
        let why = |verdict: &Verdict| format!("{verdict:?}").replace('`', "'");
        let one = |one: &Asked| format!("{}: `{}`", one.entry.name, why(&one.verdict));
        servers.iter().map(one).collect()
    };
    part("Entered", new.entered.clone());
    let left = format!("Left, after {MOST_MISSED} months without an answer");
    part(&left, with_reason(&new.left));
    part("Did not answer this time", with_reason(&new.missed));
    lines.push(String::new());
    lines.join("\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 40d.
    #[test]
    fn the_parts_ask_each_candidate_once_and_none_of_the_list() {
        let all: Vec<Known> = entries(starting_list().unwrap()).take(20).collect();
        let list = &all[..5];
        let mut asked = Vec::new();
        for part in ["1/3", "2/3", "3/3"] {
            asked.extend(this_time(all.clone(), list, part.parse().unwrap()));
        }
        let keys = |servers: &[Known]| -> BTreeSet<String> {
            servers.iter().map(|(entry, _)| server_key(entry)).collect()
        };
        assert_eq!(asked.len(), 15);
        assert_eq!(keys(&asked), keys(&all[5..]));
        for wrong in ["0/3", "4/3", "1", "1/0", "a/b"] {
            assert!(wrong.parse::<Part>().is_err(), "{wrong}");
        }
    }
}
