// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news and pages read from a dump (news-and-pages.md, items 20 to 23), with
//! fictional contents.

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
  (10,'pages','p10','opac_only',NULL,NULL,NULL,NULL,NULL,NULL);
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
  (11,10,'Título\\tcom\\ttab','<p>d</p>','default');
";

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
    let (batch, _) = read().contents_batch("pt-BR");
    let ids: Vec<u64> = batch
        .contents
        .iter()
        .map(|content| content.koha_id)
        .collect();
    assert_eq!(ids, [1, 2, 3, 10]);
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
fn the_text_in_the_server_language_comes_and_the_others_are_counted() {
    let (batch, read) = read().contents_batch("en");
    assert_eq!(batch.contents[0].title.as_str(), "Vacation");
    assert_eq!(read.other_languages, 1);
}

#[test]
fn a_row_without_a_title_takes_the_start_of_its_text() {
    let (batch, read) = read().contents_batch("pt-BR");
    assert_eq!(
        batch.contents[1].title.as_str(),
        "Biblioteca reaberta para todos os leitores da cidade, com novos horários de aten"
    );
    assert_eq!(
        batch.contents[1].title.as_str().chars().count(),
        UNTITLED_CHARS
    );
    assert_eq!(read.untitled, 1);
}

#[test]
fn what_stays_behind_is_counted_with_its_reason() {
    let (_, read) = read().contents_batch("pt-BR");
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
            ContentLeftover::Appearance
        ),
        Some(1)
    );
    assert_eq!(
        left("pages", "opac_only", ContentLeftover::UnknownBranch),
        Some(1)
    );
    assert_eq!(left("pages", "opac_only", ContentLeftover::NoText), Some(1));
    assert_eq!(read.left.values().sum::<usize>(), 6);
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
    let (batch, read) = plan.contents_batch("pt-BR");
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
    let (_, read) = plan.contents_batch("pt-BR");
    let why = (
        "pages".to_owned(),
        "opac_only".to_owned(),
        ContentLeftover::TextTooLong,
    );
    assert_eq!(read.left.get(&why), Some(&1));
}
