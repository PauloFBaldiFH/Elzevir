// SPDX-License-Identifier: GPL-3.0-or-later
//! The covers of Instances, kept by the server (docs/specs/catalog/covers.md).
//!
//! A cover is the Instance's `bf:coverArt`. The server keeps each one twice, as an image
//! and a thumbnail, written again from the decoded picture so no metadata survives.

use std::collections::BTreeMap;
use std::io::Cursor;

use elzevir_domain::catalog::InstanceId;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::content_images::{ImageType, MAX_IMAGE_BYTES};
use crate::cover_sketch::CoverSketch;
use crate::opac_rules::Hiding;
use crate::staff::StaffId;

/// Most covers of one Instance (spec, item 1).
pub const MAX_COVERS: usize = 10;

/// Most pixels on either side of a picture sent as a cover (spec, item 5).
pub const MAX_SIDE: u32 = 10_000;

/// Most pixels of a picture sent as a cover (spec, item 5).
pub const MAX_PIXELS: u64 = 40_000_000;

/// The box a cover's image fits in, as Koha's (spec, item 2).
pub const IMAGE_BOX: (u32, u32) = (600, 800);

/// The box a cover's thumbnail fits in, as Koha's (spec, item 2).
pub const THUMBNAIL_BOX: (u32, u32) = (140, 200);

/// The quality of a JPEG cover: high enough that a cover's lettering stays sharp.
const JPEG_QUALITY: u8 = 85;

/// Where covers are served from: `/capa/{id}` (spec, item 8).
const COVER_PATH: &str = "/capa/";

/// A cover kept by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CoverId(pub i64);

impl CoverId {
    /// The address of its image.
    #[must_use]
    pub fn url(self) -> String {
        format!("{COVER_PATH}{}", self.0)
    }

    /// The address of its thumbnail.
    #[must_use]
    pub fn thumbnail_url(self) -> String {
        format!("{COVER_PATH}{}/miniatura", self.0)
    }
}

/// Where a cover came from (spec, item 1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoverSource {
    /// Sent by the library, or brought by the Koha switch.
    Local,
    /// Fetched from Open Library.
    OpenLibrary {
        /// Open Library's number for the cover.
        cover_number: i64,
    },
    /// The picture of an Internet Archive item (spec, item 32).
    InternetArchive {
        /// The item's identifier.
        identifier: ArchiveIdentifier,
    },
}

/// The identifier of an Internet Archive item: 1 to 100 ASCII letters, digits, `.`, `-`
/// or `_`, which is all the Archive allows, so it can be written into an address as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ArchiveIdentifier(String);

impl ArchiveIdentifier {
    /// The identifier `text`, when it is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let valid = (1..=100).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
        valid.then(|| Self(text.to_owned()))
    }

    /// The identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The item's page at the Archive.
    #[must_use]
    pub fn page_url(&self) -> String {
        format!("https://archive.org/details/{}", self.0)
    }
}

impl TryFrom<String> for ArchiveIdentifier {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or("not an Internet Archive identifier")
    }
}

impl From<ArchiveIdentifier> for String {
    fn from(identifier: ArchiveIdentifier) -> Self {
        identifier.0
    }
}

/// The kinds of file a cover is kept as (spec, item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoverFormat {
    /// PNG, for anything sent that is not a JPEG.
    Png,
    /// JPEG, for a JPEG.
    Jpeg,
}

impl CoverFormat {
    /// Its media type, stored and served.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }

    /// The format whose media type is `name`.
    #[must_use]
    pub fn from_media_type(name: &str) -> Option<Self> {
        [Self::Png, Self::Jpeg]
            .into_iter()
            .find(|format| format.media_type() == name)
    }
}

/// One size of a cover: its pixels and its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The file.
    pub bytes: Vec<u8>,
}

/// A picture ready to keep as a cover: both sizes, written by [`prepare`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedCover {
    format: CoverFormat,
    image: Picture,
    thumbnail: Picture,
    sha256: String,
    sketch: CoverSketch,
}

impl PreparedCover {
    /// The kind of file both sizes are.
    #[must_use]
    pub const fn format(&self) -> CoverFormat {
        self.format
    }

    /// The image, at most [`IMAGE_BOX`].
    #[must_use]
    pub const fn image(&self) -> &Picture {
        &self.image
    }

