// SPDX-License-Identifier: GPL-3.0-or-later
//! How a repository file is sent: attached or shown in the browser, whole or one byte
//! range (docs/specs/repository/deposit.md, stage 5, items 13 and 14).

use std::io::{self, Read};

use axum::body::Body;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::repository::{Download, viewable_inline};
use elzevir_web_templates::url_encode;
use tokio::sync::OwnedSemaphorePermit;

/// What part of a file a `Range` header asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Span {
    /// The whole file: no range, several ranges, or a range that cannot be read.
    Whole,
    /// The bytes from `first` to `last`, both included.
    Part {
        /// First byte.
        first: u64,
        /// Last byte.
        last: u64,
    },
    /// A range that starts past the end of the file.
    Unsatisfiable,
}

/// The span of `range` in a file of `length` bytes. Only one range in bytes is honoured;
/// anything else is read as the whole file (item 14).
pub(crate) fn span(range: Option<&str>, length: u64) -> Span {
    let Some(spec) = range.and_then(|range| range.trim().strip_prefix("bytes=")) else {
        return Span::Whole;
    };
    if spec.contains(',') {
        return Span::Whole;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return Span::Whole;
    };
    let number = |text: &str| {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u64>().ok())
            .flatten()
    };
    match (first.is_empty(), number(first), number(last)) {
        // `-n`: the last n bytes.
        (true, _, Some(suffix)) => {
            if suffix == 0 || length == 0 {
                Span::Unsatisfiable
            } else {
                Span::Part {
                    first: length - suffix.min(length),
                    last: length - 1,
                }
            }
        }
        (false, Some(first), last) if last.is_some() || last_is_open(spec) => {
            if last.is_some_and(|last| last < first) {
                Span::Whole
            } else if first >= length {
                Span::Unsatisfiable
            } else {
                Span::Part {
                    first,
                    last: last.map_or(length - 1, |last| last.min(length - 1)),
                }
            }
        }
        _ => Span::Whole,
    }
}

/// Whether `spec` (`first-last`) leaves its end open, as in `100-`.
fn last_is_open(spec: &str) -> bool {
    spec.trim().ends_with('-')
}

/// How the browser receives the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Delivery {
    /// Saved as a file.
    Attachment,
    /// Shown in the browser when its type allows (item 13), else saved.
    View,
}

/// The answer that sends `download`, holding `permit` until the transfer ends.
pub(crate) fn respond(
    download: Download,
    permit: OwnedSemaphorePermit,
    method: &Method,
    delivery: Delivery,
    range: Option<&HeaderValue>,
) -> Response {
    let length = download.bytes;
    let name = download
        .name
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 255 && !s.chars().any(char::is_control))
        .unwrap_or("download");
    let shown = match delivery {
        Delivery::View => viewable_inline(&download.media_type),
        Delivery::Attachment => None,
    };
    let (content_type, disposition) = match shown {
        Some(media_type) => (media_type, "inline"),
        None => ("application/octet-stream", "attachment"),
    };
    let mut headers = vec![
        (header::CONTENT_TYPE, content_type.to_owned()),
        (
            header::CONTENT_DISPOSITION,
            format!("{disposition}; filename*=UTF-8''{}", url_encode(name)),
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        (header::ACCEPT_RANGES, "bytes".to_owned()),
    ];
    // A file shown inline opens in a panel of the record page, so only this site may frame
    // it. An image cannot run scripts, and the sandbox keeps it that way; a sandboxed PDF
    // can stop the browser's own viewer, so it gets none (item 13).
    if let Some(media_type) = shown {
        let policy = if media_type.starts_with("image/") {
            "sandbox; default-src 'none'; frame-ancestors 'self'"
        } else {
            "default-src 'self'; frame-ancestors 'self'; form-action 'none'"
        };
        headers.push((header::CONTENT_SECURITY_POLICY, policy.to_owned()));
        headers.push((header::X_FRAME_OPTIONS, "SAMEORIGIN".to_owned()));
    }
    let range = range.and_then(|value| value.to_str().ok());
    let (status, first, count) = match span(range, length) {
        Span::Whole => (StatusCode::OK, 0, length),
        Span::Part { first, last } => {
            headers.push((
                header::CONTENT_RANGE,
                format!("bytes {first}-{last}/{length}"),
            ));
            (StatusCode::PARTIAL_CONTENT, first, last - first + 1)
        }
        Span::Unsatisfiable => {
            headers.push((header::CONTENT_RANGE, format!("bytes */{length}")));
            return (StatusCode::RANGE_NOT_SATISFIABLE, headers_of(headers)).into_response();
        }
    };
    headers.push((header::CONTENT_LENGTH, count.to_string()));
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let reader: Box<dyn Read + Send> = Box::new(Skipped {
            inner: download.reader,
            skip: first,
        });
        crate::repository::stream(reader.take(count), permit)
    };
    (status, headers_of(headers), body).into_response()
}

/// The headers as axum takes them.
fn headers_of(headers: Vec<(header::HeaderName, String)>) -> axum::http::HeaderMap {
    headers
        .into_iter()
        .filter_map(|(name, value)| Some((name, HeaderValue::from_str(&value).ok()?)))
        .collect()
}

/// A reader that drops its first `skip` bytes on the first read, so the skipping happens
/// on the blocking thread that streams the file.
struct Skipped {
    inner: Box<dyn Read + Send>,
    skip: u64,
}

impl Read for Skipped {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.skip > 0 {
            let dropped = io::copy(&mut (&mut self.inner).take(self.skip), &mut io::sink())?;
            if dropped < self.skip {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            self.skip = 0;
        }
        self.inner.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_byte_range_is_honoured_and_anything_else_is_the_whole_file() {
        let part = |first, last| Span::Part { first, last };
        for (range, expected) in [
            (None, Span::Whole),
            (Some("bytes=0-3"), part(0, 3)),
            (Some("bytes=4-"), part(4, 9)),
            (Some("bytes=8-100"), part(8, 9)),
            (Some("bytes=-3"), part(7, 9)),
            (Some("bytes=-30"), part(0, 9)),
            (Some("bytes=10-"), Span::Unsatisfiable),
            (Some("bytes=-0"), Span::Unsatisfiable),
            (Some("bytes=0-1,4-5"), Span::Whole),
            (Some("bytes=5-2"), Span::Whole),
            (Some("bytes=a-2"), Span::Whole),
            (Some("bytes=-"), Span::Whole),
            (Some("bytes=1"), Span::Whole),
            (Some("items=0-3"), Span::Whole),
        ] {
            assert_eq!(span(range, 10), expected, "{range:?}");
        }
        assert_eq!(span(Some("bytes=0-"), 0), Span::Unsatisfiable);
    }

    #[test]
    fn skipping_drops_the_first_bytes_once() {
        let mut reader = Skipped {
            inner: Box::new(&b"0123456789"[..]),
            skip: 4,
        };
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "456789");
    }
}
