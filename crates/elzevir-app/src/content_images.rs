// SPDX-License-Identifier: GPL-3.0-or-later
//! The images of news and pages, kept by the server
//! (docs/specs/interface/news-and-pages.md, items 17 to 19).

use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Most bytes of one image (spec, item 17).
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// Most images an institution keeps (spec, item 17).
pub const MAX_IMAGES: usize = 10_000;

/// How long an image no text mentions is kept, so one uploaded into a form not yet saved
/// survives (spec, item 19).
pub const UNUSED_IMAGE_GRACE: SignedDuration = SignedDuration::from_hours(24);

/// Where an image is served from: `/media/{id}`.
const MEDIA_PATH: &str = "/media/";

/// An image kept by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ImageId(pub i64);

impl ImageId {
    /// Where the OPAC and the staff interface read it.
    #[must_use]
    pub fn url(self) -> String {
        format!("{MEDIA_PATH}{}", self.0)
    }

    /// The image at `address`, when it is the address of one.
    #[must_use]
    pub fn from_url(address: &str) -> Option<Self> {
        address
            .strip_prefix(MEDIA_PATH)
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
            .filter(|number| *number > 0)
            .map(Self)
    }
}

/// The kinds of image the server keeps; SVG is not one, since it can carry a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageType {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF, still or animated.
    Gif,
    /// WebP.
    Webp,
}

impl ImageType {
    /// Every kind, in the order of the specification.
    pub const ALL: [Self; 4] = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp];

    /// Its media type, stored in `content_images.media_type` and served.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    /// The kind whose media type is `name`.
    #[must_use]
    pub fn from_media_type(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.media_type() == name)
    }

    /// The kind of `bytes`, read from their first bytes alone, never from a name or a
    /// declared type (spec, item 17).
    #[must_use]
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12
            && bytes.starts_with(b"RIFF")
            && bytes.get(8..12) == Some(b"WEBP".as_slice())
        {
            Some(Self::Webp)
        } else {
            None
        }
    }
}

/// Why a file cannot be kept as an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ImageError {
    /// It is larger than [`MAX_IMAGE_BYTES`].
    #[error("the image is larger than {MAX_IMAGE_BYTES} bytes")]
    TooBig,
    /// It declares more pixels than a cover may have.
    #[error("the image has too many pixels")]
    TooManyPixels,
    /// It is not a PNG, JPEG, GIF or WebP image.
    #[error("the file is not a PNG, JPEG, GIF or WebP image")]
    NotAnImage,
}

/// An uploaded image the server may keep: its kind read from its bytes, and its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageBytes {
    kind: ImageType,
    sha256: String,
    bytes: Vec<u8>,
}

impl ImageBytes {
    /// Checks `bytes` against items 17 and 19 of the specification.
    ///
    /// # Errors
    /// [`ImageError`] for a file too big or not an image.
    pub fn new(bytes: Vec<u8>) -> Result<Self, ImageError> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(ImageError::TooBig);
        }
        let kind = ImageType::sniff(&bytes).ok_or(ImageError::NotAnImage)?;
        if crate::covers::declares_too_many(&bytes, kind) {
            return Err(ImageError::TooManyPixels);
        }
        let sha256 = hex(&Sha256::digest(&bytes));
        Ok(Self {
            kind,
            sha256,
            bytes,
        })
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> ImageType {
        self.kind
    }

    /// Its SHA-256, in lowercase hexadecimal.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Its bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

pub(crate) fn hex(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        // Writing to a String cannot fail.
        write!(text, "{byte:02x}").unwrap_or_default();
    }
    text
}

/// An image as it is served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentImage {
    /// Its number.
    pub id: ImageId,
    /// Its kind.
    pub kind: ImageType,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The images `text` mentions, by their `/media/{id}` addresses (spec, item 19).
#[must_use]
pub fn mentioned_images(text: &str) -> BTreeSet<ImageId> {
    text.match_indices(MEDIA_PATH)
        .filter_map(|(at, _)| {
            let rest = text.get(at + MEDIA_PATH.len()..)?;
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            rest.get(..digits)?.parse().ok().map(ImageId)
        })
        .collect()
}

/// Until when an unused image is kept: one uploaded before the moment returned, and that
/// no text mentions, goes (spec, item 19).
#[must_use]
pub fn unused_before(now: Timestamp) -> Timestamp {
    now.checked_sub(UNUSED_IMAGE_GRACE)
        .unwrap_or(Timestamp::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    #[test]
    fn the_kind_comes_from_the_first_bytes() {
        assert_eq!(ImageType::sniff(PNG), Some(ImageType::Png));
        assert_eq!(
            ImageType::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageType::Jpeg)
        );
        assert_eq!(ImageType::sniff(b"GIF89a..."), Some(ImageType::Gif));
        assert_eq!(
            ImageType::sniff(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageType::Webp)
        );
        assert_eq!(ImageType::sniff(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(
            ImageType::sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\">"),
            None
        );
        assert_eq!(ImageType::sniff(b"<?xml version=\"1.0\"?><svg/>"), None);
        assert_eq!(ImageType::sniff(b""), None);
        for kind in ImageType::ALL {
            assert_eq!(ImageType::from_media_type(kind.media_type()), Some(kind));
        }
        assert_eq!(ImageType::from_media_type("image/svg+xml"), None);
    }

    #[test]
    fn an_image_has_a_limit_and_its_hash() {
        let image = ImageBytes::new(PNG.to_vec()).unwrap();
        assert_eq!(image.kind(), ImageType::Png);
        assert_eq!(image.sha256().len(), 64);
        assert_eq!(
            image.sha256(),
            ImageBytes::new(PNG.to_vec()).unwrap().sha256()
        );
        let mut big = PNG.to_vec();
        big.resize(MAX_IMAGE_BYTES, 0);
        assert!(ImageBytes::new(big.clone()).is_ok());
        big.push(0);
        assert_eq!(ImageBytes::new(big), Err(ImageError::TooBig));
        // A GIF says its size in two pairs of bytes after its name.
        let gif = |side: u16| {
            let mut bytes = b"GIF89a".to_vec();
            bytes.extend(side.to_le_bytes());
            bytes.extend(side.to_le_bytes());
            // No colors of its own, and one picture of one pixel.
            bytes.extend([0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            bytes.extend([2, 2, 0x4C, 1, 0, 0x3B]);
            ImageBytes::new(bytes)
        };
        assert!(gif(6_000).is_ok());
        assert_eq!(gif(30_000), Err(ImageError::TooManyPixels));
        assert_eq!(gif(7_000), Err(ImageError::TooManyPixels), "49 million");
        assert_eq!(
            ImageBytes::new(b"just text".to_vec()),
            Err(ImageError::NotAnImage)
        );
    }

    #[test]
    fn a_text_mentions_the_images_of_its_addresses() {
        let text = "![a](/media/12) and ![b](/media/3 \"t\") /media/x /media/12 /media/";
        let found: Vec<i64> = mentioned_images(text).into_iter().map(|id| id.0).collect();
        assert_eq!(found, [3, 12]);
        assert!(mentioned_images("no image").is_empty());
        assert_eq!(ImageId(7).url(), "/media/7");
    }

    #[test]
    fn an_unused_image_is_kept_one_day() {
        let now = Timestamp::from_second(1_796_000_000).unwrap();
        assert_eq!(
            unused_before(now),
            Timestamp::from_second(1_796_000_000 - 86_400).unwrap()
        );
    }
}
