// SPDX-License-Identifier: GPL-3.0-or-later
//! Library images, the pictures card designs place (docs/specs/circulation/patron-cards.md,
//! items 7 to 9): a name, a state and a PNG or JPEG file kept as uploaded.
//!
//! The file is read once, when it is uploaded: [`ImageFile::read`] checks its size, its
//! kind (from its bytes, whatever its name says) and its size in pixels, and keeps what it
//! read so lists never decode it again.

use std::io::Cursor;

use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{FieldProblem, PrintSettingsRefusal, RowState, text_problems};

/// Most bytes of one library image (item 8).
pub const MAX_IMAGE_BYTES: usize = 1024 * 1024;

/// Most pixels of a library image each way (item 8).
pub const MAX_IMAGE_SIDE: u32 = 4_000;

/// Most library images a library keeps, retired ones included (item 8; Koha's `ImageLimit`).
pub const MAX_LIBRARY_IMAGES: usize = 50;

/// A library image's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LibraryImageId(pub i64);

/// The kinds of file a library image may be (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LibraryImageType {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
}

impl LibraryImageType {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::Png, Self::Jpeg];

    /// Its media type, stored and served.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }

    /// The kind whose media type is `name`.
    #[must_use]
    pub fn from_media_type(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.media_type() == name)
    }

    /// The kind of `bytes`, read from their first bytes alone.
    #[must_use]
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }

    const fn format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
        }
    }
}

/// Why an uploaded file cannot be a library image (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
pub enum ImageFileProblem {
    /// No file was sent, or it is empty.
    #[error("no file was sent")]
    Missing,
    /// It is larger than [`MAX_IMAGE_BYTES`].
    #[error("the file is larger than {MAX_IMAGE_BYTES} bytes")]
    TooBig,
    /// It does not decode as a PNG or JPEG image.
    #[error("the file is not a PNG or JPEG image")]
    NotAnImage,
    /// It is wider or taller than [`MAX_IMAGE_SIDE`].
    #[error("the image is {width} × {height} pixels")]
    TooManyPixels {
        /// Its width in pixels.
        width: u32,
        /// Its height in pixels.
        height: u32,
    },
}

impl ImageFileProblem {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Missing => "library-image-error-missing",
            Self::TooBig => "library-image-error-too-big",
            Self::NotAnImage => "library-image-error-not-an-image",
            Self::TooManyPixels { .. } => "library-image-error-pixels",
        }
    }
}

/// An uploaded file accepted as a library image, with what was read from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageFile {
    kind: LibraryImageType,
    width: u32,
    height: u32,
    sha256: String,
    bytes: Vec<u8>,
}

impl ImageFile {
    /// Checks `bytes` against item 8: at most [`MAX_IMAGE_BYTES`], a whole PNG or JPEG
    /// image, 1 to [`MAX_IMAGE_SIDE`] pixels each way.
    ///
    /// # Errors
    /// The [`ImageFileProblem`] of the first rule the file breaks.
    pub fn read(bytes: Vec<u8>) -> Result<Self, ImageFileProblem> {
        if bytes.is_empty() {
            return Err(ImageFileProblem::Missing);
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(ImageFileProblem::TooBig);
        }
        let kind = LibraryImageType::sniff(&bytes).ok_or(ImageFileProblem::NotAnImage)?;
        let (width, height) = {
            let decoder = ImageReader::with_format(Cursor::new(&bytes), kind.format())
                .into_decoder()
                .map_err(|_| ImageFileProblem::NotAnImage)?;
            let (width, height) = image::ImageDecoder::dimensions(&decoder);
            if width == 0 || height == 0 {
                return Err(ImageFileProblem::NotAnImage);
            }
            if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
                return Err(ImageFileProblem::TooManyPixels { width, height });
            }
            // A file whose header reads well but whose pixels do not decode would print
            // nothing, so the whole picture is decoded once here; its size is bounded by
            // the side limit above.
            image::DynamicImage::from_decoder(decoder).map_err(|_| ImageFileProblem::NotAnImage)?;
            (width, height)
        };
        let sha256 = crate::content_images::hex(&Sha256::digest(&bytes));
        Ok(Self {
            kind,
            width,
            height,
            sha256,
            bytes,
        })
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> LibraryImageType {
        self.kind
    }

    /// Its width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Its height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Its SHA-256, in lowercase hexadecimal.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Its bytes, as uploaded.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// What the audit log keeps of it: kind and sizes, not bytes (item 9).
    #[must_use]
    pub fn audited(&self) -> AuditedFile<'_> {
        AuditedFile {
            media_type: self.kind.media_type(),
            sha256: &self.sha256,
            bytes: self.bytes.len(),
            width: self.width,
            height: self.height,
        }
    }
}

/// A library image file as the audit log keeps it (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AuditedFile<'a> {
    /// Its media type.
    pub media_type: &'static str,
    /// Its SHA-256.
    pub sha256: &'a str,
    /// Its size in bytes.
    pub bytes: usize,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// A change to the library images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageCommand {
    /// Adds a library image (items 7 and 8).
    Add {
        /// Its name.
        name: String,
        /// Its file, read and checked.
        file: ImageFile,
    },
    /// Renames a library image, and gives it a new file when one is sent (item 9).
    Edit {
        /// The image.
        id: LibraryImageId,
        /// The version the person read.
        row_version: i64,
        /// Its name.
        name: String,
        /// A new file, or `None` to keep the one it has.
        file: Option<ImageFile>,
    },
    /// Retires a library image or brings it back (item 9).
    SetState {
        /// The image.
        id: LibraryImageId,
        /// The version the person read.
        row_version: i64,
        /// Its state from now on.
        state: RowState,
    },
    /// Deletes a library image (item 9).
    Delete {
        /// The image.
        id: LibraryImageId,
        /// The version the person read.
        row_version: i64,
    },
}

