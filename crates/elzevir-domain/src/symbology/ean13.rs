// SPDX-License-Identifier: GPL-3.0-or-later
//! EAN-13 (docs/specs/catalog/labels.md, item 43): 12 digits and their check digit, or 13
//! digits whose check digit is right. With it, the shorter codes of the same family that a
//! virtual card may use (docs/specs/opac/virtual-card.md, item 4).

use super::{Symbol, SymbolRefusal};

/// The left-hand odd-parity (set A) module pattern of each digit, `1` a bar module; set C
/// is its complement and set B the complement reversed.
const SET_A: [&[u8; 7]; 10] = [
    b"0001101", b"0011001", b"0010011", b"0111101", b"0100011", b"0110001", b"0101111", b"0111011",
    b"0110111", b"0001011",
];

/// For each first digit, which of the six left-hand digits use set B (`B`) instead of A.
const PARITY: [&[u8; 6]; 10] = [
    b"AAAAAA", b"AABABB", b"AABBAB", b"AABBBA", b"ABAABB", b"ABBAAB", b"ABBBAA", b"ABABAB",
    b"ABABBA", b"ABBABA",
];

/// `data` in EAN-13.
pub(super) fn encode(data: &str) -> Result<Symbol, SymbolRefusal> {
    if let Some(character) = data.chars().find(|c| !c.is_ascii_digit()) {
        return Err(SymbolRefusal::Ean13Character { character });
    }
    let digits: Vec<u8> = data.bytes().map(|byte| byte - b'0').collect();
    let (body, given) = match digits.len() {
        12 => (digits.as_slice(), None),
        13 => (digits.get(..12).unwrap_or_default(), digits.last().copied()),
        length => return Err(SymbolRefusal::Ean13Length { length }),
    };
    let expected = check_digit(body);
    if let Some(found) = given.filter(|found| *found != expected) {
        return Err(SymbolRefusal::Ean13CheckDigit { expected, found });
    }
    let mut all = body.to_vec();
    all.push(expected);
    Ok(Symbol {
        widths: runs(&modules(&all)),
        text: all.iter().map(|digit| char::from(b'0' + digit)).collect(),
    })
}

/// The EAN-13 check digit of 12 digits: weights 1 and 3 from the left, then what brings
/// the sum to a multiple of ten.
pub(crate) fn check_digit(body: &[u8]) -> u8 {
    let sum: u32 = body
        .iter()
        .enumerate()
        .map(|(index, digit)| u32::from(*digit) * if index % 2 == 0 { 1 } else { 3 })
        .sum();
    u8::try_from((10 - sum % 10) % 10).unwrap_or(0)
}

/// The 95 modules of the 13 digits `all`, `true` a bar module.
fn modules(all: &[u8]) -> Vec<bool> {
    let pattern = |digit: u8| SET_A.get(usize::from(digit)).copied().unwrap_or(&[b'0'; 7]);
    let bits = |pattern: &[u8; 7]| pattern.map(|bit| bit == b'1');
    let first = all.first().copied().unwrap_or(0);
    let parity = PARITY
        .get(usize::from(first))
        .copied()
        .unwrap_or(&[b'A'; 6]);
    let mut modules = vec![true, false, true];
    for (digit, set) in all.iter().skip(1).take(6).zip(parity) {
        let a = bits(pattern(*digit));
        if *set == b'B' {
            modules.extend(a.iter().rev().map(|bit| !bit));
        } else {
            modules.extend(a);
        }
    }
    modules.extend([false, true, false, true, false]);
    for digit in all.iter().skip(7) {
        modules.extend(bits(pattern(*digit)).map(|bit| !bit));
    }
    modules.extend([true, false, true]);
    modules
}

/// The modules of the digit in set A, whose complement is set C.
fn set_a(digit: u8) -> [bool; 7] {
    SET_A
        .get(usize::from(digit))
        .map_or([false; 7], |pattern| pattern.map(|bit| bit == b'1'))
}

/// The modules of the 12 digits of a UPC-A: the EAN-13 with a zero before.
pub(super) fn upc_a(digits: &[u8]) -> Vec<bool> {
    let mut all = vec![0];
    all.extend(digits);
    modules(&all)
}

/// The modules of the 8 digits of an EAN-8.
pub(super) fn eight(digits: &[u8]) -> Vec<bool> {
    let mut modules = vec![true, false, true];
    modules.extend(digits.iter().take(4).flat_map(|digit| set_a(*digit)));
    modules.extend([false, true, false, true, false]);
    let right = digits.iter().skip(4).flat_map(|digit| set_a(*digit));
    modules.extend(right.map(|module| !module));
    modules.extend([true, false, true]);
    modules
}

/// For each check digit, which of the six digits of a UPC-E of system 0 use set B; system 1
/// uses the other set of each.
const UPC_E_PARITY: [&[u8; 6]; 10] = [
    b"BBBAAA", b"BBABAA", b"BBAABA", b"BBAAAB", b"BABBAA", b"BAABBA", b"BAAABB", b"BABABA",
    b"BABAAB", b"BAABAB",
];

/// The modules of the 8 digits of a UPC-E: the number system, six digits and the check digit.
pub(super) fn upc_e(digits: &[u8]) -> Vec<bool> {
    let system = digits.first().copied().unwrap_or(0);
    let check = digits.last().copied().unwrap_or(0);
    let parity = UPC_E_PARITY
        .get(usize::from(check))
        .copied()
        .unwrap_or(&[b'A'; 6]);
    let mut modules = vec![true, false, true];
    for (digit, set) in digits.iter().skip(1).zip(parity) {
        let a = set_a(*digit);
        if (*set == b'B') == (system == 0) {
            modules.extend(a.iter().rev().map(|module| !module));
        } else {
            modules.extend(a);
        }
    }
    modules.extend([false, true, false, true, false, true]);
    modules
}

/// The widths of the runs of `modules`, which start with a bar.
pub(super) fn runs(modules: &[bool]) -> Vec<u8> {
    let mut widths: Vec<u8> = Vec::new();
    let mut previous = None;
    for module in modules {
        match widths.last_mut() {
            Some(width) if previous == Some(*module) => *width += 1,
            _ => widths.push(1),
        }
        previous = Some(*module);
    }
    widths
}
