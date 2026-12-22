// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the library asks its patrons to accept its privacy policy
//! (docs/specs/opac/privacy-policy-consent.md, item 2).

/// How the library asks for the consent to its privacy policy.
///
/// Koha: `PrivacyPolicyConsent`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyConsent {
    /// It does not ask.
    NotAsked,
    /// It asks, and a patron who has not accepted uses their account all the same.
    Asked,
    /// It asks, and the account opens only for who accepted.
    Required,
}

impl PolicyConsent {
    /// The name the choice is stored under and the registry declares: Koha's own, where it
    /// has one.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotAsked => "not_asked",
            Self::Asked => "Permissive",
            Self::Required => "Enforced",
        }
    }

    /// The value named `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"not_asked" => Some(Self::NotAsked),
            b"Permissive" => Some(Self::Asked),
            b"Enforced" => Some(Self::Required),
            _ => None,
        }
    }

    /// The value Koha's preference stands for: `Permissive`, `Enforced`, or empty, which
    /// Koha shows as "disabled".
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        if value.is_empty() {
            return Some(Self::NotAsked);
        }
        match Self::from_name(value) {
            Some(Self::NotAsked) | None => None,
            known => known,
        }
    }

    /// Whether patrons are asked at all.
    #[must_use]
    pub const fn asks(self) -> bool {
        !matches!(self, Self::NotAsked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_value_reads_back_by_its_name() {
        for value in [
            PolicyConsent::NotAsked,
            PolicyConsent::Asked,
            PolicyConsent::Required,
        ] {
            assert_eq!(PolicyConsent::from_name(value.name()), Some(value));
        }
        assert_eq!(PolicyConsent::from_name("enforced"), None);
    }

    #[test]
    fn kohas_values_have_theirs() {
        assert_eq!(PolicyConsent::from_koha(""), Some(PolicyConsent::NotAsked));
        assert_eq!(
            PolicyConsent::from_koha("Permissive"),
            Some(PolicyConsent::Asked)
        );
        assert_eq!(
            PolicyConsent::from_koha("Enforced"),
            Some(PolicyConsent::Required)
        );
        assert_eq!(PolicyConsent::from_koha("not_asked"), None);
        assert_eq!(PolicyConsent::from_koha("yes"), None);
    }
}
