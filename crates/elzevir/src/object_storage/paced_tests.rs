// SPDX-License-Identifier: GPL-3.0-or-later
use super::super::{FULL, PART, SLOW, UNCONFIRMED, damaged_object, hash, put};
use super::*;
use axum::{Router, body::Bytes, http::Method, routing::any};
use opendal::{HttpTransporter, Operator, services::Webdav};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const QUICK: Pace = Pace {
    grace: Duration::from_millis(400),
    slowest: 1024,
};

#[test]
fn a_part_has_time_on_the_lines_that_schools_have() {
    for megabits in [1, 2, 4] {
        // Half a megabit, one and two, in bytes a second.
        let line = megabits * 1_000_000 / 2 / 8;
        let needed = Duration::from_secs(PART.div_ceil(line));
        assert!(Pace::USUAL.allows(PART) > needed, "{line}");
    }
    assert_eq!(Pace::USUAL.allows(0), Duration::from_mins(1));
    assert!(Pace::USUAL.allows(PART) < Duration::from_mins(10));
}

/// What a server on this computer does with a file that is sent to it.
#[derive(Clone, Copy)]
enum Does {
    Answers(StatusCode, Duration),
    Stops,
}

/// Sends `bytes` to a folder that is empty and says so after: the outcome, and how many
/// times the file was sent.
async fn send(bytes: &[u8], does: Does) -> (Result<(), String>, usize) {
    let uploads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&uploads);
    let handler = move |method: Method, _: Bytes| {
        let uploads = Arc::clone(&counted);
        async move {
            if method != Method::PUT {
                return StatusCode::NOT_FOUND;
            }
            uploads.fetch_add(1, Ordering::SeqCst);
            match does {
                Does::Answers(status, after) => {
                    tokio::time::sleep(after).await;
                    status
                }
                Does::Stops => std::future::pending().await,
            }
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let service = Router::new().fallback(any(handler));
    let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    drop(rustls::crypto::ring::default_provider().install_default());
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let transport = Paced::at(ReqwestTransport::new(client), QUICK);
    let op = Operator::new(
        Webdav::default()
            .endpoint(&endpoint)
            .disable_create_dir(true),
    )
    .unwrap();
    let context = op
        .context()
        .with_http_transport(HttpTransporter::new(transport));
    let result = put(&op.with_context(context), bytes.to_vec(), &hash(bytes)).await;
    server.abort();
    (result, uploads.load(Ordering::SeqCst))
}

#[tokio::test]
async fn a_line_that_stopped_is_said_to_be_slow_and_nothing_is_sent_twice() {
    let (result, uploads) = send(b"archive", Does::Stops).await;
    assert_eq!(result.unwrap_err(), SLOW);
    assert_eq!(uploads, 1);
}

#[tokio::test]
async fn a_large_part_has_more_time_than_a_question() {
    let late = Does::Answers(StatusCode::CREATED, Duration::from_secs(2));
    // A small file took too long; one of four kilobytes has three seconds more, arrives, and
    // is then looked for, in vain: this server keeps nothing.
    assert_eq!(send(b"small", late).await.0.unwrap_err(), SLOW);
    assert_eq!(send(&[1; 4096], late).await.0.unwrap_err(), UNCONFIRMED);
}

#[tokio::test]
async fn a_full_account_is_said_to_be_full() {
    let full = Does::Answers(StatusCode::INSUFFICIENT_STORAGE, Duration::ZERO);
    let (result, uploads) = send(b"archive", full).await;
    assert_eq!(result.unwrap_err(), FULL);
    assert_eq!(uploads, 1);
}

#[test]
fn only_a_damaged_object_has_a_name_to_delete() {
    let error = super::super::damaged("abc.v1.3");
    assert_eq!(damaged_object(&error), Some("abc.v1.3"));
    assert_eq!(damaged_object(SLOW), None);
}
