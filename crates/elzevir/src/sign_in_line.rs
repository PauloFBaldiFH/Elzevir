// SPDX-License-Identifier: GPL-3.0-or-later
//! The network by which Elzevir talks to the institution's sign-in
//! (docs/specs/operations/institutional-login.md, items 5 and 8).

use std::io;
use std::time::Duration;

use elzevir_identity::{Line, LineError, Request, Response};

use crate::draft_search::{NotPublic, is_cause, is_inside, public_agent};
use crate::http_client::secure_agent;

/// How long a provider has to answer each request: a person is waiting.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Longest answer read. The keys of a large institution take some tens of kilobytes.
const MAX_ANSWER: u64 = 1024 * 1024;

/// Connections by `https` alone, whose certificates are checked, that follow no address: the
/// secret goes where the provider's own document says, and to no other place.
pub(crate) struct WebLine {
    /// Reaches any address, for a provider of the library's own network.
    any: ureq::Agent,
    /// Reaches public addresses alone.
    public: ureq::Agent,
}

impl WebLine {
    /// The line, or why TLS cannot be set up.
    pub(crate) fn new() -> Result<Self, String> {
        let any = secure_agent(0, TIME_LIMIT)?;
        Ok(Self {
            public: public_agent(any.config().clone()),
            any,
        })
    }
}

impl Line for WebLine {
    fn send(&self, request: &Request, own_network: bool) -> Result<Response, LineError> {
        // Behind a proxy no name is looked up here, but an address written as one is.
        if !own_network && is_inside(&request.address) {
            return Err(LineError::NotPublic);
        }
        let agent = if own_network { &self.any } else { &self.public };
        let agent_name = concat!("Elzevir/", env!("CARGO_PKG_VERSION"));
        let authorization = request.authorization.as_ref();
        let sent = if let Some(form) = &request.form {
            let mut post = agent
                .post(&request.address)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .header("Accept", "application/json")
                .header("User-Agent", agent_name);
            if let Some(authorization) = authorization {
                post = post.header("Authorization", authorization.as_str());
            }
            post.config()
                .max_redirects(0)
                .max_redirects_will_error(false)
                .build()
                .send(form.as_str())
        } else {
            let mut get = agent
                .get(&request.address)
                .header("Accept", "application/json")
                .header("User-Agent", agent_name);
            if let Some(authorization) = authorization {
                get = get.header("Authorization", authorization.as_str());
            }
            get.config()
                .max_redirects(0)
                .max_redirects_will_error(false)
                .build()
                .call()
        };
        let mut answer = sent.map_err(|error| why(&error))?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_vec()
            .map_err(|error| why(&error))?;
        Ok(Response { status, body })
    }
}

/// Which of the three `error` is. What it says stays out of the page: it may have the address
/// of a computer of the library.
fn why(error: &ureq::Error) -> LineError {
    match error {
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) | ureq::Error::Pem(_) => LineError::Untrusted,
        ureq::Error::Io(error) if is_cause::<NotPublic>(error) => LineError::NotPublic,
        ureq::Error::Io(error)
            if is_cause::<rustls::Error>(error) || error.kind() == io::ErrorKind::InvalidData =>
        {
            LineError::Untrusted
        }
        _ => LineError::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    fn get(address: &str) -> Request {
        Request {
            address: address.to_owned(),
            authorization: None,
            form: None,
        }
    }

    #[test]
    fn an_address_of_the_own_network_is_asked_only_with_the_mark() {
        let line = WebLine::new().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("https://{}/", listener.local_addr().unwrap());
        assert_eq!(
            line.send(&get(&address), false).unwrap_err(),
            LineError::NotPublic
        );
        assert!(listener.accept().is_err(), "nothing went there");
        drop(listener);
        assert_eq!(
            line.send(&get(&address), true).unwrap_err(),
            LineError::Unreachable
        );
        // And nothing goes without a certificate.
        let plain = address.replace("https", "http");
        assert!(line.send(&get(&plain), true).is_err());
    }
}
