// SPDX-License-Identifier: GPL-3.0-or-later
//! The network a branch works from: the addresses of its computers, which say at which branch
//! a staff session starts (docs/specs/operations/staff-profiles.md, items 57 to 60).

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

/// Why a text is not the network of a branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WorkNetworkProblem {
    /// A part that is neither an address nor the start of one.
    #[error("a part is not a network address")]
    NotAnAddress,
    /// More than [`WorkNetwork::MAX_BLOCKS`] parts.
    #[error("too many network addresses")]
    TooMany,
}

/// The addresses that share their first `bits` bits with `base`, whose other bits are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    base: IpAddr,
    bits: u8,
}

/// The network of a branch: one or more blocks of addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkNetwork(Vec<Block>);

impl WorkNetwork {
    /// The most blocks a branch has.
    pub const MAX_BLOCKS: usize = 16;

    /// Reads the text a person typed: addresses separated by spaces or commas, each one whole
    /// (`10.0.0.7`), with the number of fixed bits (`10.0.0.0/24`) or, for IPv4, only its
    /// first numbers (`10.0.0.*` or `10.0.0`). An empty text is `None`.
    ///
    /// # Errors
    ///
    /// [`WorkNetworkProblem`] when a part is not an address or there are too many.
    pub fn parse(text: &str) -> Result<Option<Self>, WorkNetworkProblem> {
        let mut blocks = Vec::new();
        for part in text
            .split(|separator: char| separator.is_whitespace() || separator == ',')
            .filter(|part| !part.is_empty())
        {
            if blocks.len() == Self::MAX_BLOCKS {
                return Err(WorkNetworkProblem::TooMany);
            }
            let block = Block::parse(part).ok_or(WorkNetworkProblem::NotAnAddress)?;
            if !blocks.contains(&block) {
                blocks.push(block);
            }
        }
        Ok((!blocks.is_empty()).then_some(Self(blocks)))
    }

    /// Whether `address` is of this network. An IPv4 address that arrived inside an IPv6 one
    /// is the IPv4 one.
    ///
    /// Koha: `C4::Auth::checkauth`, which compares the start of the text (`branchip`), so
    /// there `10.0.0.1` also takes `10.0.0.17`; here a number is compared whole.
    #[must_use]
    pub fn has(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        self.0.iter().any(|block| block.has(address))
    }
}

impl fmt::Display for WorkNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (place, block) in self.0.iter().enumerate() {
            if place > 0 {
                f.write_str(" ")?;
            }
            block.fmt(f)?;
        }
        Ok(())
    }
}

impl Block {
    fn parse(part: &str) -> Option<Self> {
        if let Some((base, bits)) = part.split_once('/') {
            let base = IpAddr::from_str(base).ok()?;
            let bits = bits.parse().ok()?;
            return (bits >= 1 && bits <= whole(base)).then(|| Self::new(base, bits));
        }
        if let Ok(address) = IpAddr::from_str(part) {
            let address = address.to_canonical();
            return Some(Self::new(address, whole(address)));
        }
        Self::first_numbers(part)
    }

    /// `10.0.0.*`, `10.0.0.` and `10.0.0`: the first one to three numbers of an IPv4 address.
    fn first_numbers(part: &str) -> Option<Self> {
        let mut numbers = part;
        while let Some(rest) = numbers.strip_suffix(".*") {
            numbers = rest;
        }
        let numbers = numbers.strip_suffix('.').unwrap_or(numbers);
        let given = numbers.split('.').count();
        if given > 3 {
            return None;
        }
        // The standard reader refuses what is not a number up to 255.
        let filled = format!("{numbers}{}", ".0".repeat(4 - given));
        let base = Ipv4Addr::from_str(&filled).ok()?;
        let bits = u8::try_from(given * 8).ok()?;
        Some(Self::new(base.into(), bits))
    }

    fn new(base: IpAddr, bits: u8) -> Self {
        Self {
            base: first_bits(base, bits),
            bits,
        }
    }

