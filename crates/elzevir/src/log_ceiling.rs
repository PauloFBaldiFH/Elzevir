// SPDX-License-Identifier: GPL-3.0-or-later
//! How large the log of a day may get (docs/specs/operations/operational-logs.md, item 12).

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Past this size of the day's file, the lines of the protocols' requests stay out.
const REQUESTS: u64 = 16 * 1024 * 1024;
/// Past this one, every line does.
const ALL: u64 = 64 * 1024 * 1024;

/// How the line of a request of a protocol names its event.
const OF_REQUESTS: [&[u8]; 3] = [
    br#""event":"oai."#,
    br#""event":"sru."#,
    br#""event":"z3950."#,
];

/// Lets the lines of the log through to `inner` while the file of the day has room.
pub(crate) struct Ceiling<W> {
    inner: W,
    directory: PathBuf,
    requests: u64,
    all: u64,
    day: jiff::civil::Date,
    /// The size of the day's file.
    size: u64,
}

impl<W: Write> Ceiling<W> {
    /// For the files that `inner` writes in `directory`, one a day.
    pub(crate) fn new(inner: W, directory: &Path) -> Self {
        let day = today();
        Self {
            inner,
            directory: directory.to_owned(),
            requests: REQUESTS,
            all: ALL,
            day,
            size: size_of(directory, day),
        }
    }

    /// Writes `line`, or leaves it out when it does not fit. The first one left
    /// out at each of the two sizes leaves in its place a line that says so.
    fn pass(&mut self, line: &[u8]) -> io::Result<()> {
        let of_request = OF_REQUESTS
            .iter()
            .any(|event| line.windows(event.len()).any(|part| part == *event));
        let (limit, lines) = if of_request {
            (self.requests, "requests")
        } else {
            (self.all, "all")
        };
        let after = self.size.saturating_add(length(line));
        if after <= limit {
            self.inner.write_all(line)?;
            self.size = after;
            return Ok(());
        }
        if self.size < limit {
            let notice = reached(lines);
            self.inner.write_all(notice.as_bytes())?;
            // Counted as full from here, so that it is said once.
            self.size = limit.max(self.size.saturating_add(length(notice.as_bytes())));
        }
        Ok(())
    }
}

impl<W: Write> Write for Ceiling<W> {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let day = today();
        if day != self.day {
            self.day = day;
            self.size = size_of(&self.directory, day);
        }
        self.pass(line)?;
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// The day of the file in use, which changes at midnight UTC.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date()
}

/// What the file of `day` already has; nothing when it is still to be made.
fn size_of(directory: &Path, day: jiff::civil::Date) -> u64 {
    std::fs::metadata(directory.join(format!("elzevir.{day}.jsonl")))
        .map_or(0, |metadata| metadata.len())
}

fn length(line: &[u8]) -> u64 {
    u64::try_from(line.len()).unwrap_or(u64::MAX)
}

/// The line that says that no more `lines` go into the file of the day.
fn reached(lines: &str) -> String {
    let now = jiff::Timestamp::now();
    format!(
        r#"{{"timestamp":"{now}","level":"WARN","fields":{{"message":"the log of the day is full; these lines are left out until midnight UTC","institution":"local","event":"log.full","lines":"{lines}"}},"target":"elzevir::ops"}}"#
    ) + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST: &[u8] = b"{\"fields\":{\"event\":\"oai.request\"}}\n";
    const FAILURE: &[u8] = b"{\"fields\":{\"event\":\"store.failed\"}}\n";

    fn ceiling(directory: &Path) -> Ceiling<std::fs::File> {
        let path = directory.join(format!("elzevir.{}.jsonl", today()));
        let file = (std::fs::OpenOptions::new().create(true).append(true))
            .open(path)
            .unwrap();
        Ceiling {
            requests: 4_000,
            all: 8_000,
            ..Ceiling::new(file, directory)
        }
    }

    fn text(directory: &Path) -> String {
        std::fs::read_to_string(directory.join(format!("elzevir.{}.jsonl", today()))).unwrap()
    }

    #[test]
    fn thousands_of_requests_stop_at_their_ceiling_and_leave_room_for_the_rest() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = ceiling(directory.path());
        for _ in 0..5_000 {
            log.write_all(REQUEST).unwrap();
        }
        let requests = text(directory.path());
        assert!(requests.len() < 4_400, "{}", requests.len());
        assert_eq!(requests.matches("log.full").count(), 1);
        let last: serde_json::Value =
            serde_json::from_str(requests.lines().last().unwrap()).unwrap();
        assert_eq!(last["fields"]["lines"], "requests");
        // What failed still enters, up to the larger ceiling.
        log.write_all(FAILURE).unwrap();
        assert!(text(directory.path()).ends_with(std::str::from_utf8(FAILURE).unwrap()));
        for _ in 0..5_000 {
            log.write_all(FAILURE).unwrap();
            log.write_all(REQUEST).unwrap();
        }
        // A server that starts again goes on from the size the file has.
        let mut again = ceiling(directory.path());
        for _ in 0..50 {
            again.write_all(REQUEST).unwrap();
            again.write_all(FAILURE).unwrap();
        }
        let all = text(directory.path());
        assert!(all.len() < 8_400, "{}", all.len());
        assert_eq!(all.matches(r#""lines":"all""#).count(), 1);
        assert_eq!(all.matches(r#""lines":"requests""#).count(), 1);
        // The next day starts empty.
        again.day = today().yesterday().unwrap();
        std::fs::write(
            directory.path().join(format!("elzevir.{}.jsonl", today())),
            "",
        )
        .unwrap();
        again.write_all(REQUEST).unwrap();
        assert_eq!(text(directory.path()).as_bytes(), REQUEST);
    }
}
