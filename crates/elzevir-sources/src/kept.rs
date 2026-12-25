// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages the servers sent lately, so that the same search asks nobody twice
//! (docs/specs/catalog/copy-cataloging.md, items 16 to 16b). They stay in memory, without
//! who searched.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use elzevir_app::drafts::{DraftField, FoundRecord, ReceivedRecord};
use elzevir_marc::{Field, Record};
use jiff::{SignedDuration, Timestamp};

use crate::manner::Manner;
use crate::{Credentials, DraftServer, Page};

/// How long a page with records is kept.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(24);
/// How long it is kept that a server has nothing.
const NOTHING_KEPT_FOR: SignedDuration = SignedDuration::from_hours(1);
/// Most pages kept; the oldest goes first.
const MOST_PAGES: usize = 1000;
/// Most bytes of records kept, about; the oldest goes first.
const MOST_BYTES: usize = 32 * 1024 * 1024;

/// What the servers answered lately, shared by the searches of a library.
#[derive(Default)]
pub struct KeptAnswers {
    pages: Mutex<Pages>,
    /// The servers that do not understand the usual search.
    learned: Mutex<Vec<Learned>>,
}

#[derive(Default)]
struct Pages {
    /// The oldest first.
    kept: VecDeque<Kept>,
    bytes: usize,
}

/// How a server was found to understand a search.
struct Learned {
    server: DraftServer,
    manner: Manner,
    at: Timestamp,
}

struct Kept {
    asked: Question,
    at: Timestamp,
    page: Page,
    bytes: usize,
}

/// What makes two searches the same: the server with its settings, what was searched, and
/// the page.
#[derive(PartialEq, Eq)]
pub(crate) struct Question {
    /// Without its login, which this memory has no need to hold.
    server: DraftServer,
    fields: Vec<(DraftField, String)>,
    page: u32,
}

impl Question {
    pub(crate) fn new(server: &DraftServer, fields: &[(DraftField, &str)], page: u32) -> Self {
        Self {
            server: without_login(server),
            fields: fields
                .iter()
                .map(|(field, value)| (*field, (*value).to_owned()))
                .collect(),
            page,
        }
    }
}

/// `server` and its settings, without what this memory has no need to hold.
fn without_login(server: &DraftServer) -> DraftServer {
    let mut server = server.clone();
    match &mut server {
        DraftServer::Sru(server) => server.credentials = Credentials::default(),
        DraftServer::Z3950(server) => server.credentials = Credentials::default(),
    }
    server
}

/// Whether what is from `at` still stands at `now`, `limit` later at most. A clock set back
/// makes it from the future, which is as unknown as an old one.
fn stands(at: Timestamp, now: Timestamp, limit: SignedDuration) -> bool {
    let age = now.duration_since(at);
    !age.is_negative() && age < limit
}

impl KeptAnswers {
    /// The way `server`, with the settings it has, was found to understand a search, for as
    /// long as an answer is kept (item 16f).
    pub(crate) fn manner(&self, server: &DraftServer, now: Timestamp) -> Option<Manner> {
        let server = without_login(server);
        self.learned()
            .iter()
            .find(|learned| learned.server == server && stands(learned.at, now, KEPT_FOR))
            .map(|learned| learned.manner.clone())
    }

    /// Keeps the way `server` understood a search at `now`.
    pub(crate) fn learn(&self, server: &DraftServer, manner: Manner, now: Timestamp) {
        let server = without_login(server);
        let mut learned = self.learned();
        learned.retain(|one| one.server != server && stands(one.at, now, KEPT_FOR));
        learned.push(Learned {
            server,
            manner,
            at: now,
        });
    }

    fn learned(&self) -> MutexGuard<'_, Vec<Learned>> {
        // A panic between two steps leaves at most one way less.
        self.learned.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page kept for `asked`, and when the server sent it, unless it is too old at `now`.
    pub(crate) fn page(&self, asked: &Question, now: Timestamp) -> Option<(Page, Timestamp)> {
        let pages = self.pages();
        let kept = pages.kept.iter().find(|kept| kept.asked == *asked)?;
        let limit = if kept.page.is_empty() {
            NOTHING_KEPT_FOR
        } else {
            KEPT_FOR
        };
        stands(kept.at, now, limit).then(|| (kept.page.clone(), kept.at))
    }

