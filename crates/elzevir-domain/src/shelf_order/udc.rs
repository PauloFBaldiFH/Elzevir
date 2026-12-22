// SPDX-License-Identifier: GPL-3.0-or-later
//! The UDC number, whose order on the shelf is the order of its signs.

/// One digit or sign of a UDC number. The order of the variants is the filing order: a
/// number followed by `+` or `/` comes before the number alone, which comes before the
/// number followed by any other sign, which comes before its subdivisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum UdcStep {
    /// `+`
    Plus,
    /// `/`
    Stroke,
    /// The number ends here.
    End,
    /// `)` or the closing quotation mark: what is inside ends here.
    Close,
    /// `:`
    Colon,
    /// `::`
    DoubleColon,
    /// `=`
    Language,
    /// `(0`
    Form,
    /// `(1` to `(9`
    Place,
    /// `(=`
    Ethnic,
    /// The opening quotation mark.
    Time,
    /// `*`
    Asterisk,
    /// A letter of a name or a word.
    Letter(char),
    /// `.00`
    PointNoughtNought,
    /// `-`
    Hyphen,
    /// `.0`
    PointNought,
    /// `'`
    Apostrophe,
    /// A digit of the number itself.
    Digit(char),
}

/// Whether letters are part of the number, as in `622.341.1GOE`.
pub(super) fn has_letters(steps: &[UdcStep]) -> bool {
    steps.iter().any(|step| matches!(step, UdcStep::Letter(_)))
}

/// `c` with the typographic quotation marks and apostrophe as the plain ones.
fn plain(c: char) -> char {
    match c {
        '“' | '”' | '″' | '„' => '"',
        '’' | '‘' | '′' => '\'',
        '–' => '-',
        other => other,
    }
}

/// Reads the UDC number `text` starts with, and gives what follows it. `None` when there
/// is no number or a sign does not read as one.
pub(super) fn read(text: &str) -> Option<(Vec<UdcStep>, &str)> {
    let mut steps = Vec::new();
    let mut rest = text;
    // What closes the parenthesis or the quotation marks that are open.
    let mut open: Option<char> = None;
    while let Some(c) = rest.chars().next() {
        let after = rest.get(c.len_utf8()..)?;
        let next = after.chars().next().map(plain);
        let digit_next = next.is_some_and(|c| c.is_ascii_digit());
        let number_next = digit_next || matches!(next, Some('(' | '=' | '"' | '.'));
        let mut taken = after;
        let step = match plain(c) {
            digit if digit.is_ascii_digit() => UdcStep::Digit(digit),
            '.' => {
                if let Some(more) = after.strip_prefix("00") {
                    taken = more;
                    UdcStep::PointNoughtNought
                } else if let Some(more) = after.strip_prefix('0') {
                    taken = more;
                    UdcStep::PointNought
                } else if digit_next {
                    // A point every three digits only helps the eye.
                    rest = after;
                    continue;
                } else {
                    break;
                }
            }
            '+' if number_next => UdcStep::Plus,
            '/' if number_next || open.is_some() => UdcStep::Stroke,
            ':' => match after.strip_prefix(':') {
                Some(more) => {
                    taken = more;
                    UdcStep::DoubleColon
                }
                None => UdcStep::Colon,
            },
            closing if open == Some(closing) => {
                open = None;
                UdcStep::Close
            }
            '=' => UdcStep::Language,
            '(' if open.is_none() => {
                open = Some(')');
                match next? {
                    '0' => UdcStep::Form,
                    '1'..='9' => UdcStep::Place,
                    '=' => {
                        taken = after.get(1..)?;
                        UdcStep::Ethnic
                    }
                    _ => return None,
                }
            }
            '"' if open.is_none() => {
                open = Some('"');
                UdcStep::Time
            }
            '*' => UdcStep::Asterisk,
            '-' if digit_next => UdcStep::Hyphen,
            '\'' if digit_next => UdcStep::Apostrophe,
            letter if letter.is_alphabetic() && !steps.is_empty() => {
                UdcStep::Letter(letter.to_uppercase().next()?)
            }
            ' ' if open.is_none() && sign_follows(after) => {
                rest = after;
                continue;
            }
            ' ' | '/' | ';' | ',' if open.is_none() => break,
            // A hyphen before a letter only separates the book number.
            '-' if open.is_none() && next.is_some_and(char::is_alphabetic) => break,
            _ => return None,
        };
        steps.push(step);
        rest = taken;
    }
    if open.is_some() || steps.is_empty() {
        return None;
    }
    steps.push(UdcStep::End);
    Some((steps, rest))
}

/// Whether the number goes on after a space, as in `622.341.1 "18"`.
fn sign_follows(text: &str) -> bool {
    let mut chars = text.chars().map(plain);
    match chars.next() {
        Some('+' | ':' | '=' | '"') => true,
        Some('(') => chars.next().is_some_and(|c| c.is_ascii_digit() || c == '='),
        _ => false,
    }
}
