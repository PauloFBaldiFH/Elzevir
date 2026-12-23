// SPDX-License-Identifier: GPL-3.0-or-later
//! Printed labels and cards (docs/specs/catalog/labels.md, docs/specs/circulation/patron-cards.md).

use std::sync::LazyLock;

use regex::Regex;

/// The lines a Dewey call number takes on a spine label: the class, with any letters before
/// it on a line of their own, then each word of the rest.
///
/// Koha: `C4::ClassSplitRoutine::Dewey::split_callnumber`, after trimming the call number;
/// slashes are dropped, and a call number that does not start with a class is split at its
/// spaces.
#[must_use]
pub fn split_dewey_call_number(call_number: &str) -> Vec<String> {
    let text: String = call_number.trim().chars().filter(|c| *c != '/').collect();
    let Some(end) = class_end(&text) else {
        return text.split_whitespace().map(str::to_owned).collect();
    };
    let (class, rest) = text.split_at(end);
    let mut lines = match prefixed_class(class) {
        Some((prefix, number)) => vec![prefix.to_owned(), number.to_owned()],
        None => vec![class.to_owned()],
    };
    lines.extend(rest.split_whitespace().map(str::to_owned));
    lines
}

/// The same lines with each abbreviation beside its number: `v.` and `3` become `v. 3`, and
/// `2.` and `ed.` become `2. ed.` (item 80). The first line is the class and stays alone.
#[must_use]
pub fn keep_together(lines: Vec<String>) -> Vec<String> {
    let mut lines = lines.into_iter().peekable();
    let mut kept: Vec<String> = lines.next().into_iter().collect();
    while let Some(line) = lines.next() {
        let pair = lines.next_if(|next| {
            (is_abbreviation(&line) && is_numeral(next)) || (is_ordinal(&line) && is_edition(next))
        });
        kept.push(match pair {
            Some(next) => format!("{line} {next}"),
            None => line,
        });
    }
    kept
}

/// One to six letters and a period: `v.`, `ex.`, `fasc.`.
fn is_abbreviation(word: &str) -> bool {
    word.strip_suffix('.').is_some_and(|letters| {
        (1..=6).contains(&letters.chars().count()) && letters.chars().all(char::is_alphabetic)
    })
}

/// What an abbreviation counts: digits first (`3`, `2-4`, `12a`), a Roman number or one
/// capital letter.
fn is_numeral(word: &str) -> bool {
    let mut letters = word.chars();
    let first = letters.next();
    first.is_some_and(|c| c.is_ascii_digit())
        || (first.is_some_and(|c| c.is_ascii_uppercase()) && letters.next().is_none())
        || (!word.is_empty() && word.chars().all(|c| "IVXLCDM".contains(c)))
}

/// `2.`, `2ª`, `2nd`: one to three digits and how a language ends an ordinal.
fn is_ordinal(word: &str) -> bool {
    let ending = word.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = word.len() - ending.len();
    (1..=3).contains(&digits)
        && matches!(ending, "." | "ª" | "a" | "a." | "st" | "nd" | "rd" | "th")
}

/// `ed.` and longer forms of the word.
fn is_edition(word: &str) -> bool {
    word.get(..2)
        .is_some_and(|start| start.eq_ignore_ascii_case("ed"))
        && word.trim_end_matches('.').chars().all(char::is_alphabetic)
}

/// Where the leading part ends: letters and hyphens, at most one space, then maybe a Dewey
/// number of three digits or more, followed by a space (Koha's
/// `^([-a-zA-Z]*\s?(?:\d{3,}(?:\.\d+)?)?)\s+(.+)`, with its backtracking).
fn class_end(text: &str) -> Option<usize> {
    let letters = text
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic() || *b == b'-')
        .count();
    let space = text
        .get(letters..)
        .and_then(|after| after.chars().next())
        .filter(|c| c.is_whitespace())
        .map_or(0, char::len_utf8);
    let mut tries = vec![(space, true), (space, false)];
    if space > 0 {
        tries.extend([(0, true), (0, false)]);
    }
    tries.into_iter().find_map(|(space, with_number)| {
        let mut end = letters + space;
        if with_number {
            end += text.get(end..).and_then(dewey_number)?;
        }
        let rest = text.get(end..)?;
        (rest.starts_with(char::is_whitespace) && !rest.trim().is_empty()).then_some(end)
    })
}