    /// The thumbnail, at most [`THUMBNAIL_BOX`].
    #[must_use]
    pub const fn thumbnail(&self) -> &Picture {
        &self.thumbnail
    }

    /// The SHA-256 of the image's file, in lowercase hexadecimal, for the audit log.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Its colours on a small grid (spec, item 29).
    #[must_use]
    pub const fn sketch(&self) -> &CoverSketch {
        &self.sketch
    }
}

/// Why a file cannot be a cover (spec, item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum CoverImageError {
    /// It is larger than [`MAX_IMAGE_BYTES`].
    #[error("the image is larger than {MAX_IMAGE_BYTES} bytes")]
    TooBig,
    /// It is not a PNG, JPEG, GIF or WebP image.
    #[error("the file is not a PNG, JPEG, GIF or WebP image")]
    NotAnImage,
    /// It cannot be read as an image.
    #[error("the image is damaged")]
    Damaged,
    /// It declares more than [`MAX_SIDE`] pixels on a side or [`MAX_PIXELS`] in all.
    #[error("the image has {width} × {height} pixels")]
    TooManyPixels {
        /// Its declared width.
        width: u32,
        /// Its declared height.
        height: u32,
    },
}

/// The size of a `width` × `height` picture fitted inside `bounds` with its proportions
/// kept, never enlarged, and at least one pixel on each side (spec, item 2).
///
/// Koha: `Koha::CoverImage::_scale_image`, which scales by the width whenever the width
/// is too large and so can pass the height; here both limits hold (spec, section 5).
#[must_use]
pub fn fitted(width: u32, height: u32, bounds: (u32, u32)) -> (u32, u32) {
    let (max_width, max_height) = bounds;
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (width, height) = (u64::from(width), u64::from(height));
    let (max_width, max_height) = (u64::from(max_width), u64::from(max_height));
    // The side whose overage is larger sets the scale: width / max_width against
    // height / max_height, compared without division.
    let (new_width, new_height) = if width * max_height >= height * max_width {
        (max_width, rounded(height * max_width, width))
    } else {
        (rounded(width * max_height, height), max_height)
    };
    (
        u32::try_from(new_width.max(1)).unwrap_or(u32::MAX),
        u32::try_from(new_height.max(1)).unwrap_or(u32::MAX),
    )
}

/// `numerator / denominator` rounded half up; `denominator` is never zero here, since a
/// side larger than its bound is at least one pixel.
const fn rounded(numerator: u64, denominator: u64) -> u64 {
    match numerator.checked_mul(2) {
        Some(double) => match (double + denominator).checked_div(denominator * 2) {
            Some(quotient) => quotient,
            None => 0,
        },
        None => numerator / denominator,
    }
}

/// Checks `bytes` against item 5 and writes both sizes of item 2.
///
/// # Errors
/// [`CoverImageError`] for a file too big, of another kind, damaged or with too many
/// pixels. The pixels are checked from the header, before the picture is decoded.
pub fn prepare(bytes: &[u8]) -> Result<PreparedCover, CoverImageError> {
    let (picture, kind) = decoded(bytes, MAX_IMAGE_BYTES)?;
    let format = if kind == ImageType::Jpeg {
        CoverFormat::Jpeg
    } else {
        CoverFormat::Png
    };
    let (width, height) = (picture.width(), picture.height());
    let image = scaled(&picture, fitted(width, height, IMAGE_BOX));
    let thumbnail = scaled(&image, fitted(width, height, THUMBNAIL_BOX));
    let sketch = CoverSketch::of(&thumbnail);
    let image = encoded(&image, format)?;
    let thumbnail = encoded(&thumbnail, format)?;
    let sha256 = crate::content_images::hex(&Sha256::digest(&image.bytes));
    Ok(PreparedCover {
        format,
        image,
        thumbnail,
        sha256,
        sketch,
    })
}

/// The sketch of a picture the server does not keep, such as an outside cover the
/// reader's browser loads; `None` for a file [`prepare`] would refuse (spec, item 29).
#[must_use]
pub fn sketch(bytes: &[u8]) -> Option<CoverSketch> {
    let (picture, _) = decoded(bytes, MAX_IMAGE_BYTES).ok()?;
    Some(CoverSketch::of(&picture))
}