    /// Keeps `page`, sent at `now`, in place of the one of the same question. A page the
    /// server did not send whole is not kept: asked again, it may come.
    pub(crate) fn keep(&self, asked: Question, page: &Page, now: Timestamp) {
        let mut pages = self.pages();
        if let Some(place) = pages.kept.iter().position(|kept| kept.asked == asked)
            && let Some(old) = pages.kept.remove(place)
        {
            pages.bytes = pages.bytes.saturating_sub(old.bytes);
        }
        let bytes = page.records.iter().map(size).sum();
        if page.missing() > 0 || bytes > MOST_BYTES {
            return;
        }
        pages.bytes = pages.bytes.saturating_add(bytes);
        pages.kept.push_back(Kept {
            asked,
            at: now,
            page: page.clone(),
            bytes,
        });
        while pages.kept.len() > MOST_PAGES || pages.bytes > MOST_BYTES {
            let Some(oldest) = pages.kept.pop_front() else {
                break;
            };
            pages.bytes = pages.bytes.saturating_sub(oldest.bytes);
        }
    }

    fn pages(&self) -> MutexGuard<'_, Pages> {
        // A panic between two steps leaves at most a wrong sum of bytes.
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// About how many bytes `received` takes.
fn size(received: &ReceivedRecord) -> usize {
    let original = received.original.as_ref().map_or(0, |one| one.bytes.len());
    match &received.record {
        FoundRecord::Marc(record) => size_of_record(record).saturating_add(original),
        // What was read of the document, and the document.
        FoundRecord::Bibframe(_) => original.saturating_mul(2),
    }
}

fn size_of_record(record: &Record) -> usize {
    let of = |field: &Field| {
        size_of::<Field>()
            + match field {
                Field::Control { value, .. } => value.len(),
                Field::Data { subfields, .. } => subfields
                    .iter()
                    .map(|subfield| size_of_val(subfield) + subfield.value.len())
                    .sum(),
            }
    };
    record.fields.iter().map(of).sum()
}

#[cfg(test)]
mod tests {
    use elzevir_app::source_servers::{
        ServerAccess, ServerEntry, ServerLogin, ServerPassword, ServerRecords, ServerState,
        SruAccess, SruVersion,
    };
    use elzevir_marc::Tag;

    use super::*;

    fn entry(name: &str) -> ServerEntry {
        ServerEntry {
            name: name.to_owned(),
            records: ServerRecords::Bibliographic,
            access: ServerAccess::Sru(SruAccess {
                url: "https://sru.example.org/cat".to_owned(),
                version: SruVersion::V1_2,
                record_schema: "marcxml".to_owned(),
                fields: std::collections::BTreeMap::new(),
            }),
            timeout_seconds: 10,
            country: None,
            state: ServerState::InUse,
            login: ServerLogin::default(),
            own_network: false,
        }
    }

    fn asked(entry: &ServerEntry, title: &str, page: u32) -> Question {
        let server = DraftServer::new(entry, None);
        Question::new(&server, &[(DraftField::Title, title)], page)
    }

    /// A page of `total` records, of which came one with `bytes` of text for each of `sent`.
    fn page(total: u64, sent: u32, bytes: usize) -> Page {
        let record = |number: u32| {
            let mut value = number.to_be_bytes().to_vec();
            value.resize(bytes, b'x');
            ReceivedRecord {
                record: FoundRecord::Marc(Record {
                    leader: *b"00000nam a2200000 a 4500",
                    fields: vec![Field::Control {
                        tag: Tag::new(*b"001"),
                        value,
                    }],
                }),
                original: None,
            }
        };
        let mut page = Page::new(1, total);
        page.add((0..sent).map(record).collect(), 0);
        page
    }

    #[test]
    fn a_page_is_kept_a_day_and_nothing_an_hour() {
        let kept = KeptAnswers::default();
        let sent: Timestamp = "2026-12-23T12:00:00Z".parse().unwrap();
        let after = |minutes| sent + SignedDuration::from_mins(minutes);
        let one = entry("One");
        kept.keep(asked(&one, "rio", 1), &page(1, 1, 10), sent);
        kept.keep(asked(&one, "mar", 1), &page(0, 0, 0), sent);
        for (title, minutes, expected) in [
            ("rio", 0, true),
            ("rio", 24 * 60 - 1, true),
            ("rio", 24 * 60, false),
            ("rio", -1, false),
            ("mar", 59, true),
            ("mar", 60, false),
        ] {
            let found = kept.page(&asked(&one, title, 1), after(minutes));
            assert_eq!(found.is_some(), expected, "{title} {minutes}");
            assert!(found.is_none_or(|(_, at)| at == sent));
        }
        // Obtained again, it starts over.
        kept.keep(asked(&one, "rio", 1), &page(1, 1, 10), after(60));
        let (_, at) = kept
            .page(&asked(&one, "rio", 1), after(25 * 60 - 1))
            .unwrap();
        assert_eq!(at, after(60));
        assert_eq!(kept.pages().kept.len(), 2);
    }