/// The length of the Dewey number at the start of `text`: three digits or more, then maybe a
/// period and digits.
fn dewey_number(text: &str) -> Option<usize> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(text);
    if whole < 3 {
        return None;
    }
    let fraction = text
        .get(whole..)
        .and_then(|rest| rest.strip_prefix('.'))
        .map_or(0, digits);
    Some(if fraction > 0 {
        whole + 1 + fraction
    } else {
        whole
    })
}

/// Letters before a Dewey number and the number, when the class is only that
/// (`^([-a-zA-Z]+)\s?(\d{3,}(?:\.\d+)?)$`).
fn prefixed_class(class: &str) -> Option<(&str, &str)> {
    let letters = class
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic() || *b == b'-')
        .count();
    if letters == 0 {
        return None;
    }
    let (prefix, rest) = class.split_at(letters);
    let number = rest
        .strip_prefix(|c: char| c.is_whitespace())
        .unwrap_or(rest);
    (dewey_number(number) == Some(number.len())).then_some((prefix, number))
}

/// The lines a Library of Congress (or NLM) call number takes on a spine label: its class
/// letters, class number, further number and up to three Cutters, each present one on its
/// own line, then each word of the rest (docs/specs/catalog/labels.md, item 76). A call
/// number that does not read that way is split at its spaces.
///
/// Koha: `C4::ClassSplitRoutine::LCC::split_callnumber` over
/// `Library::CallNumber::LC::components` (0.23), with line breaks dropped and the call number
/// trimmed first. As in Koha, a last piece of `0` is dropped, since Perl reads it as false,
/// and a call number that leaves no line is split by `C4::ClassSplitRoutine::Generic`, as
/// `C4::Labels::Label::draw_label_text` does.
#[must_use]
pub fn split_lc_call_number(call_number: &str) -> Vec<String> {
    let joined: String = call_number
        .chars()
        .filter(|c| *c != '\n' && *c != '\r')
        .collect();
    let text = joined.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = lc_components(text).unwrap_or_else(|| vec![text.to_owned()]);
    if let Some(last) = lines.pop()
        && !last.is_empty()
        && last != "0"
    {
        lines.extend(last.split_whitespace().map(str::to_owned));
    }
    if lines.is_empty() {
        return split_generic_call_number(text);
    }
    lines
}

/// The words of a call number, the last one cut after its last digit that a non-digit
/// follows, unless it holds a digit, a hyphen and a digit.
///
/// Koha: `C4::ClassSplitRoutine::Generic::split_callnumber`
fn split_generic_call_number(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    let Some(last) = lines.pop() else {
        return vec![text.to_owned()];
    };
    let chars: Vec<char> = last.chars().collect();
    let digit_hyphen_digit = chars
        .windows(3)
        .any(|three| matches!(three, [a, '-', b] if a.is_ascii_digit() && b.is_ascii_digit()));
    let cut = chars
        .windows(2)
        .rposition(|two| matches!(two, [a, b] if a.is_ascii_digit() && !b.is_ascii_digit()));
    match cut {
        Some(at) if !digit_hyphen_digit => {
            let head: String = chars.iter().take(at + 1).collect();
            let tail: String = chars.iter().skip(at + 1).collect();
            lines.extend([head, tail]);
        }
        _ => lines.push(last),
    }
    lines
}

