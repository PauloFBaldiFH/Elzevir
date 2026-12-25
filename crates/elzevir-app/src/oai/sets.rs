// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets a library offers for harvest (docs/specs/opac/oai-pmh.md, items 11 to 11h):
//! each is a search of the OPAC with a name, and the records it found stay written, so that
//! one that leaves is told as deleted from the set.
//!
//! Koha: `C4::OAI::Sets`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};

use elzevir_domain::catalog::InstanceId;
use serde::{Deserialize, Serialize};

use super::OaiUnavailable;
use super::response::{dc_element, escape};
use crate::oai::DcElement;
use crate::saved_searches::MAX_SEARCH_ADDRESS;
use crate::search::SearchError;
use crate::staff::StaffId;

/// The most sets a library keeps.
pub const MAX_SETS: usize = 200;
/// The longest `setSpec`, in characters, as in Koha.
pub const MAX_SPEC: usize = 80;
/// The longest name, in characters.
pub const MAX_SET_NAME: usize = 200;
/// The longest description, in characters.
pub const MAX_SET_DESCRIPTION: usize = 4_000;
/// How many records one command puts in or takes out of a set, so that no desk waits for a
/// large one.
const RECORDS_PER_COMMAND: usize = 2_000;

/// A set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OaiSetId(pub i64);

/// What the library says of a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OaiSetFields {
    /// Its `setSpec`: colons separate the levels of a hierarchy.
    pub spec: String,
    /// Its name.
    pub name: String,
    /// Its description; paragraphs are separated by an empty line. Empty for none.
    pub description: String,
    /// The search that decides what is in it, as the OPAC's address carries it (`q=…&f=…`).
    pub search: String,
}

/// A set as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaiSet {
    /// The set.
    pub id: OaiSetId,
    /// What the library says of it.
    pub fields: OaiSetFields,
    /// Its version.
    pub row_version: i64,
}

/// The records that entered and left one set since it was last read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OaiSetRefresh {
    /// The set.
    pub set: OaiSetId,
    /// The version whose search found them; another version leaves the set as it is.
    pub row_version: i64,
    /// The last change the index had when it was asked.
    pub cursor: i64,
    /// The records that entered.
    pub joined: Vec<InstanceId>,
    /// The records that left.
    pub left: Vec<InstanceId>,
}

/// A change of the sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OaiSetCommand {
    /// A new set, with nothing in it until it is read.
    Add(OaiSetFields),
    /// A set said another way.
    Change {
        /// The set.
        set: OaiSetId,
        /// The version the person read.
        row_version: i64,
        /// What the library says of it now.
        fields: OaiSetFields,
    },
    /// A set gone; its records stay in the repository.
    Delete {
        /// The set.
        set: OaiSetId,
        /// The version the person read.
        row_version: i64,
        /// The name the person read, for the History, which has no set to ask any more.
        name: String,
    },
    /// What the search of a set finds now. Only the server sends it.
    Refresh(OaiSetRefresh),
}

impl OaiSetCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "oai_sets.add",
            Self::Change { .. } => "oai_sets.change",
            Self::Delete { .. } => "oai_sets.delete",
            Self::Refresh(_) => "oai_sets.refresh",
        }
    }
}

/// Why a change of the sets was refused (item 11h).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OaiSetRefusal {
    /// The `setSpec` is not one the protocol takes, or is too long.
    #[error("`{0}` is not a setSpec")]
    BadSpec(String),
    /// Another set has this `setSpec`.
    #[error("another set has the setSpec `{0}`")]
    SpecTaken(String),
    /// The name is empty or too long.
    #[error("a set has a name of 1 to {MAX_SET_NAME} characters")]
    BadName,
    /// The description is too long.
    #[error("the description has {given} characters, more than {MAX_SET_DESCRIPTION}")]
    LongDescription {
        /// How many it has.
        given: usize,
    },
    /// The search is empty, too long or not an encoded address.
    #[error("the search of the set cannot be read")]
    BadSearch,
    /// The library has as many sets as it may.
    #[error("the library already has {MAX_SETS} sets")]
    TooMany,
    /// No set has this number.
    #[error("no such set")]
    Unknown,
    /// Somebody else changed the set meanwhile.
    #[error("the set changed meanwhile")]
    Stale,
}

