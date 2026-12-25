// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news, pages and blocks read from a dump (news-and-pages.md, items 20 to 23;
//! appearance.md, item 13), with fictional contents.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::contents::ContentKind;
use crate::koha_migration::plan;

const DUMP: &str = "
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('CTR','Central');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'ana'),
  (8,'X2','Leitora','CTR','ADU',NULL,'leitora');
CREATE TABLE `additional_contents` (`id` int, `category` varchar(20), `code` varchar(100),
  `location` varchar(255), `branchcode` varchar(10), `published_on` date,
  `updated_on` timestamp, `expirationdate` date, `number` int, `borrowernumber` int);
INSERT INTO `additional_contents` VALUES
  (1,'news','n1','opac_only',NULL,'2026-12-01',NULL,NULL,0,7),
  (2,'news','n2','staff_and_opac','CTR','2026-12-02',NULL,'2026-12-31',1,8),
  (3,'pages','p3','staff_only',NULL,'2026-01-01',NULL,NULL,NULL,NULL),
  (4,'news','n4','slip',NULL,'2026-12-01',NULL,NULL,NULL,NULL),
  (5,'news','n5','opac_only',NULL,'2026-12-10',NULL,'2026-12-09',NULL,NULL),
  (6,'news','n6','opac_only',NULL,NULL,NULL,NULL,NULL,NULL),
  (7,'html_customizations','b7','OpacMainUserBlock',NULL,NULL,NULL,NULL,NULL,NULL),
  (8,'pages','p8','opac_only','GONE',NULL,NULL,NULL,NULL,NULL),
  (9,'pages','p9','opac_only',NULL,NULL,NULL,NULL,NULL,NULL),
  (10,'pages','p10','opac_only',NULL,NULL,NULL,NULL,NULL,NULL),
  (11,'html_customizations','b11','OpacNavRight','CTR','2026-12-01',NULL,NULL,NULL,NULL),
  (12,'html_customizations','b12','opacheader',NULL,'2026-12-01',NULL,NULL,NULL,NULL),
  (13,'html_customizations','b13','opaccredits',NULL,'2026-11-01',NULL,'2026-12-05',NULL,NULL),
  (14,'html_customizations','b14','StaffLoginInstructions',NULL,'2026-12-06',NULL,'2026-12-06',NULL,NULL),
  (15,'html_customizations','b15','opaccredits',NULL,'2026-12-07',NULL,NULL,NULL,NULL),
  (16,'html_customizations','b16','RoutingListNote','CTR','2026-12-01',NULL,NULL,NULL,NULL);
CREATE TABLE `additional_contents_localizations` (`id` int, `additional_content_id` int,
  `title` varchar(250), `content` mediumtext, `lang` varchar(50));
INSERT INTO `additional_contents_localizations` VALUES
  (1,1,'Férias','<p>Fechado de <strong>20</strong> a 31.</p>','default'),
  (2,1,'Vacation','<p>Closed.</p>','en'),
  (3,2,'','<p>Biblioteca\\nreaberta para todos os leitores da cidade, com novos horários de atendimento ao público</p>','default'),
  (4,3,'Manual','<script>x()</script><p>Passos</p>','default'),
  (5,4,'Recibo','<p>Volte sempre</p>','default'),
  (6,5,'Errada','<p>a</p>','default'),
  (7,6,'Sem dia','<p>b</p>','default'),
  (8,7,'','<h1>Bloco</h1>','default'),
  (9,8,'Outra','<p>c</p>','default'),
  (10,9,'Vazia','<p>&nbsp;</p>','default'),
  (11,10,'Título\\tcom\\ttab','<p>d</p>','default'),
  (12,11,'Horário','<p>Aberto das <em>8h</em> às 17h.</p>','default'),
  (13,12,'Topo','<p>Cabeçalho</p>','default'),
  (14,13,'Antigo','<p>Rodapé antigo</p>','default'),
  (15,14,'','<p>Use seu login da rede.</p>','default'),
  (16,15,'Futuro','<p>Rodapé novo</p>','default'),
  (17,16,'Prazo','<p>Devolva em <strong>dois</strong> dias.</p>','default');
";

/// The library's day of the switch in these tests.
const SWITCH_DAY: Date = date(2026, 12, 6);