/// The pattern `Library::CallNumber::LC` reads a call number with, as Koha's version 0.23
/// writes it; `\Z` and `$` are `\z` here, since the call number is trimmed first.
const LC_PATTERN: &str = r"(?x)
    ^ \s*
    (?:VIDEO-D)? (?:DVD-ROM)? (?:CD-ROM)? (?:TAPE-C)?
    \s*
    ([A-Z]{1,3})
    \s*
    (?: (\d+) (?: \s*? \. \s*? (\d+) )? )?
    \s*
    (\d+[stndrh]*)?
    \s*
    (?: (\.)? \s* ([A-Z]) \s* (\d+ | \z)? )?
    \s*
    (?: \.? \s* ([A-Z]) \s* (\d+ | \z)? )?
    \s*
    (?: \.? \s* ([A-Z]) \s* (\d+ | \z)? )?
    (\s+.+?)?
    \s* \z
";

/// What `Library::CallNumber::LC` refuses before trying [`LC_PATTERN`]: letters, then a
/// number with two decimal points.
const LC_WEIRD: &str = r"^\s*[A-Z]+\s*\d+\.\d+\.\d+";

/// The two patterns, built once. Both are constant and valid, so `None` never happens; the
/// split then falls back to spaces rather than panicking.
static LC_PATTERNS: LazyLock<Option<(Regex, Regex)>> =
    LazyLock::new(|| Some((Regex::new(LC_WEIRD).ok()?, Regex::new(LC_PATTERN).ok()?)));

/// The components of an LC call number in print order, or `None` when it does not read as
/// one.
///
/// Koha: `Library::CallNumber::LC::components` (0.23) without `returnAll`.
fn lc_components(text: &str) -> Option<Vec<String>> {
    let (weird, pattern) = LC_PATTERNS.as_ref()?;
    if weird.is_match(text) {
        return None;
    }
    let found = pattern.captures(text)?;
    let group = |index: usize| found.get(index).map_or("", |each| each.as_str());
    let mut number = group(2).to_owned();
    // Perl's `if ($dec)`: a decimal part of "0" is false and is left out.
    let decimals = group(3);
    if !decimals.is_empty() && decimals != "0" {
        number.push('.');
        number.push_str(decimals);
    }
    let mut first_cutter = format!("{}{}", group(6), group(7));
    if found.get(5).is_some() {
        first_cutter.insert(0, '.');
    }
    let components = [
        group(1).to_owned(),
        number,
        group(4).to_owned(),
        first_cutter,
        format!("{}{}", group(8), group(9)),
        format!("{}{}", group(10), group(11)),
        group(12).to_owned(),
    ];
    Some(
        components
            .into_iter()
            .filter(|each| each.chars().any(|c| !c.is_whitespace()))
            .map(|each| each.trim().to_owned())
            .collect(),
    )
}

/// The Dewey main class of a call number: the hundreds (0, 100, …, 900) of the first line
/// of its spine label that starts with three digits or more, after any letters before it
/// ([`split_dewey_call_number`]); `None` when it does not start with a class
/// (docs/specs/operations/reports.md, item 5).
#[must_use]
pub fn dewey_main_class(call_number: &str) -> Option<u16> {
    let lines = split_dewey_call_number(call_number);
    let class = lines
        .iter()
        .find(|line| line.bytes().next().is_some_and(|b| b.is_ascii_digit()))?;
    dewey_number(class)?;
    let hundreds = class.bytes().next()?;
    Some(u16::from(hundreds - b'0') * 100)
}

