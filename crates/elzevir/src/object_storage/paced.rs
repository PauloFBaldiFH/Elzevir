// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the remote folder may take: what is sent has time by its size, so that a slow
//! line finishes it, and a line that stopped still ends.
use super::{FULL, SLOW};
use axum::http::{Request, Response, StatusCode};
use opendal::{Buffer, ErrorKind, HttpBody, HttpTransport};
use opendal_http_transport_reqwest::ReqwestTransport;
use std::time::Duration;

/// The time a transfer has.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    /// What any request has, and how long a download may bring nothing.
    pub(super) grace: Duration,
    /// Bytes a second of the slowest line that still finishes.
    pub(super) slowest: u64,
}

impl Pace {
    /// 16 KiB a second is about an eighth of a megabit: less than any line sold today gives,
    /// even shared by a whole school.
    pub(super) const USUAL: Self = Self {
        grace: Duration::from_mins(1),
        slowest: 16 * 1024,
    };

    /// The time to send or receive `bytes`.
    pub(super) const fn allows(self, bytes: u64) -> Duration {
        let sending = Duration::from_secs(bytes.div_ceil(self.slowest));
        self.grace.saturating_add(sending)
    }
}

/// A transport whose requests have the time of their size.
#[derive(Debug)]
pub(super) struct Paced {
    inner: ReqwestTransport,
    pace: Pace,
}

impl Paced {
    pub(super) const fn new(inner: ReqwestTransport) -> Self {
        Self::at(inner, Pace::USUAL)
    }

    pub(super) const fn at(inner: ReqwestTransport, pace: Pace) -> Self {
        Self { inner, pace }
    }
}

impl HttpTransport for Paced {
    async fn fetch(&self, request: Request<Buffer>) -> opendal::Result<Response<HttpBody>> {
        let bytes = u64::try_from(request.body().len()).unwrap_or(u64::MAX);
        let response = tokio::time::timeout(self.pace.allows(bytes), self.inner.fetch(request))
            .await
            .map_err(|_| opendal::Error::new(ErrorKind::Unexpected, SLOW))??;
        // What a WebDAV or an S3 server answers when the account or its disk is full.
        if response.status() == StatusCode::INSUFFICIENT_STORAGE {
            return Err(opendal::Error::new(ErrorKind::RateLimited, FULL));
        }
        Ok(response)
    }
}

#[cfg(test)]
#[path = "paced_tests.rs"]
mod tests;
