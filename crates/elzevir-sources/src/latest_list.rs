// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the starting list the project publishes
//! (docs/specs/catalog/copy-cataloging.md, item 40f).

use std::time::Duration;

use elzevir_app::server_discovery::{
    LATEST_LIST, LatestList, LatestProblem, StartingList, read_starting_list,
};

use crate::Transport;

/// The time the list has to come.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// The list, read over `transport`.
#[derive(Debug)]
pub struct WebLatestList<T>(pub T);

impl<T: Transport + Send + Sync> LatestList for WebLatestList<T> {
    fn latest(&self) -> Result<StartingList, LatestProblem> {
        let answer = self
            .0
            .get_as(LATEST_LIST, "application/json", TIME_LIMIT)
            .map_err(|_| LatestProblem::NoResponse)?;
        if !(200..300).contains(&answer.status) {
            return Err(LatestProblem::Status(answer.status));
        }
        str::from_utf8(&answer.body)
            .ok()
            .and_then(|text| read_starting_list(text).ok())
            .ok_or(LatestProblem::Unreadable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HttpAnswer, TransportError};

    struct Site(u16, &'static str);

    impl Transport for Site {
        fn get(
            &self,
            url: &str,
            authorization: Option<&str>,
            own_network: bool,
            _: Duration,
        ) -> Result<HttpAnswer, TransportError> {
            assert_eq!((url, authorization), (LATEST_LIST, None));
            assert!(!own_network, "only public addresses");
            if self.0 == 0 {
                return Err(TransportError::NoResponse);
            }
            Ok(HttpAnswer {
                status: self.0,
                body: self.1.as_bytes().to_vec(),
                retry_after: None,
                moved_to: None,
            })
        }
    }

    #[test]
    fn the_list_is_read_or_says_why_not() {
        let list = r#"{"servers": [{"name": "Alfa", "kind": "z3950", "host": "alfa.example.br",
            "database": "books", "published": "https://a.example", "added": "2026-12-05"}]}"#;
        let read = WebLatestList(Site(200, list)).latest().unwrap();
        assert_eq!(read.read.lines[0].name, "Alfa");
        assert_eq!(read.evidence.len(), 1);
        for (site, why) in [
            (Site(0, ""), LatestProblem::NoResponse),
            (Site(404, list), LatestProblem::Status(404)),
            (Site(200, "<html>"), LatestProblem::Unreadable),
            (Site(200, "[]"), LatestProblem::Unreadable),
        ] {
            assert_eq!(WebLatestList(site).latest(), Err(why));
        }
    }
}
