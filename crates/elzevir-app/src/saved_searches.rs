// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved searches of the staff listing (docs/specs/catalog/advanced-search.md, items 54
//! to 56): a name and the search's address parameters, shared by the library.

use serde::{Deserialize, Serialize};

/// Longest name of a saved search, in characters (advanced-search.md, item 54).
pub const MAX_SEARCH_NAME: usize = 100;

/// Longest saved address, in characters (advanced-search.md, item 54).
pub const MAX_SEARCH_ADDRESS: usize = 2_000;

/// A saved search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SavedSearchId(pub i64);

/// A saved search as the strip names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSearch {
    /// The search.
    pub id: SavedSearchId,
    /// Its name.
    pub name: String,
    /// Its address parameters, `q=…&f=…`, without the listing's path or `?`.
    pub address: String,
}

/// A change of the saved searches (advanced-search.md, item 56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedSearchChange {
    /// A new saved search.
    Create {
        /// Its name.
        name: String,
        /// Its address parameters.
        address: String,
    },
    /// A saved search under another name; its parameters stay.
    Rename {
        /// The search.
        search: SavedSearchId,
        /// Its new name.
        name: String,
    },
    /// A saved search's parameters replaced by those of the search shown; its name stays.
    Replace {
        /// The search.
        search: SavedSearchId,
        /// The new parameters.
        address: String,
    },
    /// The saved search gone.
    Delete {
        /// The search.
        search: SavedSearchId,
    },
}

impl SavedSearchChange {
    /// The search changed, `None` for a new one.
    #[must_use]
    pub const fn search(&self) -> Option<SavedSearchId> {
        match self {
            Self::Create { .. } => None,
            Self::Rename { search, .. }
            | Self::Replace { search, .. }
            | Self::Delete { search } => Some(*search),
        }
    }
}

/// Why a change of the saved searches was refused (advanced-search.md, item 54).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedSearchRefusal {
    /// The name is empty or too long.
    BadName,
    /// Another saved search has this name, case aside.
    NameTaken,
    /// The parameters are empty, too long or not an encoded address.
    BadAddress,
    /// No saved search has this id.
    Unknown,
}

impl SavedSearchRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "saved-search-error-name",
            Self::NameTaken => "saved-search-error-taken",
            Self::BadAddress => "saved-search-error-address",
            Self::Unknown => "saved-search-error-unknown",
        }
    }
}

/// `change` with its name trimmed, or why it is refused.
///
/// # Errors
///
/// [`SavedSearchRefusal::BadName`] for an empty or too long name, and
/// [`SavedSearchRefusal::BadAddress`] for parameters that are empty, longer than
/// [`MAX_SEARCH_ADDRESS`] or hold anything but printable ASCII, as an encoded address
/// does.
pub fn checked(change: SavedSearchChange) -> Result<SavedSearchChange, SavedSearchRefusal> {
    match change {
        SavedSearchChange::Create { name, address } => Ok(SavedSearchChange::Create {
            name: named(&name)?,
            address: addressed(address)?,
        }),
        SavedSearchChange::Rename { search, name } => Ok(SavedSearchChange::Rename {
            search,
            name: named(&name)?,
        }),
        SavedSearchChange::Replace { search, address } => Ok(SavedSearchChange::Replace {
            search,
            address: addressed(address)?,
        }),
        delete @ SavedSearchChange::Delete { .. } => Ok(delete),
    }
}

fn named(name: &str) -> Result<String, SavedSearchRefusal> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_SEARCH_NAME
        || name.chars().any(char::is_control)
    {
        return Err(SavedSearchRefusal::BadName);
    }
    Ok(name.to_owned())
}

fn addressed(address: String) -> Result<String, SavedSearchRefusal> {
    if address.is_empty()
        || address.len() > MAX_SEARCH_ADDRESS
        || !address.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(SavedSearchRefusal::BadAddress);
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_limits_refuse() {
        let create = |name: &str, address: &str| {
            checked(SavedSearchChange::Create {
                name: name.to_owned(),
                address: address.to_owned(),
            })
        };
        assert_eq!(
            create("  Romances  ", "q=&f=genre:Romance"),
            Ok(SavedSearchChange::Create {
                name: "Romances".to_owned(),
                address: "q=&f=genre:Romance".to_owned(),
            })
        );
        assert_eq!(create(" ", "q=x"), Err(SavedSearchRefusal::BadName));
        assert_eq!(create("a\tb", "q=x"), Err(SavedSearchRefusal::BadName));
        assert!(create(&"é".repeat(MAX_SEARCH_NAME), "q=x").is_ok());
        assert_eq!(
            create(&"é".repeat(MAX_SEARCH_NAME + 1), "q=x"),
            Err(SavedSearchRefusal::BadName)
        );
        assert_eq!(create("x", ""), Err(SavedSearchRefusal::BadAddress));
        assert_eq!(create("x", "q=a\nb"), Err(SavedSearchRefusal::BadAddress));
        assert_eq!(create("x", "q=maré"), Err(SavedSearchRefusal::BadAddress));
        assert_eq!(create("x", "q=a b"), Err(SavedSearchRefusal::BadAddress));
        let longest = format!("q={}", "a".repeat(MAX_SEARCH_ADDRESS - 2));
        assert!(create("x", &longest).is_ok());
        assert_eq!(
            create("x", &format!("{longest}a")),
            Err(SavedSearchRefusal::BadAddress)
        );
        let rename = SavedSearchChange::Rename {
            search: SavedSearchId(4),
            name: " Novo ".to_owned(),
        };
        assert_eq!(
            checked(rename),
            Ok(SavedSearchChange::Rename {
                search: SavedSearchId(4),
                name: "Novo".to_owned(),
            })
        );
        let delete = SavedSearchChange::Delete {
            search: SavedSearchId(4),
        };
        assert_eq!(delete.search(), Some(SavedSearchId(4)));
        assert_eq!(checked(delete.clone()), Ok(delete));
    }
}
