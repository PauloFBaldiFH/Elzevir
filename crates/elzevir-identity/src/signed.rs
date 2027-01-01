// SPDX-License-Identifier: GPL-3.0-or-later
//! A signed answer and the keys it may be signed with (RFC 7515, 7517 and 7518), with the
//! two ways of signing the library accepts and no other
//! (docs/specs/operations/institutional-login.md, item 9).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_app::sign_in_providers::Unfit;
use ring::signature::{
    ECDSA_P256_SHA256_FIXED, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
};
use serde_json::Value;

use crate::text;

/// Bytes of each coordinate of a point of P-256.
const COORDINATE: usize = 32;

/// Why a signature was not accepted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rejected {
    /// It names a key that is not among those the provider had when they were read.
    UnknownKey,
    /// Something else is wrong.
    Unfit(Unfit),
}

/// A public key of a provider, by the only algorithm it serves here.
#[derive(Clone, Debug)]
pub(crate) struct Key {
    /// Its name, when it has one.
    name: Option<String>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    /// `RS256`: the modulus and the exponent, without zeros at the start.
    Rsa { modulus: Vec<u8>, exponent: Vec<u8> },
    /// `ES256`: the point, uncompressed.
    P256(Vec<u8>),
}

impl Key {
    /// The keys of a key set that may sign an answer accepted here. Others, such as the ones
    /// for encryption, are left out.
    pub(crate) fn of_set(set: &Value) -> Vec<Self> {
        let keys = set.get("keys").and_then(Value::as_array);
        keys.into_iter().flatten().filter_map(Self::of).collect()
    }

    fn of(key: &Value) -> Option<Self> {
        if text(key, "use").is_some_and(|purpose| purpose != "sig") {
            return None;
        }
        let number = |name| decoded(text(key, name)?);
        let (algorithm, kind) = match text(key, "kty")? {
            "RSA" => {
                let kind = Kind::Rsa {
                    modulus: without_zeros(number("n")?),
                    exponent: without_zeros(number("e")?),
                };
                ("RS256", kind)
            }
            "EC" if text(key, "crv") == Some("P-256") => {
                let (x, y) = (number("x")?, number("y")?);
                if x.len() != COORDINATE || y.len() != COORDINATE {
                    return None;
                }
                ("ES256", Kind::P256([&[4], &x[..], &y[..]].concat()))
            }
            _ => return None,
        };
        // A key that says what it is for is for nothing else.
        if text(key, "alg").is_some_and(|said| said != algorithm) {
            return None;
        }
        Some(Self {
            name: text(key, "kid").map(str::to_owned),
            kind,
        })
    }

    const fn algorithm(&self) -> &'static str {
        match self.kind {
            Kind::Rsa { .. } => "RS256",
            Kind::P256(_) => "ES256",
        }
    }

    /// Whether this key made `signature` over `message`. The library `ring` refuses an RSA
    /// key of less than 2,048 bits.
    fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        match &self.kind {
            Kind::Rsa { modulus, exponent } => RsaPublicKeyComponents {
                n: modulus,
                e: exponent,
            }
            .verify(&RSA_PKCS1_2048_8192_SHA256, message, signature),
            Kind::P256(point) => {
                UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point).verify(message, signature)
            }
        }
        .is_ok()
    }
}

fn decoded(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

fn without_zeros(number: Vec<u8>) -> Vec<u8> {
    number.into_iter().skip_while(|&byte| byte == 0).collect()
}

/// What `token` says, once one of `keys` is found to have signed it. Nothing of what it says
/// is read before.
pub(crate) fn read(token: &str, keys: &[Key]) -> Result<Value, Rejected> {
    let unfit = |why| Rejected::Unfit(why);
    let unreadable = || unfit(Unfit::Unreadable);
    let (message, signature) = token.rsplit_once('.').ok_or_else(unreadable)?;
    let (header, payload) = message.split_once('.').ok_or_else(unreadable)?;
    // An encrypted answer has five parts, and none is asked for.
    if payload.contains('.') {
        return Err(unreadable());
    }
    let object = |part: &str| {
        let value: Value = serde_json::from_slice(&decoded(part)?).ok()?;
        value.is_object().then_some(value)
    };
    let header = object(header).ok_or_else(unreadable)?;
    // The algorithm is the one of the key. What the answer says only chooses among the keys,
    // and "none" or a shared secret chooses nobody.
    let algorithm = text(&header, "alg").unwrap_or_default();
    if !["RS256", "ES256"].contains(&algorithm) {
        return Err(unfit(Unfit::Algorithm));
    }
    // It asks for something that has to be understood and is not (RFC 7515, section 4.1.11).
    if header.get("crit").is_some() {
        return Err(unreadable());
    }
    let name = text(&header, "kid");
    let candidates: Vec<&Key> = keys
        .iter()
        .filter(|key| key.algorithm() == algorithm)
        .filter(|key| name.is_none() || key.name.as_deref() == name)
        .collect();
    if candidates.is_empty() {
        return Err(Rejected::UnknownKey);
    }
    // One key signs. Without its name, a provider that has several does not say which
    // (OpenID Connect Core 1.0, section 10.1).
    if name.is_none() && candidates.len() > 1 {
        return Err(unfit(Unfit::Signature));
    }
    let signature = decoded(signature).ok_or_else(unreadable)?;
    if !candidates
        .iter()
        .any(|key| key.signed(message.as_bytes(), &signature))
    {
        return Err(unfit(Unfit::Signature));
    }
    object(payload).ok_or_else(unreadable)
}