const fn format_of(kind: ImageType) -> ImageFormat {
    match kind {
        ImageType::Png => ImageFormat::Png,
        ImageType::Jpeg => ImageFormat::Jpeg,
        ImageType::Gif => ImageFormat::Gif,
        ImageType::Webp => ImageFormat::WebP,
    }
}

/// Whether a picture of this size is refused: a few bytes can declare one that no browser
/// can show.
const fn too_many((width, height): (u32, u32)) -> bool {
    width > MAX_SIDE || height > MAX_SIDE || width as u64 * height as u64 > MAX_PIXELS
}

/// Whether the picture in `bytes`, which is only measured, is larger than a cover may be.
pub(crate) fn declares_too_many(bytes: &[u8], kind: ImageType) -> bool {
    ImageReader::with_format(Cursor::new(bytes), format_of(kind))
        .into_dimensions()
        .is_ok_and(too_many)
}

/// The picture in `bytes`, upright, checked against item 5 with at most `most_bytes`,
/// with its kind.
pub(crate) fn decoded(
    bytes: &[u8],
    most_bytes: usize,
) -> Result<(DynamicImage, ImageType), CoverImageError> {
    if bytes.len() > most_bytes {
        return Err(CoverImageError::TooBig);
    }
    let kind = ImageType::sniff(bytes).ok_or(CoverImageError::NotAnImage)?;
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format_of(kind))
        .into_decoder()
        .map_err(|_| CoverImageError::Damaged)?;
    let (width, height) = decoder.dimensions();
    if too_many((width, height)) {
        return Err(CoverImageError::TooManyPixels { width, height });
    }
    // A camera that cannot say how it was held is taken as upright.
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| CoverImageError::Damaged)?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Ok((picture, kind))
}

/// `picture` at `size`, or itself when it already has it.
pub(crate) fn scaled(picture: &DynamicImage, (width, height): (u32, u32)) -> DynamicImage {
    if picture.width() == width && picture.height() == height {
        picture.clone()
    } else {
        picture.resize_exact(width, height, FilterType::CatmullRom)
    }
}

/// `picture` written as `format`: JPEG without transparency, PNG with eight bits a
/// channel and transparency only when the picture has it.
pub(crate) fn encoded(
    picture: &DynamicImage,
    format: CoverFormat,
) -> Result<Picture, CoverImageError> {
    let mut bytes = Vec::new();
    let written = match format {
        CoverFormat::Jpeg => DynamicImage::ImageRgb8(picture.to_rgb8())
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)),
        CoverFormat::Png if picture.color().has_alpha() => {
            DynamicImage::ImageRgba8(picture.to_rgba8())
                .write_with_encoder(PngEncoder::new(&mut bytes))
        }
        CoverFormat::Png => DynamicImage::ImageRgb8(picture.to_rgb8())
            .write_with_encoder(PngEncoder::new(&mut bytes)),
    };
    // Writing a decoded picture to memory fails only for a picture the encoder cannot
    // take, which the conversions above rule out; it is still refused rather than kept.
    written.map_err(|_| CoverImageError::Damaged)?;
    Ok(Picture {
        width: picture.width(),
        height: picture.height(),
        bytes,
    })
}

/// A cover as the staff page lists it (spec, item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverSummary {
    /// The cover.
    pub id: CoverId,
    /// Where it came from.
    pub source: CoverSource,
    /// The size of its image.
    pub width: u32,
    /// The size of its image.
    pub height: u32,
    /// Its sketch, when it was kept with one (spec, item 29).
    pub sketch: Option<CoverSketch>,
}

/// What an Instance shows as its cover: one the server keeps, or else an outside address
/// (spec, item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShownCover {
    /// A cover the server keeps, with its sketch when it was kept with one.
    Kept(CoverId, Option<CoverSketch>),
    /// An address at Google Books or Amazon, which carries its own sketch.
    Outside(crate::cover_lookup::CoverLink),
}

impl ShownCover {
    /// The sketch a page draws while the picture loads (spec, item 29).
    #[must_use]
    pub fn sketch(&self) -> Option<&CoverSketch> {
        match self {
            Self::Kept(_, sketch) => sketch.as_ref(),
            Self::Outside(link) => link.sketch(),
        }
    }

    /// The address lists show.
    #[must_use]
    pub fn thumbnail_url(&self) -> String {
        match self {
            Self::Kept(cover, _) => cover.thumbnail_url(),
            Self::Outside(link) => link.thumbnail_url(),
        }
    }

