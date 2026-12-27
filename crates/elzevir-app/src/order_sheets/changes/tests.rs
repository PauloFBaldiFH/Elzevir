// SPDX-License-Identifier: GPL-3.0-or-later
//! What a returned sheet asks for (docs/specs/acquisitions/order-sheets.md, items 10 to 15).

use elzevir_domain::acquisitions::currency::ExchangeRate;
use elzevir_domain::acquisitions::order_line::{LineStatus, PriceSetting};
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::catalog::InstanceId;
use jiff::civil::date;

use super::super::SheetRecord;
use super::super::reading::{KnownHeadings, SheetProblem, read};
use super::*;
use crate::baskets::BasketId;

fn price(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

/// A line of three copies at 1234.50, less 10%, on fund `LIV` (id 1).
fn line(id: i64) -> SheetLine {
    let terms = LineDraft {
        quantity: 3,
        list_price: price("1234.5"),
        discount: Discount::from_ten_thousandths(100_000).unwrap(),
        tax_rate: TaxRate::ZERO,
        replacement: Some(price("50")),
        unit: None,
        uncertain: false,
        note: "Processo 12/2027".to_owned(),
        vendor_note: String::new(),
        delivery_on: Some(date(2027, 4, 1)),
    }
    .checked(false)
    .unwrap();
    let rate = ExchangeRate::parse("1").unwrap();
    let prices = terms.prices(PriceSetting {
        rate,
        list_includes_tax: true,
        rounding: PriceRounding::Exact,
    });
    SheetLine {
        line: StoredLine {
            branches: Vec::new(),
            id: LineId(id),
            row_version: 7,
            basket: BasketId(1),
            instance: Some(InstanceId(1)),
            title: "Dom Casmurro".to_owned(),
            fund: FundId(1),
            fund_code: "LIV".to_owned(),
            currency: None,
            rate,
            list_includes_tax: true,
            terms,
            prices,
            status: LineStatus::New,
            received: 0,
            creator: None,
            created_on: date(2027, 1, 5),
            items: 0,
            subscription: None,
        },
        record: SheetRecord::default(),
        fund_name: "Livros".to_owned(),
        budget: "2027".to_owned(),
    }
}

/// What the export writes, for the columns these tests use, with a decimal comma.
fn exported(line: &SheetLine, column: SheetColumn) -> FileCell {
    use SheetColumn as C;
    let terms = &line.line.terms;
    let number = |plain: String| FileCell::Number {
        shown: plain.replace('.', ","),
        plain,
    };
    let text = |text: &str| {
        if text.is_empty() {
            FileCell::Empty
        } else {
            FileCell::Text(text.to_owned())
        }
    };
    match column {
        C::Line => number(line.line.id.0.to_string()),
        C::Title => text(&line.line.title),
        C::Isbn => text("8535914846"),
        C::Quantity => number(terms.quantity.to_string()),
        C::ListPrice => number("1234.5".to_owned()),
        C::Discount => number("10".to_owned()),
        C::Fund => text(&line.line.fund_code),
        C::Uncertain => text("Não"),
        C::Expected => text("01/04/2027"),
        C::Note => text(&terms.note),
        _ => FileCell::Empty,
    }
}

fn headings() -> KnownHeadings {
    let mut known = KnownHeadings::default();
    for column in SheetColumn::ALL {
        known.name(column.as_str(), *column);
    }
    known
}

fn fund_choice(id: i64, code: &str, budget: &str) -> FundChoice {
    FundChoice {
        id: FundId(id),
        code: code.to_owned(),
        name: code.to_owned(),
        budget: budget.to_owned(),
        active: true,
    }
}

/// Reads `file` and compares it with lines 1 and 2, in a library that writes in Portuguese.
fn compared(file: &str) -> SheetRead {
    let sheet = read(file.as_bytes(), &[headings()]).unwrap();
    let (yes, no) = (["yes".to_owned(), "sim".to_owned()], ["não".to_owned()]);
    let funds = [
        fund_choice(1, "LIV", "2027"),
        fund_choice(2, "DVD", "2027"),
        fund_choice(3, "PER", "2027"),
        fund_choice(4, "PER", "2028"),
    ];
    let vendor = Purchasing {
        discount: Some(Discount::from_ten_thousandths(50_000).unwrap()),
        ..Purchasing::default()
    };
    let terms = Terms {
        mark: DecimalMark::Comma,
        date: DateForm::DayMonthYear,
        yes_no: (&yes, &no),
        funds: &funds,
        vendor: &vendor,
    };
    compare(&sheet, &[line(1), line(2)], &terms, exported)
}

fn only(file: &str) -> RowAction {
    compared(file).rows.remove(0).action
}

fn changed(file: &str) -> LineChange {
    match only(file) {
        RowAction::Change(change) => *change,
        other => panic!("{other:?}"),
    }
}

fn brought(file: &str) -> NewLine {
    match only(file) {
        RowAction::New(line) => *line,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_sheet_as_it_went_out_asks_for_nothing() {
    let rows = "line;isbn;quantity;list-price;discount;fund;uncertain;expected;note\n\
                1;8535914846;3;1234,5;10;LIV;Não;01/04/2027;Processo 12/2027\n\
                2;8535914846;3;1234,5;10;LIV;Não;01/04/2027;Processo 12/2027\n";
    let read = compared(rows);
    assert!(read.rows.iter().all(|row| row.action == RowAction::Same));
    assert!(read.missing.is_empty());
    // Another program: commas between columns, points in numbers, the day as a number, the
    // text protected, the note's spaces, and the headings in capitals below a title.
    let other = "Compras 2027,,,\n\
                 LINE,ISBN,LIST-PRICE,DISCOUNT,EXPECTED,NOTE\n\
                 1.0,8535914846,1234.50,10.0000,46478,Processo  12/2027 \n";
    let read = compared(other);
    assert_eq!(read.rows[0].action, RowAction::Same);
    assert_eq!(read.rows[0].number, 3);
    assert_eq!(read.missing, [LineId(2)]);
}

#[test]
fn a_changed_cell_changes_its_column_alone() {
    let made = changed(
        "line;quantity;list-price;expected;fund;note\n\
         1;5;1.300,456789123;15/04/2027;dvd;=1+1\n",
    );
    assert_eq!(made.row_version, 7);
    assert_eq!(made.terms.quantity, 5);
    assert_eq!(made.terms.list_price, price("1300.456789"));
    assert_eq!(made.terms.delivery_on, Some(date(2027, 4, 15)));
    assert_eq!(made.fund, FundId(2));
    assert_eq!(made.terms.note, "=1+1");
    // What the file does not have stays.
    assert_eq!(made.terms.replacement, Some(price("50")));
    assert_eq!(made.changed.len(), 5);
}

#[test]
fn an_empty_cell_clears_what_may_be_empty_and_keeps_the_rest() {
    let made = changed("line;quantity;expected;note;fund\n1;;;;\n");
    assert_eq!(made.changed, [SheetColumn::Expected, SheetColumn::Note]);
    assert_eq!(made.terms.quantity, 3);
    assert_eq!(made.terms.delivery_on, None);
    // A row a program cut short after its last cell says the same.
    let cut = changed("line;quantity;expected;note;fund\n1;3\n");
    assert_eq!(cut.changed, made.changed);
}

#[test]
fn what_is_not_written_is_said() {
    let read = compared("line;title;quantity\n1;Outro título;3\n");
    assert_eq!(read.rows[0].action, RowAction::Same);
    assert_eq!(read.rows[0].not_written, [SheetColumn::Title]);
}

#[test]
fn a_number_or_a_day_that_reads_two_ways_is_refused() {
    use SheetColumn as C;
    let left = |file: &str| match only(file) {
        RowAction::Left(problem) => problem,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        left("line;list-price\n1;1.234\n"),
        RowProblem::TwoWays(C::ListPrice, "1.234".to_owned())
    );
    for (column, cell) in [
        (C::ListPrice, "12,5,3.1"),
        (C::ListPrice, "-3"),
        (C::ListPrice, "3,5abc"),
        (C::Quantity, "2,5"),
        (C::Expected, "31/02/2027"),
        (C::Expected, "4/27"),
        (C::Expected, "01/04/27"),
        (C::Expected, "2027"),
        (C::Uncertain, "talvez"),
        (C::Discount, "120"),
    ] {
        assert_eq!(
            left(&format!("line;{}\n1;{cell}\n", column.as_str())),
            RowProblem::Cell(column, cell.to_owned()),
        );
    }
    assert_eq!(
        left("line;fund\n1;XYZ\n"),
        RowProblem::UnknownFund("XYZ".to_owned())
    );
    assert_eq!(
        left("line;fund\n1;PER\n"),
        RowProblem::FundOfTwoBudgets("PER".to_owned())
    );
    assert_eq!(changed("line;fund;budget\n1;PER;2028\n").fund, FundId(4));
    assert_eq!(
        changed("line;list-price;discount\n1;R$ 12,34;7,5%\n").changed,
        [C::ListPrice, C::Discount]
    );
}

#[test]
fn a_row_of_another_basket_or_twice_there_is_left_out() {
    let read = compared("line;quantity\n1;4\n1;5\n9;1\nabc;1\n");
    let problems: Vec<_> = read
        .rows
        .into_iter()
        .map(|row| match row.action {
            RowAction::Left(problem) => problem,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        problems,
        [
            RowProblem::RepeatedLine,
            RowProblem::RepeatedLine,
            RowProblem::OtherLine,
            RowProblem::OtherLine,
        ]
    );
    assert_eq!(read.missing, [LineId(2)]);
}

#[test]
fn a_row_without_a_number_brings_a_line() {
    let made = brought("line;title;isbn;quantity;list-price;fund\n;Quincas Borba;;2;30;LIV\n");
    assert_eq!(made.record.title, "Quincas Borba");
    assert_eq!((made.fund, made.terms.quantity), (Some(FundId(1)), 2));
    assert!(!made.terms.uncertain);
    // The vendor's discount, one copy, and a price nobody gave.
    let made = brought("title;author\nEsaú e Jacó;Assis\n");
    assert_eq!(made.terms.discount.ten_thousandths(), 50_000);
    assert_eq!(made.terms.quantity, 1);
    assert!(made.terms.uncertain);
    assert_eq!(made.fund, None);
    assert_eq!(
        only("line;title;quantity\n;;4\n"),
        RowAction::Left(RowProblem::Nothing)
    );
}

#[test]
fn an_isbn_gets_its_zeros_back() {
    // 0-19-852663-6, whose zero a spreadsheet drops.
    assert_eq!(brought("isbn\n198526636\n").record.isbn, "0198526636");
    assert_eq!(
        brought("isbn\n9788535914849\n").record.isbn,
        "9788535914849"
    );
    assert_eq!(
        only("isbn\n\"9,78854E+12\"\n"),
        RowAction::Left(RowProblem::LostIsbn("9,78854E+12".to_owned()))
    );
}

#[test]
fn a_file_that_is_no_sheet_of_lines_is_refused() {
    let known = [headings()];
    let refused = |bytes: &[u8]| read(bytes, &known).unwrap_err();
    assert_eq!(refused(b""), SheetProblem::NoHeadings);
    assert_eq!(refused(b"a;b\n1;2\n"), SheetProblem::NoHeadings);
    assert_eq!(refused(b"quantity;fund\n1;LIV\n"), SheetProblem::NoHeadings);
    assert_eq!(refused(b"\0\x01\x02"), SheetProblem::NotASheet);
    assert_eq!(refused(b"PK\x03\x04broken"), SheetProblem::NotASheet);
    assert_eq!(
        refused(b"line;quantity;quantity\n1;2;3\n"),
        SheetProblem::RepeatedColumn(SheetColumn::Quantity)
    );
    let long = format!("line\n{}", "1\n".repeat(1_001));
    assert_eq!(refused(long.as_bytes()), SheetProblem::TooLarge);
    let whole = format!("line\n{}", "1\n".repeat(1_000));
    assert_eq!(read(whole.as_bytes(), &known).unwrap().rows.len(), 1_000);
    assert_eq!(refused(&vec![b'a'; 3 << 20]), SheetProblem::TooLarge);
}

#[test]
fn a_model_s_headings_win_and_two_models_that_disagree_are_asked_about() {
    let mut town = headings();
    town.name("Valor", SheetColumn::ListPrice);
    let mut state = headings();
    state.name("Valor", SheetColumn::Unit);
    let file = "line;Valor;Obs\n1;3;x\n".as_bytes();
    let sheet = read(file, &[headings(), town.clone()]).unwrap();
    assert_eq!(sheet.columns, [SheetColumn::Line, SheetColumn::ListPrice]);
    assert_eq!(sheet.unread, ["Obs"]);
    assert_eq!(
        read(file, &[headings(), town, state]).unwrap_err(),
        SheetProblem::TwoModels
    );
}
