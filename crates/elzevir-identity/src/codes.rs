// SPDX-License-Identifier: GPL-3.0-or-later
//! The codes of the second factor (docs/specs/operations/second-factor.md, items 5, 10 and
//! 19): RFC 6238 over the HMAC of `ring`, and the seal of each person's key.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_app::second_factor::{
    CODE_DIGITS, CodeKey, CodeKeys, KEY_BYTES, KeysUnavailable, RECOVERY_CODES, RecoveryCode,
    SealedKey, Step, code_typed,
};
use elzevir_app::staff::StaffId;
use jiff::Timestamp;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};
use zeroize::Zeroizing;

/// The bytes of the key of the installation.
pub const INSTALLATION_KEY_BYTES: usize = 32;

/// The key of the installation, kept outside the database.
pub trait InstallationKey: Send + Sync {
    /// The key there is; `None` when there is none, or it cannot be read.
    fn read(&self) -> Option<Zeroizing<[u8; INSTALLATION_KEY_BYTES]>>;

    /// The key there is, or this one, kept from now on. `None` when neither is possible: a
    /// file that is there and is not a key is never written over.
    fn read_or_keep(
        &self,
        new: Zeroizing<[u8; INSTALLATION_KEY_BYTES]>,
    ) -> Option<Zeroizing<[u8; INSTALLATION_KEY_BYTES]>>;
}

/// What makes, closes and checks the codes.
pub struct Codes {
    installation: Box<dyn InstallationKey>,
    chance: SystemRandom,
}

impl Codes {
    /// Over the key of this installation.
    #[must_use]
    pub fn new(installation: Box<dyn InstallationKey>) -> Self {
        Self {
            installation,
            chance: SystemRandom::new(),
        }
    }

    fn bytes<const N: usize>(&self) -> Result<[u8; N], KeysUnavailable> {
        let mut bytes = [0; N];
        self.chance.fill(&mut bytes).map_err(|_| KeysUnavailable)?;
        Ok(bytes)
    }
}

/// The cipher of the installation's key.
fn cipher(key: &[u8; INSTALLATION_KEY_BYTES]) -> Result<LessSafeKey, KeysUnavailable> {
    UnboundKey::new(&CHACHA20_POLY1305, key)
        .map(LessSafeKey::new)
        .map_err(|_| KeysUnavailable)
}

/// What a sealed key is bound to, so that it opens for its own account alone.
fn bound_to(staff: StaffId) -> Aad<String> {
    Aad::from(format!("elzevir second factor {}", staff.0))
}

/// The code of `step` (RFC 4226, section 5.3).
fn code(key: &CodeKey, step: Step) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key.bytes());
    let tag = hmac::sign(&key, &step.0.to_be_bytes());
    let digest = tag.as_ref();
    let offset = usize::from(digest.last().copied().unwrap_or_default() & 0xf);
    let number = digest
        .iter()
        .skip(offset)
        .take(4)
        .fold(0_u32, |number, byte| (number << 8) | u32::from(*byte))
        & 0x7fff_ffff;
    format!("{:0CODE_DIGITS$}", number % 1_000_000)
}

impl CodeKeys for Codes {
    fn draw(&self) -> Result<CodeKey, KeysUnavailable> {
        self.bytes().map(CodeKey::new)
    }

    fn draw_recovery(&self) -> Result<Vec<RecoveryCode>, KeysUnavailable> {
        (0..RECOVERY_CODES)
            .map(|_| self.bytes().map(RecoveryCode::new))
            .collect()
    }

