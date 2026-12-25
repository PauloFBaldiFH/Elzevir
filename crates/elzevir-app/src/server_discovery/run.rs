// SPDX-License-Identifier: GPL-3.0-or-later
//! A discovery started from the screen (docs/specs/catalog/copy-cataloging.md, items 41 to
//! 41e): the directories are read page by page and then each server is tested, one at a
//! time. Every step is kept when it ends, so a pause or a restart loses at most one.

use std::collections::BTreeMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::{Candidate, ServerDirectory, Verdict, check, directory_pages, gather, server_key};
use crate::server_test::ServerTester;
use crate::source_servers::{ServerEntry, ServerError};

/// Most countries a discovery is limited to.
pub const MAX_COUNTRIES: usize = 20;
/// The time between two requests, whether to one server or to two.
pub const PAUSE: Duration = Duration::from_secs(3);

/// Where a discovery is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    /// It goes on while Elzevir runs.
    Running,
    /// Somebody stopped it for now.
    Paused,
    /// Every page was read and every server tested.
    Finished,
}

impl RunState {
    /// Every state, with its stable name.
    const NAMES: [(Self, &'static str); 3] = [
        (Self::Running, "running"),
        (Self::Paused, "paused"),
        (Self::Finished, "finished"),
    ];

    /// Its stable name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        name_of(&Self::NAMES, self)
    }

    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        value_of(&Self::NAMES, name)
    }
}

/// What a tested server is for the library, in the few kinds a screen shows (item 39).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// It can enter the list.
    Usable,
    /// It needs a password.
    NeedsPassword,
    /// It answers at another address.
    Moved,
    /// It answers, and is not accepted.
    Useless,
    /// It did not answer, or not in a way that can be used.
    Failed,
}

impl Outcome {
    /// Every outcome, with its stable name.
    const NAMES: [(Self, &'static str); 5] = [
        (Self::Usable, "usable"),
        (Self::NeedsPassword, "password"),
        (Self::Moved, "moved"),
        (Self::Useless, "useless"),
        (Self::Failed, "failed"),
    ];

    /// The outcomes other than a server that can be used.
    pub const LEFT_OUT: [Self; 4] = [
        Self::NeedsPassword,
        Self::Moved,
        Self::Useless,
        Self::Failed,
    ];

    /// The one of `verdict`.
    #[must_use]
    pub const fn of(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::Ready | Verdict::Reserved(_) => Self::Usable,
            Verdict::NeedsPassword(_) => Self::NeedsPassword,
            Verdict::Moved(_) => Self::Moved,
            Verdict::Useless(_) => Self::Useless,
            Verdict::Failed(..) => Self::Failed,
        }
    }

    /// Its stable name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        name_of(&Self::NAMES, self)
    }

    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        value_of(&Self::NAMES, name)
    }
}

fn name_of<T: Copy + PartialEq>(names: &[(T, &'static str)], value: T) -> &'static str {
    let found = names.iter().find(|(known, _)| *known == value);
    found.map_or("", |(_, name)| name)
}

fn value_of<T: Copy>(names: &[(T, &'static str)], name: &str) -> Option<T> {
    let found = names.iter().find(|(_, known)| *known == name);
    found.map(|(value, _)| *value)
}

/// How far the last discovery went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Where it is.
    pub state: RunState,
    /// When it started.
    pub started: Timestamp,
    /// The countries it is limited to, in capital letters; none means every server.
    pub countries: Vec<String>,
    /// How many pages of directories were read or tried.
    pub pages: usize,
    /// How many of them could not be read.
    pub pages_failed: usize,
    /// How many servers were found.
    pub servers: usize,
    /// How many were tested, by outcome.
    pub tested: BTreeMap<Outcome, usize>,
}

impl Progress {
    /// How many pages there are to read.
    #[must_use]
    pub fn all_pages() -> usize {
        directory_pages().len()
    }

    /// How many servers were tested.
    #[must_use]
    pub fn all_tested(&self) -> usize {
        self.tested.values().sum()
    }
}

/// A server a discovery found and tested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovered {
    /// The server.
    pub entry: ServerEntry,
    /// How many libraries it was published for.
    pub libraries: usize,
    /// Where it was published.
    pub place: String,
    /// What the test said.
    pub verdict: Verdict,
    /// The day of the test.
    pub checked: Date,
}

/// What a discovery does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextStep {
    /// Read this page of [`directory_pages`].
    Page(usize),
    /// Test this server.
    Server(Box<ServerEntry>),
    /// Nothing is left.
    Finish,
}

/// A change to the discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiscoveryCommand {
    /// Starts one, in place of the last and of what it found.
    Start {
        /// The countries it is limited to; none for every server.
        countries: Vec<String>,
    },
    /// Stops it for now.
    Pause,
    /// Goes on from where it stopped.
    Resume,
    /// A page was read, or could not be. Only the installation sends it, as the two below.
    PageRead {
        /// Which page.
        page: usize,
        /// The servers found in it; `None` when it could not be read.
        found: Option<Vec<Candidate>>,
    },
    /// A server was tested.
    Tested {
        /// Its [`server_key`].
        key: String,
        /// What the test said.
        verdict: Verdict,
        /// The day.
        day: Date,
    },
    /// Every page was read and every server tested.
    Finished,
}

impl DiscoveryCommand {
    /// Whether it is a step of the discovery, which no person sends.
    #[must_use]
    pub const fn is_step(&self) -> bool {
        matches!(
            self,
            Self::PageRead { .. } | Self::Tested { .. } | Self::Finished
        )
    }

    /// Stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Start { .. } => "sources.start_discovery",
            Self::Pause => "sources.pause_discovery",
            Self::Resume => "sources.resume_discovery",
            Self::PageRead { .. } => "sources.discovery_page",
            Self::Tested { .. } => "sources.discovery_test",
            Self::Finished => "sources.finish_discovery",
        }
    }
}

