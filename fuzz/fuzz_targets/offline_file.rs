// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::offline_file::{ActWord, Column, MAX_OFFLINE_LINES, SheetWords, read};
use elzevir_domain::written_forms::DateForm;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let words = SheetWords {
        headings: [
            ("t", Column::Time),
            ("a", Column::Act),
            ("c", Column::Card),
            ("b", Column::BarcodeOrAmount),
        ]
        .map(|(word, column)| (word.to_owned(), column))
        .to_vec(),
        acts: [
            ("o", ActWord::Checkout),
            ("i", ActWord::Return),
            ("p", ActWord::Payment),
        ]
        .map(|(word, act)| (word.to_owned(), act))
        .to_vec(),
    };
    for form in [DateForm::DayMonthYear, DateForm::MonthDayYear] {
        if let Ok(file) = read(data, &words, form) {
            assert!(file.lines.len() + file.unread.len() <= MAX_OFFLINE_LINES);
        }
    }
});
