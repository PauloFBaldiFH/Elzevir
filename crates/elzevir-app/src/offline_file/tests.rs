// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::io::Cursor;

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::offline::{OfflineAct, OfflineLine, identified};
use elzevir_domain::written_forms::DateForm;
use jiff::civil::date;
use proptest::prelude::*;

use super::*;
use crate::reports::spreadsheet::{Format, Sheet, SheetCell};

const HEADER: &str = "Version=1.0\tGenerator=desk\tGeneratorVersion=0.1\n";

fn words() -> SheetWords {
    let headings = [
        ("time", Column::Time),
        ("act", Column::Act),
        ("card", Column::Card),
        ("barcode or amount", Column::BarcodeOrAmount),
        ("horário", Column::Time),
        ("operação", Column::Act),
        ("cartão", Column::Card),
        ("código ou valor", Column::BarcodeOrAmount),
    ];
    let acts = [
        ("checkout", ActWord::Checkout),
        ("return", ActWord::Return),
        ("payment", ActWord::Payment),
        ("empréstimo", ActWord::Checkout),
        ("devolução", ActWord::Return),
        ("pagamento", ActWord::Payment),
    ];
    SheetWords {
        headings: headings.map(|(word, of)| (word.to_owned(), of)).to_vec(),
        acts: acts.map(|(word, of)| (word.to_owned(), of)).to_vec(),
    }
}

fn read_text(text: &str) -> Result<OfflineFile, FileRefusal> {
    read(text.as_bytes(), &words(), DateForm::DayMonthYear)
}

/// The three acts of 7 December, as every form of the file below tells them.
fn three_acts() -> Vec<OfflineLine> {
    let day = date(2026, 12, 7);
    let (card, barcode) = ("0012".to_owned(), "9001".to_owned());
    vec![
        OfflineLine {
            at: day.at(10, 30, 15, 0),
            act: OfflineAct::Checkout {
                card: card.clone(),
                barcode: barcode.clone(),
            },
        },
        OfflineLine {
            at: day.at(11, 0, 0, 0),
            act: OfflineAct::Return { barcode },
        },
        OfflineLine {
            at: day.at(11, 5, 0, 0),
            act: OfflineAct::Payment {
                card,
                amount: Money(250),
            },
        },
    ]
}

fn faults(file: &OfflineFile) -> Vec<(u64, LineFault)> {
    file.unread
        .iter()
        .map(|line| (line.number, line.fault))
        .collect()
}

#[test]
fn a_koc_file_gives_its_three_acts() {
    let file = read_text(&format!(
        "{HEADER}2026-12-07 10:30:15 17\tissue\t0012\t9001\r\n\
         2026-12-07 11:00:00 18\treturn\t9001\n\n\
         2026-12-07 11:05:00 19\tpayment\t0012\t2.50\n"
    ))
    .unwrap();
    assert_eq!(file.lines, three_acts());
    assert_eq!(file.unread, []);
}

/// The desktop window writes this same file (`desktop/src/journal/koc.rs`), so the two agree.
#[test]
fn the_file_of_the_desktop_window_is_read() {
    let written = include_str!("../../../../desktop/src/journal/sample.koc");
    let read = read_text(written).unwrap();
    assert_eq!(read.unread, []);
    let at = |second| date(2026, 12, 7).at(10, 30, second, 0);
    let (card, barcode) = ("0042".to_owned(), "39001 A".to_owned());
    let acts = [
        OfflineAct::Checkout {
            card: card.clone(),
            barcode: barcode.clone(),
        },
        OfflineAct::Return { barcode },
        OfflineAct::Payment {
            card,
            amount: Money(1005),
        },
    ];
    let lines = (1..).zip(acts).map(|(second, act)| OfflineLine {
        at: at(second),
        act,
    });
    assert_eq!(read.lines, lines.collect::<Vec<_>>());
}

#[test]
fn a_koc_file_of_another_version_is_refused() {
    let refused = |version: &str| {
        read_text(&format!(
            "Version={version}\n2026-12-07 10:30:15 1\treturn\t9001\n"
        ))
        .unwrap_err()
    };
    for version in ["1.1", "2.0", ""] {
        assert_eq!(
            refused(version),
            FileRefusal::OtherVersion {
                found: version.to_owned()
            }
        );
    }
}

