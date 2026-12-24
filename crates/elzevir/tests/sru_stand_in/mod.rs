// SPDX-License-Identifier: GPL-3.0-or-later
//! A local stand-in for an SRU server, for the pages that bring a record from a draft
//! source.

use std::io::{BufRead, BufReader, Write as _};
use std::net::TcpListener;

/// Two fictional records; the first has [`ISBN`].
pub(crate) const ANSWER: &str =
    include_str!("../../../elzevir-sources/tests/data/sru-1.2-two-records.xml");

/// The ISBN of the first record, "O rio das águas claras".
pub(crate) const ISBN: &str = "9780000000002";

/// A stand-in that answers every request with [`ANSWER`]: its address.
pub(crate) fn sru() -> String {
    sru_with(ANSWER.to_owned())
}

/// A stand-in that answers every request with `answer`: its address.
pub(crate) fn sru_with(answer: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/sru", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.trim_end().is_empty() {
                line.clear();
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
        }
    });
    url
}

/// The key of the first draft that `page` offers.
pub(crate) fn draft_key(page: &str) -> String {
    let (_, rest) = page.split_once("rascunho=").unwrap();
    rest.split_once('"').unwrap().0.to_owned()
}
