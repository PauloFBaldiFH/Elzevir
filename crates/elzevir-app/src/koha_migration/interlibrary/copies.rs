// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's requests for articles of its own shelves (`article_requests`), read for the
//! migration (docs/specs/circulation/article-copies.md, item 26).

use std::collections::BTreeMap;

use elzevir_domain::article_copies::CopyFormat;
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::RequestState;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::circulation::barcodes;
use super::super::dump::{Row, Table};
use super::super::{KohaItem, KohaPlan, date, number, text};
use super::{KohaInterlibrary, fitted};
use crate::interlibrary::copies::{MAX_FILES, files_of};
use crate::interlibrary::requests::{RequestField, WorkAsked};

/// The list of the reasons of a cancellation.
const REASONS: &str = "AR_CANCELLATION";

/// A request for an article, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCopy {
    /// `article_requests.id`. Koha counts these apart, so the request gets another number.
    pub number: i64,
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// `biblionumber`.
    pub biblionumber: u64,
    /// `itemnumber`.
    pub item: Option<KohaItem>,
    /// `branchcode`.
    pub branch: String,
    /// The article.
    pub work: WorkAsked,
    /// `chapters`.
    pub chapters: String,
    /// `toc_request`.
    pub contents_only: bool,
    /// `patron_notes`.
    pub patron_note: String,
    /// `notes`, while it was not given up.
    pub note: String,
    /// `cancellation_reason` in words, and then `notes`.
    pub reason: String,
    /// `format`.
    pub format: CopyFormat,
    /// `urls`, one in each line.
    pub files: String,
    /// Where it stands.
    pub state: RequestState,
    /// `created_on`.
    pub asked_on: Date,
    /// `updated_on`, for one that ended.
    pub finished_on: Option<Date>,
    /// When `debit_id` was charged, and how much, which tell the line of the account.
    pub charged: Option<(String, Money)>,
}

/// Where a request with a status of Koha stands here; `None` for one it does not have.
///
/// Koha: `Koha::ArticleRequest::Status`.
fn state_of(status: &str) -> Option<RequestState> {
    Some(match status {
        "REQUESTED" => RequestState::Asked,
        "PENDING" => RequestState::Approved,
        "PROCESSING" => RequestState::Promised,
        "COMPLETED" => RequestState::Delivered,
        "CANCELED" => RequestState::Cancelled,
        _ => return None,
    })
}

/// Reads the requests; those without a number, a patron, a title, a branch or a day are
/// counted.
pub(super) fn read(
    tables: &BTreeMap<Table, Vec<Row>>,
    plan: &KohaPlan,
    read: &mut KohaInterlibrary,
) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    if rows(Table::ArticleRequests).is_empty() {
        return;
    }
    let beside = Beside {
        barcodes: barcodes(tables),
        reasons: rows(Table::AuthorisedValues)
            .iter()
            .filter(|row| text(row, "category").as_deref() == Some(REASONS))
            .filter_map(|row| {
                let said = text(row, "lib_opac").or_else(|| text(row, "lib"))?;
                Some((text(row, "authorised_value")?, said))
            })
            .collect(),
        charges: (plan.accounts.iter())
            .flat_map(|account| &account.lines)
            .map(|line| (line.accountlines_id, (line.created_at.clone(), line.amount)))
            .collect(),
    };
    for row in rows(Table::ArticleRequests) {
        match copy(row, &beside, &mut read.cut) {
            Some(copy) => read.copies.push(copy),
            None => read.copies_left += 1,
        }
    }
}

/// What the rows name.
struct Beside {
    barcodes: BTreeMap<u64, String>,
    reasons: BTreeMap<String, String>,
    charges: BTreeMap<u64, (String, Money)>,
}

