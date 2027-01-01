// SPDX-License-Identifier: GPL-3.0-or-later
//! How the text of a base of ISIS is written, which its files do not say
//! (spec `universal-import-v4.md`, "ISIS databases", point 7).
use serde::{Deserialize, Serialize};

use super::biblioteca_facil::windows_1252;

/// The codes above 127 of the DOS code page of Western Europe.
const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒ\
    áíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐\
    └┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀\
    ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
/// The codes above 127 of the DOS code page of Central Europe.
const CP852: &str = "ÇüéâäůćçłëŐőîŹÄĆÉĹĺôöĽľŚśÖÜŤťŁ×č\
    áíóúĄąŽžĘę¬źČş«»░▒▓│┤ÁÂĚŞ╣║╗╝Żż┐\
    └┴┬├─┼Ăă╚╔╩╦╠═╬¤đĐĎËďŇÍÎě┘┌█▄ŢŮ▀\
    ÓßÔŃńňŠšŔÚŕŰýÝţ´\u{ad}˝˛ˇ˘§÷¸°¨˙űŘř■\u{a0}";
/// Letters and signs that the library's languages write with those codes.
const LOWER: &str = "áàâãäåçéèêëíìîïñóòôõöúùûüªº";
const UPPER: &str = "ÁÀÂÃÄÅÇÉÈÊËÍÌÎÏÑÓÒÔÕÖÚÙÛÜ";

/// A way to write text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextCode {
    /// The DOS code page of Western Europe, which `WinISIS` keeps.
    Cp850,
    /// The one of Windows in Western Europe and the Americas.
    Windows1252,
    /// Unicode.
    Utf8,
    /// The DOS code page of Central Europe. It is never proposed.
    Cp852,
}

impl TextCode {
    /// Every code, the ones that can be proposed first.
    pub const ALL: [Self; 4] = [Self::Cp850, Self::Windows1252, Self::Utf8, Self::Cp852];

    /// Its name on the command line and in a form.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cp850 => "cp850",
            Self::Windows1252 => "windows1252",
            Self::Utf8 => "utf8",
            Self::Cp852 => "cp852",
        }
    }

    /// The text of `bytes`.
    ///
    /// # Errors
    /// Says that a byte is not defined, without the text.
    pub(crate) fn decode(self, bytes: &[u8]) -> Result<String, &'static str> {
        let table = match self {
            Self::Windows1252 => return windows_1252(bytes),
            Self::Utf8 => {
                return String::from_utf8(bytes.to_vec())
                    .map_err(|_| "the text is not UTF-8; choose another way it is written");
            }
            Self::Cp850 => CP850,
            Self::Cp852 => CP852,
        };
        let high: Vec<char> = table.chars().collect();
        let letter = |byte: &u8| match byte.checked_sub(128) {
            None => Some(char::from(*byte)),
            Some(place) => high.get(usize::from(place)).copied(),
        };
        bytes
            .iter()
            .map(letter)
            .collect::<Option<String>>()
            .ok_or("the text has a byte its code page leaves empty")
    }
}

impl std::str::FromStr for TextCode {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|code| code.name() == name)
            .ok_or_else(|| {
                let names: Vec<_> = Self::ALL.iter().map(|code| code.name()).collect();
                format!("unknown way to write text; use one of {}", names.join(", "))
            })
    }
}

/// How the cells of a base are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsisText {
    /// How its text is read.
    pub code: TextCode,
    /// What stands between the values of one cell.
    pub separator: char,
}

/// The bytes that a base has, counted.
pub(super) struct Evidence {
    seen: [u64; 256],
    utf8: bool,
}

impl Default for Evidence {
    fn default() -> Self {
        Self {
            seen: [0; 256],
            utf8: true,
        }
    }
}

impl Evidence {
    pub(super) fn add(&mut self, value: &[u8]) {
        for byte in value {
            if let Some(count) = self.seen.get_mut(usize::from(*byte)) {
                *count += 1;
            }
        }
        self.utf8 = self.utf8 && std::str::from_utf8(value).is_ok();
    }

    /// Whether the ASCII character `sought` is in some value.
    pub(super) fn has(&self, sought: char) -> bool {
        u8::try_from(sought)
            .ok()
            .and_then(|byte| self.seen.get(usize::from(byte)))
            .is_some_and(|count| *count > 0)
    }

    /// The code to propose.
    pub(super) fn code(&self) -> TextCode {
        let high = || (128..=u8::MAX).zip(self.seen.iter().skip(128));
        if self.utf8 && high().any(|(_, count)| *count > 0) {
            return TextCode::Utf8;
        }
        // A lowercase letter weighs more: it is what most text is made of.
        let weight = |code: TextCode| -> u64 {
            high()
                .map(|(byte, count)| {
                    let text = code.decode(&[byte]).unwrap_or_default();
                    let letter = |set: &str| !text.is_empty() && set.contains(&text);
                    count * (2 * u64::from(letter(LOWER)) + u64::from(letter(UPPER)))
                })
                .sum()
        };
        if weight(TextCode::Windows1252) > weight(TextCode::Cp850) {
            TextCode::Windows1252
        } else {
            TextCode::Cp850
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_page_has_a_letter_for_every_byte() {
        for code in [TextCode::Cp850, TextCode::Cp852] {
            let all: Vec<u8> = (0..=255).collect();
            assert_eq!(code.decode(&all).unwrap().chars().count(), 256);
        }
        assert_eq!(TextCode::Cp850.decode(b"cora\x87\xc6o").unwrap(), "coração");
        assert_eq!(TextCode::Cp852.decode(b"op\x86a").unwrap(), "opća");
    }

    #[test]
    fn the_accents_say_how_portuguese_is_written() {
        let text = "Memórias póstumas, edição crítica; ÍNDICE É só isto. São Tomé";
        let dos: Vec<u8> = text
            .chars()
            .map(|c| {
                let place = CP850.chars().position(|high| high == c);
                place.map_or_else(
                    || u8::try_from(c).unwrap(),
                    |p| u8::try_from(p + 128).unwrap(),
                )
            })
            .collect();
        let windows: Vec<u8> = text.chars().map(|c| u8::try_from(c).unwrap()).collect();
        for (bytes, code) in [
            (dos.as_slice(), TextCode::Cp850),
            (&windows, TextCode::Windows1252),
            (text.as_bytes(), TextCode::Utf8),
            // One accent alone, the most common one of each.
            (b"caf\x82", TextCode::Cp850),
            (b"caf\xe9", TextCode::Windows1252),
            (b"plain", TextCode::Cp850),
        ] {
            let mut evidence = Evidence::default();
            evidence.add(bytes);
            assert_eq!(evidence.code(), code);
            assert_eq!(code.name().parse(), Ok(code));
        }
        assert!("latin1".parse::<TextCode>().is_err());
    }
}