impl OaiSetFields {
    /// The fields trimmed, or why they are refused.
    ///
    /// # Errors
    ///
    /// [`OaiSetRefusal`] naming the first field that cannot be kept.
    pub fn checked(&self) -> Result<Self, OaiSetRefusal> {
        let spec = self.spec.trim();
        if !is_spec(spec) {
            return Err(OaiSetRefusal::BadSpec(spec.to_owned()));
        }
        let name = self.name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_SET_NAME
            || name.chars().any(char::is_control)
        {
            return Err(OaiSetRefusal::BadName);
        }
        let description = self.description.trim();
        let given = description.chars().count();
        if given > MAX_SET_DESCRIPTION {
            return Err(OaiSetRefusal::LongDescription { given });
        }
        let search = self.search.trim();
        if search.is_empty()
            || search.len() > MAX_SEARCH_ADDRESS
            || !search.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(OaiSetRefusal::BadSearch);
        }
        Ok(Self {
            spec: spec.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            search: search.to_owned(),
        })
    }
}

/// Whether the protocol takes `text` as a `setSpec`: levels separated by colons, each of
/// unreserved URI characters.
#[must_use]
pub fn is_spec(text: &str) -> bool {
    text.len() <= MAX_SPEC
        && text.split(':').all(|level| {
            !level.is_empty()
                && level
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte))
        })
}