    fn seal(&self, staff: StaffId, key: &CodeKey) -> Result<SealedKey, KeysUnavailable> {
        let new = Zeroizing::new(self.bytes()?);
        let installation = self.installation.read_or_keep(new).ok_or(KeysUnavailable)?;
        // 96 bits of chance, for the few keys one installation ever closes.
        let nonce: [u8; NONCE_LEN] = self.bytes()?;
        let mut sealed = key.bytes().to_vec();
        cipher(&installation)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                bound_to(staff),
                &mut sealed,
            )
            .map_err(|_| KeysUnavailable)?;
        let whole = [nonce.as_slice(), &sealed].concat();
        Ok(SealedKey::new(URL_SAFE_NO_PAD.encode(whole)))
    }

    fn open(&self, staff: StaffId, sealed: &SealedKey) -> Result<CodeKey, KeysUnavailable> {
        let installation = self.installation.read().ok_or(KeysUnavailable)?;
        let whole = URL_SAFE_NO_PAD
            .decode(sealed.as_str())
            .map_err(|_| KeysUnavailable)?;
        let (nonce, closed) = whole.split_first_chunk().ok_or(KeysUnavailable)?;
        let mut closed = Zeroizing::new(closed.to_vec());
        let opened = cipher(&installation)?
            .open_in_place(
                Nonce::assume_unique_for_key(*nonce),
                bound_to(staff),
                &mut closed,
            )
            .map_err(|_| KeysUnavailable)?;
        <[u8; KEY_BYTES]>::try_from(&*opened)
            .map(CodeKey::new)
            .map_err(|_| KeysUnavailable)
    }

    fn step_of(&self, key: &CodeKey, typed: &str, now: Timestamp) -> Option<Step> {
        let typed = code_typed(typed)?;
        // Every one is compared, whichever is the right one.
        Step::that_count(now).into_iter().fold(None, |found, step| {
            let same = same(&code(key, step), &typed);
            found.or(same.then_some(step))
        })
    }
}

/// Whether two codes are the same, in a time that does not tell how much of them is.
fn same(one: &str, other: &str) -> bool {
    let differ = (one.bytes().zip(other.bytes())).fold(0_u8, |differ, (a, b)| differ | (a ^ b));
    one.len() == other.len() && differ == 0
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Kept(Mutex<Option<[u8; INSTALLATION_KEY_BYTES]>>);

    impl InstallationKey for Kept {
        fn read(&self) -> Option<Zeroizing<[u8; INSTALLATION_KEY_BYTES]>> {
            self.0.lock().unwrap().map(Zeroizing::new)
        }

        fn read_or_keep(
            &self,
            new: Zeroizing<[u8; INSTALLATION_KEY_BYTES]>,
        ) -> Option<Zeroizing<[u8; INSTALLATION_KEY_BYTES]>> {
            Some(Zeroizing::new(*self.0.lock().unwrap().get_or_insert(*new)))
        }
    }

    fn codes() -> Codes {
        Codes::new(Box::new(Kept::default()))
    }

    #[test]
    fn the_codes_are_those_of_the_standard() {
        let key = CodeKey::new(*b"12345678901234567890");
        // RFC 6238, appendix B: the last six of the eight digits it gives for SHA-1.
        for (second, expected) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            let now = Timestamp::from_second(second).unwrap();
            assert_eq!(code(&key, Step::at(now)), expected);
            assert_eq!(codes().step_of(&key, expected, now), Some(Step::at(now)));
        }
    }

    #[test]
    fn a_code_counts_in_its_half_minute_and_in_the_ones_beside_it() {
        let key = codes().draw().unwrap();
        let at = |second| Timestamp::from_second(second).unwrap();
        let own = Step(1_000);
        let typed = code(&key, own);
        for (second, counts) in [
            (29_969, false),
            (29_970, true),
            (30_000, true),
            (30_059, true),
            (30_060, false),
        ] {
            let found = codes().step_of(&key, &typed, at(second));
            // Another half minute may have the same six digits, one time in a million.
            assert_eq!(found == Some(own), counts, "{second}");
        }
        assert_eq!(codes().step_of(&key, "not one", at(30_000)), None);
    }

    #[test]
    fn a_key_opens_for_its_account_and_in_its_installation_alone() {
        let here = codes();
        let key = here.draw().unwrap();
        let sealed = here.seal(StaffId(7), &key).unwrap();
        assert_eq!(here.open(StaffId(7), &sealed), Ok(key.clone()));
        assert_eq!(here.open(StaffId(8), &sealed), Err(KeysUnavailable));
        assert_eq!(codes().open(StaffId(7), &sealed), Err(KeysUnavailable));
        let other = codes();
        other.seal(StaffId(7), &key).unwrap();
        assert_eq!(other.open(StaffId(7), &sealed), Err(KeysUnavailable));
        for broken in ["", "AAAA", "not base64!"] {
            let broken = SealedKey::new(broken.to_owned());
            assert_eq!(here.open(StaffId(7), &broken), Err(KeysUnavailable));
        }
        // The same key closed twice is not the same text.
        assert_ne!(here.seal(StaffId(7), &key).unwrap(), sealed);
    }

    #[test]
    fn recovery_codes_are_ten_different_ones() {
        let codes = codes().draw_recovery().unwrap();
        let shown: std::collections::BTreeSet<String> =
            codes.iter().map(RecoveryCode::shown).collect();
        assert_eq!(shown.len(), RECOVERY_CODES);
    }
}