    fn has(&self, address: IpAddr) -> bool {
        address.is_ipv4() == self.base.is_ipv4() && first_bits(address, self.bits) == self.base
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bits == whole(self.base) {
            write!(f, "{}", self.base)
        } else {
            write!(f, "{}/{}", self.base, self.bits)
        }
    }
}

/// The bits of an address of this family.
const fn whole(address: IpAddr) -> u8 {
    if address.is_ipv4() { 32 } else { 128 }
}

/// `address` with only its first `bits` bits.
fn first_bits(address: IpAddr, bits: u8) -> IpAddr {
    let bits = u32::from(bits);
    match address {
        IpAddr::V4(address) => {
            let mask = u32::MAX.checked_shl(32 - bits.min(32)).unwrap_or(0);
            Ipv4Addr::from_bits(address.to_bits() & mask).into()
        }
        IpAddr::V6(address) => {
            let mask = u128::MAX.checked_shl(128 - bits.min(128)).unwrap_or(0);
            Ipv6Addr::from_bits(address.to_bits() & mask).into()
        }
    }
}

/// Where a staff session starts, by the library's choices and the address of the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartingRules {
    /// The branch is the one whose network the computer is on (Koha:
    /// `StaffLoginLibraryBasedOnIP`).
    pub by_network: bool,
    /// A branch with a network is worked at only from it (Koha:
    /// `StaffLoginRestrictLibraryByIP`).
    pub only_from_network: bool,
}

/// A branch a session may start at, and its network when it has one.
pub type Candidate<'a> = (i64, Option<&'a WorkNetwork>);

impl StartingRules {
    /// Whether the session of a computer at `address` may be at `branch`. The computer the
    /// server runs on may always: behind a proxy or a tunnel every session comes from there,
    /// and it is the way in when a network was typed wrong.
    #[must_use]
    pub fn may_be_at(self, branch: Candidate<'_>, address: Option<IpAddr>) -> bool {
        match (self.only_from_network, branch.1) {
            (false, _) | (_, None) => true,
            (true, Some(network)) => address.is_some_and(|address| {
                address.to_canonical().is_loopback() || network.has(address)
            }),
        }
    }

