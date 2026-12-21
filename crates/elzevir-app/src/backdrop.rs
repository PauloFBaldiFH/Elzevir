// SPDX-License-Identifier: GPL-3.0-or-later
//! The background of the OPAC pages and the browser icon
//! (docs/specs/interface/appearance.md, items 15 to 21).

use image::{DynamicImage, RgbaImage, imageops};
use serde::{Deserialize, Serialize};

use crate::content_images::{ImageBytes, ImageId, MAX_IMAGE_BYTES};
use crate::covers::{CoverFormat, CoverImageError, decoded, encoded, fitted, scaled};

/// Most bytes of a picture sent as the background: a photo from a phone (spec, item 16).
pub const MAX_BACKGROUND_UPLOAD_BYTES: usize = 12 * 1024 * 1024;

/// Fewest pixels of a background's shorter side.
pub const MIN_BACKGROUND_SIDE: u32 = 600;

/// The box the kept background fits in.
pub const BACKGROUND_BOX: (u32, u32) = (1920, 1920);

/// Most bytes of a picture sent as the browser icon (spec, item 20).
pub const MAX_ICON_UPLOAD_BYTES: usize = MAX_IMAGE_BYTES;

/// Fewest pixels of the longer side of a picture sent as the icon.
pub const MIN_ICON_SIDE: u32 = 16;

/// The most pixels of the kept icon's side.
pub const ICON_SIDE: u32 = 256;

/// The drawings the library picks from (spec, item 15). Their files are in the web
/// crate's `assets/backdrops/` and their strength and size in `elzevir.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Backdrop {
    /// The grid of dots the OPAC always had.
    #[default]
    Dots,
    /// No drawing.
    Plain,
    /// Waves at the foot of the window.
    Waves,
    /// Two shelves of books.
    Shelf,
    /// Books, glasses, cups and lamps, in line.
    Reading,
    /// Letters of every size.
    Letters,
    /// Leaves.
    Leaves,
    /// Constellations.
    Stars,
    /// Hills with trees and the sun.
    Hills,
    /// Tiles after the Portuguese ones.
    Tiles,
    /// The contour lines of a map.
    Contours,
    /// Soft patches of color.
    Aurora,
    /// Small shapes.
    Confetti,
}

impl Backdrop {
    /// Every drawing, in the order of the specification.
    pub const ALL: [Self; 13] = [
        Self::Dots,
        Self::Plain,
        Self::Waves,
        Self::Shelf,
        Self::Reading,
        Self::Letters,
        Self::Leaves,
        Self::Stars,
        Self::Hills,
        Self::Tiles,
        Self::Contours,
        Self::Aurora,
        Self::Confetti,
    ];

    /// Its name, stored in `appearance.background`, sent by the form and written in the
    /// page's `data-backdrop`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dots => "dots",
            Self::Plain => "plain",
            Self::Waves => "waves",
            Self::Shelf => "shelf",
            Self::Reading => "reading",
            Self::Letters => "letters",
            Self::Leaves => "leaves",
            Self::Stars => "stars",
            Self::Hills => "hills",
            Self::Tiles => "tiles",
            Self::Contours => "contours",
            Self::Aurora => "aurora",
            Self::Confetti => "confetti",
        }
    }

    /// The drawing named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// Whether it draws enough for the page's content to need its own sheet (spec,
    /// item 18).
    #[must_use]
    pub const fn needs_sheet(self) -> bool {
        !matches!(self, Self::Dots | Self::Plain)
    }
}

/// The library's own background image, kept until it is deleted or replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnBackground {
    /// The image.
    pub image: ImageId,
    /// Whether the OPAC shows it in place of the drawing.
    pub shown: bool,
}

/// The background of the OPAC pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Background {
    /// The drawing chosen last, which comes back when the image goes.
    pub drawing: Backdrop,
    /// The library's image, if it sent one.
    pub own: Option<OwnBackground>,
}

impl Background {
    /// The library's image, when the OPAC shows it.
    #[must_use]
    pub fn shown_image(&self) -> Option<ImageId> {
        self.own.filter(|own| own.shown).map(|own| own.image)
    }
}

