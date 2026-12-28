// SPDX-License-Identifier: GPL-3.0-or-later
//! The network by which a message goes to the system of a partner library
//! (docs/specs/circulation/interlibrary-loan.md, items 114 and 119).

use std::io;
use std::time::Duration;

use elzevir::partner_systems::{Line, Posted};
use elzevir_sources::iso18626::MAX_ANSWER_BYTES;

use crate::draft_search::{is_inside, public_agent};
use crate::http_client::secure_agent;

/// How long a partner's system has to answer.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// Connections by `https` alone, whose certificates are checked, that follow no address.
pub(crate) struct WebLine {
    /// Reaches any address, for a system of the library's own network.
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
    fn post(&self, address: &str, own_network: bool, message: &str) -> Posted {
        // Behind a proxy no name is looked up here, but an address written as one is.
        if !own_network && is_inside(address) {
            return Posted::NotSent;
        }
        let agent = if own_network { &self.any } else { &self.public };
        let sent = agent
            .post(address)
            .header("Content-Type", "application/xml; charset=utf-8")
            .header("User-Agent", concat!("Elzevir/", env!("CARGO_PKG_VERSION")))
            .config()
            // The message has the security code: it goes to this address and to no other.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .send(message);
        let mut response = match sent {
            Ok(response) => response,
            Err(error) if never_went(&error) => return Posted::NotSent,
            Err(_) => return Posted::Unanswered,
        };
        let status = response.status().as_u16();
        let limit = u64::try_from(MAX_ANSWER_BYTES).unwrap_or(u64::MAX);
        match response.body_mut().with_config().limit(limit).read_to_vec() {
            Ok(body) => Posted::Answered { status, body },
            Err(_) => Posted::Unanswered,
        }
    }
}

/// Whether `error` came before the message: the address was not found, was not allowed, or
/// did not take the connection. Any other may have come after it.
fn never_went(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::HostNotFound
        | ureq::Error::BadUri(_)
        | ureq::Error::RequireHttpsOnly(_)
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_)
        | ureq::Error::Pem(_)
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_)
        | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => true,
        ureq::Error::Io(error) => {
            error.kind() == io::ErrorKind::ConnectionRefused
                || crate::draft_search::is_cause::<crate::draft_search::NotPublic>(error)
                || crate::draft_search::is_cause::<rustls::Error>(error)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    /// A line that also speaks plain `http`, for a server of the test.
    fn plain() -> WebLine {
        let any = crate::http_client::agent(0, Duration::from_secs(5), false).unwrap();
        // The proxy of the machine is not for a server of the test.
        let config = any.config().clone();
        let config = ureq::Agent::config_builder()
            .tls_config(config.tls_config().clone())
            .http_status_as_error(false)
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        WebLine {
            any: config.clone().into(),
            public: public_agent(config),
        }
    }

    /// The address of a server that takes one message, and answers with `answer`.
    fn answering(answer: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/iso18626", listener.local_addr().unwrap());
        let taken = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut taken = Vec::new();
            let mut part = [0; 1024];
            while !taken.ends_with(b"</a>") {
                let read = stream.read(&mut part).unwrap();
                assert!(read > 0, "the message ended early");
                taken.extend_from_slice(&part[..read]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(taken).unwrap()
        });
        (address, taken)
    }

    fn http(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_message_goes_once_and_what_comes_back_is_the_answer() {
        for status in ["201 Created", "400 Bad Request", "302 Found"] {
            let (address, taken) = answering(http(status, "<b/>"));
            let posted = plain().post(&address, true, "<a>x</a>");
            let number: u16 = status.split(' ').next().unwrap().parse().unwrap();
            assert_eq!(
                posted,
                Posted::Answered {
                    status: number,
                    body: b"<b/>".to_vec()
                }
            );
            let taken = taken.join().unwrap().to_lowercase();
            assert!(taken.starts_with("post /iso18626 "), "{taken}");
            assert!(taken.contains("content-type: application/xml"), "{taken}");
        }
    }

    #[test]
    fn an_answer_cut_short_or_too_long_may_have_the_message() {
        let long = "x".repeat(MAX_ANSWER_BYTES + 1);
        for answer in [String::new(), http("200 OK", &long)] {
            let (address, taken) = answering(answer);
            assert_eq!(plain().post(&address, true, "<a>x</a>"), Posted::Unanswered);
            taken.join().unwrap();
        }
    }

    #[test]
    fn an_address_not_reached_or_not_public_gets_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        // Only with the mark of the library's own network does it go there.
        assert_eq!(plain().post(&address, false, "<a>x</a>"), Posted::NotSent);
        let named = address.replace("127.0.0.1", "localhost");
        assert_eq!(plain().post(&named, false, "<a>x</a>"), Posted::NotSent);
        drop(listener);
        assert_eq!(plain().post(&address, true, "<a>x</a>"), Posted::NotSent);
        // The line of the program refuses what is not `https`.
        let line = WebLine::new().unwrap();
        assert_eq!(line.post(&address, true, "<a>x</a>"), Posted::NotSent);
    }
}
