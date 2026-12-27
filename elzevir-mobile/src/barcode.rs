// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds a barcode in a picture.

use std::collections::HashSet;

use rxing::helpers::detect_in_luma_slice_with_hints;
use rxing::{BarcodeFormat, DecodeHints};

/// The codes on books (EAN, UPC) and on library labels.
const FORMATS: [BarcodeFormat; 6] = [
    BarcodeFormat::EAN_13,
    BarcodeFormat::EAN_8,
    BarcodeFormat::UPC_A,
    BarcodeFormat::CODE_39,
    BarcodeFormat::CODE_128,
    BarcodeFormat::CODABAR,
];

/// How long a code has to be out of sight, in milliseconds, to be read again.
const AWAY: f64 = 1500.0;

/// The barcode in a picture of red, green, blue and alpha bytes. The code may
/// lie across the picture or along it.
pub(crate) fn find(pixels: &[u8], width: u32, height: u32) -> Option<String> {
    let gray: Vec<u8> = pixels
        .chunks_exact(4)
        .map(|pixel| match pixel {
            // The usual weights of brightness, in parts of 256.
            &[red, green, blue, _] => {
                let sum = u32::from(red) * 77 + u32::from(green) * 150 + u32::from(blue) * 29;
                u8::try_from(sum / 256).unwrap_or(u8::MAX)
            }
            _ => 0,
        })
        .collect();
    decode(&gray, width, height).or_else(|| decode(&contrasted(&gray, width)?, width, height))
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

/// Black where a point is darker than what is around it, white elsewhere. The
/// decoder looks for one limit between dark and light in a whole line, which a
/// cover or a table around the label, or a shadow, puts in the wrong place.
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

/// Decides when a code seen by the camera counts as a reading.
///
/// Code 39 and Codabar have no check digit, and a blurred picture can give a
/// wrong code: two pictures in a row have to agree. A code that stays in front
/// of the camera counts once.
#[derive(Default)]
pub(crate) struct Sightings {
    previous: Option<String>,
    taken: Option<(String, f64)>,
}

impl Sightings {
    /// Takes what one picture showed at `now`, in milliseconds.
    pub(crate) fn see(&mut self, code: Option<String>, now: f64) -> Option<String> {
        let agreed = code.is_some() && code == self.previous;
        self.previous.clone_from(&code);
        let code = code?;
        if let Some((taken, seen)) = &mut self.taken
            && *taken == code
            && now - *seen < AWAY
        {
            *seen = now;
            return None;
        }
        agreed.then(|| {
            self.taken = Some((code.clone(), now));
            code
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;
    use rxing::{MultiFormatWriter, Writer};

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;

    /// A code drawn on a gray table, by the camera's size of picture.
    fn picture(code: &str, format: BarcodeFormat) -> Vec<u8> {
        let bars = MultiFormatWriter.encode(code, &format, 640, 160).unwrap();
        let (left, top) = (300, 250);
        (0..HEIGHT)
            .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let inside = (left..left + bars.width()).contains(&x)
                    && (top..top + bars.height()).contains(&y);
                let light = match inside {
                    true if bars.get(x - left, y - top) => 40,
                    true => 220,
                    false => 128,
                };
                [light, light, light, 255]
            })
            .collect()
    }

    fn turned(pixels: &[u8]) -> Vec<u8> {
        let row = WIDTH as usize * 4;
        (0..WIDTH as usize)
            .flat_map(|x| {
                (0..HEIGHT as usize).rev().flat_map(move |y| {
                    let at = y * row + x * 4;
                    pixels.get(at..at + 4).unwrap().to_vec()
                })
            })
            .collect()
    }

    /// Mixes each pixel with its neighbors, as a camera out of focus does.
    fn blurred(pixels: &[u8]) -> Vec<u8> {
        (0..pixels.len())
            .map(|at| {
                let near = [at.saturating_sub(4), at, (at + 4).min(pixels.len() - 1)];
                let sum: u32 = near.iter().map(|&i| u32::from(pixels[i])).sum();
                u8::try_from(sum / 3).unwrap()
            })
            .collect()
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
            let found = |pixels: &[u8], w, h| find(pixels, w, h);
            assert_eq!(found(&straight, WIDTH, HEIGHT).as_deref(), Some(code));
            assert_eq!(
                found(&turned(&straight), HEIGHT, WIDTH).as_deref(),
                Some(code),
                "{format:?} turned"
            );
            assert_eq!(
                found(&blurred(&straight), WIDTH, HEIGHT).as_deref(),
                Some(code),
                "{format:?} blurred"
            );
        }
    }

    #[test]
    fn a_picture_without_a_barcode_gives_nothing() {
        let table = [128, 128, 128, 255].repeat((WIDTH * HEIGHT) as usize);
        assert_eq!(find(&table, WIDTH, HEIGHT), None);
        assert_eq!(find(&[], 0, 0), None);
        assert_eq!(find(&[1, 2, 3], WIDTH, HEIGHT), None);
    }

    #[test]
    fn two_pictures_have_to_agree() {
        let code = |text: &str| Some(text.to_owned());
        let mut sightings = Sightings::default();
        assert_eq!(sightings.see(code("101"), 0.0), None);
        assert_eq!(sightings.see(code("107"), 100.0), None);
        assert_eq!(sightings.see(None, 200.0), None);
        assert_eq!(sightings.see(code("101"), 300.0), None);
        assert_eq!(sightings.see(code("101"), 400.0), code("101"));
    }

    #[test]
    fn a_book_left_in_front_of_the_camera_counts_once() {
        let code = |text: &str| Some(text.to_owned());
        let mut sightings = Sightings::default();
        sightings.see(code("101"), 0.0);
        assert_eq!(sightings.see(code("101"), 100.0), code("101"));
        for now in [200.0, 1600.0, 3000.0] {
            assert_eq!(sightings.see(code("101"), now), None);
        }
        // The next book, and then the first one again after it went away.
        sightings.see(code("102"), 3100.0);
        assert_eq!(sightings.see(code("102"), 3200.0), code("102"));
        assert_eq!(sightings.see(None, 3300.0), None);
        assert_eq!(sightings.see(code("102"), 5000.0), None);
        assert_eq!(sightings.see(code("102"), 5100.0), code("102"));
    }
}
