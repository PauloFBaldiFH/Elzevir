// SPDX-License-Identifier: GPL-3.0-or-later
//! What a browser shows or plays of a file without saving it, and the texts that go with a
//! recording (docs/specs/repository/deposit.md, stage 5, item 13, and "Audio and video on
//! the record").
use super::{FileId, RepositoryError, VersionRef};
use std::io::{Read, Seek};

/// How a browser shows a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    /// In a frame, by the browser's own viewer.
    Document,
    /// As a picture.
    Image,
    /// In the browser's own player.
    Audio,
    /// In the browser's own player.
    Video,
    /// Over a recording that plays, never by itself.
    Captions,
}

impl Showing {
    /// Whether it plays, so it is sent in pieces as the player asks for them.
    #[must_use]
    pub const fn plays(self) -> bool {
        matches!(self, Self::Audio | Self::Video)
    }
}

/// The media type sent for each kind of recording and of captions, with the names of file
/// that say it when the version was sent without a type, as some systems do with captions.
///
/// Koha: `HTML5MediaExtensions` (`C4::HTML5Media`), here a closed list.
const RECORDINGS: [(&str, Showing, &[&str], &[&str]); 11] = [
    (
        "audio/mpeg",
        Showing::Audio,
        &["audio/mpeg", "audio/mp3"],
        &["mp3"],
    ),
    (
        "audio/mp4",
        Showing::Audio,
        &["audio/mp4", "audio/x-m4a", "audio/m4a"],
        &["m4a"],
    ),
    (
        "audio/ogg",
        Showing::Audio,
        &["audio/ogg", "audio/opus"],
        &["oga", "ogg", "opus"],
    ),
    ("audio/webm", Showing::Audio, &["audio/webm"], &["weba"]),
    (
        "audio/wav",
        Showing::Audio,
        &["audio/wav", "audio/x-wav", "audio/wave", "audio/vnd.wave"],
        &["wav"],
    ),
    (
        "audio/flac",
        Showing::Audio,
        &["audio/flac", "audio/x-flac"],
        &["flac"],
    ),
    ("audio/aac", Showing::Audio, &["audio/aac"], &["aac"]),
    (
        "video/mp4",
        Showing::Video,
        &["video/mp4", "video/x-m4v"],
        &["mp4", "m4v"],
    ),
    ("video/webm", Showing::Video, &["video/webm"], &["webm"]),
    ("video/ogg", Showing::Video, &["video/ogg"], &["ogv"]),
    ("text/vtt", Showing::Captions, &["text/vtt"], &["vtt"]),
];

/// The media type to send and how the browser shows a file of `media_type` called `name`,
/// or `None` when the file is only offered as an attachment: PDF, raster images, and
/// recordings, none of which can run scripts.
///
/// Koha: `Koha::UploadedFile::httpheaders` (PDF inline, the rest attached).
#[must_use]
pub fn shown_inline(media_type: &str, name: &str) -> Option<(&'static str, Showing)> {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match essence.as_str() {
        "application/pdf" => return Some(("application/pdf", Showing::Document)),
        "image/png" => return Some(("image/png", Showing::Image)),
        "image/jpeg" => return Some(("image/jpeg", Showing::Image)),
        "image/gif" => return Some(("image/gif", Showing::Image)),
        "image/webp" => return Some(("image/webp", Showing::Image)),
        _ => {}
    }
    let unsaid = matches!(essence.as_str(), "" | "application/octet-stream");
    RECORDINGS
        .iter()
        .find(|(_, _, types, extensions)| {
            types.contains(&essence.as_str()) || unsaid && ends_in(name, extensions)
        })
        .map(|(sent, showing, ..)| (*sent, *showing))
}

/// How the file an address ends in plays: by its extension alone, as an address says no
/// media type.
///
/// Koha: `C4::HTML5Media::gethtml5media`.
#[must_use]
pub fn plays_by_name(name: &str) -> Option<Showing> {
    RECORDINGS
        .iter()
        .find(|(_, showing, _, extensions)| showing.plays() && ends_in(name, extensions))
        .map(|(_, showing, ..)| *showing)
}

/// Whether `name` has one of `extensions`.
fn ends_in(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, said)| extensions.iter().any(|one| said.eq_ignore_ascii_case(one)))
}

/// What a text is to the recording it goes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// Timed captions, shown while the recording plays.
    Captions,
    /// The whole text, read apart.
    Transcript,
}

impl TextKind {
    /// Its stored value.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Captions => "captions",
            Self::Transcript => "transcript",
        }
    }

    /// The kind stored as `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        [Self::Captions, Self::Transcript]
            .into_iter()
            .find(|kind| kind.code() == code)
    }
}

/// The recording a file is the text of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextOf {
    /// The recording, a file of the same deposit.
    pub recording: FileId,
    /// What the text is to it.
    pub kind: TextKind,
}

/// Bytes a player asks for in any order.
pub trait Seekable: Read + Seek + Send {}
impl<T: Read + Seek + Send> Seekable for T {}

/// A recording open to be sent in pieces.
pub struct Playing {
    /// Version served.
    pub version: VersionRef,
    /// Name for presentation.
    pub name: String,
    /// Media type.
    pub media_type: String,
    /// Size in bytes.
    pub bytes: u64,
    /// The bytes, from the start.
    pub reader: Box<dyn Seekable>,
}

impl Playing {
    /// The recording of `receipt`, when it is one a browser plays, or its captions.
    pub(super) fn from_receipt(
        receipt: &super::UploadReceipt,
        open: impl FnOnce(super::ObjectInfo) -> super::Result<Box<dyn Seekable>>,
    ) -> super::Result<Self> {
        let upload = &receipt.upload;
        shown_inline(&upload.media_type, &upload.display_name)
            .filter(|(_, showing)| showing.plays())
            .ok_or(RepositoryError::NotVisible)?;
        Ok(Self {
            version: receipt.version,
            name: upload.display_name.clone(),
            media_type: upload.media_type.clone(),
            bytes: receipt.object.bytes,
            reader: open(receipt.object)?,
        })
    }
}
