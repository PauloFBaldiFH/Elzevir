// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's purchase suggestions read from a dump (suggestions.md, item 29), with fictional
//! patrons and suggestions.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const DUMP: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'compras'),
  (8,'X2','Leitora','CTR','ADU',NULL,'leitora'),
  (9,'X3','Antiga','CTR','ADU',1,NULL);
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'OPAC_SUG','lazer','Leitura de lazer',NULL),
  (2,'OPAC_SUG','escola','Pesquisa escolar',NULL),
  (3,'SUGGEST','BSELL','Mais vendido',NULL),
  (4,'SUGGEST','bsell','mais VENDIDO',NULL),
  (5,'SUGGEST','SEM',NULL,NULL),
  (6,'LOC','REF','Referência',NULL);
CREATE TABLE `suggestions` (`suggestionid` int, `suggestedby` int, `suggesteddate` date,
  `managedby` int, `manageddate` date, `acceptedby` int, `accepteddate` date,
  `rejectedby` int, `rejecteddate` date, `lastmodificationby` int,
  `lastmodificationdate` date, `STATUS` varchar(10), `archived` tinyint(1), `note` longtext,
  `staff_note` longtext, `author` varchar(80), `title` varchar(255), `copyrightdate` smallint,
  `publishercode` varchar(255), `date` timestamp, `volumedesc` varchar(255),
  `publicationyear` smallint, `place` varchar(255), `isbn` varchar(30), `biblionumber` int,
  `reason` mediumtext, `patronreason` mediumtext, `budgetid` int, `branchcode` varchar(10),
  `collectiontitle` mediumtext, `itemtype` varchar(30), `quantity` smallint,
  `currency` varchar(10), `price` decimal(28,6), `total` decimal(28,6));
INSERT INTO `suggestions` VALUES
  (3,8,'2026-11-02',7,'2026-11-05',7,'2026-11-05',NULL,NULL,9,'2026-11-06','ACCEPTED',1,
   'Para o clube','Comprar em dezembro','Clara Mendes','Rios do interior',2019,
   'Editora Serra','2026-11-06 10:00:00','v. 2',0,'Curitiba','85-7232-040-x',41,
   'Mais vendido','Leitura de lazer',NULL,'CTR','Coleção Águas','LIVRO',2,
   NULL,NULL,NULL),
  (1,NULL,'2026-10-01',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'ASKED',0,NULL,NULL,NULL,
   'Atlas escolar',NULL,NULL,'2026-10-01 10:00:00',NULL,2024,NULL,NULL,NULL,NULL,NULL,
   5,NULL,NULL,NULL,0,'BRL',12.500000,25.000000),
  (4,8,'2026-10-03',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'MYSTATUS',0,NULL,NULL,NULL,
   '  Contos\\tdo rio  ',NULL,NULL,'2026-10-03 10:00:00',NULL,NULL,NULL,NULL,NULL,NULL,
   NULL,NULL,NULL,NULL,NULL,1200,NULL,0.000000,NULL),
  (5,8,'0000-00-00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'ASKED',0,NULL,NULL,NULL,
   'Sem dia',NULL,NULL,'2026-10-03 10:00:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,
   NULL,NULL,NULL,NULL,NULL,NULL),
  (6,8,'2026-10-04',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'ASKED',0,NULL,NULL,NULL,
   '   ',NULL,NULL,'2026-10-04 10:00:00',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,
   NULL,NULL,NULL,NULL,NULL);
";

