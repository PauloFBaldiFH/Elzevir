// SPDX-License-Identifier: GPL-3.0-or-later
//! The signature of a published version (docs/specs/operations/distribution.md, "The
//! signature of a version").
//!
//! The checksums come from the same place as the packages, so alone they only show that a
//! download is whole. The signature shows that the project published it: its key is not on
//! the page the packages come from.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

/// The file with the signature of `SHA256SUMS`, beside it.
pub(crate) const FILE: &str = "SHA256SUMS.sig";
/// Most bytes of it.
pub(crate) const LIMIT: u64 = 4_096;

/// The public key of the project, the same that the desktop window carries.
const KEY: &str = "RWS0/nlGAG6RkigSltbMfGuwUHGNsnDJ45UFVnr0P7l20bMmVqlFGKVP";

/// Checks that the project signed `sums` as the checksums of `version`, such as `v1.2.3`.
pub(crate) fn check(sums: &[u8], signature: &[u8], version: &str) -> Result<(), String> {
    signed_by(KEY, sums, signature, version)
}

fn signed_by(key: &str, sums: &[u8], signature: &[u8], version: &str) -> Result<(), String> {
    let refused = |_| "the signature of this version is not valid; nothing was installed";
    let key = PublicKey::from_base64(key).map_err(refused)?;
    let text = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| STANDARD.decode(text.trim()).ok())
        .and_then(|text| String::from_utf8(text).ok())
        .ok_or("the signature of this version cannot be read; nothing was installed")?;
    let signature = Signature::decode(&text).map_err(refused)?;
    key.verify(sums, &signature, false).map_err(refused)?;
    // The comment is part of what is signed. Without this, the checksums of an old version
    // with a known problem could be served as those of a new one.
    let named = signature
        .trusted_comment()
        .split('\t')
        .find_map(|part| part.strip_prefix("version:"));
    if named != Some(version.trim_start_matches('v')) {
        return Err("the signature is of another version; nothing was installed".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key made for this test and thrown away, with what it signed as version 9.8.7.
    const TEST_KEY: &str = "RWSC4FJZy4nmzkKLKKa5LwT5GFL0K0b/m0NKSazizVFG0jccrfrzLgSn";
    const SUMS: &str = "0000000000000000000000000000000000000000000000000000000000000000  elzevir-v9\
        .8.7-x86_64-unknown-linux-gnu.tar.gz\n";
    const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTQzRG\
        Slp5NG5tem5td0tCMmRUZ1ZPZnFMSWlObHFwc2JlRlhCRmpEK2ZQUW51R0hjVkU5RmhuSlpWUGNs\
        VUJ6YmJKSWc2bEhtNG1rZXJwcTRSaldCKzc0VDdGUnR2NUFvPQp0cnVzdGVkIGNvbW1lbnQ6IHRp\
        bWVzdGFtcDoxNzk4NzQxNDMwCWZpbGU6U0hBMjU2U1VNUwl2ZXJzaW9uOjkuOC43CkdVb1Z2Qmxi\
        TFBmN1BhTE5lWEI4WlZncXF0aCtqTk5qemU3aTJBQTNSRVAwbzFhemh3QWtjcE14S25reDdMUjc4\
        ZW0zRk43c1dqdFhFUDh4L1FvWENnPT0K";

    fn checked(sums: &str, signature: &str, version: &str) -> Result<(), String> {
        signed_by(TEST_KEY, sums.as_bytes(), signature.as_bytes(), version)
    }

    #[test]
    fn only_what_the_project_signed_for_that_version_passes() {
        checked(SUMS, SIGNED, "v9.8.7").unwrap();
        checked(SUMS, &format!("{SIGNED}\n"), "v9.8.7").unwrap();
        let other = SUMS.replacen('0', "1", 1);
        let refused = checked(&other, SIGNED, "v9.8.7").unwrap_err();
        assert!(refused.contains("not valid"), "{refused}");
        let refused = checked(SUMS, SIGNED, "v9.8.8").unwrap_err();
        assert!(refused.contains("another version"), "{refused}");
        for unreadable in ["", "not a signature", "bm90IGEgc2lnbmF0dXJl"] {
            checked(SUMS, unreadable, "v9.8.7").unwrap_err();
        }
        // Another key signed it.
        check(SUMS.as_bytes(), SIGNED.as_bytes(), "v9.8.7").unwrap_err();
    }

    #[test]
    fn the_key_is_the_one_of_the_desktop_window() {
        let desktop: serde_json::Value =
            serde_json::from_str(include_str!("../../../desktop/tauri.conf.json")).unwrap();
        let written = desktop
            .pointer("/plugins/updater/pubkey")
            .and_then(serde_json::Value::as_str)
            .unwrap();
        let text = String::from_utf8(STANDARD.decode(written).unwrap()).unwrap();
        assert_eq!(text.lines().nth(1), Some(KEY));
    }
}
