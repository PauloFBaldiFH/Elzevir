// SPDX-License-Identifier: GPL-3.0-or-later
//! The server answers before its indexer has read what the library already had, so a search
//! asked at once on a slow machine finds nothing. The tests that search wait here for the
//! first reading, which the health address tells.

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