    /// The address the record page shows.
    #[must_use]
    pub fn url(&self) -> String {
        match self {
            Self::Kept(cover, _) => cover.url(),
            Self::Outside(link) => link.url(),
        }
    }
}

/// Which size of a cover to serve (spec, item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSize {
    /// The image, at most [`IMAGE_BOX`].
    Image,
    /// The thumbnail, at most [`THUMBNAIL_BOX`].
    Thumbnail,
}

/// One size of a cover, to serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverFile {
    /// Its kind of file.
    pub format: CoverFormat,
    /// The file.
    pub bytes: Vec<u8>,
}

/// A change to an Instance's covers (spec, items 4 to 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverCommand {
    /// Keeps a new cover.
    Add {
        /// Whose cover.
        instance: InstanceId,
        /// Its two sizes.
        cover: Box<PreparedCover>,
        /// Where it came from.
        source: CoverSource,
        /// Whether it becomes the main cover; otherwise it is the last.
        first: bool,
        /// Who sent it, if a person did.
        author: Option<StaffId>,
        /// When.
        at: Timestamp,
    },
    /// Removes one cover.
    Remove {
        /// Whose cover.
        instance: InstanceId,
        /// The cover.
        cover: CoverId,
    },
    /// Moves one cover to the front, the others keeping their order.
    MakeMain {
        /// Whose cover.
        instance: InstanceId,
        /// The cover.
        cover: CoverId,
    },
    /// Removes the outside address of an Instance and blocks its ISBN (spec, item 24).
    RemoveLink {
        /// Whose address.
        instance: InstanceId,
    },
    /// Keeps what a batch of lookups found and when it was looked up (spec, items 20 to
    /// 22). A cover is kept only for an Instance that still has none.
    Looked {
        /// The lookups.
        results: Vec<crate::cover_lookup::Looked>,
        /// When.
        at: Timestamp,
    },
    /// Keeps what a batch of searches without an ISBN found and with which values
    /// (spec, items 30 and 31). A cover is kept only for an Instance that still has none
    /// and no outside address.
    Searched {
        /// The searches.
        results: Vec<crate::cover_lookup::search::Searched>,
        /// When.
        at: Timestamp,
    },
    /// Replaces the covers an earlier switch brought from Koha with these
    /// (spec, item 16).
    MigrateKoha {
        /// The covers.
        batch: Box<crate::koha_migration::KohaCoversBatch>,
        /// When.
        at: Timestamp,
    },
}

impl CoverCommand {
    /// The audit log's name for it.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "covers.add",
            Self::Remove { .. } => "covers.remove",
            Self::MakeMain { .. } => "covers.make_main",
            Self::RemoveLink { .. } => "covers.remove_link",
            Self::Looked { .. } => "covers.looked",
            Self::Searched { .. } => "covers.searched",
            Self::MigrateKoha { .. } => "covers.migrate_koha",
        }
    }

    /// How many covers the switch brings, or lookups or searches it keeps; 0 for the
    /// other commands, which the audit log records one by one.
    #[must_use]
    pub const fn registration_rows(&self) -> usize {
        match self {
            Self::MigrateKoha { batch, .. } => batch.covers.len(),
            Self::Looked { results, .. } => results.len(),
            Self::Searched { results, .. } => results.len(),
            _ => 0,
        }
    }

    /// The one Instance it changes; `None` for the switch, which changes many.
    #[must_use]
    pub const fn instance(&self) -> Option<InstanceId> {
        match self {
            Self::Add { instance, .. }
            | Self::Remove { instance, .. }
            | Self::MakeMain { instance, .. }
            | Self::RemoveLink { instance } => Some(*instance),
            Self::Looked { .. } | Self::Searched { .. } | Self::MigrateKoha { .. } => None,
        }
    }
}

/// What a cover command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverOutput {
    /// The new cover.
    Added(CoverId),
    /// The cover was removed or moved.
    Changed,
    /// How many covers the lookups kept.
    Looked {
        /// Covers kept.
        kept: usize,
    },
    /// What the switch wrote.
    KohaMigrated(crate::koha_migration::KohaCoversMigrated),
}