    #[test]
    fn only_the_same_search_of_the_same_server_finds_it() {
        let kept = KeptAnswers::default();
        let now = Timestamp::UNIX_EPOCH;
        let one = entry("One");
        kept.keep(asked(&one, "rio", 1), &page(1, 1, 10), now);
        assert!(kept.page(&asked(&one, "rio", 1), now).is_some());
        assert!(kept.page(&asked(&one, "Rio", 1), now).is_none());
        assert!(kept.page(&asked(&one, "rio", 2), now).is_none());
        assert!(kept.page(&asked(&entry("Two"), "rio", 1), now).is_none());
        let mut changed = entry("One");
        changed.timeout_seconds = 20;
        assert!(kept.page(&asked(&changed, "rio", 1), now).is_none());
        // The login is no part of what is kept.
        let mut known = entry("One");
        known.login.name = "library".to_owned();
        let password = ServerPassword::new("not a real one");
        let server = DraftServer::new(&known, password);
        let question = Question::new(&server, &[(DraftField::Title, "rio")], 1);
        assert!(kept.page(&question, now).is_some());
    }

    #[test]
    fn how_a_server_understands_is_known_a_day_and_until_it_changes() {
        let kept = KeptAnswers::default();
        let now = Timestamp::UNIX_EPOCH;
        let server = |entry: &ServerEntry| DraftServer::new(entry, None);
        let mut one = entry("One");
        let plain = Manner {
            plain: true,
            ..Manner::default()
        };
        assert_eq!(kept.manner(&server(&one), now), None);
        kept.learn(&server(&one), plain.clone(), now);
        let hours = |hours| now + SignedDuration::from_hours(hours);
        assert_eq!(kept.manner(&server(&one), hours(23)), Some(plain.clone()));
        assert_eq!(kept.manner(&server(&one), hours(24)), None);
        kept.learn(&server(&one), Manner::default(), hours(1));
        assert_eq!(kept.manner(&server(&one), now), None);
        assert_eq!(
            kept.manner(&server(&one), hours(24)),
            Some(Manner::default())
        );
        one.timeout_seconds = 20;
        assert_eq!(kept.manner(&server(&one), hours(2)), None);
    }

    #[test]
    fn a_page_that_did_not_come_whole_is_asked_again() {
        let kept = KeptAnswers::default();
        let now = Timestamp::UNIX_EPOCH;
        let one = entry("One");
        kept.keep(asked(&one, "rio", 1), &page(1, 1, 10), now);
        kept.keep(asked(&one, "rio", 1), &page(3, 1, 10), now);
        assert!(kept.page(&asked(&one, "rio", 1), now).is_none());
        assert_eq!(kept.pages().bytes, 0);
    }

    #[test]
    fn what_is_kept_has_a_limit_and_the_oldest_goes_first() {
        let kept = KeptAnswers::default();
        let now = Timestamp::UNIX_EPOCH;
        let one = entry("One");
        let title = |number: usize| format!("title {number}");
        for number in 0..=MOST_PAGES {
            kept.keep(asked(&one, &title(number), 1), &page(1, 1, 10), now);
        }
        assert!(kept.page(&asked(&one, &title(0), 1), now).is_none());
        assert!(kept.page(&asked(&one, &title(1), 1), now).is_some());

        let half = MOST_BYTES / 2;
        for name in ["a", "b"] {
            kept.keep(asked(&one, name, 1), &page(1, 1, half), now);
        }
        assert!(kept.page(&asked(&one, "a", 1), now).is_none());
        assert!(kept.page(&asked(&one, "b", 1), now).is_some());
        assert!(kept.pages().bytes <= MOST_BYTES);
        // One too large for the whole memory sends nothing away.
        kept.keep(asked(&one, "c", 1), &page(1, 1, MOST_BYTES + 1), now);
        assert!(kept.page(&asked(&one, "b", 1), now).is_some());
    }
}