/// What the form chooses (spec, item 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundChoice {
    /// A drawing.
    Drawing(Backdrop),
    /// The library's image.
    Own,
}

/// Why a picture cannot be the background or the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// The file has too many bytes.
    #[error("the file is too large")]
    TooBig,
    /// It is not a PNG, JPEG, GIF or WebP image.
    #[error("the file is not a PNG, JPEG, GIF or WebP image")]
    NotAnImage,
    /// It cannot be read to its end.
    #[error("the image is damaged")]
    Damaged,
    /// It has too few pixels.
    #[error("the image is too small: {width} by {height} pixels")]
    TooSmall {
        /// Its width.
        width: u32,
        /// Its height.
        height: u32,
    },
    /// It has too many pixels.
    #[error("the image has too many pixels: {width} by {height}")]
    TooManyPixels {
        /// Its declared width.
        width: u32,
        /// Its declared height.
        height: u32,
    },
}

impl From<CoverImageError> for PictureError {
    fn from(error: CoverImageError) -> Self {
        match error {
            CoverImageError::TooBig => Self::TooBig,
            CoverImageError::NotAnImage => Self::NotAnImage,
            CoverImageError::Damaged => Self::Damaged,
            CoverImageError::TooManyPixels { width, height } => {
                Self::TooManyPixels { width, height }
            }
        }
    }
}

/// `picture` written again as `format`, to keep with the images of news and pages.
fn kept(picture: &DynamicImage, format: CoverFormat) -> Result<ImageBytes, PictureError> {
    ImageBytes::new(encoded(picture, format)?.bytes).map_err(|_| PictureError::TooBig)
}

/// The background as the server keeps it (spec, item 16): upright, small enough for a
/// slow connection, and with nothing the camera wrote beside the picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundImage(ImageBytes);

impl BackgroundImage {
    /// Reads and redraws the picture in `bytes`.
    ///
    /// # Errors
    /// [`PictureError`] when it is not a picture or passes the limits of item 16.
    pub fn from_upload(bytes: &[u8]) -> Result<Self, PictureError> {
        let (picture, _) = decoded(bytes, MAX_BACKGROUND_UPLOAD_BYTES)?;
        let (width, height) = (picture.width(), picture.height());
        if width.min(height) < MIN_BACKGROUND_SIDE {
            return Err(PictureError::TooSmall { width, height });
        }
        let format = if picture.color().has_alpha() {
            CoverFormat::Png
        } else {
            CoverFormat::Jpeg
        };
        let picture = scaled(&picture, fitted(width, height, BACKGROUND_BOX));
        kept(&picture, format).map(Self)
    }

    /// The image.
    #[must_use]
    pub const fn image(&self) -> &ImageBytes {
        &self.0
    }
}

/// The browser icon as the server keeps it (spec, item 20): a square PNG, with the
/// picture whole in the middle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconImage(ImageBytes);

impl IconImage {
    /// Reads and redraws the picture in `bytes`.
    ///
    /// # Errors
    /// [`PictureError`] when it is not a picture or passes the limits of item 20.
    pub fn from_upload(bytes: &[u8]) -> Result<Self, PictureError> {
        let (picture, _) = decoded(bytes, MAX_ICON_UPLOAD_BYTES)?;
        let (width, height) = (picture.width(), picture.height());
        if width.max(height) < MIN_ICON_SIDE {
            return Err(PictureError::TooSmall { width, height });
        }
        let picture = scaled(&picture, fitted(width, height, (ICON_SIDE, ICON_SIDE)));
        let side = picture.width().max(picture.height());
        let mut square = RgbaImage::new(side, side);
        imageops::overlay(
            &mut square,
            &picture.to_rgba8(),
            i64::from((side - picture.width()) / 2),
            i64::from((side - picture.height()) / 2),
        );
        kept(&DynamicImage::ImageRgba8(square), CoverFormat::Png).map(Self)
    }

    /// The image.
    #[must_use]
    pub const fn image(&self) -> &ImageBytes {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView as _, RgbImage};

