// SPDX-License-Identifier: GPL-3.0-or-later
//! How a repository file is sent: attached or shown in the browser, whole or one byte
//! range (docs/specs/repository/deposit.md, stage 5, items 13 and 14), and in the pieces a
//! player asks for ("Audio and video on the record").

use std::io::{self, Read, Seek as _};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::repository::{Download, Playing, Showing, shown_inline};
use elzevir_web_templates::url_encode;
use tokio::sync::Semaphore;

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

/// The headers that say what is sent and how a browser may show it. A file shown inline
/// opens in a panel of the record page, so only this site may frame it.
fn described(
    name: &str,
    shown: Option<(&'static str, Showing)>,
) -> Vec<(header::HeaderName, String)> {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 255 && !s.chars().any(char::is_control))
        .unwrap_or("download");
    let (content_type, disposition) = match shown {
        Some((media_type, _)) => (media_type, "inline"),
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
    // An image cannot run scripts, and the sandbox keeps it that way; a sandboxed PDF can
    // stop the browser's own viewer, so it gets none (item 13).
    if let Some((_, showing)) = shown {
        let policy = match showing {
            Showing::Image | Showing::Captions => {
                "sandbox; default-src 'none'; frame-ancestors 'self'"
            }
            Showing::Document => "default-src 'self'; frame-ancestors 'self'; form-action 'none'",
            Showing::Audio | Showing::Video => {
                "default-src 'none'; media-src 'self'; frame-ancestors 'self'"
            }
        };
        headers.push((header::CONTENT_SECURITY_POLICY, policy.to_owned()));
        headers.push((header::X_FRAME_OPTIONS, "SAMEORIGIN".to_owned()));
    }
    headers
}

/// The answer that sends `download`, holding `permit` until the transfer ends.
pub(crate) fn respond(
    download: Download,
    permit: impl Send + 'static,
    method: &Method,
    delivery: Delivery,
    range: Option<&HeaderValue>,
) -> Response {
    let length = download.bytes;
    let shown = match delivery {
        Delivery::View => shown_inline(&download.media_type, &download.name),
        Delivery::Attachment => None,
    };
    let mut headers = described(&download.name, shown);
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
        Span::Unsatisfiable => return past_the_end(headers, length),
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

/// The answer to a range that starts past the end of a file of `length` bytes.
fn past_the_end(mut headers: Vec<(header::HeaderName, String)>, length: u64) -> Response {
    headers.push((header::CONTENT_RANGE, format!("bytes */{length}")));
    (StatusCode::RANGE_NOT_SATISFIABLE, headers_of(headers)).into_response()
}

/// The most of a recording one answer carries when the player leaves the end open.
const PIECE: u64 = 1 << 20;

/// The transfers of recordings to players that ask for a range up to its end. Apart from the
/// downloads, as a paused player keeps its transfer open.
pub(crate) fn play_slots() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(16))
}

/// Whether a request shown in the browser asks for a part, as every player does. `None` when
/// it asks for the whole file, which is a transfer like any other.
pub(crate) fn player_range(delivery: Delivery, range: Option<&HeaderValue>) -> Option<String> {
    let range = range
        .filter(|_| delivery == Delivery::View)?
        .to_str()
        .ok()?;
    // The length only says where the part ends, not whether one was asked for.
    match span(Some(range), u64::MAX) {
        Span::Whole => None,
        Span::Part { .. } | Span::Unsatisfiable => Some(range.to_owned()),
    }
}

