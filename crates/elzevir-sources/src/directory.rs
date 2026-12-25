// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the pages that publish servers, as their sites ask
//! (docs/specs/catalog/copy-cataloging.md, items 36 and 36a).

use std::sync::Mutex;
use std::time::Duration;

use elzevir_app::server_discovery::{
    PageProblem, Published, ServerDirectory, may_read, read_directory,
};

use crate::Transport;

/// The time one page has.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// The directories, read over `transport`. The `robots.txt` of a site is asked for once.
#[derive(Debug, Default)]
pub struct WebDirectories<T> {
    transport: T,
    /// The site last read, and what it lets a program read.
    robots: Mutex<Option<(String, String)>>,
}

impl<T: Transport> WebDirectories<T> {
    /// The directories read over `transport`.
    #[must_use]
    pub const fn new(transport: T) -> Self {
        Self {
            transport,
            robots: Mutex::new(None),
        }
    }

    /// The `robots.txt` of `site`. A site without one lets everything be read; one that
    /// does not answer is not read (RFC 9309, section 2.3.1).
    fn robots(&self, site: &str) -> Result<String, PageProblem> {
        let mut kept = self
            .robots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((known, robots)) = kept.as_ref()
            && known == site
        {
            return Ok(robots.clone());
        }
        let address = format!("{site}/robots.txt");
        let answer = self
            .transport
            .get_as(&address, "text/plain", TIME_LIMIT)
            .map_err(|_| PageProblem::NoResponse)?;
        let robots = match answer.status {
            200..300 => String::from_utf8_lossy(&answer.body).into_owned(),
            400..500 => String::new(),
            _ => return Err(PageProblem::NotAllowed),
        };
        *kept = Some((site.to_owned(), robots.clone()));
        Ok(robots)
    }
}

impl<T: Transport + Send + Sync> ServerDirectory for WebDirectories<T> {
    fn published_at(&self, address: &str) -> Result<Vec<Published>, PageProblem> {
        let (scheme, rest) = address.split_once("://").ok_or(PageProblem::NotAllowed)?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let robots = self.robots(&format!("{scheme}://{host}"))?;
        if !may_read(&robots, &format!("/{path}")) {
            return Err(PageProblem::NotAllowed);
        }
        let answer = self
            .transport
            .get_as(address, "text/html", TIME_LIMIT)
            .map_err(|_| PageProblem::NoResponse)?;
        if !(200..300).contains(&answer.status) {
            return Err(PageProblem::Status(answer.status));
        }
        Ok(read_directory(
            &String::from_utf8_lossy(&answer.body),
            address,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HttpAnswer, TransportError};

    /// A site with a `robots.txt` of this status and text, and one page.
    struct Site {
        robots: (u16, &'static str),
        asked: Mutex<Vec<String>>,
    }

    impl Transport for Site {
        fn get(
            &self,
            url: &str,
            _: Option<&str>,
            own_network: bool,
            _: Duration,
        ) -> Result<HttpAnswer, TransportError> {
            assert!(!own_network, "only public addresses");
            self.asked.lock().unwrap().push(url.to_owned());
            let (status, body) = match url {
                "https://directory.example/robots.txt" => self.robots,
                "https://directory.example/k" => (
                    200,
                    "<table><tr><th>Address<th>Port<th>Database\
                     <tr><td>opac.example.org<td>210<td>books</table>",
                ),
                _ => (404, ""),
            };
            Ok(HttpAnswer {
                status,
                body: body.as_bytes().to_vec(),
                retry_after: None,
                moved_to: None,
            })
        }
    }

    fn site(status: u16, robots: &'static str) -> WebDirectories<Site> {
        WebDirectories::new(Site {
            robots: (status, robots),
            asked: Mutex::default(),
        })
    }

    /// Item 36.
    #[test]
    fn a_page_is_read_only_where_its_site_lets_programs_read() {
        let page = "https://directory.example/k";
        for (status, robots, expected) in [
            (200, "User-agent: *\nDisallow: /admin/", Ok(1)),
            (404, "", Ok(1)),
            (
                200,
                "User-agent: *\nDisallow: /",
                Err(PageProblem::NotAllowed),
            ),
            (503, "", Err(PageProblem::NotAllowed)),
        ] {
            let site = site(status, robots);
            let found = site.published_at(page).map(|found| found.len());
            assert_eq!(found, expected, "{status} {robots}");
            let asked = site.transport.asked.lock().unwrap().len();
            assert_eq!(asked, if expected.is_ok() { 2 } else { 1 });
        }
        let site = site(200, "");
        assert!(site.published_at(page).is_ok());
        let missing = site.published_at("https://directory.example/none");
        assert_eq!(missing, Err(PageProblem::Status(404)));
        let asked = site.transport.asked.lock().unwrap();
        let robots = asked.iter().filter(|url| url.ends_with("robots.txt"));
        assert_eq!(robots.count(), 1, "asked for once");
    }
}
