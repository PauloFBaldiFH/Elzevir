// SPDX-License-Identifier: GPL-3.0-or-later
//! `[opac]` of `elzevir.toml`: the OPAC's public address, password recovery and
//! self-registration (docs/specs/opac/patron-account.md, items 28 and 35).

use serde::Deserialize;

/// `[opac]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpacSection {
    /// The OPAC's public address, where links in e-mails point.
    address: Option<String>,
    /// Whether patrons choose a new password from an e-mailed link (Koha:
    /// `OpacResetPassword`, off by default).
    #[serde(default)]
    password_reset: bool,
    /// Whether people create their own accounts (Koha: `PatronSelfRegistration`, off by
    /// default).
    #[serde(default)]
    self_registration: bool,
    /// The patron category new patrons wait in, by name (Koha:
    /// `PatronSelfRegistrationDefaultCategory`).
    self_registration_category: Option<String>,
    /// The branches a patron may choose, by name; every branch when empty (Koha:
    /// `PatronSelfRegistrationLibraryList`).
    #[serde(default)]
    self_registration_branches: Vec<String>,
}

/// Self-registration as configured; the server finds the names when it starts (item 35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SelfRegistrationNames {
    /// The waiting category.
    pub(crate) category: String,
    /// The branches offered; every branch when empty.
    pub(crate) branches: Vec<String>,
}

impl OpacSection {
    /// The names of self-registration when it is on, or what is wrong: it needs the
    /// waiting category.
    pub(crate) fn self_registration(&self) -> Result<Option<SelfRegistrationNames>, String> {
        if !self.self_registration {
            return Ok(None);
        }
        let category = self
            .self_registration_category
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or("self_registration needs self_registration_category, a patron category")?;
        Ok(Some(SelfRegistrationNames {
            category: category.to_owned(),
            branches: self
                .self_registration_branches
                .iter()
                .map(|name| name.trim().to_owned())
                .collect(),
        }))
    }

    /// The address links point to when password recovery is on, or what is wrong: it
    /// needs the address and a mail server (`has_mail`).
    pub(crate) fn password_reset(&self, has_mail: bool) -> Result<Option<String>, String> {
        if !self.password_reset {
            return Ok(None);
        }
        let address = self
            .address
            .as_deref()
            .map(str::trim)
            .ok_or("password_reset needs address, the OPAC's public address")?;
        let valid = (address.starts_with("http://") || address.starts_with("https://"))
            && address.len() > "https://".len()
            && !address.contains(['?', '#', ' '])
            && address.len() <= 512;
        if !valid {
            return Err("address is an http:// or https:// address, without ? or #".to_owned());
        }
        if !has_mail {
            return Err("password_reset needs the mail server of [notices.email]".to_owned());
        }
        Ok(Some(address.trim_end_matches('/').to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(text: &str) -> OpacSection {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn recovery_is_off_by_default_and_needs_an_address_and_mail() {
        assert_eq!(OpacSection::default().password_reset(true), Ok(None));
        let on = section("password_reset = true\naddress = \"https://opac.example.org/\"\n");
        assert_eq!(
            on.password_reset(true),
            Ok(Some("https://opac.example.org".to_owned()))
        );
        assert!(on.password_reset(false).is_err());
        assert!(
            section("password_reset = true\n")
                .password_reset(true)
                .is_err()
        );
        for address in ["ftp://x", "https://x?y", "https://"] {
            let text = format!("password_reset = true\naddress = \"{address}\"\n");
            assert!(section(&text).password_reset(true).is_err(), "{address}");
        }
    }

    #[test]
    fn self_registration_is_off_by_default_and_needs_a_category() {
        assert_eq!(OpacSection::default().self_registration(), Ok(None));
        assert!(
            section("self_registration = true\n")
                .self_registration()
                .is_err()
        );
        let on = section(
            "self_registration = true\nself_registration_category = \" Visitante \"\n\
             self_registration_branches = [\"Central\"]\n",
        );
        assert_eq!(
            on.self_registration(),
            Ok(Some(SelfRegistrationNames {
                category: "Visitante".to_owned(),
                branches: vec!["Central".to_owned()],
            }))
        );
    }
}