/// The Code 39 pattern of each character it encodes: nine elements, bar first, `w` wide and
/// `n` narrow; `*` is the start and stop character.
const CODE39: [(char, [u8; 9]); 44] = [
    ('0', *b"nnnwwnwnn"),
    ('1', *b"wnnwnnnnw"),
    ('2', *b"nnwwnnnnw"),
    ('3', *b"wnwwnnnnn"),
    ('4', *b"nnnwwnnnw"),
    ('5', *b"wnnwwnnnn"),
    ('6', *b"nnwwwnnnn"),
    ('7', *b"nnnwnnwnw"),
    ('8', *b"wnnwnnwnn"),
    ('9', *b"nnwwnnwnn"),
    ('A', *b"wnnnnwnnw"),
    ('B', *b"nnwnnwnnw"),
    ('C', *b"wnwnnwnnn"),
    ('D', *b"nnnnwwnnw"),
    ('E', *b"wnnnwwnnn"),
    ('F', *b"nnwnwwnnn"),
    ('G', *b"nnnnnwwnw"),
    ('H', *b"wnnnnwwnn"),
    ('I', *b"nnwnnwwnn"),
    ('J', *b"nnnnwwwnn"),
    ('K', *b"wnnnnnnww"),
    ('L', *b"nnwnnnnww"),
    ('M', *b"wnwnnnnwn"),
    ('N', *b"nnnnwnnww"),
    ('O', *b"wnnnwnnwn"),
    ('P', *b"nnwnwnnwn"),
    ('Q', *b"nnnnnnwww"),
    ('R', *b"wnnnnnwwn"),
    ('S', *b"nnwnnnwwn"),
    ('T', *b"nnnnwnwwn"),
    ('U', *b"wwnnnnnnw"),
    ('V', *b"nwwnnnnnw"),
    ('W', *b"wwwnnnnnn"),
    ('X', *b"nwnnwnnnw"),
    ('Y', *b"wwnnwnnnn"),
    ('Z', *b"nwwnwnnnn"),
    ('-', *b"nwnnnnwnw"),
    ('.', *b"wwnnnnwnn"),
    (' ', *b"nwwnnnwnn"),
    ('$', *b"nwnwnwnnn"),
    ('/', *b"nwnwnnnwn"),
    ('+', *b"nwnnnwnwn"),
    ('%', *b"nnnwnwnwn"),
    ('*', *b"nwnnwnwnn"),
];

/// The Code 39 value of `character` (0 to 42: digits, capital letters, then `-. $/+%`),
/// which the modulo 43 check character sums; `None` for `*` and characters Code 39 does
/// not carry.
#[must_use]
pub fn code39_value(character: char) -> Option<u8> {
    CODE39
        .iter()
        .take(43)
        .position(|(key, _)| *key == character)
        .and_then(|index| u8::try_from(index).ok())
}

/// The Code 39 character whose value is `value` (0 to 42).
#[must_use]
pub fn code39_character(value: u8) -> Option<char> {
    CODE39
        .iter()
        .take(43)
        .nth(usize::from(value))
        .map(|(key, _)| *key)
}

/// Width of a wide element of [`code39`], in narrow elements.
pub const CODE39_WIDE: u8 = 3;

