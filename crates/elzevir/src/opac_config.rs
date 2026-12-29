// SPDX-License-Identifier: GPL-3.0-or-later
//! `[opac]` of `elzevir.toml`: the OPAC's public address, password recovery,
//! self-registration and patrons changing their details (docs/specs/opac/patron-account.md,
//! items 28, 35, 41, 45, 47, 50 and 59), and sharing patron lists by link
//! (docs/specs/opac/lists.md, item 21).

use elzevir_domain::opac_policy::OpacFile;
use serde::Deserialize;

/// `[opac]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpacSection {
    /// The OPAC's public address, where links in e-mails point.
    address: Option<String>,
    /// Whether patrons choose a new password from an e-mailed link (Koha:
    /// `OpacResetPassword`, off by default).
    password_reset: Option<bool>,
    /// Whether people create their own accounts (Koha: `PatronSelfRegistration`, off by
    /// default).
    self_registration: Option<bool>,
    /// The patron category new patrons wait in, by name (Koha:
    /// `PatronSelfRegistrationDefaultCategory`).
    self_registration_category: Option<String>,
    /// The branches a patron may choose, by name; every branch when empty (Koha:
    /// `PatronSelfRegistrationLibraryList`).
    #[serde(default)]
    self_registration_branches: Vec<String>,
    /// Whether the patron exists only after opening a link sent to their e-mail (Koha:
    /// `PatronSelfRegistrationVerifyByEmail`, off by default).
    self_registration_verify: Option<bool>,
    /// Days after which a patron still in the waiting category is anonymized; never
    /// without it (Koha: `PatronSelfRegistrationExpireTemporaryAccountsDelay`).
    self_registration_waiting_days: Option<u32>,
    /// Whether patrons ask to change their details on the OPAC (Koha: `OPACPatronDetails`,
    /// on by default).
    patron_details: Option<bool>,
    /// Whether signed-in patrons change their own password (Koha: `OpacPasswordChange`,
    /// on by default).
    password_change: Option<bool>,
    /// Whether their changes apply without the staff (Koha:
    /// `AutoApprovePatronProfileSettings`, off by default).
    approve_details: Option<bool>,
    /// Whether patrons share their lists by link (Koha: `OpacAllowSharingPrivateLists`,
    /// off by default).
    list_sharing: Option<bool>,
    /// How many latest issues of each subscription the OPAC record shows, 1 to 100; 3
    /// when absent (docs/specs/serials/history-and-alerts.md, item 5; Koha:
    /// `OPACSerialIssueDisplayCount`).
    serial_issue_count: Option<u8>,
}

/// Self-registration as configured; the server finds the names when it starts (item 35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SelfRegistrationNames {
    /// The waiting category.
    pub(crate) category: String,
    /// The branches offered; every branch when empty.
    pub(crate) branches: Vec<String>,
}

/// The address of the links that change a password, which need a mail server too,
/// self-registration's names when it is on, and the address of the links that share lists.
/// The library chooses whether patrons have those links (policy-choices.md, item 105).
type OpacSettings = (
    Option<String>,
    Option<SelfRegistrationNames>,
    Option<String>,
);

impl OpacSection {
    /// `serial_issue_count` as written, checked by the caller (history-and-alerts.md,
    /// item 5).
    pub(crate) const fn serial_issue_count(&self) -> Option<u8> {
        self.serial_issue_count
    }

    /// What is on, or what is wrong; `has_mail` says whether a mail server is configured.
    pub(crate) fn settings(&self, has_mail: bool) -> Result<OpacSettings, String> {
        Ok((
            self.password_reset(has_mail)?,
            self.self_registration(has_mail)?,
            self.list_sharing()?,
        ))
    }

    /// What the file says for the choices the library may save instead (items 47, 50 and
    /// 59), each `None` when absent.
    pub(crate) const fn choices(&self) -> OpacFile {
        OpacFile {
            patron_details: self.patron_details,
            approve_details: self.approve_details,
            password_change: self.password_change,
            password_reset: self.password_reset,
            list_sharing: self.list_sharing,
            self_registration: self.self_registration,
            self_registration_verify: self.self_registration_verify,
            self_registration_waiting_days: self.self_registration_waiting_days,
            purchase_suggestions: None,
            suggestion_fields: [None; 11],
            max_open_suggestions: None,
            max_total_suggestions: None,
            suggestion_period_days: None,
        }
    }

