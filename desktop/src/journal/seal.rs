// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of the journal's file: a heading, then one sealed record a line. Each record
//! is bound to its journal and to its number, so one copied from another journal, moved,
//! or changed does not open.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD as BASE64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use super::keychain::{KEY_BYTES, Key};

const HEADING: &str = "elzevir-offline-journal";
const VERSION: &str = "1";
const ID_BYTES: usize = 16;
const NONCE_BYTES: usize = 24;

/// Why nothing could be sealed: the system gave no random bytes, or the text was refused.
#[derive(Debug, thiserror::Error)]
#[error("the record could not be encrypted")]
pub(crate) struct SealError;

/// What the first line of a file says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Heading {
    /// A journal of this format, with its identity.
    Ours([u8; ID_BYTES]),
    /// Something else, or a journal of a later version.
    Other,
}

/// Bytes nobody can guess.
fn random<const N: usize>() -> Result<[u8; N], SealError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| SealError)?;
    Ok(bytes)
}

/// A new key.
pub(crate) fn new_key() -> Result<Key, SealError> {
    random::<KEY_BYTES>().map(Key::new)
}

/// Seals and opens the records of one journal.
pub(crate) struct Seal {
    cipher: XChaCha20Poly1305,
    id: [u8; ID_BYTES],
}

impl Seal {
    /// The seal of a new journal.
    pub(crate) fn begin(key: &Key) -> Result<Self, SealError> {
        random().map(|id| Self::of(key, id))
    }

    /// The seal of the journal `id`.
    pub(crate) fn of(key: &Key, id: [u8; ID_BYTES]) -> Self {
        let key: &[u8; KEY_BYTES] = key;
        Self {
            cipher: XChaCha20Poly1305::new(key.into()),
            id,
        }
    }

    /// The first line of the file.
    pub(crate) fn heading(&self) -> String {
        format!("{HEADING}\t{VERSION}\t{}\n", BASE64.encode(self.id))
    }

    fn bound_to(&self, number: u32) -> Vec<u8> {
        [self.id.as_slice(), &number.to_be_bytes()].concat()
    }

    /// The line of the record `number`.
    pub(crate) fn line(&self, number: u32, text: &[u8]) -> Result<String, SealError> {
        let nonce = random::<NONCE_BYTES>()?;
        let aad = self.bound_to(number);
        let payload = Payload {
            msg: text,
            aad: &aad,
        };
        let sealed = self
            .cipher
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| SealError)?;
        let record = [nonce.as_slice(), &sealed].concat();
        Ok(format!("{number}\t{}\n", BASE64.encode(record)))
    }

    /// The number and the text of a line, or `None` when it is not whole and ours.
    pub(crate) fn open(&self, line: &str) -> Option<(u32, Vec<u8>)> {
        let (number, record) = line.split_once('\t')?;
        let number: u32 = number.parse().ok()?;
        let record = BASE64.decode(record).ok()?;
        let (nonce, sealed) = record.split_first_chunk::<NONCE_BYTES>()?;
        let aad = self.bound_to(number);
        let payload = Payload {
            msg: sealed,
            aad: &aad,
        };
        let text = self.cipher.decrypt(&XNonce::from(*nonce), payload).ok()?;
        Some((number, text))
    }
}

/// Reads the first line of a file.
pub(crate) fn heading(line: &str) -> Heading {
    let mut fields = line.split('\t');
    let ours = fields.next() == Some(HEADING) && fields.next() == Some(VERSION);
    fields
        .next()
        .filter(|_| ours)
        .and_then(|id| BASE64.decode(id).ok())
        .and_then(|id| id.try_into().ok())
        .map_or(Heading::Other, Heading::Ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_opens_only_whole_in_its_place_and_with_its_key() {
        let key = new_key().unwrap();
        let seal = Seal::begin(&key).unwrap();
        let line = seal.line(3, b"card 0042").unwrap();
        let line = line.trim_end();
        assert_eq!(seal.open(line), Some((3, b"card 0042".to_vec())));
        assert!(!line.contains("0042"));

        let (_, record) = line.split_once('\t').unwrap();
        assert_eq!(seal.open(&format!("4\t{record}")), None, "moved");
        let cut = line.get(..line.len() - 4).unwrap();
        assert_eq!(seal.open(cut), None, "cut");
        assert_eq!(Seal::begin(&key).unwrap().open(line), None, "other journal");
        let other = Seal::of(&new_key().unwrap(), seal.id);
        assert_eq!(other.open(line), None, "other key");
        assert_eq!(seal.open("3"), None);
        assert_eq!(seal.open("3\tnot base64!"), None);
        assert_eq!(seal.open("3\tQUJD"), None);
    }

    #[test]
    fn the_heading_says_whether_the_file_is_ours() {
        let seal = Seal::begin(&new_key().unwrap()).unwrap();
        let line = seal.heading();
        assert_eq!(heading(line.trim_end()), Heading::Ours(seal.id));
        assert_eq!(
            heading(&line.trim_end().replace("\t1\t", "\t2\t")),
            Heading::Other
        );
        assert_eq!(heading("elzevir-offline-journal\t1\tQUJD"), Heading::Other);
        assert_eq!(heading(""), Heading::Other);
    }
}
