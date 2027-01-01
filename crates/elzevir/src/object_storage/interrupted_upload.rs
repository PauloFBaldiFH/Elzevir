// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use axum::{Router, body::Bytes, http::Method, routing::any};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

/// Discard the acknowledgement after the local server has handled the PUT.
#[derive(Debug)]
struct LostAcknowledgement(opendal_http_transport_reqwest::ReqwestTransport);

impl HttpTransport for LostAcknowledgement {
    async fn fetch(&self, request: Request<Buffer>) -> opendal::Result<Response<HttpBody>> {
        let upload = request.method() == Method::PUT;
        let response = self.0.fetch(request).await?;
        if upload && response.status().is_success() {
            return Err(opendal::Error::new(ErrorKind::Unexpected, "response lost"));
        }
        Ok(response)
    }
}

#[tokio::test]
async fn lost_upload_acknowledgement_requires_matching_remote_bytes() {
    for (stored, expected) in [
        (Some(b"managed archive".as_slice()), Ok(())),
        (
            Some(b"damaged".as_slice()),
            Err(damaged(&hash(b"managed archive"))),
        ),
        // The folder is there: it is the copy that did not arrive.
        (None, Err(UNCONFIRMED.to_owned())),
    ] {
        let bytes = b"managed archive";
        let digest = hash(bytes);
        let content = Arc::new(Mutex::new(None::<Bytes>));
        let uploads = Arc::new(AtomicUsize::new(0));
        let handler = {
            let content = Arc::clone(&content);
            let uploads = Arc::clone(&uploads);
            move |method: Method, uri: axum::http::Uri, body: Bytes| {
                let content = Arc::clone(&content);
                let uploads = Arc::clone(&uploads);
                async move {
                    let mut file = content.lock().unwrap();
                    match method {
                        Method::PUT => {
                            assert_eq!(body.as_ref(), bytes);
                            uploads.fetch_add(1, Ordering::SeqCst);
                            *file = stored.map(Bytes::from_static);
                            (StatusCode::CREATED, Bytes::new())
                        }
                        Method::GET => file
                            .clone()
                            .map_or((StatusCode::NOT_FOUND, Bytes::new()), |body| {
                                (StatusCode::OK, body)
                            }),
                        _ if method.as_str() == "PROPFIND" => match file.as_ref() {
                            None => (StatusCode::NOT_FOUND, Bytes::new()),
                            Some(file) => {
                                let xml = format!(
                                    r#"<multistatus xmlns="DAV:"><response><href>{}</href><propstat><prop><resourcetype/><getcontentlength>{}</getcontentlength></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#,
                                    uri.path(),
                                    file.len()
                                );
                                (StatusCode::MULTI_STATUS, Bytes::from(xml))
                            }
                        },
                        _ => (StatusCode::METHOD_NOT_ALLOWED, Bytes::new()),
                    }
                }
            }
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let service = Router::new().route(&format!("/{digest}"), any(handler));
        let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        let op = Operator::new(
            Webdav::default()
                .endpoint(&endpoint)
                .disable_create_dir(true),
        )
        .unwrap();
        drop(rustls::crypto::ring::default_provider().install_default());
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let ctx = op
            .context()
            .with_http_transport(HttpTransporter::new(LostAcknowledgement(
                opendal_http_transport_reqwest::ReqwestTransport::new(client),
            )));
        let result = put(&op.with_context(ctx), bytes.to_vec(), &digest).await;
        assert_eq!(result, expected);
        assert_eq!(uploads.load(Ordering::SeqCst), 1);
        server.abort();
    }
}