    use super::*;
    use crate::content_images::ImageType;

    fn file(picture: &DynamicImage) -> Vec<u8> {
        encoded(picture, CoverFormat::Png).unwrap().bytes
    }

    fn plain(width: u32, height: u32) -> Vec<u8> {
        file(&DynamicImage::ImageRgb8(RgbImage::new(width, height)))
    }

    fn size(image: &ImageBytes) -> (u32, u32) {
        image::load_from_memory(image.bytes()).unwrap().dimensions()
    }

    #[test]
    fn drawings_round_trip_by_name() {
        for drawing in Backdrop::ALL {
            assert_eq!(Backdrop::from_name(drawing.as_str()), Some(drawing));
        }
        assert_eq!(Backdrop::from_name("own"), None);
        assert_eq!(Backdrop::default(), Backdrop::Dots);
        assert!(!Backdrop::Dots.needs_sheet() && !Backdrop::Plain.needs_sheet());
        assert!(Backdrop::Tiles.needs_sheet());
    }

    #[test]
    fn a_background_is_redrawn_within_its_box() {
        let wide = BackgroundImage::from_upload(&plain(2400, 1200)).unwrap();
        assert_eq!(size(wide.image()), (1920, 960));
        assert_eq!(wide.image().kind(), ImageType::Jpeg);
        // A smaller one keeps its size, and a transparent one its transparency.
        let clear = DynamicImage::ImageRgba8(RgbaImage::new(700, 600));
        let clear = BackgroundImage::from_upload(&file(&clear)).unwrap();
        assert_eq!(size(clear.image()), (700, 600));
        assert_eq!(clear.image().kind(), ImageType::Png);
    }

    #[test]
    fn a_background_out_of_its_limits_is_refused_with_the_size_found() {
        let refused = |bytes: &[u8]| BackgroundImage::from_upload(bytes).unwrap_err();
        assert_eq!(
            refused(&plain(1200, 599)),
            PictureError::TooSmall {
                width: 1200,
                height: 599
            }
        );
        assert_eq!(
            refused(&plain(10_001, 1)),
            PictureError::TooManyPixels {
                width: 10_001,
                height: 1
            }
        );
        assert_eq!(refused(b"<svg onload='x'/>"), PictureError::NotAnImage);
        let whole = plain(700, 700);
        assert_eq!(refused(whole.get(..40).unwrap()), PictureError::Damaged);
        assert_eq!(
            refused(&vec![0; MAX_BACKGROUND_UPLOAD_BYTES + 1]),
            PictureError::TooBig
        );
    }

    #[test]
    fn an_icon_is_a_square_with_the_whole_picture_in_the_middle() {
        let logo = DynamicImage::ImageRgb8(RgbImage::from_pixel(800, 200, image::Rgb([200, 0, 0])));
        let icon = IconImage::from_upload(&file(&logo)).unwrap();
        assert_eq!(icon.image().kind(), ImageType::Png);
        let drawn = image::load_from_memory(icon.image().bytes()).unwrap();
        assert_eq!(drawn.dimensions(), (256, 256));
        assert_eq!(drawn.get_pixel(128, 10).0[3], 0);
        assert_eq!(drawn.get_pixel(128, 128).0, [200, 0, 0, 255]);
        // A small one is not enlarged, and one of 15 pixels is refused.
        let small = IconImage::from_upload(&plain(32, 32)).unwrap();
        assert_eq!(size(small.image()), (32, 32));
        assert_eq!(
            IconImage::from_upload(&plain(15, 15)),
            Err(PictureError::TooSmall {
                width: 15,
                height: 15
            })
        );
    }

    #[test]
    fn a_kept_image_is_shown_only_when_chosen() {
        let own = |shown| Background {
            drawing: Backdrop::Waves,
            own: Some(OwnBackground {
                image: ImageId(4),
                shown,
            }),
        };
        assert_eq!(own(true).shown_image(), Some(ImageId(4)));
        assert_eq!(own(false).shown_image(), None);
        assert_eq!(Background::default().shown_image(), None);
    }
}