fn copy(row: &Row, beside: &Beside, cut: &mut usize) -> Option<KohaCopy> {
    let number_of = |column| number(text(row, column).as_deref());
    let day = |column| date(text(row, column).as_deref());
    let id = number_of("id")?;
    let state = state_of(&text(row, "status")?)?;
    let changed = day("updated_on");
    let asked_on = day("created_on").or(changed)?;
    let mut fit = |column, field: RequestField, lines| {
        let value = text(row, column).unwrap_or_default();
        fitted(&value, field.most(), lines, cut)
    };
    let work = WorkAsked {
        title: fit("title", RequestField::Title, false),
        author: fit("author", RequestField::Author, false),
        volume: fit("volume", RequestField::Volume, false),
        issue: fit("issue", RequestField::Issue, false),
        year: fit("date", RequestField::Year, false),
        pages: fit("pages", RequestField::Pages, false),
        ..WorkAsked::default()
    };
    let chapters = fit("chapters", RequestField::Chapters, false);
    let patron_note = fit("patron_notes", RequestField::Note, true);
    let ended_badly = state == RequestState::Cancelled;
    let note = if ended_badly {
        String::new()
    } else {
        fit("notes", RequestField::Note, true)
    };
    let why = text(row, "cancellation_reason")
        .map(|code| beside.reasons.get(&code).cloned().unwrap_or(code));
    let said: Vec<String> = [why, text(row, "notes")].into_iter().flatten().collect();
    let reason = if ended_badly {
        fitted(&said.join(". "), RequestField::Reason.most(), false, cut)
    } else {
        String::new()
    };
    Some(KohaCopy {
        number: i64::try_from(id).ok()?,
        borrowernumber: number_of("borrowernumber")?,
        biblionumber: number_of("biblionumber")?,
        item: number_of("itemnumber").map(|itemnumber| KohaItem {
            itemnumber,
            barcode: beside.barcodes.get(&itemnumber).cloned(),
        }),
        branch: text(row, "branchcode")?,
        work,
        chapters,
        contents_only: text(row, "toc_request").is_some_and(|value| value != "0"),
        patron_note,
        note,
        reason,
        format: text(row, "format")
            .and_then(|name| CopyFormat::of_koha(&name))
            .unwrap_or(CopyFormat::Paper),
        files: files(&text(row, "urls").unwrap_or_default(), cut),
        state,
        asked_on,
        finished_on: (!state.is_open()).then(|| changed.unwrap_or(asked_on)),
        charged: number_of("debit_id").and_then(|line| beside.charges.get(&line).cloned()),
    })
}

/// The web addresses of what Koha has, which takes any text, as many as fit; `cut` counts
/// a text of which something stayed.
fn files(written: &str, cut: &mut usize) -> String {
    let lines: Vec<&str> = written.split_whitespace().collect();
    let good: Vec<&str> = (lines.iter().copied())
        .filter(|line| files_of(line).is_ok())
        .take(MAX_FILES)
        .collect();
    *cut += usize::from(good.len() < lines.len());
    good.join("\n")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    const DUMP: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('ArticleRequests','1');
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32), `authorised_value` varchar(80),
  `lib` varchar(200), `lib_opac` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'AR_CANCELLATION','LOST','It is lost',NULL);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20));
INSERT INTO `items` VALUES (100,1,'A100');
CREATE TABLE `article_requests` (`id` int, `borrowernumber` int, `biblionumber` int,
  `itemnumber` int, `branchcode` varchar(10), `title` mediumtext, `author` mediumtext,
  `volume` mediumtext, `issue` mediumtext, `date` mediumtext, `pages` mediumtext,
  `chapters` mediumtext, `patron_notes` mediumtext, `status` varchar(20), `notes` mediumtext,
  `format` varchar(20), `urls` mediumtext, `cancellation_reason` varchar(80), `debit_id` int,
  `created_on` timestamp, `updated_on` timestamp, `toc_request` tinyint(4));
INSERT INTO `article_requests` VALUES
  (1,7,1,100,'CTR','On wool','Ana','3','2','1999','10-20','','Please','COMPLETED',NULL,'SCAN',
   'https://a.example/1.pdf\\nnot an address','',NULL,'2026-10-01 12:00:00','2026-10-03 12:00:00',0),
  (2,7,1,NULL,'CTR',NULL,NULL,NULL,NULL,NULL,NULL,'1',NULL,'CANCELED','Sorry','PHOTOCOPY',NULL,
   'LOST',NULL,'2026-10-01 12:00:00','2026-10-02 12:00:00',1),
  (3,7,1,NULL,NULL,'No branch',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'PENDING',NULL,'PHOTOCOPY',NULL,
   NULL,NULL,'2026-10-01 12:00:00','2026-10-02 12:00:00',0);
";

    #[test]
    fn a_request_for_an_article_comes_with_its_step_its_files_and_its_reason() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let plan = super::super::super::plan(DUMP.as_bytes(), date(2026, 12, 1), &zone).unwrap();
        let read = plan.interlibrary;
        assert!(read.copies_used && !read.used);
        assert_eq!((read.copies_left, read.cut), (1, 1));
        let [ready, given_up] = read.copies.as_slice() else {
            panic!("{:?}", read.copies);
        };
        assert_eq!(ready.state, RequestState::Delivered);
        assert_eq!(ready.format, CopyFormat::File);
        assert_eq!(ready.files, "https://a.example/1.pdf");
        assert_eq!(ready.finished_on, Some(date(2026, 10, 3)));
        assert_eq!(ready.work.pages, "10-20");
        let barcode = ready.item.as_ref().and_then(|item| item.barcode.as_deref());
        assert_eq!(barcode, Some("A100"));
        assert_eq!(given_up.state, RequestState::Cancelled);
        assert_eq!(given_up.reason, "It is lost. Sorry");
        assert!(given_up.contents_only && given_up.note.is_empty());
    }
}