/// Whether what is in `spec` is in `asked` too: the same set, or one below it.
pub(super) fn is_within(spec: &str, asked: &str) -> bool {
    spec.strip_prefix(asked)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// The `ListSets` element of `sets`, each paragraph of a description as a `dc:description`.
pub(super) fn list_sets(sets: &[OaiSet]) -> String {
    let mut xml = String::from("<ListSets>");
    for OaiSet { fields, .. } in sets {
        let _written = write!(
            xml,
            "<set><setSpec>{}</setSpec><setName>{}</setName>",
            escape(&fields.spec),
            escape(&fields.name)
        );
        let paragraphs: Vec<(DcElement, String)> = fields
            .description
            .replace("\r\n", "\n")
            .split("\n\n")
            .map(str::trim)
            .filter(|paragraph| !paragraph.is_empty())
            .map(|paragraph| (DcElement::Description, paragraph.to_owned()))
            .collect();
        if !paragraphs.is_empty() {
            let _written = write!(
                xml,
                "<setDescription>{}</setDescription>",
                dc_element(&paragraphs)
            );
        }
        xml.push_str("</set>");
    }
    xml.push_str("</ListSets>");
    xml
}

/// Port: the records written in each set. The store implements it.
pub trait OaiSetStore: Send + Sync {
    /// Every set, by its `setSpec`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable>;

    /// The records in `set` as it was last read, in order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn records_of(&self, set: OaiSetId) -> Result<BTreeSet<InstanceId>, OaiUnavailable>;

    /// The last change the index had when a set last changed.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn read_up_to(&self) -> Result<i64, OaiUnavailable>;

    /// Writes what entered and left a set.
    ///
    /// # Errors
    ///
    /// When storage fails or has too many changes waiting.
    fn refresh(&self, refresh: OaiSetRefresh) -> Result<(), OaiUnavailable>;
}

/// Why a change of the sets did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OaiSetError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] OaiSetRefusal),
    /// The person may not change them.
    #[error("the person may not change the sets")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error(transparent)]
    Unavailable(#[from] OaiUnavailable),
}

/// Port: the sets as the staff changes them. The store implements it.
pub trait OaiSetEditor: OaiSetStore {
    /// How many records the public sees have an Item it sees too: what the choice of
    /// sending the Items is about (item 15a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn records_with_items(&self) -> Result<u64, OaiUnavailable>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    ///
    /// [`OaiSetError`] when it is refused or storage fails.
    fn change_oai_sets(
        &self,
        actor: StaffId,
        command: OaiSetCommand,
    ) -> Result<OaiSetId, OaiSetError>;
}

/// What finds the records of a set: the OPAC's search, with the OPAC's visibility.
pub trait SetFinder {
    /// The last change the index has.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<i64, SearchError>;

    /// The records the public finds with `search`; `None` when part of it is no longer
    /// understood, which would find more than the library chose.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find(&self, search: &str) -> Result<Option<Vec<InstanceId>>, SearchError>;
}

/// Why the sets could not be read again.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetsNotRead {
    /// Storage failed.
    #[error(transparent)]
    Store(#[from] OaiUnavailable),
    /// The index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// What the sets were last read from: the index's last change, and each set's version.
type Read = (i64, Vec<(OaiSetId, i64)>);

/// Reads the sets again before an answer, only when the index or a set changed since
/// (item 11d).
#[derive(Debug, Default)]
pub struct SetReader {
    last: Mutex<Option<Read>>,
}

impl SetReader {
    /// Brings `store` up to what `finder` finds now.
    ///
    /// An index being filled again after an update has fewer records than the library: until
    /// it reaches the point the sets were last written at, they stay as they are.
    ///
    /// # Errors
    ///
    /// [`SetsNotRead`]; the sets then stay as they were last written.
    pub fn read(&self, store: &dyn OaiSetStore, finder: &dyn SetFinder) -> Result<(), SetsNotRead> {
        // A poisoned lock means a reading panicked: what it wrote stands, and the next
        // reading starts over.
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let sets = store.sets()?;
        if sets.is_empty() {
            return Ok(());
        }
        // Read before the searches: they then have at least this much.
        let cursor = finder.cursor()?;
        let now: Read = (
            cursor,
            sets.iter().map(|set| (set.id, set.row_version)).collect(),
        );
        if last.as_ref() == Some(&now) || cursor < store.read_up_to()? {
            return Ok(());
        }
        for set in &sets {
            let Some(found) = finder.find(&set.fields.search)? else {
                continue;
            };
            let found: BTreeSet<InstanceId> = found.into_iter().collect();
            let had = store.records_of(set.id)?;
            let joined: Vec<InstanceId> = found.difference(&had).copied().collect();
            let left: Vec<InstanceId> = had.difference(&found).copied().collect();
            let refresh = |joined: &[InstanceId], left: &[InstanceId]| OaiSetRefresh {
                set: set.id,
                row_version: set.row_version,
                cursor,
                joined: joined.to_vec(),
                left: left.to_vec(),
            };
            for some in left.chunks(RECORDS_PER_COMMAND) {
                store.refresh(refresh(&[], some))?;
            }
            for some in joined.chunks(RECORDS_PER_COMMAND) {
                store.refresh(refresh(some, &[]))?;
            }
        }
        *last = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> OaiSetFields {
        OaiSetFields {
            spec: " theses:law ".to_owned(),
            name: " Theses ".to_owned(),
            description: String::new(),
            search: "f=genre:Thesis".to_owned(),
        }
    }

    #[test]
    fn a_spec_is_what_the_protocol_takes() {
        for good in ["a", "theses:law", "a-b_c.d!~*'()", &"a".repeat(MAX_SPEC)] {
            assert!(is_spec(good), "{good}");
        }
        let long = "a".repeat(MAX_SPEC + 1);
        for bad in ["", ":", "a:", ":a", "a::b", "a b", "a/b", "ação", &long] {
            assert!(!is_spec(bad), "{bad}");
        }
        assert!(is_within("theses:law", "theses"));
        assert!(is_within("theses", "theses"));
        assert!(!is_within("theses2", "theses"));
        assert!(!is_within("theses", "theses:law"));
    }

    #[test]
    fn fields_are_trimmed_or_refused_by_name() {
        let kept = fields().checked().unwrap();
        assert_eq!(
            (kept.spec.as_str(), kept.name.as_str()),
            ("theses:law", "Theses")
        );
        let refused = |change: fn(&mut OaiSetFields)| {
            let mut changed = fields();
            change(&mut changed);
            changed.checked().unwrap_err()
        };
        assert_eq!(
            refused(|set| set.spec = "a b".to_owned()),
            OaiSetRefusal::BadSpec("a b".to_owned())
        );
        assert_eq!(
            refused(|set| set.name = " ".to_owned()),
            OaiSetRefusal::BadName
        );
        assert_eq!(
            refused(|set| set.description = "é".repeat(MAX_SET_DESCRIPTION + 1)),
            OaiSetRefusal::LongDescription {
                given: MAX_SET_DESCRIPTION + 1
            }
        );
        for search in ["", "q=ação", "q=a b"] {
            let mut changed = fields();
            search.clone_into(&mut changed.search);
            assert_eq!(changed.checked(), Err(OaiSetRefusal::BadSearch), "{search}");
        }
    }

    /// One set in memory, and what the index has.
    struct Fake {
        set: Mutex<BTreeSet<InstanceId>>,
        written: Mutex<Vec<OaiSetRefresh>>,
        up_to: i64,
        cursor: i64,
        found: Option<Vec<i64>>,
    }

    impl OaiSetStore for Fake {
        fn sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
            Ok(vec![OaiSet {
                id: OaiSetId(1),
                fields: fields(),
                row_version: 3,
            }])
        }
        fn records_of(&self, _: OaiSetId) -> Result<BTreeSet<InstanceId>, OaiUnavailable> {
            Ok(self.set.lock().unwrap().clone())
        }
        fn read_up_to(&self) -> Result<i64, OaiUnavailable> {
            Ok(self.up_to)
        }
        fn refresh(&self, refresh: OaiSetRefresh) -> Result<(), OaiUnavailable> {
            let mut set = self.set.lock().unwrap();
            set.extend(&refresh.joined);
            set.retain(|record| !refresh.left.contains(record));
            self.written.lock().unwrap().push(refresh);
            Ok(())
        }
    }

    impl SetFinder for Fake {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self.cursor)
        }
        fn find(&self, _: &str) -> Result<Option<Vec<InstanceId>>, SearchError> {
            Ok(self
                .found
                .as_ref()
                .map(|found| found.iter().copied().map(InstanceId).collect()))
        }
    }

    fn fake(up_to: i64, cursor: i64, found: Option<Vec<i64>>) -> Fake {
        Fake {
            set: Mutex::new([InstanceId(1), InstanceId(2)].into()),
            written: Mutex::default(),
            up_to,
            cursor,
            found,
        }
    }

    #[test]
    fn a_reading_writes_only_what_changed_and_only_once() {
        let library = fake(5, 9, Some(vec![2, 3, 2]));
        let reader = SetReader::default();
        for _ in 0..2 {
            reader.read(&library, &library).unwrap();
        }
        let written = library.written.lock().unwrap();
        assert_eq!(written.len(), 2);
        assert_eq!(written[0].left, [InstanceId(1)]);
        assert_eq!(written[1].joined, [InstanceId(3)]);
        assert!(
            written
                .iter()
                .all(|one| (one.row_version, one.cursor) == (3, 9))
        );
    }

    #[test]
    fn a_half_filled_index_or_a_search_not_understood_takes_no_record_out() {
        for library in [fake(5, 4, Some(Vec::new())), fake(5, 9, None)] {
            SetReader::default().read(&library, &library).unwrap();
            assert!(library.written.lock().unwrap().is_empty());
        }
    }
}