/// Why a cover command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CoverRefusal {
    /// The Instance does not exist.
    #[error("the Instance does not exist")]
    UnknownInstance,
    /// The cover is not one of the Instance's.
    #[error("the cover is not one of the Instance's")]
    UnknownCover,
    /// The Instance already has [`MAX_COVERS`] covers (spec, item 5).
    #[error("the Instance already has {MAX_COVERS} covers")]
    Full,
}

/// Covers failed or refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoverError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CoverRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("covers unavailable: {0}")]
    Unavailable(String),
}

/// How many Instances show a cover of each source, and how many show none (spec, item
/// 36). An Instance counts once, by the cover it shows: its main cover, or else its
/// outside address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CoverTally {
    /// Sent by the library, or brought by the Koha switch.
    pub local: u64,
    /// Kept from Open Library.
    pub open_library: u64,
    /// Kept from the Internet Archive.
    pub internet_archive: u64,
    /// An address at Google Books.
    pub google: u64,
    /// An address at Amazon.
    pub amazon: u64,
    /// Without a cover.
    pub without: u64,
}

/// The covers kept by the server.
pub trait CoverLibrary: Send + Sync {
    /// The covers of `instance`, main cover first.
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn covers(&self, instance: InstanceId) -> Result<Vec<CoverSummary>, CoverError>;

    /// The outside address of `instance`, if it has one (spec, item 24).
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn link(
        &self,
        instance: InstanceId,
    ) -> Result<Option<crate::cover_lookup::CoverLink>, CoverError>;

    /// What "Look for covers" searches `instance` by; `None` for an unknown Instance
    /// (spec, item 33).
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn choice_record(
        &self,
        instance: InstanceId,
    ) -> Result<Option<crate::cover_lookup::search::choices::ChoiceRecord>, CoverError>;

