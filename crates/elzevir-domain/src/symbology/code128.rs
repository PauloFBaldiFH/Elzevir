// SPDX-License-Identifier: GPL-3.0-or-later
//! Code 128 (docs/specs/catalog/labels.md, item 42): the printable ASCII characters in code
//! sets B and C, with the set changes that make the symbol shortest.

use super::{Symbol, SymbolRefusal};

/// The bar and space widths of each symbol value, bar first: 0 to 102 are data and
/// functions, 103 to 105 the start characters A, B and C.
const PATTERNS: [[u8; 6]; 106] = [
    *b"212222", *b"222122", *b"222221", *b"121223", *b"121322", *b"131222", *b"122213", *b"122312",
    *b"132212", *b"221213", *b"221312", *b"231212", *b"112232", *b"122132", *b"122231", *b"113222",
    *b"123122", *b"123221", *b"223211", *b"221132", *b"221231", *b"213212", *b"223112", *b"312131",
    *b"311222", *b"321122", *b"321221", *b"312212", *b"322112", *b"322211", *b"212123", *b"212321",
    *b"232121", *b"111323", *b"131123", *b"131321", *b"112313", *b"132113", *b"132311", *b"211313",
    *b"231113", *b"231311", *b"112133", *b"112331", *b"132131", *b"113123", *b"113321", *b"133121",
    *b"313121", *b"211331", *b"231131", *b"213113", *b"213311", *b"213131", *b"311123", *b"311321",
    *b"331121", *b"312113", *b"312311", *b"332111", *b"314111", *b"221411", *b"431111", *b"111224",
    *b"111422", *b"121124", *b"121421", *b"141122", *b"141221", *b"112214", *b"112412", *b"122114",
    *b"122411", *b"142112", *b"142211", *b"241211", *b"221114", *b"413111", *b"241112", *b"134111",
    *b"111242", *b"121142", *b"121241", *b"114212", *b"124112", *b"124211", *b"411212", *b"421112",
    *b"421211", *b"212141", *b"214121", *b"412121", *b"111143", *b"111341", *b"131141", *b"114113",
    *b"114311", *b"411113", *b"411311", *b"113141", *b"114131", *b"311141", *b"411131", *b"211412",
    *b"211214", *b"211232",
];

/// The stop character, with its final bar.
const STOP: [u8; 7] = *b"2331112";

/// The value of the start character of code set B.
const START_B: u16 = 104;
/// The value of the start character of code set C.
const START_C: u16 = 105;
/// In code set B, the value that changes to code set C.
const CODE_C: u16 = 99;
/// In code set C, the value that changes to code set B.
const CODE_B: u16 = 100;

/// A code set this encoder uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    /// One printable ASCII character per symbol.
    B,
    /// Two digits per symbol.
    C,
}

/// `data` in Code 128.
pub(super) fn encode(data: &str) -> Result<Symbol, SymbolRefusal> {
    let bytes = data.as_bytes();
    if let Some(character) = data.chars().find(|c| !(' '..='~').contains(c)) {
        return Err(SymbolRefusal::Code128Character { character });
    }
    let values = values(bytes);
    let mut widths = Vec::with_capacity(values.len() * 6 + 8);
    let mut sum = 0u32;
    for (weight, value) in values.iter().enumerate() {
        let weight = u32::try_from(weight.max(1)).unwrap_or(u32::MAX);
        sum = (sum + weight.wrapping_mul(u32::from(*value)) % 103) % 103;
        push(&mut widths, *value);
    }
    push(&mut widths, u16::try_from(sum).unwrap_or(0));
    widths.extend(STOP.iter().map(|digit| digit - b'0'));
    Ok(Symbol {
        widths,
        text: data.to_owned(),
    })
}

/// Appends the widths of `value`.
fn push(widths: &mut Vec<u8>, value: u16) {
    if let Some(pattern) = PATTERNS.get(usize::from(value)) {
        widths.extend(pattern.iter().map(|digit| digit - b'0'));
    }
}

/// The symbol values of `bytes` (printable ASCII), start character first, without the
/// check character: the shortest sequence of code sets B and C, preferring C on a tie.
fn values(bytes: &[u8]) -> Vec<u16> {
    let sets = sets(bytes);
    let mut values = Vec::with_capacity(bytes.len() + 2);
    let mut current = None;
    let mut index = 0;
    while let Some(set) = sets.get(index).copied() {
        match (current, set) {
            (None, Set::B) => values.push(START_B),
            (None, Set::C) => values.push(START_C),
            (Some(Set::B), Set::C) => values.push(CODE_C),
            (Some(Set::C), Set::B) => values.push(CODE_B),
            _ => {}
        }
        current = Some(set);
        match set {
            Set::B => {
                values.push(bytes.get(index).map_or(0, |byte| u16::from(*byte) - 32));
                index += 1;
            }
            Set::C => {
                let pair = bytes.get(index..index + 2).unwrap_or_default();
                values.push(
                    pair.iter()
                        .fold(0, |sum, byte| sum * 10 + u16::from(byte - b'0')),
                );
                index += 2;
            }
        }
    }
    if values.is_empty() {
        values.push(START_B);
    }
    values
}

/// What a choice costs when it is impossible: more than any real symbol count.
const IMPOSSIBLE: usize = usize::MAX / 4;

/// The fewest symbols for the bytes from some position on, when the symbol there is in set
/// B and when it is in set C; a change of set counts as one symbol.
#[derive(Debug, Clone, Copy)]
struct Costs {
    /// Starting in set B.
    b: usize,
    /// Starting in set C.
    c: usize,
}

impl Costs {
    /// The cost of going on in `set`, changing to the other set if that is cheaper.
    fn going_on(self, set: Set) -> usize {
        match set {
            Set::B => self.b.min(self.c + 1),
            Set::C => self.c.min(self.b + 1),
        }
    }
}

/// For each position where a symbol starts, the code set that encodes it, found by
/// counting from the end the fewest symbols each choice needs.
fn sets(bytes: &[u8]) -> Vec<Set> {
    let length = bytes.len();
    // costs[i] is for bytes[i..]; past the end nothing is left to encode.
    let mut costs = vec![Costs { b: 0, c: 0 }; length + 1];
    for index in (0..length).rev() {
        let after = |position: usize, set: Set| {
            if position >= length {
                0
            } else {
                costs
                    .get(position)
                    .map_or(IMPOSSIBLE, |costs| costs.going_on(set))
            }
        };
        let pair = bytes
            .get(index..index + 2)
            .is_some_and(|pair| pair.iter().all(u8::is_ascii_digit));
        let here = Costs {
            b: 1 + after(index + 1, Set::B),
            c: if pair {
                1 + after(index + 2, Set::C)
            } else {
                IMPOSSIBLE
            },
        };
        if let Some(slot) = costs.get_mut(index) {
            *slot = here;
        }
    }
    let mut sets = vec![Set::B; length];
    let mut index = 0;
    let mut current = None;
    while let Some(here) = costs.get(index).copied().filter(|_| index < length) {
        let change = |set: Set| usize::from(current.is_some_and(|now| now != set));
        let set = if here.c + change(Set::C) <= here.b + change(Set::B) {
            Set::C
        } else {
            Set::B
        };
        if let Some(slot) = sets.get_mut(index) {
            *slot = set;
        }
        current = Some(set);
        index += match set {
            Set::B => 1,
            Set::C => 2,
        };
    }
    sets
}
