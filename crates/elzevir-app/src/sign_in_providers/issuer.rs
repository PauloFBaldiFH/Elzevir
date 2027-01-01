// SPDX-License-Identifier: GPL-3.0-or-later
//! The address of a provider, and which institution it serves
//! (docs/specs/operations/institutional-login.md, items 3 and 4).

use serde::{Deserialize, Serialize};

use super::MAX_TEXT_CHARS;

/// Microsoft's tenant of the accounts anybody makes for themselves.
const PERSONAL_ACCOUNTS: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";
/// Microsoft's addresses that serve more than one institution.
const SHARED_TENANTS: [&str; 3] = ["common", "organizations", "consumers"];
/// Sign-ins in which anybody makes an account, and nothing says who is of the institution.
const OPEN_TO_ANYBODY: [&str; 6] = [
    "appleid.apple.com",
    "www.facebook.com",
    "www.linkedin.com",
    "gitlab.com",
    "api.login.yahoo.com",
    "login.live.com",
];

/// Why an address cannot be an issuer's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum IssuerProblem {
    /// It is not an address, or has parts an issuer's does not have.
    #[error("not the address of an issuer")]
    NotAnAddress,
    /// It is not `https`.
    #[error("not https")]
    NotHttps,
    /// It is the configuration document itself, instead of the address before it.
    #[error("the address of the configuration document")]
    Document,
    /// It is Microsoft's, and does not say which institution.
    #[error("an address that serves every Microsoft institution")]
    SharedTenant,
    /// Anybody can have an account there.
    #[error("anybody can have an account there")]
    OpenToAnybody,
}

/// How a provider says of which institution a person is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Family {
    /// Google, which serves every domain: the claim `hd`.
    Google,
    /// Microsoft, where the address has the institution's own number: the claim `tid`.
    Microsoft {
        /// That number.
        tenant: String,
    },
    /// A provider of the institution alone.
    Own,
}

impl Family {
    /// The family of `issuer`.
    ///
    /// # Errors
    ///
    /// See [`IssuerProblem`].
    pub fn of(issuer: &str) -> Result<Self, IssuerProblem> {
        let (scheme, rest) = issuer
            .split_once("://")
            .ok_or(IssuerProblem::NotAnAddress)?;
        if scheme.eq_ignore_ascii_case("http") {
            return Err(IssuerProblem::NotHttps);
        }
        // An issuer has no query and no fragment (OpenID Connect Core 1.0, section 2); a name
        // or a password in the address would reach the log of the provider.
        let clean = issuer
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"?#@\\\"<>".contains(&byte));
        if scheme != "https" || !clean || issuer.len() > MAX_TEXT_CHARS {
            return Err(IssuerProblem::NotAnAddress);
        }
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        if !is_authority(authority) {
            return Err(IssuerProblem::NotAnAddress);
        }
        if path.contains(".well-known/") {
            return Err(IssuerProblem::Document);
        }
        let host = authority.split(':').next().unwrap_or_default();
        if OPEN_TO_ANYBODY.contains(&host) || path.contains(PERSONAL_ACCOUNTS) {
            return Err(IssuerProblem::OpenToAnybody);
        }
        match host {
            "accounts.google.com" => Ok(Self::Google),
            "login.microsoftonline.com" | "sts.windows.net" => {
                let tenant = path.split('/').next().unwrap_or_default();
                if tenant.is_empty() || SHARED_TENANTS.contains(&tenant) {
                    return Err(IssuerProblem::SharedTenant);
                }
                if is_uuid(tenant) {
                    Ok(Self::Microsoft {
                        tenant: tenant.to_owned(),
                    })
                } else {
                    // The provider answers with the number, never with the domain.
                    Err(IssuerProblem::SharedTenant)
                }
            }
            _ => Ok(Self::Own),
        }
    }
}

/// Whether `text` is a host in lower case, with or without a port. An address with capitals
/// names the same host, but would never be equal to the one the provider writes.
fn is_authority(text: &str) -> bool {
    let (host, port) = match text.rsplit_once(':') {
        // The colons of an IPv6 address stay inside its brackets.
        Some((host, port)) if !port.ends_with(']') => (host, Some(port)),
        _ => (text, None),
    };
    let host_reads = if host.starts_with('[') {
        host.ends_with(']')
    } else {
        !host.is_empty()
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            })
    };
    host_reads && port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0))
}

fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Whether `text`, in lower case, is the domain of an institution.
pub(super) fn is_domain(text: &str) -> bool {
    text.len() <= 253
        && text.contains('.')
        && text.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TENANT: &str = "0b5a7c1e-1111-4222-8333-444455556666";

    #[test]
    fn each_family_says_which_institution_in_its_own_way() {
        assert_eq!(
            Family::of("https://accounts.google.com"),
            Ok(Family::Google)
        );
        assert_eq!(
            Family::of(&format!("https://login.microsoftonline.com/{TENANT}/v2.0")),
            Ok(Family::Microsoft {
                tenant: TENANT.to_owned()
            })
        );
        for own in [
            "https://login.ficticia.example",
            "https://login.ficticia.example/realms/campus",
            "https://10.0.0.7:8443/cas/oidc",
            "https://[fd00::7]:8443/",
            // A name that only looks like Google's.
            "https://accounts.google.com.ficticia.example",
        ] {
            assert_eq!(Family::of(own), Ok(Family::Own), "{own}");
        }
    }

    #[test]
    fn an_address_that_serves_everybody_is_refused() {
        for shared in [
            "",
            "common/v2.0",
            "organizations/v2.0",
            "ficticia.example/v2.0",
        ] {
            let address = format!("https://login.microsoftonline.com/{shared}");
            let refused = Family::of(&address);
            assert_eq!(refused, Err(IssuerProblem::SharedTenant), "{address}");
        }
        for open in [
            "https://appleid.apple.com",
            "https://gitlab.com",
            "https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0",
        ] {
            assert_eq!(
                Family::of(open),
                Err(IssuerProblem::OpenToAnybody),
                "{open}"
            );
        }
    }

    #[test]
    fn what_is_not_an_issuer_is_refused() {
        assert_eq!(
            Family::of("http://login.example"),
            Err(IssuerProblem::NotHttps)
        );
        assert_eq!(
            Family::of("https://login.example/.well-known/openid-configuration"),
            Err(IssuerProblem::Document)
        );
        for wrong in [
            "",
            "login.example",
            "ftp://login.example",
            "https://",
            "https:///realms",
            "https://login.example?x=1",
            "https://login.example#x",
            "https://ana:senha@login.example",
            "https://Login.example",
            "https://login..example",
            "https://login.example:0",
            "https://login.example:porta",
            "https://login example",
        ] {
            assert_eq!(
                Family::of(wrong),
                Err(IssuerProblem::NotAnAddress),
                "{wrong}"
            );
        }
    }
}
