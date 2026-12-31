// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the barcode in a picture from the camera of a staff member's phone
//! (docs/specs/interface/camera.md, items 7 to 10).

use std::collections::HashSet;
use std::io::Cursor;

use image::{ImageFormat, ImageReader};
use rxing::helpers::detect_in_luma_slice_with_hints;
use rxing::{BarcodeFormat, DecodeHints};

/// Most bytes of a picture: far more than a frame of [`MAX_SIDE`] needs.
pub const MAX_PICTURE_BYTES: usize = 1024 * 1024;

/// The longest side of a picture, checked before it is opened.
const MAX_SIDE: u32 = 1920;

/// The codes on books (EAN, UPC) and on library labels. The 2 of 5 kinds have no reliable
/// start and stop, so a label cut by the edge of the picture would give another number.
const FORMATS: [BarcodeFormat; 6] = [
    BarcodeFormat::EAN_13,
    BarcodeFormat::EAN_8,
    BarcodeFormat::UPC_A,
    BarcodeFormat::CODE_39,
    BarcodeFormat::CODE_128,
    BarcodeFormat::CODABAR,
];

/// Why a picture was not searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// More than [`MAX_PICTURE_BYTES`], or a side longer than the camera page sends.
    #[error("the picture is too large")]
    TooLarge,
    /// Not a JPEG that can be opened.
    #[error("not a readable JPEG picture")]
    Unreadable,
}

/// The barcode in a JPEG picture, lying across it or along it; `None` when it shows none.
///
/// # Errors
///
/// [`PictureError`] for a picture that is too large or cannot be opened.
pub fn barcode_in(picture: &[u8]) -> Result<Option<String>, PictureError> {
    if picture.len() > MAX_PICTURE_BYTES {
        return Err(PictureError::TooLarge);
    }
    let reader = || ImageReader::with_format(Cursor::new(picture), ImageFormat::Jpeg);
    let (width, height) = reader()
        .into_dimensions()
        .map_err(|_| PictureError::Unreadable)?;
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(PictureError::TooLarge);
    }
    let gray = reader()
        .decode()
        .map_err(|_| PictureError::Unreadable)?
        .into_luma8()
        .into_raw();
    Ok(decode(&gray, width, height).or_else(|| decode(&contrasted(&gray, width)?, width, height)))
}

fn decode(gray: &[u8], width: u32, height: u32) -> Option<String> {
    let mut hints = DecodeHints {
        PossibleFormats: Some(HashSet::from(FORMATS)),
        TryHarder: Some(true),
        ..DecodeHints::default()
    };
    // An error here is a picture without a barcode, which is most of them.
    let found = detect_in_luma_slice_with_hints(gray, width, height, None, &mut hints).ok()?;
    let code = found.getText().trim();
    (!code.is_empty()).then(|| code.to_owned())
}

/// Black where a point is darker than what is around it, white elsewhere. The decoder looks
/// for one limit between dark and light in a whole line, which a cover or a table around the
/// label, or a shadow, puts in the wrong place.
fn contrasted(gray: &[u8], width: u32) -> Option<Vec<u8>> {
    /// How far around a point to look: wider than the widest bar.
    const AROUND: usize = 24;
    /// How much darker it has to be, so that a flat surface stays white.
    const DARKER: u32 = 10;
    let width = usize::try_from(width).ok().filter(|width| *width > 0)?;
    let height = gray.len() / width;
    // Each place holds the sum of all points above and to the left of it.
    let line = width + 1;
    let mut sums = vec![0_u32; line];
    for row in gray.chunks_exact(width) {
        let above = sums.len() - line;
        let mut sum = 0_u32;
        sums.push(0);
        for (x, light) in row.iter().enumerate() {
            sum += u32::from(*light);
            sums.push(sum + sums.get(above + x + 1)?);
        }
    }
    let mut result = Vec::with_capacity(gray.len());
    for (y, row) in gray.chunks_exact(width).enumerate() {
        let top = y.saturating_sub(AROUND);
        let bottom = (y + AROUND + 1).min(height);
        for (x, light) in row.iter().enumerate() {
            let left = x.saturating_sub(AROUND);
            let right = (x + AROUND + 1).min(width);
            let at = |x: usize, y: usize| sums.get(y * line + x).copied();
            let sum = at(right, bottom)? + at(left, top)? - at(left, bottom)? - at(right, top)?;
            let points = u32::try_from((right - left) * (bottom - top)).ok()?;
            let dark = (u32::from(*light) + DARKER) * points < sum;
            result.push(if dark { 0 } else { u8::MAX });
        }
    }
    Some(result)
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::{GrayImage, Luma, imageops};
    use rxing::{MultiFormatWriter, Writer};

    /// A code drawn on a gray table, by the size of picture the page sends.
    fn picture(code: &str, format: BarcodeFormat) -> GrayImage {
        let bars = MultiFormatWriter.encode(code, &format, 640, 160).unwrap();
        let (left, top) = (300, 250);
        GrayImage::from_fn(1280, 720, |x, y| {
            let inside =
                (left..left + bars.width()).contains(&x) && (top..top + bars.height()).contains(&y);
            Luma([match inside {
                true if bars.get(x - left, y - top) => 40,
                true => 220,
                false => 128,
            }])
        })
    }

    fn jpeg(picture: &GrayImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 80)
            .encode_image(picture)
            .unwrap();
        bytes
    }

    #[test]
    fn every_kind_of_label_is_read() {
        for (code, format) in [
            ("9788535910667", BarcodeFormat::EAN_13),
            ("96385074", BarcodeFormat::EAN_8),
            ("036000291452", BarcodeFormat::UPC_A),
            ("BIB-00101", BarcodeFormat::CODE_39),
            ("ab00101", BarcodeFormat::CODE_128),
            ("30001000101", BarcodeFormat::CODABAR),
        ] {
            let straight = picture(code, format);
            for (how, seen) in [
                ("straight", straight.clone()),
                ("turned", imageops::rotate90(&straight)),
                ("out of focus", imageops::blur(&straight, 0.8)),
            ] {
                assert_eq!(
                    barcode_in(&jpeg(&seen)),
                    Ok(Some(code.to_owned())),
                    "{format:?} {how}"
                );
            }
        }
    }

    #[test]
    fn a_picture_without_a_barcode_gives_nothing() {
        let table = GrayImage::from_pixel(1280, 720, Luma([128]));
        assert_eq!(barcode_in(&jpeg(&table)), Ok(None));
        let dot = GrayImage::from_pixel(1, 1, Luma([0]));
        assert_eq!(barcode_in(&jpeg(&dot)), Ok(None));
    }

    #[test]
    fn what_is_not_a_picture_of_the_camera_is_refused() {
        assert_eq!(barcode_in(b""), Err(PictureError::Unreadable));
        assert_eq!(barcode_in(b"not a picture"), Err(PictureError::Unreadable));
        let wide = GrayImage::from_pixel(MAX_SIDE + 1, 1, Luma([0]));
        assert_eq!(barcode_in(&jpeg(&wide)), Err(PictureError::TooLarge));
        assert_eq!(
            barcode_in(&vec![0; MAX_PICTURE_BYTES + 1]),
            Err(PictureError::TooLarge)
        );
        let whole = jpeg(&picture("ab00101", BarcodeFormat::CODE_128));
        // A file cut in the middle of its head.
        assert_eq!(
            barcode_in(whole.get(..20).unwrap()),
            Err(PictureError::Unreadable)
        );
    }
}