    /// The names of self-registration when the file has the waiting category, or what is
    /// wrong when the file turns it on with the e-mail verified: it needs the address and a
    /// mail server. Without the category here, the library marks one.
    pub(crate) fn self_registration(
        &self,
        has_mail: bool,
    ) -> Result<Option<SelfRegistrationNames>, String> {
        let on = self.self_registration == Some(true);
        let category = self
            .self_registration_category
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());
        if on && self.self_registration_verify == Some(true) {
            self.public_address("self_registration_verify", has_mail)?;
        }
        Ok(category.map(|category| SelfRegistrationNames {
            category: category.to_owned(),
            branches: self
                .self_registration_branches
                .iter()
                .map(|name| name.trim().to_owned())
                .collect(),
        }))
    }

    /// The address the links that change a password point to, when the server can send them,
    /// or what is wrong when the file turns them on: they need the address and a mail server
    /// (`has_mail`).
    pub(crate) fn password_reset(&self, has_mail: bool) -> Result<Option<String>, String> {
        if self.password_reset == Some(true) {
            return self.public_address("password_reset", has_mail).map(Some);
        }
        Ok(self.known_address().filter(|_| has_mail))
    }

    /// The address invitation links point to, or what is wrong when the file turns sharing
    /// on: they need the address, and no mail server, since Elzevir sends no invitation
    /// (docs/specs/opac/lists.md, items 21 and 22).
    pub(crate) fn list_sharing(&self) -> Result<Option<String>, String> {
        if self.list_sharing == Some(true) {
            return self.address("list_sharing").map(Some);
        }
        Ok(self.known_address())
    }

    /// Whether the file writes an address that no link can use, which only stops the server
    /// when the file itself turns on what needs it (docs/specs/operations/system-health.md,
    /// item 12a).
    pub(crate) fn address_wrong(&self) -> bool {
        let written = self.address.as_deref().map(str::trim);
        written.is_some_and(|address| !address.is_empty()) && self.known_address().is_none()
    }

    /// The OPAC's public address, when the file has one that can be used.
    fn known_address(&self) -> Option<String> {
        self.address("address").ok()
    }

    /// The OPAC's public address, which `option` needs with a mail server (`has_mail`).
    fn public_address(&self, option: &str, has_mail: bool) -> Result<String, String> {
        let address = self.address(option)?;
        if !has_mail {
            return Err(format!("{option} needs the mail server of [notices.email]"));
        }
        Ok(address)
    }

    /// The OPAC's public address, without a closing slash, which `option` needs.
    fn address(&self, option: &str) -> Result<String, String> {
        let address = self
            .address
            .as_deref()
            .map(str::trim)
            .ok_or_else(|| format!("{option} needs address, the OPAC's public address"))?;
        elzevir_app::opac::public_address(address)
            .map(str::to_owned)
            .ok_or_else(|| "address is an http:// or https:// address, without ? or #".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(text: &str) -> OpacSection {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn the_choices_of_the_patrons_account_are_as_written_or_absent() {
        assert_eq!(OpacSection::default().choices(), OpacFile::default());
        let written = section(
            "patron_details = false\napprove_details = true\npassword_change = false\n\
             password_reset = false\nlist_sharing = true\nself_registration = true\n\
             self_registration_verify = false\nself_registration_waiting_days = 30",
        );
        assert_eq!(
            written.choices(),
            OpacFile {
                patron_details: Some(false),
                approve_details: Some(true),
                password_change: Some(false),
                password_reset: Some(false),
                list_sharing: Some(true),
                self_registration: Some(true),
                self_registration_verify: Some(false),
                self_registration_waiting_days: Some(30),
                ..OpacFile::default()
            }
        );
    }

    #[test]
    fn recovery_is_off_by_default_and_needs_an_address_and_mail() {
        assert_eq!(OpacSection::default().password_reset(true), Ok(None));
        // With the address, and for the passwords the mail server, the choice decides.
        let known = section("address = \"https://opac.example.org/\"\n");
        let address = Some("https://opac.example.org".to_owned());
        assert_eq!(known.password_reset(true), Ok(address.clone()));
        assert_eq!(known.password_reset(false), Ok(None));
        assert_eq!(known.list_sharing(), Ok(address));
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
    fn self_registration_is_off_by_default_and_the_category_may_be_marked() {
        assert_eq!(
            OpacSection::default().settings(true),
            Ok((None, None, None))
        );
        assert_eq!(
            section("self_registration = true\n").self_registration(true),
            Ok(None)
        );
        let on = section(
            "self_registration = true\nself_registration_category = \" Visitante \"\n\
             self_registration_branches = [\"Central\"]\n",
        );
        assert_eq!(
            on.self_registration(false),
            Ok(Some(SelfRegistrationNames {
                category: "Visitante".to_owned(),
                branches: vec!["Central".to_owned()],
            }))
        );
        let verify = section(
            "self_registration = true\nself_registration_category = \"Visitante\"\n\
             self_registration_verify = true\nself_registration_waiting_days = 30\n\
             address = \"https://opac.example.org/\"\n",
        );
        assert!(verify.self_registration(true).unwrap().is_some());
        assert_eq!(verify.choices().self_registration_waiting_days, Some(30));
        assert!(
            verify.self_registration(false).is_err(),
            "needs a mail server"
        );
        // The category alone is known, for the library to turn it on by the choice.
        let category = section("self_registration_category = \"Visitante\"\n");
        assert!(category.self_registration(false).unwrap().is_some());
    }

    #[test]
    fn an_address_no_link_can_use_is_told_without_stopping_the_server() {
        for (address, wrong) in [
            ("opac.example.org", true),
            ("https://opac.example.org/?a=1", true),
            ("https://opac.example.org/", false),
            ("", false),
        ] {
            let section = section(&format!("address = \"{address}\"\n"));
            assert_eq!(section.address_wrong(), wrong, "{address:?}");
            assert!(section.settings(true).is_ok());
        }
        assert!(!OpacSection::default().address_wrong());
    }

    #[test]
    fn sharing_lists_is_off_unless_asked_and_needs_only_the_address() {
        assert_eq!(OpacSection::default().list_sharing(), Ok(None));
        assert_eq!(
            section("list_sharing = true").list_sharing(),
            Err("list_sharing needs address, the OPAC's public address".to_owned())
        );
        assert_eq!(
            section("list_sharing = true\naddress = \"https://opac.example.org/\"").list_sharing(),
            Ok(Some("https://opac.example.org".to_owned()))
        );
        assert!(
            section("list_sharing = true\naddress = \"opac.example.org\"")
                .list_sharing()
                .is_err()
        );
    }
}
