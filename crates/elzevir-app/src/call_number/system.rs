// SPDX-License-Identifier: GPL-3.0-or-later
//! The notation system a library declares for a table version (CN-05). A declaration is
//! the library's own statement about its copy, never a claim Elzevir checked.
use serde::{Deserialize, Serialize};

/// Systems whose rules the profiles know. A table without a declaration stays generic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
    /// Heloísa de Almeida Prado's table.
    Pha,
    /// A Cutter-Sanborn table, in any edition.
    CutterSanborn,
}

impl System {
    /// Every system, in the order a form offers them.
    pub const ALL: [Self; 2] = [Self::Pha, Self::CutterSanborn];

    /// The stable identifier used in storage and requests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pha => "pha",
            Self::CutterSanborn => "cutter_sanborn",
        }
    }

    /// The system with this identifier.
    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|system| system.code() == code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_audit_and_requests_share_one_identifier() {
        for system in System::ALL {
            assert_eq!(System::parse(system.code()), Some(system));
            assert_eq!(serde_json::to_value(system).unwrap(), system.code());
        }
        assert_eq!(System::parse(""), None);
        assert_eq!(System::parse("PHA"), None);
    }
}