/// Port: the last discovery, as it is kept.
pub trait Discoveries: Send + Sync {
    /// How far it went; `None` when there was none.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn progress(&self) -> Result<Option<Progress>, ServerError>;

    /// What it does next; `None` while none is running.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn next_step(&self) -> Result<Option<NextStep>, ServerError>;

    /// The servers tested with this outcome, by country and then by name.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn discovered(&self, outcome: Outcome) -> Result<Vec<Discovered>, ServerError>;
}

/// The countries of `text`, two letters each, parted by commas or spaces, or the first part
/// that is not one. Nothing means every country.
///
/// # Errors
///
/// The part that is no country, or the text when it has more than [`MAX_COUNTRIES`].
pub fn read_countries(text: &str) -> Result<Vec<String>, String> {
    let mut countries: Vec<String> = Vec::new();
    for part in text.split([',', ';', ' ']).filter(|part| !part.is_empty()) {
        if part.len() != 2 || !part.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(part.to_owned());
        }
        let country = part.to_ascii_uppercase();
        if !countries.contains(&country) {
            countries.push(country);
        }
    }
    if countries.len() > MAX_COUNTRIES {
        return Err(text.to_owned());
    }
    Ok(countries)
}

/// Does `step` and says what to keep of it. `known` are the servers already in the list,
/// which are not tested again, and `rest` is called between two requests.
pub fn take_step(
    step: &NextStep,
    (directory, tester): (&dyn ServerDirectory, &dyn ServerTester),
    (known, countries): (&[ServerEntry], &[String]),
    day: Date,
    rest: impl FnMut(),
) -> DiscoveryCommand {
    match step {
        NextStep::Page(page) => {
            let address = directory_pages().into_iter().nth(*page);
            let published = address.and_then(|address| directory.published_at(&address).ok());
            let wanted = |entry: &ServerEntry| {
                countries.is_empty()
                    || entry
                        .country
                        .as_ref()
                        .is_some_and(|country| countries.contains(country))
            };
            DiscoveryCommand::PageRead {
                page: *page,
                found: published.map(|published| {
                    let mut found = gather(published, known);
                    found.retain(|one| wanted(&one.entry));
                    found
                }),
            }
        }
        NextStep::Server(entry) => DiscoveryCommand::Tested {
            key: server_key(entry),
            verdict: check(tester, entry, rest),
            day,
        },
        NextStep::Finish => DiscoveryCommand::Finished,
    }
}

#[cfg(test)]
mod tests {
    use super::super::directory::z3950;
    use super::super::{PageProblem, Published};
    use super::*;
    use crate::server_test::{ServerTest, TestEnd};
    use crate::source_servers::ServerPassword;

    #[test]
    fn countries_are_two_letters_each() {
        assert_eq!(read_countries(" br, PT;br ").unwrap(), ["BR", "PT"]);
        assert_eq!(read_countries("").unwrap(), [""; 0]);
        assert_eq!(read_countries("BR, Brasil"), Err("Brasil".to_owned()));
    }

    struct Outside;

    impl ServerDirectory for Outside {
        fn published_at(&self, address: &str) -> Result<Vec<Published>, PageProblem> {
            if !address.ends_with("/b") {
                return Err(PageProblem::NoResponse);
            }
            Ok([
                "a.example.br",
                "b.example.pt",
                "c.example.org",
                "d.example.br",
            ]
            .map(|host| Published {
                entry: z3950(host, host, 210, "x").unwrap(),
                place: address.to_owned(),
            })
            .into())
        }
    }

    impl ServerTester for Outside {
        fn test(&self, _: &ServerEntry, _: &str, _: Option<&ServerPassword>) -> ServerTest {
            ServerTest {
                steps: Vec::new(),
                end: TestEnd::NothingFound,
                moved_to: None,
            }
        }
    }

    /// Items 41a and 41c.
    #[test]
    fn a_step_brings_only_new_servers_of_the_countries_asked_for() {
        let known = [z3950("Ours", "d.example.br", 210, "x").unwrap()];
        let day = jiff::civil::date(2026, 12, 23);
        let take = |step: &NextStep, countries: &[String]| {
            take_step(step, (&Outside, &Outside), (&known, countries), day, || {})
        };
        let hosts = |command| match command {
            DiscoveryCommand::PageRead { page: 0, found } => found.map(|found: Vec<Candidate>| {
                let names = found.into_iter().map(|one| one.entry.name);
                names.collect::<Vec<_>>().join(" ")
            }),
            other => panic!("{other:?}"),
        };
        let all = hosts(take(&NextStep::Page(0), &[]));
        assert_eq!(
            all.as_deref(),
            Some("a.example.br b.example.pt c.example.org")
        );
        let some = hosts(take(&NextStep::Page(0), &["BR".to_owned()]));
        assert_eq!(some.as_deref(), Some("a.example.br"));
        let unread = DiscoveryCommand::PageRead {
            page: 1,
            found: None,
        };
        assert_eq!(take(&NextStep::Page(1), &[]), unread);

        let server = z3950("A", "a.example.br", 210, "x").unwrap();
        let tested = take(&NextStep::Server(Box::new(server.clone())), &[]);
        let DiscoveryCommand::Tested { key, verdict, .. } = tested else {
            panic!("{tested:?}");
        };
        assert_eq!(key, server_key(&server));
        assert_eq!(Outcome::of(&verdict), Outcome::Useless);
        assert_eq!(take(&NextStep::Finish, &[]), DiscoveryCommand::Finished);
    }
}