/// The answer to a player that asks for `range` of a recording ("Audio and video on the
/// record", item 3). A range with an open end, or one asked for with every slot taken, gets
/// one piece, read here, and the player asks for the next: nothing stays open while it is
/// paused. The 206 says which bytes it carries (RFC 9110, 15.3.7). It blocks on the disk.
///
/// # Errors
/// The file cannot be read.
pub(crate) fn play(
    mut playing: Playing,
    slots: &Arc<Semaphore>,
    method: &Method,
    range: &str,
) -> io::Result<Response> {
    let length = playing.bytes;
    let mut headers = described(
        &playing.name,
        shown_inline(&playing.media_type, &playing.name),
    );
    let (first, last) = match span(Some(range), length) {
        Span::Part { first, last } => (first, last),
        Span::Whole => (0, length.saturating_sub(1)),
        Span::Unsatisfiable => return Ok(past_the_end(headers, length)),
    };
    let asked = last - first + 1;
    let slot = if asked <= PIECE || range.trim_end().ends_with('-') {
        None
    } else {
        // With none free, a piece is still an answer.
        Arc::clone(slots).try_acquire_owned().ok()
    };
    let count = if slot.is_some() {
        asked
    } else {
        asked.min(PIECE)
    };
    headers.push((
        header::CONTENT_RANGE,
        format!("bytes {first}-{}/{length}", first + count - 1),
    ));
    headers.push((header::CONTENT_LENGTH, count.to_string()));
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        playing.reader.seek(io::SeekFrom::Start(first))?;
        let reader: Box<dyn Read + Send> = Box::new(playing.reader);
        let mut reader = reader.take(count);
        if let Some(slot) = slot {
            crate::repository::stream(reader, slot)
        } else {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            if bytes.len() as u64 != count {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            Body::from(bytes)
        }
    };
    Ok((StatusCode::PARTIAL_CONTENT, headers_of(headers), body).into_response())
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

    fn recording(name: &str, bytes: usize) -> Playing {
        use elzevir_app::repository::{DepositId, FileId, VersionRef};
        let body: Vec<u8> = (0..=250).cycle().take(bytes).collect();
        Playing {
            version: VersionRef {
                deposit: DepositId(1),
                file: FileId(1),
                seq: 1,
            },
            name: name.to_owned(),
            media_type: "audio/mpeg".to_owned(),
            bytes: bytes as u64,
            reader: Box::new(io::Cursor::new(body)),
        }
    }

    #[tokio::test]
    async fn a_player_gets_pieces_and_a_closed_range_whole_while_a_slot_is_free() {
        use http_body_util::BodyExt as _;
        const LONG: usize = 3 << 20;
        let slots = Arc::new(Semaphore::new(1));
        for (range, free, status, sent, bytes) in [
            ("bytes=0-", true, 206, "bytes 0-1048575/3145728", 1 << 20),
            (
                "bytes=3000000-",
                true,
                206,
                "bytes 3000000-3145727/3145728",
                145_728,
            ),
            ("bytes=0-1", true, 206, "bytes 0-1/3145728", 2),
            (
                "bytes=0-3145727",
                true,
                206,
                "bytes 0-3145727/3145728",
                LONG,
            ),
            (
                "bytes=0-3145727",
                false,
                206,
                "bytes 0-1048575/3145728",
                1 << 20,
            ),
            ("bytes=3145728-", true, 416, "bytes */3145728", 0),
        ] {
            let taken = (!free).then(|| Arc::clone(&slots).try_acquire_owned().unwrap());
            let answer = play(recording("a.mp3", LONG), &slots, &Method::GET, range).unwrap();
            assert_eq!(answer.status().as_u16(), status, "{range}");
            assert_eq!(answer.headers()[header::CONTENT_RANGE], sent, "{range}");
            assert_eq!(answer.headers()[header::CONTENT_TYPE], "audio/mpeg");
            let body = answer.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(body.len(), bytes, "{range}");
            if range == "bytes=3000000-" {
                assert_eq!(usize::from(body[0]), 3_000_000 % 251);
            }
            drop(taken);
            assert_eq!(slots.available_permits(), 1, "{range}");
        }
    }

    #[test]
    fn only_a_part_shown_in_the_browser_is_for_a_player() {
        let range = |text: &'static str| HeaderValue::from_static(text);
        let asked = |delivery, text| player_range(delivery, Some(&range(text)));
        assert_eq!(
            asked(Delivery::View, "bytes=0-").as_deref(),
            Some("bytes=0-")
        );
        assert_eq!(asked(Delivery::View, "bytes=0-1,3-4"), None);
        assert_eq!(asked(Delivery::Attachment, "bytes=0-"), None);
        assert_eq!(player_range(Delivery::View, None), None);
    }
}