    /// The branch a session starts at: of `offered`, in order, the one whose network the
    /// computer is on, with the `wanted` one first; without one, `wanted` while the session
    /// may be there, and otherwise the first where it may. `None` when it may be at none.
    ///
    /// Koha: `C4::Auth::checkauth`. With the restriction, a wanted branch without a network
    /// stays, whatever network the computer is on.
    #[must_use]
    pub fn starting(
        self,
        offered: &[Candidate<'_>],
        wanted: Option<i64>,
        address: Option<IpAddr>,
    ) -> Option<i64> {
        let wanted = offered.iter().find(|branch| Some(branch.0) == wanted);
        let ordered = || wanted.into_iter().chain(offered);
        let looks = if self.only_from_network {
            wanted.is_none_or(|branch| branch.1.is_some())
        } else {
            self.by_network
        };
        let found = ordered().find(|branch| {
            looks
                && branch
                    .1
                    .zip(address)
                    .is_some_and(|(network, address)| network.has(address))
        });
        found
            .or_else(|| ordered().find(|branch| self.may_be_at(**branch, address)))
            .map(|branch| branch.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(text: &str) -> WorkNetwork {
        WorkNetwork::parse(text).unwrap().unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_network_is_read_as_people_and_koha_write_it() {
        for (typed, kept) in [
            ("10.0.0.*", "10.0.0.0/24"),
            ("10.0.0", "10.0.0.0/24"),
            ("10.0.", "10.0.0.0/16"),
            ("10.*.*.*", "10.0.0.0/8"),
            ("10.0.0.7", "10.0.0.7"),
            ("10.0.0.7/24, 10.0.0.*", "10.0.0.0/24"),
            ("2001:db8:1::/48 10.1.0.0/20", "2001:db8:1::/48 10.1.0.0/20"),
            ("::ffff:10.0.0.7", "10.0.0.7"),
        ] {
            let read = network(typed);
            assert_eq!(read.to_string(), kept, "{typed}");
            assert_eq!(network(kept), read, "{kept}");
        }
        assert_eq!(WorkNetwork::parse(" , "), Ok(None));
    }

    #[test]
    fn what_is_not_an_address_is_refused() {
        for typed in [
            "10.0.0.256",
            "10.0.0.0.*",
            "10..1",
            "*",
            ".",
            "desk",
            "10.0.0.0/33",
            "10.0.0.0/0",
            "10.0.0.0/x",
            "2001:db8:*",
            "10.0.0.1-9",
        ] {
            assert_eq!(
                WorkNetwork::parse(typed),
                Err(WorkNetworkProblem::NotAnAddress),
                "{typed}"
            );
        }
        let many: Vec<String> = (0..17).map(|last| format!("10.0.0.{last}")).collect();
        assert_eq!(
            WorkNetwork::parse(&many.join(" ")),
            Err(WorkNetworkProblem::TooMany)
        );
    }

    #[test]
    fn a_number_is_compared_whole() {
        let one = network("10.0.0.1");
        assert!(one.has(ip("10.0.0.1")) && one.has(ip("::ffff:10.0.0.1")));
        assert!(!one.has(ip("10.0.0.17")));
        let block = network("10.0.1.*");
        assert!(block.has(ip("10.0.1.200")) && !block.has(ip("10.0.10.2")));
        assert!(!block.has(ip("2001:db8::1")));
        assert!(network("2001:db8::/32").has(ip("2001:db8:9::1")));
    }

    #[test]
    fn a_session_starts_at_the_branch_of_its_computer() {
        let (north, south) = (network("10.1.0.0/16"), network("10.2.0.0/16"));
        let offered = [(1, None), (2, Some(&north)), (3, Some(&south))];
        let rules = |by_network, only_from_network| StartingRules {
            by_network,
            only_from_network,
        };
        let from = |text| Some(ip(text));
        // Koha's default: the network decides over the branch chosen last.
        let usual = rules(true, false);
        assert_eq!(usual.starting(&offered, Some(3), from("10.1.0.9")), Some(2));
        assert_eq!(usual.starting(&offered, Some(3), from("10.9.0.9")), Some(3));
        assert_eq!(usual.starting(&offered, None, from("10.9.0.9")), Some(1));
        assert_eq!(usual.starting(&offered, Some(9), None), Some(1));
        // Off: only what the account chose.
        let off = rules(false, false);
        assert_eq!(off.starting(&offered, Some(3), from("10.1.0.9")), Some(3));
        // The restriction moves a session away from a branch it may not be at, and leaves
        // alone one that has no network.
        let strict = rules(true, true);
        assert_eq!(
            strict.starting(&offered, Some(3), from("10.1.0.9")),
            Some(2)
        );
        assert_eq!(
            strict.starting(&offered, Some(1), from("10.1.0.9")),
            Some(1)
        );
        assert_eq!(
            strict.starting(&offered, Some(3), from("10.9.0.9")),
            Some(1)
        );
        assert_eq!(
            strict.starting(&offered[1..], Some(3), from("10.9.0.9")),
            None
        );
        // The computer of the server is always a way in.
        assert_eq!(
            strict.starting(&offered[1..], Some(3), from("127.0.0.1")),
            Some(3)
        );
        assert!(!strict.may_be_at(offered[1], None));
    }

    proptest::proptest! {
        #[test]
        fn a_network_has_its_own_addresses_and_reads_back(address: [u8; 4], bits in 1_u8..=32) {
            let address = IpAddr::from(address);
            let read = network(&format!("{address}/{bits}"));
            proptest::prop_assert!(read.has(address));
            proptest::prop_assert_eq!(network(&read.to_string()), read);
        }

        #[test]
        fn no_text_stops_the_reader(text in "\\PC{0,60}") {
            if let Ok(Some(read)) = WorkNetwork::parse(&text) {
                proptest::prop_assert_eq!(network(&read.to_string()), read);
            }
        }
    }
}
