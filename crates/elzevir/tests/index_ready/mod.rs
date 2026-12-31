// SPDX-License-Identifier: GPL-3.0-or-later
//! The server answers before its indexer has read what the library already had, so a search
//! asked at once on a slow machine finds nothing. The tests that search wait here for the
//! first reading, which the health address tells.
#![allow(
    dead_code,
    reason = "each test binary that declares this module uses only part of it"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

/// Waits until the server that writes its output to `log` has read the whole library into
/// the index once. A reading that failed also ends the wait: the test then says what is wrong.
pub(crate) fn wait(log: &Path) {
    let deadline = Instant::now() + Duration::from_mins(2);
    loop {
        let output = std::fs::read_to_string(log).unwrap();
        let health = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: health on http://"))
            .and_then(|address| address.strip_suffix("/health"));
        if let Some(address) = health
            && !starting(address.parse().unwrap())
        {
            return;
        }
        assert!(Instant::now() < deadline, "no first reading: {output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until the automatic tasks that run as the server on `data` starts have ended. They
/// write while the first pages are already answered: one of them takes ended loans off the
/// history of a patron, and each write brings to the index what changed before it.
pub(crate) fn first_round(data: &Path) {
    let deadline = Instant::now() + Duration::from_mins(1);
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    database.busy_timeout(Duration::from_secs(5)).unwrap();
    let ended = "SELECT EXISTS (SELECT 1 FROM task_runs
                                WHERE task = 'patrons.retention' AND outcome = 'done')";
    while !database
        .query_row(ended, [], |row| row.get::<_, bool>(0))
        .unwrap()
    {
        assert!(Instant::now() < deadline, "the first round did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn starting(health: SocketAddr) -> bool {
    let mut stream = TcpStream::connect_timeout(&health, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    stream.write_all(b"GET /health HTTP/1.0\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.contains("\"indexer\":"), "{answer}");
    answer.contains("\"indexer\":\"starting\"")
}
