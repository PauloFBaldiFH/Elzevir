// SPDX-License-Identifier: GPL-3.0-or-later
//! `[opac]` of `elzevir.toml`: the OPAC's public address and password recovery
//! (docs/specs/opac/patron-account.md, item 28).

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
}

impl OpacSection {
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
}
