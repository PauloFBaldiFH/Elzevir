// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's local covers read from a dump (covers.md, items 14, 15 and 17), with
//! fictional records and images drawn here.

use std::fmt::Write as _;
use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::covers::{CoverFormat, IMAGE_BOX};
use crate::koha_migration::plan;

/// A PNG of `width` × `height` pixels of one colour.
fn png(width: u32, height: u32, shade: u8) -> Vec<u8> {
    let picture = RgbImage::from_pixel(width, height, Rgb([shade, 40, 90]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// The bytes as an `X'…'` literal of `MySQL`.
fn hex(bytes: &[u8]) -> String {
    let mut text = String::from("X'");
    for byte in bytes {
        write!(text, "{byte:02X}").unwrap();
    }
    text.push('\'');
    text
}

/// The bytes as `mysqldump` writes a blob by default: `_binary '…'` with escapes.
fn escaped(bytes: &[u8]) -> String {
    let mut text = String::from("_binary '");
    for byte in bytes {
        match byte {
            0 => text.push_str("\\0"),
            b'\'' => text.push_str("\\'"),
            b'\\' => text.push_str("\\\\"),
            b'\n' => text.push_str("\\n"),
            b'\r' => text.push_str("\\r"),
            26 => text.push_str("\\Z"),
            // The dump is read as bytes; a byte past ASCII stands for itself.
            byte => text.push(char::from(*byte)),
        }
    }
    text.push('\'');
    text
}

fn dump(rows: &[String], preferences: &str) -> Vec<u8> {
    let mut sql = String::from(
        "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `systempreferences` (`variable` varchar(50), `value` mediumtext);
",
    );
    if !preferences.is_empty() {
        writeln!(sql, "INSERT INTO `systempreferences` VALUES {preferences};").unwrap();
    }
    sql.push_str(
        "CREATE TABLE `cover_images` (`imagenumber` int, `biblionumber` int, `itemnumber` int,
  `mimetype` varchar(15), `imagefile` mediumblob, `thumbnail` mediumblob,
  `timestamp` timestamp);
",
    );
    writeln!(sql, "INSERT INTO `cover_images` VALUES {};", rows.join(",")).unwrap();
    // `_binary` strings hold bytes past ASCII as themselves, not as UTF-8.
    sql.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect()
}

fn row(imagenumber: u64, biblio: &str, item: &str, image: &str) -> String {
    format!("({imagenumber},{biblio},{item},'image/png',{image},X'00','2026-12-06 10:00:00')")
}

fn read(rows: &[String], preferences: &str) -> KohaPlan {
    plan(
        Cursor::new(dump(rows, preferences)),
        date(2026, 12, 6),
        &TimeZone::UTC,
    )
    .unwrap()
}

#[test]
fn covers_come_by_record_in_imagenumber_order() {
    let plan = read(
        &[
            row(9, "20", "NULL", &hex(&png(30, 40, 9))),
            row(3, "20", "NULL", &escaped(&png(30, 40, 3))),
            row(5, "10", "NULL", &hex(&png(30, 40, 5))),
        ],
        "",
    );
    assert_eq!(plan.covers.len(), 3);
    let (batch, read) = plan.covers_batch();
    let order: Vec<(u64, u64)> = batch
        .covers
        .iter()
        .map(|cover| (cover.biblionumber, cover.koha_id))
        .collect();
    assert_eq!(order, [(10, 5), (20, 3), (20, 9)]);
    assert!(read.left.is_empty());
    assert_eq!(batch.covers[1].cover.format(), CoverFormat::Png);
    assert_eq!(batch.covers[1].cover.image().width, 30);
}

/// `mysqldump` puts a backslash before a byte that could start a character of the
/// connection's character set and does not; the byte is the byte.
#[test]
fn a_backslash_before_a_byte_past_ascii_leaves_the_cover_as_it_was() {
    let image = png(30, 40, 200);
    assert!(image.iter().any(|byte| !byte.is_ascii()));
    let mut guarded = String::new();
    for character in escaped(&image).chars() {
        if !character.is_ascii() {
            guarded.push('\\');
        }
        guarded.push(character);
    }
    let plain = read(&[row(1, "10", "NULL", &hex(&image))], "");
    let guarded = read(&[row(1, "10", "NULL", &guarded)], "");
    assert_eq!(guarded.covers.len(), 1);
    let (plain, _) = plain.covers_batch();
    let (guarded, _) = guarded.covers_batch();
    assert_eq!(
        guarded.covers[0].cover.image(),
        plain.covers[0].cover.image()
    );
}

#[test]
fn an_items_cover_comes_with_its_record_and_one_without_a_record_does_not() {
    let plan = read(
        &[
            row(1, "10", "100", &hex(&png(20, 30, 1))),
            row(2, "NULL", "200", &hex(&png(20, 30, 2))),
            row(3, "NULL", "NULL", &hex(&png(20, 30, 3))),
        ],
        "",
    );
    let (batch, read) = plan.covers_batch();
    assert_eq!(batch.covers.len(), 1);
    assert_eq!(batch.covers[0].koha_id, 1);
    assert_eq!(read.item_covers, 1);
    assert_eq!(read.left.get(&CoverLeftover::ItemOnly), Some(&1));
    assert_eq!(read.left.get(&CoverLeftover::Unlinked), Some(&1));
}

#[test]
fn a_damaged_image_is_left_out_and_a_large_one_is_fitted() {
    let plan = read(
        &[
            row(1, "10", "NULL", "X'89504E470D0A1A0A0000'"),
            row(2, "10", "NULL", "'not an image'"),
            row(3, "11", "NULL", &hex(&png(1200, 1600, 3))),
        ],
        "",
    );
    let (batch, read) = plan.covers_batch();
    assert_eq!(batch.covers.len(), 1);
    let image = batch.covers[0].cover.image();
    assert_eq!((image.width, image.height), IMAGE_BOX);
    assert_eq!(read.left.get(&CoverLeftover::Damaged), Some(&1));
    assert_eq!(read.left.get(&CoverLeftover::NotAnImage), Some(&1));
}

#[test]
fn koha_settings_are_read_with_koha_defaults() {
    let plan = read(&[row(1, "10", "NULL", &hex(&png(5, 5, 1)))], "");
    assert_eq!(plan.covers_shown, KohaCoversShown::default());
    let plan = read(
        &[row(1, "10", "NULL", &hex(&png(5, 5, 1)))],
        "('LocalCoverImages','1'),('OPACLocalCoverImages','0'),('OpenLibraryCovers','1')",
    );
    assert_eq!(
        plan.covers_shown,
        KohaCoversShown {
            staff: true,
            opac: false
        }
    );
    assert_eq!(plan.covers_batch().1.shown, plan.covers_shown);
}

#[test]
fn a_dump_without_covers_brings_none() {
    let sql = "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');";
    let plan = plan(Cursor::new(sql), date(2026, 12, 6), &TimeZone::UTC).unwrap();
    let (batch, read) = plan.covers_batch();
    assert!(batch.covers.is_empty());
    assert_eq!(read, CoversRead::default());
}