#[test]
fn lines_that_cannot_be_read_are_listed_and_the_others_are_read() {
    let file = read_text(&format!(
        "{HEADER}2026-13-07 10:30:15 1\treturn\t9001\n\
         2026-12-07 10:30:15 2\trenew\t9001\n\
         2026-12-07 10:30:15 3\tissue\t\t9001\n\
         2026-12-07 10:30:15 4\tissue\t0012\n\
         2026-12-07 10:30:15 5\tpayment\t0012\t0.00\n\
         2026-12-07 10:30:15 6\tpayment\t0012\t-3\n\
         2026-12-07 11:00:00 7\treturn\t9001\n\
         2026-12-07 11:05:00 8\tpayment\t0012\t1"
    ))
    .unwrap();
    assert_eq!(file.lines, three_acts()[1..2]);
    assert_eq!(
        faults(&file),
        [
            (2, LineFault::Time),
            (3, LineFault::Act),
            (4, LineFault::Card),
            (5, LineFault::Barcode),
            (6, LineFault::Amount),
            (7, LineFault::Amount),
            (9, LineFault::Cut),
        ]
    );
}

#[test]
fn a_text_table_is_read_in_both_languages_and_with_any_separator() {
    let english = "Time,Act,Card,Barcode or amount\n\
         2026-12-07 10:30:15,Checkout,0012,9001\n\
         2026-12-07T11:00,Return,,9001\n\
         2026-12-07 11:05,Payment,0012,2.50\n";
    let portuguese = "\u{feff}Código ou valor;Obs.;CARTAO;Operação;Horário\n\
         9001;levou;0012;emprestimo;07/12/2026 10:30:15\n\n\
         9001;;0012;Devolução;07/12/2026 11:00\n\
         2,50;;0012;PAGAMENTO;07/12/2026 11:05\n";
    for text in [english, &english.replace(',', "\t"), portuguese] {
        let file = read_text(text).unwrap();
        assert_eq!((file.lines, file.unread), (three_acts(), vec![]), "{text}");
    }
    // As a Windows program saves it.
    let latin: Vec<u8> = portuguese
        .trim_start_matches('\u{feff}')
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect();
    let file = read(&latin, &words(), DateForm::DayMonthYear).unwrap();
    assert_eq!(file.lines, three_acts());
}

#[test]
fn a_bad_line_of_a_text_table_has_the_number_the_program_shows() {
    let file = read_text(
        "time,act,card,barcode or amount\n\n\
         2026-12-07,return,,9001\n2026-12-07 11:05,payment,0012,1",
    )
    .unwrap();
    assert_eq!(faults(&file), [(3, LineFault::Time), (4, LineFault::Cut)]);
}

#[test]
fn the_library_says_which_comes_first_the_day_or_the_month() {
    let at = |text, form| moment(text, form).map(DateTime::date);
    let text = "12/07/2026 10:30";
    assert_eq!(at(text, DateForm::DayMonthYear), Some(date(2026, 7, 12)));
    assert_eq!(at(text, DateForm::MonthDayYear), Some(date(2026, 12, 7)));
    let dots = "07.12.2026 10:30";
    assert_eq!(at(dots, DateForm::MonthDayYear), Some(date(2026, 12, 7)));
    for bad in [
        "7-12-2026 10:30",
        "07/12/26 10:30",
        "07/12/2026 24:00",
        "now",
    ] {
        assert_eq!(at(bad, DateForm::DayMonthYear), None, "{bad}");
    }
}

#[test]
fn a_workbook_is_read_with_its_dates_as_numbers() {
    for format in [Format::Xlsx, Format::Ods] {
        let mut sheet = Sheet::new(Cursor::new(Vec::new()), format, "Desk").unwrap();
        let text = SheetCell::Text;
        // 7 December 2026 is day 46,363; the fractions are of the day.
        for row in [
            [
                text("time"),
                text("act"),
                text("card"),
                text("barcode or amount"),
            ],
            [
                SheetCell::Number("46363.437673611108"),
                text("checkout"),
                text("0012"),
                SheetCell::Number("9001"),
            ],
            [
                SheetCell::Number("46363.458333333336"),
                text("return"),
                SheetCell::Empty,
                text("9001"),
            ],
            [
                text("2026-12-07 11:05"),
                text("payment"),
                text("0012"),
                SheetCell::Number("2.5"),
            ],
        ] {
            sheet.row(row).unwrap();
        }
        let input = sheet.finish().unwrap().into_inner();
        let file = read(&input, &words(), DateForm::DayMonthYear).unwrap();
        assert_eq!((file.lines, file.unread), (three_acts(), vec![]));
    }
}

