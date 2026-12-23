// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports the product brings written (docs/specs/operations/reports.md,
//! "Ready reports").

use serde_json::Value;

use crate::staff::Permission;

/// A report an operator of the Studio can take a copy of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    /// Items by main class and kind of content, as the fixed report of the collection.
    Collection,
    /// How many Works name each Agent.
    Authors,
    /// The publishers with the most Instances.
    Publishers,
    /// What the desk did in a period by branch and patron category, as the fixed report of
    /// circulation.
    Circulation,
    /// Registered and active patrons by category, as the fixed report of patrons.
    Patrons,
    /// The lost Items, by branch and by when they were lost, with what replacing them costs.
    Lost,
    /// The desk exceptions of a period, by branch, reason, and operation.
    Exceptions,
    /// How many times patrons signed in to the OPAC in a period, by branch and category.
    SignIns,
}

impl Ready {
    /// Every one, in the order they are offered.
    pub const ALL: [Self; 8] = [
        Self::Collection,
        Self::Authors,
        Self::Publishers,
        Self::Circulation,
        Self::Patrons,
        Self::Lost,
        Self::Exceptions,
        Self::SignIns,
    ];

    /// What an account needs to run it, beyond the Studio.
    #[must_use]
    pub const fn needs(self) -> Option<Permission> {
        match self {
            Self::Collection | Self::Authors | Self::Publishers | Self::Lost => None,
            Self::Circulation | Self::Exceptions | Self::SignIns => Some(Permission::OperateDesk),
            Self::Patrons => Some(Permission::SeePatrons),
        }
    }

    /// Its name in an address and a form.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Authors => "authors",
            Self::Publishers => "publishers",
            Self::Circulation => "circulation",
            Self::Patrons => "patrons",
            Self::Lost => "lost",
            Self::Exceptions => "exceptions",
            Self::SignIns => "sign-ins",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ready| ready.name() == name)
    }

    /// The key of its title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Collection => "reports-collection",
            Self::Authors => "studio-ready-authors",
            Self::Publishers => "studio-ready-publishers",
            Self::Circulation => "studio-ready-circulation",
            Self::Patrons => "studio-ready-patrons",
            Self::Lost => "studio-ready-lost",
            Self::Exceptions => "studio-ready-exceptions",
            Self::SignIns => "studio-ready-sign-ins",
        }
    }

    /// Its definition, of version 2. Each title in it is the key of an interface text, for
    /// [`Self::written`] to replace.
    #[must_use]
    pub const fn definition(self) -> &'static str {
        match self {
            Self::Collection => include_str!("ready/collection.json"),
            Self::Authors => include_str!("ready/authors.json"),
            Self::Publishers => include_str!("ready/publishers.json"),
            Self::Circulation => include_str!("ready/circulation.json"),
            Self::Patrons => include_str!("ready/patrons.json"),
            Self::Lost => include_str!("ready/lost.json"),
            Self::Exceptions => include_str!("ready/exceptions.json"),
            Self::SignIns => include_str!("ready/sign_ins.json"),
        }
    }

    /// Its definition with its titles in the words of an operator.
    ///
    /// # Errors
    /// Returns an error if the definition is not JSON, which a test makes sure of.
    pub fn written(self, word: impl Fn(&str) -> String) -> serde_json::Result<String> {
        fn titled(part: &mut Value, word: &impl Fn(&str) -> String) {
            match part {
                Value::Object(parts) => {
                    for (name, part) in parts {
                        match part {
                            Value::String(key) if name == "title" => *key = word(key),
                            part => titled(part, word),
                        }
                    }
                }
                Value::Array(parts) => parts.iter_mut().for_each(|part| titled(part, word)),
                _ => {}
            }
        }
        let mut definition = serde_json::from_str(self.definition())?;
        titled(&mut definition, &word);
        serde_json::to_string(&definition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::definition::open;

    #[test]
    fn each_is_a_report_found_by_its_name() {
        for ready in Ready::ALL {
            let report = open(ready.definition()).unwrap();
            // The reports of the catalog open and run.
            let asks = report.questions().count() > 0;
            assert_eq!(asks, ready.needs().is_some());
            let written = ready.written(|key| format!("<{key}>")).unwrap();
            assert_eq!(
                written.matches("\"title\":\"<").count(),
                written.matches("\"title\":").count()
            );
            assert!(open(&written).is_ok());
            assert_eq!(Ready::by_name(ready.name()), Some(ready));
        }
        assert_eq!(Ready::by_name("other"), None);
    }
}
