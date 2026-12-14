// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's library images and card layouts read from a dump and fitted to card designs
//! (patron-cards.md, items 28 and 29), with fictional rows and images drawn here.

use std::fmt::Write as _;
use std::io::Cursor;

use elzevir_domain::label_design::{FontFamily, Style};
use elzevir_domain::length::LengthUnit;
use image::{ImageFormat, Rgb, RgbImage};
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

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

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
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
CREATE TABLE `creator_images` (`image_id` int(4), `imagefile` mediumblob,
  `image_name` char(20));
";

/// The layouts as `XMLout` writes them, inside `MySQL` strings.
const LAYOUTS: &str = r#"
INSERT INTO `creator_layouts` VALUES
  (1,'CODE39',1,'BAR','Carteirinha fictícia',0,0,'TR',3,0.8,0.01,'CM',0,'L','barcode',
   '<opt guide_box=\"0\" guide_grid=\"0\" page_side=\"F\" units=\"CM\">\n  <barcode height_scale=\"0.01\" llx=\"0.5\" lly=\"0.2\" type=\"CODE39\" width_scale=\"0.8\" />\n  <images name=\"image_2\" Dx=\"20.2\" Tx=\"1\" Ty=\"0.5\">\n    <data_source image_name=\"logo fictício\" image_source=\"creator_images\" />\n  </images>\n  <images name=\"image_1\" Dx=\"10\" Tx=\"0\" Ty=\"0\">\n    <data_source image_name=\"\" image_source=\"patronimages\" />\n  </images>\n  <text>Nome: &lt;firstname&gt; &lt;surname&gt;</text>\n  <text font=\"TR\" font_size=\"7\" llx=\"0.3\" lly=\"1.8\" text_alignment=\"L\" />\n  <text>(&lt;cardnumber&gt;) &lt;email&gt;</text>\n  <text font=\"HB\" font_size=\"8\" llx=\"0.3\" lly=\"1.2\" text_alignment=\"C\" />\n</opt>\n',
   'Patroncards'),
  (2,'CODE39',1,'BAR',NULL,0,0,'TR',3,0.8,0.01,'INCH',0,'L','barcode',
   '<opt guide_box=\"1\" guide_grid=\"1\" page_side=\"B\" units=\"INCH\"><barcode height_scale=\"0\" llx=\"0.25\" lly=\"0\" text_print=\"1\" type=\"EAN13\" width_scale=\"\" /><text>Leitor</text><text font=\"TB\" font_size=\"9\" llx=\"0.1\" lly=\"1.5\" text_alignment=\"R\" /></opt>',
   'Patroncards'),
  (3,'CODE39',1,'BAR','Quebrado',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode','<opt','Patroncards'),
  (5,'CODE39',1,'BAR','Fonte estranha',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode',
   '<opt units=\"MM\"><text>Leitor</text><text font=\"XX\" font_size=\"7\" /></opt>','Patroncards'),
  (6,'CODE39',1,'BAR','Só e-mail',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode',
   '<opt units=\"MM\"><text>&lt;email&gt;</text><text font=\"TR\" font_size=\"7\" /></opt>','Patroncards'),
  (7,'CODE39',1,'BAR','Unidade estranha',0,0,'TR',3,0.8,0.01,'MM',0,'L','barcode',
   '<opt units=\"FOO\"><barcode llx=\"10\" lly=\"10\" type=\"COOP2OF5\" /><images name=\"image_1\" Dx=\"5\" Tx=\"0\" Ty=\"0\"><data_source image_name=\"Quebrada\" image_source=\"creator_images\" /></images></opt>',
   'Patroncards'),
  (8,'CODE39',1,'BAR','Etiqueta',0,0,'TR',10,0.8,0.01,'POINT',0,'L','barcode','','Labels');
"#;

fn dump() -> Vec<u8> {
    let mut sql = format!("{TABLES}{LAYOUTS}");
    writeln!(
        sql,
        "INSERT INTO `creator_images` VALUES (1,{},'Logo fictício'),(2,X'00','Quebrada'),\
         (3,{},NULL);",
        hex(&png(40, 20)),
        hex(&png(10, 10)),
    )
    .unwrap();
    sql.into_bytes()
}

fn read_plan() -> KohaPlan {
    plan(
        Cursor::new(dump()),
        date(2026, 12, 12),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

fn read() -> (Vec<KohaCardDesign>, CardLayoutsRead, Vec<KohaImage>) {
    let plan = read_plan();
    let (batch, _) = plan.print_batch();
    let (images, _) = plan.library_images();
    let (designs, read) = plan.card_designs(&batch.sheets, &images);
    (designs, read, images)
}

fn design(designs: &[KohaCardDesign], koha_id: u64) -> &KohaCardDesign {
    designs
        .iter()
        .find(|design| design.koha_id == koha_id)
        .unwrap()
}

fn um(micrometres: i64) -> Length {
    Length::from_micrometres(micrometres)
}

#[test]
fn images_come_checked_and_named() {
    let plan = read_plan();
    let (images, read) = plan.library_images();
    let brought: Vec<(u64, &str)> = images
        .iter()
        .map(|image| (image.koha_id, image.name.as_str()))
        .collect();
    assert_eq!(brought, [(1, "Logo fictício"), (3, "Koha image 3")]);
    assert_eq!(images[0].file.width(), 40);
    assert_eq!(read.named, [3]);
    assert_eq!(
        read.left,
        [ImageLeftOutRow {
            koha_id: 2,
            name: Some("Quebrada".to_owned()),
            reason: ImageLeftOut::File(ImageFileProblem::NotAnImage),
        }]
    );
}

#[test]
fn images_past_the_most_a_library_keeps_are_left_out() {
    let file = png(1, 1);
    let plan = KohaPlan {
        library_images: (1..=52)
            .map(|id| KohaImageRow {
                id,
                name: Some(format!("Imagem {id}")),
                file: file.clone(),
            })
            .collect(),
        ..KohaPlan::default()
    };
    let (images, read) = plan.library_images();
    assert_eq!(images.len(), MAX_LIBRARY_IMAGES);
    let left: Vec<(u64, ImageLeftOut)> = read
        .left
        .iter()
        .map(|row| (row.koha_id, row.reason))
        .collect();
    assert_eq!(
        left,
        [(51, ImageLeftOut::TooMany), (52, ImageLeftOut::TooMany)]
    );
}

#[test]
fn a_layout_brings_its_barcode_images_and_texts_measured_from_the_top() {
    let (designs, read, _) = read();
    let card = design(&designs, 1);
    assert_eq!(card.name, "Carteirinha fictícia");
    assert_eq!(card.sheet, Some(4));
    assert_eq!(card.design.side, Side::Front);
    assert!(!card.design.outlines && !card.design.grid);
    assert_eq!(card.design.unit, LengthUnit::Centimetre);
    // The card is 50 mm tall; the bars start 29 × 0.01 × 50 mm above `lly`.
    let barcode = CardElement::Barcode(BarcodeElement {
        position: Position::micrometres(5_000, 50_000 - 2_000 - 14_500),
        symbology: Symbology::Code39,
        width: 800,
        bar_height: 200,
        number: false,
    });
    // `Dx` 20.2 points rounds up to 21 points, 7.408 mm.
    let logo = CardElement::Image(ImageElement {
        position: Position::micrometres(10_000, 50_000 - 5_000 - 7_408),
        image: 1,
        height: um(7_408),
    });
    let name = CardElement::Text(TextElement {
        parts: vec![
            CardPart::FixedText("Nome:".to_owned()),
            CardPart::GivenName,
            CardPart::Surname,
        ],
        most_lines: 4,
        ..elzevir_domain::card_design::text(
            CardPart::GivenName,
            7,
            Position::micrometres(3_000, 32_000),
        )
    });
    let number = CardElement::Text(TextElement {
        font: FontFamily::Sans,
        style: Style::Bold,
        align: Across::Centre,
        most_lines: 4,
        ..elzevir_domain::card_design::text(
            CardPart::CardNumber,
            8,
            Position::micrometres(3_000, 38_000),
        )
    });
    assert_eq!(card.design.elements, [barcode, logo, name, number]);
    assert!(read.images.contains(&(1, CardImageLeftOut::PatronPhoto)));
    assert!(read.columns.contains(&(1, "email".to_owned())));
    assert!(read.patterns.contains(&(1, "(<cardnumber>)".to_owned())));
    assert!(read.aligned.contains(&(1, "C".to_owned())));
}

#[test]
fn a_layout_without_a_name_keeps_koha_defaults_and_reports_what_changes() {
    let (designs, read, _) = read();
    let back = design(&designs, 2);
    assert_eq!(back.name, "Koha layout 2");
    assert_eq!(read.named, [2]);
    assert_eq!(back.design.side, Side::Back);
    assert!(back.design.outlines && back.design.grid);
    assert_eq!(back.design.unit, LengthUnit::Inch);
    // An empty or zero scale reads as Koha's default.
    assert_eq!(
        back.design.elements[0],
        CardElement::Barcode(BarcodeElement {
            position: Position::micrometres(6_350, 50_000 - 14_500),
            symbology: Symbology::Ean13,
            width: 800,
            bar_height: 200,
            number: true,
        })
    );
    let CardElement::Text(reader) = &back.design.elements[1] else {
        panic!("a text");
    };
    assert_eq!(reader.parts, [CardPart::FixedText("Leitor".to_owned())]);
    assert_eq!((reader.style, reader.align), (Style::Bold, Across::Right));
    assert_eq!(
        reader.position,
        Position::micrometres(2_540, 50_000 - 38_100)
    );
    assert_eq!(read.ean13, [2]);
    assert!(read.aligned.contains(&(2, "R".to_owned())));
}

#[test]
fn layouts_the_rules_refuse_are_left_out_and_lost_images_reported() {
    let (designs, read, _) = read();
    let ids: Vec<u64> = designs.iter().map(|design| design.koha_id).collect();
    assert_eq!(ids, [1, 2, 7]);
    let left: Vec<(u64, CardLayoutLeftOut)> = read
        .left
        .iter()
        .map(|row| (row.koha_id, row.reason.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (3, CardLayoutLeftOut::Unreadable),
            (5, CardLayoutLeftOut::Font(Some("XX".to_owned()))),
            (6, CardLayoutLeftOut::Design(vec![CardRefusal::NoElements])),
        ]
    );
    // An unknown unit reads as points; a COOP 2 of 5 barcode as itself.
    let odd = design(&designs, 7);
    assert_eq!(odd.design.unit, LengthUnit::Point);
    assert_eq!(odd.design.elements.len(), 1);
    assert_eq!(read.points, [7]);
    assert!(matches!(
        odd.design.elements.first(),
        Some(CardElement::Barcode(barcode)) if barcode.symbology == Symbology::Coop2Of5
    ));
    assert!(
        read.images
            .contains(&(7, CardImageLeftOut::NotBrought(Some("Quebrada".to_owned()))))
    );
    assert!(read.columns.contains(&(6, "email".to_owned())));
}

#[test]
fn without_a_card_template_the_factory_card_height_is_used() {
    let plan = read_plan();
    let (images, _) = plan.library_images();
    let (designs, _) = plan.card_designs(&[], &images);
    let back = design(&designs, 2);
    assert_eq!(back.sheet, None);
    let CardElement::Text(reader) = &back.design.elements[1] else {
        panic!("a text");
    };
    assert_eq!(reader.position.down, um(54_000 - 38_100));
}

#[test]
fn card_layouts_are_read_apart_from_label_layouts() {
    let plan = read_plan();
    assert_eq!(plan.label_layouts.len(), 1);
    assert_eq!(plan.card_layouts.len(), 6);
}

#[test]
fn words_split_as_koha_splits_them() {
    let mut read = CardLayoutsRead::default();
    let mut reading = Reading {
        id: 9,
        unit: KohaUnit::Millimetre,
        height: ID1_HEIGHT,
        read: &mut read,
    };
    assert_eq!(
        reading.parts("Cartão nº  <cardnumber>, válido até <dateexpiry> "),
        [
            CardPart::FixedText("Cartão nº".to_owned()),
            CardPart::CardNumber,
            CardPart::FixedText("válido até".to_owned()),
            CardPart::ExpiresOn,
        ]
    );
    assert_eq!(
        reading.parts("<categorycode>/<branchcode> <dateenrolled>"),
        [CardPart::Category, CardPart::EnrolledOn]
    );
    assert!(reading.parts("").is_empty());
    assert_eq!(column_in("a<b>c<d>"), Some("b"));
    assert_eq!(column_in("<>x<y z>"), None);
}

#[test]
fn decimals_round_as_koha_draws_them() {
    assert_eq!(ceiling("20.2"), Some(21));
    assert_eq!(ceiling("20"), Some(20));
    assert_eq!(ceiling("-0.5"), Some(0));
    assert_eq!(ceiling("2e1"), Some(20));
    assert_eq!(times(um(50_000), "0.01"), Some(um(500)));
    assert_eq!(times(um(3), "0.5"), Some(um(2)));
    assert_eq!(times(um(-3), "0.5"), Some(um(-2)));
    assert_eq!(times(um(1), "x"), None);
}

#[test]
fn the_xml_reader_keeps_what_koha_writes_and_refuses_the_rest() {
    let root = xml::parse(
        "<?xml version=\"1.0\"?>\n<opt a=\"1 &amp; 2\"><text>&lt;x&gt; &#233;<![CDATA[<y>]]></text><e/></opt>\n",
    )
    .unwrap();
    assert_eq!(root.name, "opt");
    assert_eq!(root.attribute("a"), Some("1 & 2"));
    assert_eq!(root.child("text").unwrap().text, "<x> é<y>");
    assert!(root.child("e").is_some());
    for refused in [
        "<!DOCTYPE opt [<!ENTITY a \"b\">]><opt/>",
        "<opt>&a;</opt>",
        "<opt/><opt/>",
        "<opt/>text",
        "<opt><a></opt>",
        "",
    ] {
        assert_eq!(xml::parse(refused), None, "{refused}");
    }
    let deep = format!("{}{}", "<a>".repeat(9), "</a>".repeat(9));
    assert_eq!(xml::parse(&deep), None);
    let many = format!("<opt>{}</opt>", "<a/>".repeat(200));
    assert_eq!(xml::parse(&many), None);
}
