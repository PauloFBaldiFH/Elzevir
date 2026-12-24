// SPDX-License-Identifier: GPL-3.0-or-later
//! Which addresses a server may have (docs/specs/catalog/copy-cataloging.md, item 22).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `address` is one of the public network, and not of this computer, of the
/// library's own network, or of the equipment on the way.
///
/// The ranges kept for examples in documents count as public: nothing answers there.
#[must_use]
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

/// By the registry of special addresses of RFC 6890.
fn is_public_v4(address: Ipv4Addr) -> bool {
    let special = address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || match address.octets() {
            // This network, and the reserved ones at the end with the broadcast address.
            [0 | 240..=255, ..]
            // The network between a provider and its customers (RFC 6598).
            | [100, 64..=127, ..]
            // Assignments of protocols (RFC 6890), and the tests of equipment (RFC 2544).
            | [192, 0, 0, _]
            | [198, 18 | 19, ..] => true,
            _ => false,
        };
    !special
}

/// An IPv6 address that carries an IPv4 one leads to it, so the inner one decides.
fn is_public_v6(address: Ipv6Addr) -> bool {
    let inner = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match address.segments() {
        // Mapped (`::ffff:0:0/96`), and through a translator (`64:ff9b::/96`).
        [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => {
            inner(high, low)
        }
        // 6to4 (`2002::/16`).
        [0x2002, high, low, ..] => inner(high, low),
        // Unspecified, loopback and the old "compatible" form (`::/96`), and the translator
        // of a network itself (`64:ff9b:1::/48`, RFC 8215).
        [0, 0, 0, 0, 0, 0, ..] | [0x64, 0xff9b, 1, ..] => false,
        // Unique local, link-local, the former site-local, and multicast.
        [first, ..] => !matches!(first, 0xfc00..=0xfdff | 0xfe80..=0xfeff | 0xff00..),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_of_the_public_network_is_public() {
        for public in [
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "192.0.2.10",
            "198.17.0.1",
            "223.255.255.254",
            "2606:4700::1111",
            "2001:db8::1",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::1",
        ] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
        for inside in [
            "0.0.0.0",
            "0.1.2.3",
            "10.1.2.3",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "127.1.2.3",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.168.0.10",
            "198.18.0.1",
            "198.19.255.255",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::7f00:1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.0.10",
            "64:ff9b::a01:203",
            "64:ff9b:1::1",
            "2002:7f00:1::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!is_public(inside.parse().unwrap()), "{inside}");
        }
    }
}