impl ImageCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "labels.add_image",
            Self::Edit { .. } => "labels.edit_image",
            Self::SetState { .. } => "labels.set_image_state",
            Self::Delete { .. } => "labels.delete_image",
        }
    }

    /// What the audit log keeps of a command that carries a file: the name and the file's
    /// kind and sizes, never its bytes (item 9). `None` for a command without a file,
    /// which is logged whole.
    #[must_use]
    pub fn audited(&self) -> Option<serde_json::Value> {
        let (id, name, file) = match self {
            Self::Add { name, file } => (None, name, file),
            Self::Edit {
                id,
                name,
                file: Some(file),
                ..
            } => (Some(id.0), name, file),
            Self::Edit { file: None, .. } | Self::SetState { .. } | Self::Delete { .. } => {
                return None;
            }
        };
        Some(serde_json::json!({
            "kind": self.kind(),
            "image": id,
            "name": name,
            "file": file.audited(),
        }))
    }
}

/// The name of a library image, trimmed.
///
/// # Errors
///
/// [`PrintSettingsRefusal::Invalid`] for a name missing or longer than
/// [`super::MAX_NAME`] (item 7).
pub fn checked_image_name(name: &str) -> Result<String, PrintSettingsRefusal> {
    let problems: Vec<FieldProblem> = text_problems(Some(name), false, &[]);
    if problems.is_empty() {
        Ok(name.trim().to_owned())
    } else {
        Err(PrintSettingsRefusal::Invalid(problems))
    }
}

/// A library image as stored, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredImage {
    /// The image.
    pub id: LibraryImageId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its name.
    pub name: String,
    /// Whether it is offered to designs.
    pub state: RowState,
    /// Its kind.
    pub kind: LibraryImageType,
    /// Its size in bytes.
    pub bytes: u32,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// How many card designs place it; deleting it is refused while any does (item 9).
    pub designs: u32,
}

/// A library image's file, as served (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedImage {
    /// Its kind.
    pub kind: LibraryImageType,
    /// Its bytes, as uploaded.
    pub bytes: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};

    fn png(width: u32, height: u32) -> Vec<u8> {
        let picture: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(width, height);
        let mut bytes = Vec::new();
        picture
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let picture: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(width, height);
        let mut bytes = Vec::new();
        picture
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg)
            .unwrap();
        bytes
    }

    #[test]
    fn a_png_or_jpeg_is_read_with_its_size() {
        let file = ImageFile::read(png(30, 20)).unwrap();
        assert_eq!(file.kind(), LibraryImageType::Png);
        assert_eq!((file.width(), file.height()), (30, 20));
        assert_eq!(file.sha256().len(), 64);
        let file = ImageFile::read(jpeg(4_000, 1)).unwrap();
        assert_eq!(file.kind(), LibraryImageType::Jpeg);
        assert_eq!((file.width(), file.height()), (4_000, 1));
    }

    #[test]
    fn the_file_is_kept_as_uploaded() {
        let bytes = jpeg(8, 8);
        assert_eq!(ImageFile::read(bytes.clone()).unwrap().bytes(), bytes);
    }

    #[test]
    fn files_breaking_a_rule_are_refused() {
        assert_eq!(ImageFile::read(Vec::new()), Err(ImageFileProblem::Missing));
        assert_eq!(
            ImageFile::read(vec![0; MAX_IMAGE_BYTES + 1]),
            Err(ImageFileProblem::TooBig)
        );
        assert_eq!(
            ImageFile::read(b"GIF89a....".to_vec()),
            Err(ImageFileProblem::NotAnImage)
        );
        assert_eq!(
            ImageFile::read(b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec()),
            Err(ImageFileProblem::NotAnImage)
        );
        assert_eq!(
            ImageFile::read(png(4_001, 2)),
            Err(ImageFileProblem::TooManyPixels {
                width: 4_001,
                height: 2
            })
        );
        assert_eq!(
            ImageFile::read(jpeg(3, 4_001)),
            Err(ImageFileProblem::TooManyPixels {
                width: 3,
                height: 4_001
            })
        );
    }

    #[test]
    fn a_damaged_file_is_not_an_image() {
        let mut bytes = png(40, 40);
        let header = 40;
        bytes.truncate(header);
        assert_eq!(ImageFile::read(bytes), Err(ImageFileProblem::NotAnImage));
    }

    #[test]
    fn the_audit_log_keeps_no_bytes() {
        let file = ImageFile::read(png(5, 6)).unwrap();
        let audited = serde_json::to_value(file.audited()).unwrap();
        let fields: Vec<&String> = audited.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["bytes", "height", "media_type", "sha256", "width"]);
        assert_eq!(audited["bytes"], file.bytes().len());
    }

    #[test]
    fn a_name_is_trimmed_and_required() {
        assert_eq!(checked_image_name("  Logo ").unwrap(), "Logo");
        assert_eq!(
            checked_image_name("  "),
            Err(PrintSettingsRefusal::Invalid(vec![
                FieldProblem::NameMissing
            ]))
        );
        assert_eq!(
            checked_image_name(&"x".repeat(101)),
            Err(PrintSettingsRefusal::Invalid(vec![
                FieldProblem::NameTooLong
            ]))
        );
    }

    #[test]
    fn media_types_round_trip() {
        for kind in LibraryImageType::ALL {
            assert_eq!(
                LibraryImageType::from_media_type(kind.media_type()),
                Some(kind)
            );
        }
        assert_eq!(LibraryImageType::from_media_type("image/svg+xml"), None);
    }
}