fn read() -> KohaPlan {
    plan(
        DUMP.as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
}

#[test]
fn news_and_pages_come_with_their_days_branch_position_and_author() {
    let (batch, _) = read().contents_batch("pt-BR", SWITCH_DAY);
    let ids: Vec<u64> = batch
        .contents
        .iter()
        .map(|content| content.koha_id)
        .collect();
    assert_eq!(ids, [1, 2, 3, 10, 11, 14, 16]);
    let first = &batch.contents[0];
    assert_eq!(first.title.as_str(), "Férias");
    assert_eq!(first.text.markdown(&[]), "Fechado de **20** a 31.");
    assert_eq!(first.audience, ContentAudience::Opac);
    assert_eq!(
        first.dates,
        ContentDates::News {
            published: date(2026, 12, 1),
            expires: None
        }
    );
    // Koha's 0 and 1 become 1 and 2, in the same order (item 20).
    assert_eq!(first.position.map(Position::get), Some(1));
    assert_eq!(first.author.as_deref(), Some("ana"));
    let second = &batch.contents[1];
    assert_eq!(second.position.map(Position::get), Some(2));
    assert_eq!(second.branch.as_deref(), Some("CTR"));
    assert_eq!(second.audience, ContentAudience::Both);
    // A reader is not a staff account: no author.
    assert_eq!(second.author, None);
    let page = &batch.contents[2];
    assert_eq!(page.dates.kind(), ContentKind::Page);
    assert_eq!(page.position, None);
    assert_eq!(batch.contents[3].title.as_str(), "Título com tab");
}

#[test]
fn html_customizations_with_a_place_come_as_blocks_when_koha_shows_them() {
    let (batch, read) = read().contents_batch("pt-BR", SWITCH_DAY);
    let home = &batch.contents[4];
    assert_eq!(home.dates, ContentDates::Block(BlockPlace::OpacHome));
    assert_eq!(home.audience, ContentAudience::Opac);
    assert_eq!(home.branch.as_deref(), Some("CTR"));
    assert_eq!(home.text.markdown(&[]), "Aberto das *8h* às 17h.");
    // Shown on its last day, as Koha does; untitled, so its text names it.
    let sign_in = &batch.contents[5];
    assert_eq!(sign_in.dates, ContentDates::Block(BlockPlace::StaffSignIn));
    assert_eq!(sign_in.audience, ContentAudience::Staff);
    assert_eq!(sign_in.title.as_str(), "Use seu login da rede.");
    assert_eq!(read.untitled, 2);
    // Koha's `RoutingListNote` of one branch prints on that branch's routing slips
    // (docs/specs/serials/routing-lists.md, item 21).
    let slip = &batch.contents[6];
    assert_eq!(slip.dates, ContentDates::Block(BlockPlace::RoutingSlip));
    assert_eq!(slip.audience, ContentAudience::Staff);
    assert_eq!(slip.branch.as_deref(), Some("CTR"));
    assert_eq!(slip.text.markdown(&[]), "Devolva em **dois** dias.");
}

#[test]
fn the_text_in_the_server_language_comes_and_the_others_are_counted() {
    let (batch, read) = read().contents_batch("en", SWITCH_DAY);
    assert_eq!(batch.contents[0].title.as_str(), "Vacation");
    assert_eq!(batch.contents[0].translations, []);
    assert_eq!(read.other_languages, 1);
}

#[test]
fn the_texts_of_the_other_languages_come_beside_the_main_one() {
    // docs/specs/opac/language.md, item 25.
    let mut plan = read();
    let said = |lang: &str, title: &str, html: &str| KohaContentText {
        lang: lang.to_owned(),
        title: title.to_owned(),
        html: html.to_owned(),
    };
    plan.contents[0].texts.extend([
        said("en-GB", "Holidays", "<p>Closed too.</p>"),
        said("fr-FR", "Vacances", "<p>Fermé.</p>"),
    ]);
    // For the staff alone: only its main text.
    plan.contents[2]
        .texts
        .push(said("en", "Handbook", "<p>Steps</p>"));
    // An empty one says nothing.
    plan.contents[9].texts.push(said("en", "", "<p> </p>"));
    let (batch, read) = plan.contents_batch("pt-BR", SWITCH_DAY);
    let first = &batch.contents[0];
    assert_eq!(first.title.as_str(), "Férias");
    let kept: Vec<_> = first
        .translations
        .iter()
        .map(|text| (text.language, text.title.as_str(), text.text.markdown(&[])))
        .collect();
    assert_eq!(
        kept,
        [(Language::English, "Vacation", "Closed.".to_owned())]
    );
    assert!(
        batch.contents[1..]
            .iter()
            .all(|c| c.translations.is_empty())
    );
    assert_eq!(read.other_languages, 4);
}

#[test]
fn a_row_without_a_title_takes_the_start_of_its_text() {
    let (batch, read) = read().contents_batch("pt-BR", SWITCH_DAY);
    assert_eq!(
        batch.contents[1].title.as_str(),
        "Biblioteca reaberta para todos os leitores da cidade, com novos horários de aten"
    );
    assert_eq!(
        batch.contents[1].title.as_str().chars().count(),
        UNTITLED_CHARS
    );
    assert_eq!(read.untitled, 2);
}

#[test]
fn what_stays_behind_is_counted_with_its_reason() {
    let (_, read) = read().contents_batch("pt-BR", SWITCH_DAY);
    let left = |category: &str, location: &str, why| {
        read.left
            .get(&(category.to_owned(), location.to_owned(), why))
            .copied()
    };
    assert_eq!(left("news", "slip", ContentLeftover::Slip), Some(1));
    assert_eq!(
        left("news", "opac_only", ContentLeftover::NeverShown),
        Some(2)
    );
    assert_eq!(
        left(
            "html_customizations",
            "OpacMainUserBlock",
            ContentLeftover::NotShownToday
        ),
        Some(1)
    );
    assert_eq!(
        left(
            "html_customizations",
            "opacheader",
            ContentLeftover::NoPlace
        ),
        Some(1)
    );
    assert_eq!(
        left(
            "html_customizations",
            "opaccredits",
            ContentLeftover::NotShownToday
        ),
        Some(2)
    );
    assert_eq!(
        left("pages", "opac_only", ContentLeftover::UnknownBranch),
        Some(1)
    );
    assert_eq!(left("pages", "opac_only", ContentLeftover::NoText), Some(1));
    assert_eq!(read.left.values().sum::<usize>(), 9);
    assert_eq!(read.dropped.get(&HtmlDropped::Script), Some(&1));
    assert_eq!(read.positions_moved, 2);
}

#[test]
fn a_dump_without_contents_reads_none() {
    let dump = "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32));";
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    let (batch, read) = plan.contents_batch("pt-BR", SWITCH_DAY);
    assert!(batch.contents.is_empty());
    assert_eq!(read, ContentsRead::default());
}

#[test]
fn a_page_of_megabytes_is_read_whole() {
    // Past the 1 MiB other values may have (edge case 14).
    let long = "x".repeat(3 * 1024 * 1024);
    let dump = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int);
         CREATE TABLE `additional_contents` (`id` int, `category` varchar(20),
           `location` varchar(255));
         INSERT INTO `additional_contents` VALUES (1,'pages','opac_only');
         CREATE TABLE `additional_contents_localizations` (`id` int,
           `additional_content_id` int, `title` varchar(250), `content` mediumtext,
           `lang` varchar(50));
         INSERT INTO `additional_contents_localizations` VALUES
           (1,1,'Longa','<p>{long}</p>','default');"
    );
    let plan = plan(
        dump.as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap();
    assert_eq!(plan.contents[0].texts[0].html.len(), long.len() + 7);
    // Longer than a text may be once turned into Markdown.
    let (_, read) = plan.contents_batch("pt-BR", SWITCH_DAY);
    let why = (
        "pages".to_owned(),
        "opac_only".to_owned(),
        ContentLeftover::TextTooLong,
    );
    assert_eq!(read.left.get(&why), Some(&1));
}

/// docs/specs/opac/searches-without-result.md, item 26.
#[test]
fn what_koha_said_to_who_found_nothing_is_a_block() {
    let mut read = ContentsRead::default();
    let block = no_results_block(
        "<p>Nada para {QUERY_KW}. <a href=\"https://example.org/search?q={QUERY_KW}\">Procure \
         noutro catálogo</a>.</p><script>x()</script>",
        &mut read,
    )
    .unwrap();
    assert_eq!(block.dates, ContentDates::Block(BlockPlace::OpacNoResults));
    assert_eq!((block.koha_id, block.branch), (0, None));
    assert_eq!(
        block.text.markdown(&[]),
        "Nada para {words}. [Procure noutro catálogo](https://example.org/search?q={words})."
    );
    assert_eq!(read.dropped.get(&HtmlDropped::Script), Some(&1));
    assert_eq!(no_results_block("  ", &mut read), None);
    assert!(read.left.is_empty(), "an empty one was never written");
    assert_eq!(no_results_block("<p> </p>", &mut read), None);
    assert_eq!(read.left.values().sum::<usize>(), 1);
}