#[test]
fn a_file_that_is_neither_is_refused_with_what_it_lacks() {
    assert_eq!(read_text(""), Err(FileRefusal::Empty));
    assert_eq!(read_text(HEADER), Err(FileRefusal::Empty));
    assert_eq!(
        read_text("time,act,card\n"),
        Err(FileRefusal::NoColumn {
            missing: Column::BarcodeOrAmount
        })
    );
    assert_eq!(
        read_text("time,act,card,cartão,barcode or amount\n"),
        Err(FileRefusal::TwoColumns {
            column: Column::Card
        })
    );
    assert_eq!(
        read_text("time,act,card,barcode or amount\n2026-12-07 10:00,return,,\"9001\n"),
        Err(FileRefusal::Unreadable { line: Some(2) })
    );
    assert_eq!(
        read_text("PK\u{3}\u{4}"),
        Err(FileRefusal::Unreadable { line: None })
    );
}

#[test]
fn a_file_over_the_limits_is_refused() {
    let line = "2026-12-07 10:30:15 1\treturn\t9001\n";
    let most = format!("{HEADER}{}", line.repeat(MAX_OFFLINE_LINES));
    assert_eq!(read_text(&most).unwrap().lines.len(), MAX_OFFLINE_LINES);
    let refused = Err(FileRefusal::TooManyLines);
    assert_eq!(read_text(&format!("{most}{line}")), refused);
    let row = "2026-12-07 10:30,return,,9001\n";
    let table = format!(
        "time,act,card,barcode or amount\n{}",
        row.repeat(MAX_OFFLINE_LINES)
    );
    assert_eq!(read_text(&table).unwrap().lines.len(), MAX_OFFLINE_LINES);
    assert_eq!(read_text(&format!("{table}{row}")), refused);
    let large = " ".repeat(MAX_OFFLINE_BYTES + 1);
    assert_eq!(read_text(&large), Err(FileRefusal::TooLarge));
}

/// A desk's morning: the acts of 200 lines, some in the same second.
fn morning(acts: &[(u8, u8, u8)]) -> String {
    let mut text = HEADER.to_owned();
    for (index, (act, card, last)) in acts.iter().enumerate() {
        let (minute, second) = (index / 4 % 60, index % 4 / 2);
        let what = match act {
            0 => format!("issue\t{card}\t{last}"),
            1 => format!("return\t{last}"),
            _ => format!("payment\t{card}\t{last}.50"),
        };
        writeln!(
            text,
            "2026-12-07 10:{minute:02}:{second:02} {index}\t{what}"
        )
        .unwrap();
    }
    text
}

proptest! {
    /// Cut at any byte, the first part never gives a line the whole file does not have, and
    /// sending the whole file afterwards leaves what sending it alone would.
    #[test]
    fn a_file_cut_anywhere_invents_nothing(
        acts in prop::collection::vec((0..3_u8, 0..5_u8, 0..50_u8), 1..200),
        cut in any::<prop::sample::Index>(),
    ) {
        let whole = morning(&acts);
        let read_lines = |text: &str| read_text(text).map_or_else(|_| vec![], |file| file.lines);
        let all = identified(BranchId(1), read_lines(&whole));
        prop_assert_eq!(all.len(), acts.len());
        let start = whole.get(..cut.index(whole.len())).unwrap();
        let part = identified(BranchId(1), read_lines(start));
        for line in &part {
            prop_assert!(all.contains(line));
        }
    }

    /// No bytes stop the reader, and it never gives more lines than it says it takes.
    #[test]
    fn any_bytes_are_read_or_refused(input in prop::collection::vec(any::<u8>(), 0..400)) {
        if let Ok(file) = read(&input, &words(), DateForm::MonthDayYear) {
            prop_assert!(file.lines.len() + file.unread.len() <= MAX_OFFLINE_LINES);
        }
    }
}

/// Item 33: the spreadsheet handed out is one the reader takes, with nothing in it.
#[test]
fn the_blank_spreadsheet_is_read_back() {
    let blank = BlankSheet {
        name: "Balcão & rede".to_owned(),
        headings: ["Horário", "Operação", "Cartão", "Código ou valor"].map(str::to_owned),
        acts: ["Empréstimo", "Devolução", "Pagamento"].map(str::to_owned),
    };
    let book = blank.xlsx().unwrap();
    assert_eq!(
        read(&book, &words(), DateForm::DayMonthYear),
        Err(FileRefusal::Empty)
    );
    let mut zip = zip::ZipArchive::new(Cursor::new(book)).unwrap();
    let mut part = |name: &str| {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
        text
    };
    let sheet = part("xl/worksheets/sheet1.xml");
    // Text in every cell of the four columns keeps the zeros of a barcode.
    assert!(sheet.contains(r#"<col min="1" max="4" width="24" style="1""#));
    assert!(part("xl/styles.xml").contains(r#"<xf numFmtId="49" fontId="0""#));
    assert!(sheet.contains(r#"<formula1>"Empréstimo,Devolução,Pagamento"</formula1>"#));
    assert!(part("xl/workbook.xml").contains("Balcão &amp; rede"));
}
