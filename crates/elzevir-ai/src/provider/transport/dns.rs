// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve once per connection and give the connector only validated addresses.

use std::{
    io,
    net::{IpAddr, SocketAddr},
};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

pub(super) struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str(), 0)).await?;
            Ok(checked(addresses)?)
        })
    }
}

fn checked(addresses: impl Iterator<Item = SocketAddr>) -> io::Result<Addrs> {
    let mut accepted = Vec::new();
    for address in addresses {
        if !public(address.ip()) {
            return Err(io::Error::other("provider address refused"));
        }
        if accepted.len() < 16 {
            accepted.push(address);
        }
    }
    if accepted.is_empty() {
        return Err(io::Error::other("no provider address"));
    }
    Ok(Box::new(accepted.into_iter()))
}

// Conservative subset of globally routable unicast. Exclude special-purpose,
// transition and documentation prefixes even when a host has a default route.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v6) => {
            let [first, second, ..] = v6.segments();
            (0x2000..0x4000).contains(&first)
                && !matches!(
                    (first, second),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connector_gets_only_checked_addresses() {
        let allowed = ["8.8.8.8:0", "[2606:4700:4700::1111]:0"].map(|s| s.parse().unwrap());
        assert_eq!(
            checked(allowed.into_iter()).unwrap().collect::<Vec<_>>(),
            allowed
        );
        for blocked in [
            "127.0.0.1",
            "10.2.3.4",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:8.8.8.8",
            "64:ff9b::1",
            "2002:7f00:1::1",
            "2001:db8::1",
            "255.255.255.255",
        ] {
            let mixed = allowed
                .into_iter()
                .chain([SocketAddr::new(blocked.parse().unwrap(), 0)]);
            assert!(checked(mixed).is_err(), "{blocked}");
        }
        assert!(checked(std::iter::empty()).is_err());
    }
}