/// The bars and spaces of `data` in Code 39, as widths in narrow elements (1 or
/// [`CODE39_WIDE`]), bar first and alternating, with the start and stop characters and a
/// narrow space between characters. `None` when `data` is empty or has a character Code 39
/// does not encode (it has digits, capital letters, space and `-.$/+%`).
///
/// Koha: `C4::Patroncards::Patroncard::_draw_barcode` (type `CODE39`, the default), which
/// wraps the card number in `*`.
#[must_use]
pub fn code39(data: &str) -> Option<Vec<u8>> {
    if data.is_empty() {
        return None;
    }
    let pattern = |c: char| {
        (c != '*')
            .then(|| CODE39.iter().find(|(key, _)| *key == c))
            .flatten()
            .map(|(_, pattern)| pattern)
    };
    let stop = CODE39.last().map(|(_, pattern)| pattern)?;
    let mut patterns = vec![stop];
    for c in data.chars() {
        patterns.push(pattern(c)?);
    }
    patterns.push(stop);
    let mut widths = Vec::with_capacity(patterns.len() * 10);
    for (index, pattern) in patterns.iter().enumerate() {
        if index > 0 {
            widths.push(1);
        }
        widths.extend(
            pattern
                .iter()
                .map(|element| if *element == b'w' { CODE39_WIDE } else { 1 }),
        );
    }
    Some(widths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(call_number: &str) -> Vec<String> {
        split_dewey_call_number(call_number)
    }

    fn lc(call_number: &str) -> Vec<String> {
        split_lc_call_number(call_number)
    }

    #[test]
    fn lc_call_numbers_split_as_in_kohas_tests() {
        // reference/koha/t/Labels_split_lccn.t
        assert_eq!(
            lc("HE8700.7 .P6T44 1983"),
            ["HE", "8700.7", ".P6", "T44", "1983"]
        );
        assert_eq!(
            lc("BS2545.E8 H39 1996"),
            ["BS", "2545", ".E8", "H39", "1996"]
        );
        assert_eq!(lc("NX512.S85 A4 2006"), ["NX", "512", ".S85", "A4", "2006"]);
        assert_eq!(
            lc("QH541.15.C6 C25 2012"),
            ["QH", "541.15", ".C6", "C25", "2012"]
        );
        assert_eq!(lc("123 ABC FOO BAR"), ["123", "ABC", "FOO", "BAR"]);
    }

    #[test]
    fn lc_call_numbers_take_every_branch_of_the_pattern() {
        // A prefix is dropped with the spaces around it.
        assert_eq!(lc("DVD-ROM PN1997 .C37"), ["PN", "1997", ".C37"]);
        // A further number, with an ordinal ending.
        assert_eq!(lc("KF 4558 15th .A2"), ["KF", "4558", "15th", ".A2"]);
        // Three Cutters, the later ones without their dots, then the rest by words.
        assert_eq!(
            lc("QA76.73 .J38 .S3 .B4 2004 v. 2"),
            ["QA", "76.73", ".J38", "S3", "B4", "2004", "v.", "2"]
        );
        // A Cutter at the end with no digits.
        assert_eq!(lc("PS3545 .I345 Z"), ["PS", "3545", ".I345", "Z"]);
        // Class letters alone.
        assert_eq!(lc("KF"), ["KF"]);
        // Lowercase letters do not read: split at spaces.
        assert_eq!(lc("he8700.7 p6"), ["he8700.7", "p6"]);
        // Two decimal points: split at spaces.
        assert_eq!(lc("QA76.73.25 X1"), ["QA76.73.25", "X1"]);
        // Line breaks dropped and trimmed first; nothing gives nothing.
        assert_eq!(lc("  HE87\n00.7  "), ["HE", "8700.7"]);
        assert!(lc("   ").is_empty());
        // Perl reads "0" as false: a decimal part of 0 and a last piece of 0 are dropped.
        assert_eq!(lc("QA76.0"), ["QA", "76"]);
        // A call number that leaves no line is split as Koha's generic rule does.
        assert_eq!(lc("0"), ["0"]);
        assert_eq!(split_generic_call_number("X 12ab3c"), ["X", "12ab3", "c"]);
        assert_eq!(split_generic_call_number("1-2a"), ["1-2a"]);
    }

    proptest::proptest! {
        // Without zeros, which Perl may read as false, and without prefixes, no letter or
        // digit is lost or added; only spaces and dots change, and no line is empty.
        #[test]
        fn lc_split_keeps_every_letter_and_digit(call_number in "[A-Za-z1-9 .]{0,30}") {
            let lines = lc(&call_number);
            let kept = |text: &str| text.chars().filter(|c| *c != ' ' && *c != '.').collect::<String>();
            proptest::prop_assert_eq!(kept(&lines.concat()), kept(&call_number));
            proptest::prop_assert!(lines.iter().all(|line| !line.is_empty() && !line.contains(' ')));
        }
    }

    #[test]
    fn dewey_call_numbers_split_as_in_kohas_tests() {
        // reference/koha/t/Labels_split_ddcn.t
        assert_eq!(
            split("R220.3 H2793Z H32 c.2"),
            ["R", "220.3", "H2793Z", "H32", "c.2"]
        );
        assert_eq!(split("CD-ROM 787.87 EAS"), ["CD-ROM", "787.87", "EAS"]);
        assert_eq!(split("252.051 T147 v.1-2"), ["252.051", "T147", "v.1-2"]);
    }

    #[test]
    fn a_pha_call_number_takes_a_line_per_part() {
        assert_eq!(split(" 869.3 A474d "), ["869.3", "A474d"]);
        assert_eq!(
            split("869.3 A474d v.2 ex.3"),
            ["869.3", "A474d", "v.2", "ex.3"]
        );
        assert_eq!(split("J 869.3 A474d"), ["J", "869.3", "A474d"]);
        assert_eq!(split("869.3/A474d"), ["869.3A474d"]);
    }

    #[test]
    fn an_abbreviation_stays_with_its_number() {
        let together = |number: &str| keep_together(split(number)).join("|");
        for (number, lines) in [
            (
                "869.3 A848d 2. ed. v. 3 ex. 2",
                "869.3|A848d|2. ed.|v. 3|ex. 2",
            ),
            (
                "869.3 A848d 2ª ed. t. IV 1998",
                "869.3|A848d|2ª ed.|t. IV|1998",
            ),
            ("050 V426 v. 12 (jan. 1998)", "050|V426|v. 12|(jan.|1998)"),
            ("869.3 A848d v.3 ex.2", "869.3|A848d|v.3|ex.2"),
            // Nothing to count, so nothing joins.
            ("869.3 A848d ed. rev.", "869.3|A848d|ed.|rev."),
            ("869.3 A848d 1998 ed. 3", "869.3|A848d|1998|ed. 3"),
            // The class stays alone, also when it looks like an abbreviation.
            ("R. 869.3 A848d", "R.|869.3|A848d"),
            ("", ""),
        ] {
            assert_eq!(together(number), lines, "{number:?}");
        }
        let congress = keep_together(lc("QA76.73 .S26 2026 v. 3 c. 2")).join("|");
        assert_eq!(congress, "QA|76.73|.S26|2026|v. 3|c. 2");
    }

    #[test]
    fn what_does_not_start_with_a_class_is_split_at_spaces() {
        assert_eq!(split("Ficção A474d"), ["Ficção", "A474d"]);
        assert_eq!(split("82-31  C"), ["82-31", "C"]);
        assert_eq!(split("A474d"), ["A474d"]);
        assert!(split("  ").is_empty());
        // Two spaces after the letters: the first stays with them, as in Koha.
        assert_eq!(split("REF  x"), ["REF ", "x"]);
    }

    #[test]
    fn code39_wraps_the_data_in_start_and_stop() {
        let star = [1, 3, 1, 1, 3, 1, 3, 1, 1];
        let one = [3, 1, 1, 3, 1, 1, 1, 1, 3];
        let widths = code39("1").unwrap();
        let expected: Vec<u8> = star
            .iter()
            .chain(&[1])
            .chain(&one)
            .chain(&[1])
            .chain(&star)
            .copied()
            .collect();
        assert_eq!(widths, expected);
        // Every character is 9 elements, 3 of them wide; 16 narrow widths with its gap.
        let widths = code39("A-Z 09$/+%.").unwrap();
        assert_eq!(widths.len(), 13 * 10 - 1);
        assert_eq!(
            widths.iter().map(|w| u32::from(*w)).sum::<u32>(),
            13 * 16 - 1
        );
    }

    #[test]
    fn code39_refuses_what_it_cannot_encode() {
        assert_eq!(code39(""), None);
        assert_eq!(code39("abc"), None);
        assert_eq!(code39("12*3"), None);
        assert_eq!(code39("Ç1"), None);
    }

    #[test]
    fn the_main_class_is_the_hundreds_of_the_class() {
        assert_eq!(dewey_main_class("869.3 A474d"), Some(800));
        assert_eq!(dewey_main_class("R220.3 H2793Z"), Some(200));
        assert_eq!(dewey_main_class("J 028.5 L732m"), Some(0));
        assert_eq!(dewey_main_class("CD-ROM 787.87 EAS"), Some(700));
        assert_eq!(dewey_main_class("82-31 C"), None);
        assert_eq!(dewey_main_class("Ficção A474d"), None);
        assert_eq!(dewey_main_class("869.3/A474d"), Some(800));
        assert_eq!(dewey_main_class(""), None);
    }
}
