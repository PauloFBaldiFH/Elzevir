// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use axum::{
    Router,
    body::{Body, Bytes},
    http::{Method, Response, StatusCode},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[tokio::test]
async fn interrupted_download_leaves_folder_clean_and_can_be_retried() {
    let archive = Bytes::from(vec![0x5a; 256 * 1024]);
    let digest = hash(&archive);
    let interrupt = Arc::new(AtomicBool::new(true));
    let handler = {
        let interrupt = Arc::clone(&interrupt);
        let archive = archive.clone();
        move |method: Method, uri: axum::http::Uri| {
            let interrupt = Arc::clone(&interrupt);
            let archive = archive.clone();
            async move {
                let size = archive.len();
                if method.as_str() == "PROPFIND" {
                    let xml = format!(
                        r#"<multistatus xmlns="DAV:"><response><href>{}</href><propstat><prop><resourcetype/><getcontentlength>{size}</getcontentlength></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#,
                        uri.path()
                    );
                    return Response::builder()
                        .status(207)
                        .body(Body::from(xml))
                        .unwrap();
                }
                assert_eq!(method, Method::GET);
                let body = if interrupt.load(Ordering::SeqCst) {
                    let partial = archive.slice(..size / 2);
                    let chunks = futures_util::stream::iter([
                        Ok(partial),
                        Err(std::io::ErrorKind::ConnectionReset.into()),
                    ]);
                    Body::from_stream(futures_util::StreamExt::then(
                        chunks,
                        |chunk: std::io::Result<Bytes>| async move {
                            if chunk.is_err() {
                                tokio::time::sleep(Duration::from_millis(20)).await;
                            }
                            chunk
                        },
                    ))
                } else {
                    Body::from(archive)
                };
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-length", size)
                    .body(body)
                    .unwrap()
            }
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let service = Router::new().route(&format!("/{digest}"), axum::routing::any(handler));
    let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let op = Operator::new(Webdav::default().endpoint(&endpoint)).unwrap();
    drop(rustls::crypto::ring::default_provider().install_default());
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let ctx = op.context().with_http_transport(HttpTransporter::new(
        opendal_http_transport_reqwest::ReqwestTransport::new(client),
    ));
    let op = op.with_context(ctx);
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("archive.age");
    assert!(get(&op, &digest, &output).await.is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    interrupt.store(false, Ordering::SeqCst);
    get(&op, &digest, &output).await.unwrap();
    assert_eq!(std::fs::read(output).unwrap(), archive.as_ref());
    server.abort();
}