fn read(dump: &str) -> (KohaSuggestionsBatch, SuggestionsRead) {
    plan(
        dump.as_bytes(),
        date(2026, 12, 6),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .suggestions_batch()
}

#[test]
fn the_suggestions_come_with_their_status_marks_and_texts() {
    let (batch, read) = read(DUMP);
    let ids: Vec<u64> = batch.suggestions.iter().map(|s| s.koha_id).collect();
    assert_eq!(ids, [1, 3, 4], "by Koha number");
    let rios = &batch.suggestions[1];
    let mark = |on, by: Option<&str>| KohaMark {
        on: Some(on),
        by: by.map(str::to_owned),
    };
    assert_eq!(
        rios,
        &KohaSuggestion {
            koha_id: 3,
            patron: Some(8),
            title: "Rios do interior".to_owned(),
            author: Some("Clara Mendes".to_owned()),
            publisher: Some("Editora Serra".to_owned()),
            place: Some("Curitiba".to_owned()),
            series: Some("Coleção Águas".to_owned()),
            isbn: Some("85-7232-040-x".to_owned()),
            // `publicationyear` 0 gives way to `copyrightdate`.
            year: Some(2019),
            quantity: Some(2),
            item_type: Some("LIVRO".to_owned()),
            reader_reason: Some("Leitura de lazer".to_owned()),
            note: Some("Para o clube".to_owned()),
            branch: Some("CTR".to_owned()),
            biblionumber: Some(41),
            status: SuggestionStatus::Accepted,
            suggested_on: date(2026, 11, 2),
            managed: mark(date(2026, 11, 5), Some("compras")),
            accepted: mark(date(2026, 11, 5), Some("compras")),
            rejected: KohaMark::default(),
            // Borrower 9 has no login, so no account comes for it.
            changed: mark(date(2026, 11, 6), None),
            staff_reason: Some("Mais vendido".to_owned()),
            staff_note: Some("Comprar em dezembro".to_owned()),
            archived: true,
            cost: KohaSuggestionCost::default(),
        }
    );
    let atlas = &batch.suggestions[0];
    assert_eq!((atlas.patron, atlas.year), (None, Some(2024)));
    assert_eq!(atlas.status, SuggestionStatus::Pending);
    let price = |millionths| Some(Amount::from_millionths(millionths).unwrap());
    assert_eq!(
        atlas.cost,
        KohaSuggestionCost {
            fund: Some(5),
            price: price(12_500_000),
            currency: Some("BRL".to_owned()),
        },
        "Koha's total is computed again by the writer"
    );
    // A custom status comes as pending; the tab is taken out and the ends trimmed.
    let contos = &batch.suggestions[2];
    assert_eq!(contos.status, SuggestionStatus::Pending);
    assert_eq!(contos.title, "Contosdo rio");
    assert_eq!(contos.quantity, None, "1200 is more than 999");
    assert_eq!(
        contos.cost,
        KohaSuggestionCost {
            fund: None,
            price: price(0),
            currency: None,
        },
        "a price of zero is a price"
    );
    assert_eq!(
        read,
        SuggestionsRead {
            left: [
                (SuggestionLeftover::NoTitle, 1),
                (SuggestionLeftover::NoDate, 1)
            ]
            .into(),
            custom_status: 1,
            cut: 1,
            out_of_range: 1,
            staff_missing: 1,
            volume: 1,
            bad_price: 0,
        }
    );
}

#[test]
fn the_reason_lists_come_once_each_ignoring_case() {
    let (batch, _) = read(DUMP);
    assert_eq!(
        batch.reader_reasons,
        ["Leitura de lazer", "Pesquisa escolar"]
    );
    // A value without a description keeps its code.
    assert_eq!(batch.staff_reasons, ["Mais vendido", "SEM"]);
}

#[test]
fn long_texts_are_cut_at_their_limits() {
    let long = "x".repeat(MAX_TEXT_CHARS + 10);
    let dump = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int);
         CREATE TABLE `suggestions` (`suggestionid` int, `suggesteddate` date, `STATUS`
           varchar(10), `title` varchar(300), `isbn` varchar(40), `reason` mediumtext);
         INSERT INTO `suggestions` VALUES (2,'2026-12-01','REJECTED','{long}',
           '978-85-333-0227-3 (broch.) extra text',' {reason} ');",
        reason = "r".repeat(MAX_REASON_CHARS + 1),
    );
    let (batch, read) = read(&dump);
    let only = &batch.suggestions[0];
    assert_eq!(only.title.chars().count(), MAX_TEXT_CHARS);
    assert_eq!(only.isbn.as_ref().unwrap().chars().count(), MAX_ISBN_CHARS);
    assert_eq!(
        only.staff_reason.as_ref().unwrap().chars().count(),
        MAX_REASON_CHARS
    );
    assert_eq!(only.status, SuggestionStatus::Rejected);
    assert_eq!(read.cut, 1, "one suggestion, however many fields");
}

#[test]
fn a_dump_without_suggestions_brings_none() {
    let (batch, read) = read("CREATE TABLE `borrowers` (`borrowernumber` int);");
    assert_eq!(batch, KohaSuggestionsBatch::default());
    assert_eq!(read, SuggestionsRead::default());
}

#[test]
fn a_price_comes_unless_negative_or_too_large_and_its_currency_only_beside_it() {
    let dump = "CREATE TABLE `borrowers` (`borrowernumber` int);
         CREATE TABLE `suggestions` (`suggestionid` int, `suggesteddate` date, `STATUS`
           varchar(10), `title` varchar(300), `budgetid` int, `currency` varchar(10),
           `price` decimal(28,6), `total` decimal(28,6));
         INSERT INTO `suggestions` VALUES (1,'2026-12-01','ASKED','Um',NULL,'REAL',NULL,NULL),
           (2,'2026-12-01','ASKED','Dois',3,'USD',-1.000000,-3.000000),
           (3,'2026-12-01','ASKED','Tres',NULL,'USD',1000000000000.000000,NULL);";
    let (batch, read) = read(dump);
    let costs: Vec<&KohaSuggestionCost> = batch.suggestions.iter().map(|s| &s.cost).collect();
    assert_eq!(
        costs,
        [
            // The staff form always sends the active currency, price or not.
            &KohaSuggestionCost::default(),
            &KohaSuggestionCost {
                fund: Some(3),
                ..KohaSuggestionCost::default()
            },
            &KohaSuggestionCost::default(),
        ]
    );
    assert_eq!(read.bad_price, 2, "negative, and 13 whole digits");
}