    /// What each of `instances` that has a cover shows: its main cover, or else its
    /// outside address, read for all at once (spec, item 27).
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn main_covers(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, ShownCover>, CoverError>;

    /// How many Instances have a cover, by where it comes from, and how many have none
    /// (docs/specs/catalog/covers.md, item 36).
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn tally(&self) -> Result<CoverTally, CoverError>;

    /// One size of a cover, with what keeps its Instance out of the public catalogue, to
    /// serve (spec, item 8).
    ///
    /// # Errors
    /// [`CoverError::Unavailable`] when storage fails.
    fn file(
        &self,
        cover: CoverId,
        size: CoverSize,
    ) -> Result<Option<(CoverFile, Option<Hiding>)>, CoverError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CoverError`] when it is refused or storage fails.
    fn change(&self, actor: StaffId, command: CoverCommand) -> Result<CoverOutput, CoverError>;
}

#[cfg(test)]
mod tests {
    use image::{ImageBuffer, Rgb, Rgba};

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let picture = ImageBuffer::from_fn(width, height, |x, _| {
            Rgb([u8::try_from(x % 256).unwrap(), 80, 160])
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(picture)
            .write_with_encoder(PngEncoder::new(&mut bytes))
            .unwrap();
        bytes
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let picture = ImageBuffer::from_fn(width, height, |_, y| {
            Rgb([200, u8::try_from(y % 256).unwrap(), 40])
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(picture)
            .write_with_encoder(JpegEncoder::new(&mut bytes))
            .unwrap();
        bytes
    }

    fn decoded(bytes: &[u8]) -> DynamicImage {
        image::load_from_memory(bytes).unwrap()
    }

    #[test]
    fn a_picture_fits_both_limits_and_is_never_enlarged() {
        assert_eq!(fitted(1200, 1600, IMAGE_BOX), (600, 800));
        assert_eq!(fitted(1200, 1600, THUMBNAIL_BOX), (140, 187));
        // Koha keeps 140 × 204 here (edge case 3).
        assert_eq!(fitted(366, 534, THUMBNAIL_BOX), (137, 200));
        assert_eq!(fitted(366, 534, IMAGE_BOX), (366, 534));
        assert_eq!(fitted(100, 150, THUMBNAIL_BOX), (100, 150));
        assert_eq!(fitted(1, 10_000, THUMBNAIL_BOX), (1, 200));
        assert_eq!(fitted(10_000, 1, IMAGE_BOX), (600, 1));
    }

    #[test]
    fn a_jpeg_stays_a_jpeg_in_both_sizes() {
        let cover = prepare(&jpeg(1200, 1600)).unwrap();
        assert_eq!(cover.format(), CoverFormat::Jpeg);
        assert_eq!((cover.image().width, cover.image().height), (600, 800));
        assert_eq!(
            (cover.thumbnail().width, cover.thumbnail().height),
            (140, 187)
        );
        assert_eq!(
            ImageType::sniff(&cover.image().bytes),
            Some(ImageType::Jpeg)
        );
        assert_eq!(decoded(&cover.thumbnail().bytes).width(), 140);
        assert_eq!(cover.sha256().len(), 64);
    }

    #[test]
    fn a_small_png_keeps_its_size_and_a_gif_becomes_a_png() {
        let cover = prepare(&png(100, 150)).unwrap();
        assert_eq!(cover.format(), CoverFormat::Png);
        assert_eq!((cover.image().width, cover.image().height), (100, 150));
        assert_eq!(
            (cover.thumbnail().width, cover.thumbnail().height),
            (100, 150)
        );
        let mut gif = Vec::new();
        DynamicImage::ImageRgba8(ImageBuffer::from_pixel(30, 40, Rgba([1, 2, 3, 255])))
            .write_to(&mut Cursor::new(&mut gif), ImageFormat::Gif)
            .unwrap();
        let cover = prepare(&gif).unwrap();
        assert_eq!(cover.format(), CoverFormat::Png);
        assert_eq!(ImageType::sniff(&cover.image().bytes), Some(ImageType::Png));
    }

    #[test]
    fn transparency_survives() {
        let picture =
            ImageBuffer::from_fn(20, 20, |x, _| Rgba([0, 0, 0, if x < 10 { 0 } else { 255 }]));
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(picture)
            .write_with_encoder(PngEncoder::new(&mut bytes))
            .unwrap();
        let kept = decoded(&prepare(&bytes).unwrap().image().bytes);
        assert!(kept.color().has_alpha());
        assert_eq!(kept.to_rgba8().get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn a_file_too_big_another_kind_or_damaged_is_refused() {
        let mut big = png(10, 10);
        big.resize(MAX_IMAGE_BYTES + 1, 0);
        assert_eq!(prepare(&big), Err(CoverImageError::TooBig));
        assert_eq!(
            prepare(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Err(CoverImageError::NotAnImage)
        );
        assert_eq!(prepare(b"plain text"), Err(CoverImageError::NotAnImage));
        let whole = png(200, 300);
        let cut = &whole[..whole.len() / 2];
        assert_eq!(prepare(cut), Err(CoverImageError::Damaged));
    }

    #[test]
    fn too_many_pixels_are_refused_from_the_header() {
        assert_eq!(
            prepare(&png(1, 20_000)),
            Err(CoverImageError::TooManyPixels {
                width: 1,
                height: 20_000
            })
        );
        // A PNG header that declares 30,000 × 30,000 pixels and carries none.
        let mut header = png(1, 1);
        header[16..20].copy_from_slice(&30_000u32.to_be_bytes());
        header[20..24].copy_from_slice(&30_000u32.to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(&header[12..29]);
        header[29..33].copy_from_slice(&crc.sum().to_be_bytes());
        assert_eq!(
            prepare(&header),
            Err(CoverImageError::TooManyPixels {
                width: 30_000,
                height: 30_000
            })
        );
    }

    #[test]
    fn a_turned_photo_is_kept_upright_without_its_metadata() {
        // EXIF that says "turned 90°" (orientation 6), and nothing else.
        let exif = vec![
            0x4D, 0x4D, 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08, 0x00, 0x01, 0x01, 0x12, 0x00, 0x03,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let picture = ImageBuffer::from_pixel(40, 20, Rgb([10, 20, 30]));
        let mut bytes = Vec::new();
        let mut encoder = PngEncoder::new(&mut bytes);
        image::ImageEncoder::set_exif_metadata(&mut encoder, exif).unwrap();
        DynamicImage::ImageRgb8(picture)
            .write_with_encoder(encoder)
            .unwrap();
        let cover = prepare(&bytes).unwrap();
        assert_eq!((cover.image().width, cover.image().height), (20, 40));
        let kept = &cover.image().bytes;
        assert!(!kept.windows(4).any(|chunk| chunk == b"eXIf"));
    }

    #[test]
    fn the_addresses_of_a_cover() {
        assert_eq!(CoverId(7).url(), "/capa/7");
        assert_eq!(CoverId(7).thumbnail_url(), "/capa/7/miniatura");
    }
}
