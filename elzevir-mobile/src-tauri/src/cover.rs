// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes the photograph of a cover light enough to send.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};

use crate::error::AppError;

const MAX_WIDTH: u32 = 900;
const MAX_HEIGHT: u32 = 1350;
const JPEG_QUALITY: u8 = 82;
/// The largest file taken from the camera.
const MAX_BYTES: usize = 40 * 1024 * 1024;
/// The most memory one photograph may take once open (a 108 megapixel photo).
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// Reads a photograph, turns it upright, shrinks it and writes it as JPEG.
///
/// Phones store the picture as the sensor saw it and note in EXIF how it was
/// held. JPEG written here has no EXIF, so the turn is applied to the picture.
pub fn compress(photo: &[u8]) -> Result<Vec<u8>, AppError> {
    if photo.len() > MAX_BYTES {
        return Err(AppError::ImageTooLarge);
    }
    let mut reader = ImageReader::new(Cursor::new(photo))
        .with_guessed_format()
        .map_err(|_| AppError::UnreadableImage)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(refusal)?;
    // A photo with broken EXIF is still a photo: it goes as it is stored.
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(refusal)?;
    picture.apply_orientation(orientation);
    if picture.width() > MAX_WIDTH || picture.height() > MAX_HEIGHT {
        picture = picture.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }
    let mut jpeg = Vec::new();
    // JPEG has no transparency, which a PNG or WebP may bring.
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&picture.to_rgb8())
        .map_err(refusal)?;
    Ok(jpeg)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "used as a function in map_err"
)]
fn refusal(error: image::ImageError) -> AppError {
    match error {
        image::ImageError::Limits(_) => AppError::ImageTooLarge,
        _ => AppError::UnreadableImage,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    /// A JPEG lying on its side, red on the left, with the EXIF turn given.
    fn photo(width: u32, height: u32, orientation: u8) -> Vec<u8> {
        let picture = RgbImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode_image(&picture)
            .unwrap();
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        let mut whole = vec![0xff, 0xd8, 0xff, 0xe1];
        whole.extend(length);
        whole.extend(exif);
        whole.extend(jpeg.into_iter().skip(2));
        whole
    }

    #[test]
    fn a_photo_taken_upright_arrives_upright() {
        // 6: the phone was upright, so the picture turns a quarter to the right
        // and what was on the left goes to the top.
        let sent = image::load_from_memory(&compress(&photo(400, 200, 6)).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!((sent.width(), sent.height()), (200, 400));
        assert!(sent.get_pixel(100, 20).0[0] > 200);
        assert!(sent.get_pixel(100, 380).0[2] > 200);
    }

    #[test]
    fn a_large_photo_shrinks_and_a_small_one_does_not_grow() {
        let large = image::load_from_memory(&compress(&photo(3000, 4000, 1)).unwrap()).unwrap();
        assert_eq!((large.width(), large.height()), (900, 1200));
        let small = image::load_from_memory(&compress(&photo(80, 120, 1)).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (80, 120));
    }

    #[test]
    fn a_picture_with_transparency_is_taken() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(10, 10, Rgba([1, 2, 3, 0]))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        assert!(compress(png.get_ref()).is_ok());
    }

    #[test]
    fn what_is_not_a_picture_is_refused() {
        assert_eq!(compress(b"not a photo"), Err(AppError::UnreadableImage));
        assert_eq!(compress(&[]), Err(AppError::UnreadableImage));
        assert_eq!(
            compress(&vec![0; MAX_BYTES + 1]),
            Err(AppError::ImageTooLarge)
        );
    }
}
