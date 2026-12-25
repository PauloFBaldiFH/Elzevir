// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's `.koc`: a heading that says its version, then one operation a line, with tabs
//! between the values.

use elzevir_domain::offline::OfflineLine;
use elzevir_domain::written_forms::DateForm;

use super::{ActWord, FileRefusal, LineFault, OfflineFile, act, moment};

const VERSION: &str = "Version=";
/// Koha: `$FILE_VERSION` of `offline_circ/process_koc.pl`.
const READ_VERSION: &str = "1.0";

fn without_mark(input: &[u8]) -> &[u8] {
    input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input)
}

/// Whether the file says it is a `.koc`.
pub(super) fn is(input: &[u8]) -> bool {
    without_mark(input)
        .split(|byte| *byte == b'\n')
        .next()
        .unwrap_or_default()
        .split(|byte| *byte == b'\t')
        .any(|field| field.starts_with(VERSION.as_bytes()))
}

/// Koha: `parse_header_line` and `parse_command_line` of `offline_circ/process_koc.pl`. Koha
/// warns of another version and goes on; here the file is refused.
pub(super) fn read(input: &[u8]) -> Result<OfflineFile, FileRefusal> {
    let text = String::from_utf8_lossy(without_mark(input));
    let mut file = OfflineFile::default();
    for (number, whole) in (1_u64..).zip(text.split_inclusive('\n')) {
        let line = whole.trim_end_matches(['\n', '\r']);
        if number == 1 {
            let found = line
                .split('\t')
                .find_map(|field| field.strip_prefix(VERSION))
                .unwrap_or_default()
                .trim();
            if found != READ_VERSION {
                return Err(FileRefusal::OtherVersion {
                    found: found.chars().take(32).collect(),
                });
            }
        } else if !line.trim().is_empty() {
            let line = if whole.ends_with('\n') {
                operation(line)
            } else {
                Err(LineFault::Cut)
            };
            file.add(number, line)?;
        }
    }
    Ok(file)
}

fn operation(line: &str) -> Result<OfflineLine, LineFault> {
    let mut fields = line.split('\t');
    // After the date and the time comes a number of the program that wrote the line, which
    // says nothing to anyone else.
    let mut stamp = fields.next().unwrap_or_default().split_whitespace();
    let when = [stamp.next(), stamp.next()].map(Option::unwrap_or_default);
    let at = moment(&when.join(" "), DateForm::YearMonthDay).ok_or(LineFault::Time)?;
    let word = match fields.next().unwrap_or_default().trim() {
        "issue" => ActWord::Checkout,
        "return" => ActWord::Return,
        "payment" => ActWord::Payment,
        _ => return Err(LineFault::Act),
    };
    let mut value = || fields.next().unwrap_or_default();
    let (card, last) = match word {
        ActWord::Return => ("", value()),
        ActWord::Checkout | ActWord::Payment => (value(), value()),
    };
    Ok(OfflineLine {
        at,
        act: act(word, card, last)?,
    })
}
