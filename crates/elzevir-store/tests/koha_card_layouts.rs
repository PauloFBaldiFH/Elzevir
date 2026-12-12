// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's images and card layouts written by the switch as library images and card designs
//! (docs/specs/circulation/patron-cards.md, items 28 and 29), with fictional rows and
//! images drawn here.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;
use std::io::Cursor;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::print_settings::{
    CardDesignCommand, ImageCommand, ImageFile, PrintSettings, PrintSettingsCommand,
    PrintSettingsOutput, PrintSwitched, StoredCardDesign, SwitchCounts, SwitchRenamed, SwitchedRow,
};
use elzevir_domain::card_design::CardElement;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::{ImageFormat, Rgb, RgbImage};
use jiff::civil::date;
use jiff::tz::TimeZone;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

const TABLES: &str = "
CREATE TABLE `creator_templates` (`template_id` int, `profile_id` int,
  `template_code` char(100), `template_desc` char(100), `page_width` float,
  `page_height` float, `label_width` float, `label_height` float, `top_text_margin` float,
  `left_text_margin` float, `top_margin` float, `left_margin` float, `cols` int, `rows` int,
  `col_gap` float, `row_gap` float, `units` char(20), `creator` char(15));
INSERT INTO `creator_templates` VALUES
  (4,0,'Cartões fictícios','',210,297,85,50,0,0,10,10,2,5,5,5,'MM','Patroncards');
CREATE TABLE `creator_layouts` (`layout_id` int(4), `barcode_type` char(100),
  `start_label` int(2), `printing_type` char(32), `layout_name` char(25), `guidebox` int(1),
  `oblique_title` int(1), `font` char(10), `font_size` int(4), `scale_width` decimal(28,6),
  `scale_height` decimal(28,6), `units` char(20), `callnum_split` int(1),
  `text_justify` char(1), `format_string` varchar(210), `layout_xml` mediumtext,
  `creator` char(15));
INSERT INTO `creator_layouts` VALUES
  (1,'CODE39',1,'BAR','Carteirinha fictícia',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode',
   '<opt units=\"MM\"><images name=\"image_1\" Dx=\"20\" Tx=\"2\" Ty=\"30\"><data_source image_name=\"Logo fictício\" image_source=\"creator_images\" /></images><text>&lt;firstname&gt;</text><text font=\"TR\" font_size=\"8\" llx=\"2\" lly=\"10\" /></opt>',
   'Patroncards'),
  (2,'CODE39',1,'BAR','Só o selo',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode',
   '<opt units=\"MM\"><images name=\"image_1\" Dx=\"20\" Tx=\"2\" Ty=\"2\"><data_source image_name=\"Selo\" image_source=\"creator_images\" /></images></opt>',
   'Patroncards');
CREATE TABLE `creator_images` (`image_id` int(4), `imagefile` mediumblob,
  `image_name` char(20));
";

/// A PNG of `width` × `height` pixels.
fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbImage::from_pixel(width, height, Rgb([20, 40, 90]));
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

/// Image 1 is the logo layout 1 places, image 3 the seal layout 2 places.
fn the_plan(logo_width: u32) -> KohaPlan {
    let images = format!(
        "INSERT INTO `creator_images` VALUES (1,{},'Logo fictício'),(3,{},'Selo');",
        hex(&png(logo_width, 20)),
        hex(&png(10, 10)),
    );
    let dump = format!("{PATRONS}\n{TABLES}{images}");
    plan(dump.as_bytes(), date(2026, 12, 12), &TimeZone::UTC).unwrap()
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: PrintSettingsCommand) -> PrintSettingsOutput {
    match store
        .submit(WriteCommand::PrintSettings(command))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::PrintSettings(output) => output,
        other => panic!("expected a print settings answer, got {other:?}"),
    }
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> PrintSwitched {
    let (mut batch, _) = plan.print_batch();
    let (images, _) = plan.library_images();
    batch.card_designs = plan.card_designs(&batch.sheets, &images).0;
    batch.images = images;
    match submit(store, PrintSettingsCommand::MigrateKoha(Box::new(batch))) {
        PrintSettingsOutput::Switched(done) => done,
        other => panic!("expected a switch, got {other:?}"),
    }
}

