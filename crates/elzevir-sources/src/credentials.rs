// SPDX-License-Identifier: GPL-3.0-or-later
//! Who a server is told is asking (docs/specs/catalog/copy-cataloging.md, items 10 to 11c):
//! in the greeting of Z39.50, and in the `Authorization` header of SRU.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use elzevir_app::source_servers::{ServerLogin, ServerPassword};
use zeroize::Zeroizing;

use crate::ber::{Class, context, context_of, element, sequence};

/// The tag of `VisibleString`.
const VISIBLE_STRING: u32 = 26;
/// The tag of `idAuthentication` in the greeting.
const ID_AUTHENTICATION: u32 = 7;

/// The login of a server with its password, when one is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    group: String,
    login: String,
    password: Option<ServerPassword>,
}

impl Credentials {
    /// The login of a server, sent with `password`.
    #[must_use]
    pub fn new(login: &ServerLogin, password: Option<ServerPassword>) -> Self {
        Self {
            group: login.group.clone(),
            login: login.name.clone(),
            password,
        }
    }

    fn is_empty(&self) -> bool {
        self.group.is_empty() && self.login.is_empty() && self.password.is_none()
    }

    /// The `idAuthentication` of the greeting: a login alone goes as one open text, and
    /// anything else as `idPass`, with only the parts there are.
    ///
    /// Koha: `C4::Breeding::_create_connection`, by the ZOOM library it uses.
    pub(crate) fn id_authentication(&self) -> Option<Vec<u8>> {
        if self.is_empty() {
            return None;
        }
        let password = self.password.as_ref().map(ServerPassword::expose);
        let who = if self.group.is_empty() && password.is_none() {
            element(
                Class::Universal,
                false,
                VISIBLE_STRING,
                self.login.as_bytes(),
            )
        } else {
            let parts = [Some(&*self.group), Some(&*self.login), password];
            let parts: Vec<Vec<u8>> = (0..)
                .zip(parts)
                .filter_map(|(tag, part)| Some((tag, part.filter(|part| !part.is_empty())?)))
                .map(|(tag, part)| context(tag, part.as_bytes()))
                .collect();
            sequence(&parts)
        };
        Some(context_of(ID_AUTHENTICATION, &[who]))
    }

    /// The `Authorization` header of a request over HTTP (RFC 7617).
    pub(crate) fn authorization(&self) -> Option<Zeroizing<String>> {
        (!self.is_empty()).then(|| {
            let password = self.password.as_ref().map_or("", ServerPassword::expose);
            let pair = Zeroizing::new(format!("{}:{password}", self.login));
            Zeroizing::new(format!("Basic {}", STANDARD.encode(pair.as_bytes())))
        })
    }

    /// The words of a server without the password, should it send it back.
    pub(crate) fn hidden_in(&self, words: String) -> String {
        match &self.password {
            Some(password) => words.replace(password.expose(), "***"),
            None => words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials(group: &str, login: &str, password: &str) -> Credentials {
        Credentials {
            group: group.to_owned(),
            login: login.to_owned(),
            password: ServerPassword::new(password),
        }
    }

    #[test]
    fn a_server_open_to_everybody_is_told_nothing() {
        assert_eq!(credentials("", "", "").id_authentication(), None);
        assert_eq!(credentials("", "", "").authorization(), None);
    }

    #[test]
    fn a_group_goes_before_the_login_and_the_password() {
        let sent = credentials("g", "l", "p").id_authentication().unwrap();
        assert_eq!(
            sent,
            [
                0xA7, 11, 0x30, 9, 0x80, 1, b'g', 0x81, 1, b'l', 0x82, 1, b'p'
            ]
        );
    }

    /// The example of RFC 7617, section 2.
    #[test]
    fn over_http_the_login_goes_as_basic() {
        let sent = credentials("", "Aladdin", "open sesame").authorization();
        assert_eq!(&**sent.unwrap(), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
    }

    #[test]
    fn the_password_shows_nowhere() {
        let credentials = credentials("", "library", "hush");
        assert!(!format!("{credentials:?}").contains("hush"));
        assert_eq!(
            credentials.hidden_in("bad password hush".to_owned()),
            "bad password ***"
        );
    }
}
