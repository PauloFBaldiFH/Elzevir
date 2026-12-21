// SPDX-License-Identifier: GPL-3.0-or-later
//! Which copy of the Koha database a dump is: the SHA-256 of its SQL, taken while it is
//! read (docs/specs/migration/before-the-switch.md, item 4).

use std::io::{self, BufRead, Read};

use elzevir_app::koha_switch_report::preview::DumpId;
use sha2::{Digest, Sha256};

/// A reader that remembers everything that passed through it.
pub(crate) struct Identified<R> {
    inner: R,
    seen: Sha256,
}

impl<R: BufRead> Identified<R> {
    pub(crate) fn new(inner: R) -> Self {
        Self {
            inner,
            seen: Sha256::new(),
        }
    }

    /// Reads what is left and says which copy it was.
    pub(crate) fn finish(mut self) -> io::Result<DumpId> {
        loop {
            let read = self.fill_buf()?.len();
            if read == 0 {
                break;
            }
            self.consume(read);
        }
        DumpId::from_hex(&format!("{:x}", self.seen.finalize()))
            .ok_or_else(|| io::Error::other("the SHA-256 of the dump is malformed"))
    }
}

impl<R: BufRead> Read for Identified<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut from = self.fill_buf()?;
        let read = from.read(out)?;
        self.consume(read);
        Ok(read)
    }
}

impl<R: BufRead> BufRead for Identified<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.inner.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        // The bytes consumed are in the buffer already, so this reads nothing and cannot
        // fail; without them there is nothing to remember.
        if amount > 0
            && let Ok(buffer) = self.inner.fill_buf()
        {
            self.seen.update(buffer.get(..amount).unwrap_or(buffer));
        }
        self.inner.consume(amount);
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "a test fails on error")]

    use super::*;

    #[test]
    fn the_copy_is_the_same_however_it_is_read() {
        let text = b"CREATE TABLE one;\nINSERT two;\n-- the end\n";
        let whole = Identified::new(&text[..]).finish().unwrap();
        // The SHA-256 of the same bytes taken at once.
        assert_eq!(whole.as_str(), format!("{:x}", Sha256::digest(text)));

        // By lines, then by a few bytes, then the rest, through a buffer of three bytes.
        let mut pieces = Identified::new(io::BufReader::with_capacity(3, &text[..]));
        let mut line = String::new();
        pieces.read_line(&mut line).unwrap();
        let mut some = [0; 5];
        pieces.read_exact(&mut some).unwrap();
        assert_eq!(pieces.finish().unwrap(), whole);

        assert_ne!(Identified::new(&text[1..]).finish().unwrap(), whole);
    }
}