fn add_image(store: &ElzevirStore, name: &str) {
    let file = ImageFile::read(png(4, 4)).unwrap();
    let command = ImageCommand::Add {
        name: name.to_owned(),
        file,
    };
    submit(store, PrintSettingsCommand::Image(command));
}

/// The card designs the switch brought, without the factory one.
fn brought(store: &ElzevirStore) -> Vec<StoredCardDesign> {
    store
        .card_designs()
        .unwrap()
        .into_iter()
        .filter(|design| design.factory.is_none())
        .collect()
}

const fn counts(added: usize, updated: usize, unchanged: usize) -> SwitchCounts {
    SwitchCounts {
        added,
        updated,
        unchanged,
    }
}

#[test]
fn images_and_card_layouts_arrive_once_and_follow_koha() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let done = switch(&store, &the_plan(40));
    assert_eq!(
        (done.images, done.card_designs),
        (counts(2, 0, 0), counts(2, 0, 0))
    );
    let logo = store
        .images()
        .unwrap()
        .into_iter()
        .find(|image| image.name == "Logo fictício")
        .unwrap();
    assert_eq!((logo.width, logo.designs), (40, 1));
    let sheet = store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.fields.name.as_deref() == Some("Cartões fictícios"))
        .unwrap();
    let card = brought(&store)
        .into_iter()
        .find(|design| design.fields.name.as_deref() == Some("Carteirinha fictícia"))
        .unwrap();
    assert_eq!(card.fields.sheet, Some(sheet.id));
    // The element holds the library image now, not Koha's number.
    let CardElement::Image(placed) = &card.fields.design.elements[0] else {
        panic!("an image first");
    };
    assert_eq!(placed.image, logo.id.0);

    // Run again, nothing changes; a logo Koha changed since is updated in place.
    let again = switch(&store, &the_plan(40));
    assert_eq!(
        (again.images, again.card_designs),
        (counts(0, 0, 2), counts(0, 0, 2))
    );
    let changed = switch(&store, &the_plan(30));
    assert_eq!(changed.images, counts(0, 1, 1));
    assert_eq!(store.image(logo.id).unwrap().unwrap().width, 30);

    // A design the library deleted comes again as new.
    submit(
        &store,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Delete {
            id: card.id,
            row_version: card.row_version,
        }),
    );
    let back = switch(&store, &the_plan(30));
    assert_eq!(back.card_designs, counts(1, 0, 1));
}

#[test]
fn taken_names_get_a_number_with_every_letter_folded() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add_image(&store, "LOGO FICTÍCIO");
    let done = switch(&store, &the_plan(40));
    assert_eq!(
        done.renamed,
        [SwitchRenamed {
            row: SwitchedRow::Image,
            koha_id: 1,
            name: "Logo fictício (2)".to_owned(),
        }]
    );
}

#[test]
fn images_past_the_limit_stay_out_with_the_elements_that_place_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for n in 0..50 {
        add_image(&store, &format!("Imagem {n}"));
    }
    let done = switch(&store, &the_plan(40));
    assert_eq!(done.images, counts(0, 0, 0));
    assert_eq!(done.images_past_limit, [1, 3]);
    assert_eq!(done.images_not_placed, [(1, 1), (2, 3)]);
    // Layout 2 had nothing but its image; layout 1 keeps its text.
    assert_eq!(done.card_designs_emptied, [2]);
    assert_eq!(done.card_designs, counts(1, 0, 0));
    let card = &brought(&store)[0];
    assert!(matches!(
        card.fields.design.elements.as_slice(),
        [CardElement::Text(_)]
    ));
}
