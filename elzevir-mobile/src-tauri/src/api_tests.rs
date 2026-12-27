// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests against a small server on this machine.
#![allow(clippy::unwrap_used, reason = "tests may unwrap")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::*;

/// The contract Elzevir publishes today, read from the server's own source, so
/// the app and the server cannot drift apart unseen.
const TODAY: &str = include_str!("../../../crates/elzevir-web/src/api/openapi.json");
const FUTURE: &str = r#"{"info":{"title":"Elzevir API"},"paths":{
    "/api/v1/items/barcode/{barcode}":{},"/api/v1/records/{id}/cover":{},
    "/api/v1/inventory/batch":{}}}"#;

struct Request {
    line: String,
    key: Option<String>,
    body: Vec<u8>,
}

/// Answers each request with the first route its line starts with, else 404.
fn server(routes: Vec<(&'static str, u16, &'static str)>) -> (ServerConfig, Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = ServerConfig {
        base_url: format!("http://{}", listener.local_addr().unwrap()),
        api_token: Some("key".to_owned()),
        unit_id: Some("7".to_owned()),
    };
    let (seen, requests) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let (mut key, mut length) = (None, 0);
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let Some((name, value)) = header.trim().split_once(": ") else {
                    break;
                };
                match name.to_ascii_lowercase().as_str() {
                    "authorization" => key = Some(value.to_owned()),
                    "content-length" => length = value.parse().unwrap(),
                    _ => {}
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let (status, content) = routes
                .iter()
                .find(|(route, ..)| line.starts_with(route))
                .map_or((404, r#"{"error":"not_found"}"#), |(_, s, c)| (*s, *c));
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{content}",
                content.len()
            )
            .unwrap();
            // The test may have ended with its answer in hand.
            let _ = seen.send(Request { line, key, body });
        }
    });
    (config, requests)
}

#[tokio::test]
async fn todays_server_connects_and_offers_none_of_the_three() {
    let (config, requests) = server(vec![("GET /api/v1/openapi.json ", 200, TODAY)]);
    let http = client().unwrap();
    let found = test_connection(&http, &config).await.unwrap();
    assert!(!found.lookup && !found.cover && !found.inventory);
    assert_eq!(requests.recv().unwrap().key, None);
    assert_eq!(
        lookup(&http, &config, "101").await,
        Err(AppError::NotOffered)
    );
    assert_eq!(
        upload_cover(&http, &config, "1", vec![1]).await,
        Err(AppError::NotOffered)
    );
    assert_eq!(
        sync_inventory(&http, &config, &[]).await,
        Err(AppError::NotOffered)
    );
}

#[tokio::test]
async fn a_server_with_the_routes_is_used_with_the_key() {
    let item = r#"{"record_id":"1","barcode":"10 1","title":"Dom Casmurro",
        "author":null,"call_number":null,"status":"available"}"#;
    let (config, requests) = server(vec![
        ("GET /api/v1/openapi.json ", 200, FUTURE),
        ("GET /api/v1/items/barcode/10%201 ", 200, item),
        ("POST /api/v1/records/1/cover ", 201, ""),
        (
            "POST /api/v1/inventory/batch ",
            200,
            r#"{"accepted":0,"duplicates":0}"#,
        ),
    ]);
    let http = client().unwrap();
    let found = test_connection(&http, &config).await.unwrap();
    assert!(found.lookup && found.cover && found.inventory);
    requests.recv().unwrap();

    let item = lookup(&http, &config, " 10 1 ").await.unwrap();
    assert_eq!(item.title, "Dom Casmurro");
    assert_eq!(requests.recv().unwrap().key.as_deref(), Some("Bearer key"));

    upload_cover(&http, &config, "1", b"JPEG".to_vec())
        .await
        .unwrap();
    let sent = requests.recv().unwrap();
    assert!(sent.line.starts_with("POST "));
    assert!(sent.body.windows(4).any(|part| part == b"JPEG"));

    sync_inventory(&http, &config, &[]).await.unwrap();
    let batch: Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(batch["unit_id"], "7");

    assert_eq!(lookup(&http, &config, "999").await, Err(AppError::NotFound));
}

#[tokio::test]
async fn refusals_keep_their_reason() {
    let (config, _requests) = server(vec![
        ("GET /api/v1/items/barcode/1 ", 401, ""),
        ("GET /api/v1/items/barcode/2 ", 500, ""),
        ("GET /api/v1/items/barcode/3 ", 200, "<html>"),
        (
            "GET /api/v1/openapi.json ",
            200,
            r#"{"info":{"title":"Other"}}"#,
        ),
    ]);
    let http = client().unwrap();
    for (code, reason) in [
        ("1", AppError::AccessRefused),
        ("2", AppError::Server { status: 500 }),
        ("3", AppError::UnexpectedAnswer),
        ("4", AppError::NotElzevir),
        (" ", AppError::EmptyBarcode),
    ] {
        assert_eq!(lookup(&http, &config, code).await, Err(reason));
    }
}

#[tokio::test]
async fn silence_and_nobody_are_told_apart() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = ServerConfig {
        base_url: format!("http://{}", listener.local_addr().unwrap()),
        ..ServerConfig::default()
    };
    let http = Client::builder()
        .timeout(Duration::from_millis(200))
        .build()
        .unwrap();
    assert_eq!(
        test_connection(&http, &config).await,
        Err(AppError::TooSlow)
    );
    drop(listener);
    assert_eq!(
        test_connection(&http, &config).await,
        Err(AppError::Unreachable)
    );
}
