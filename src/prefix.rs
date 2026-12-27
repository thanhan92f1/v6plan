//! IPv6 prefix arithmetic on `u128`.

use std::fmt;
use std::net::Ipv6Addr;
use std::str::FromStr;

/// An IPv6 prefix such as `2001:db8::/32`. Host bits are always zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ipv6Prefix {
    addr: u128,
    len: u8,
}

/// Error returned for malformed prefixes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefixError {
    /// Not of the form `address/length`.
    Syntax(String),
    /// An IPv4 address was given.
    NotIpv6(String),
    /// The length is larger than 128.
    LengthTooLong(String),
    /// Bits after the prefix length are set, e.g. `2001:db8::1/64`.
    HostBitsSet {
        /// The text that was given.
        input: String,
        /// The prefix with host bits cleared, as a suggestion.
        network: Ipv6Prefix,
    },
}

impl fmt::Display for PrefixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PrefixError::Syntax(s) => {
                write!(f, "invalid prefix {s:?}: expected an IPv6 address/length")
            }
            PrefixError::NotIpv6(s) => write!(f, "{s:?} is not an IPv6 prefix"),
            PrefixError::LengthTooLong(s) => {
                write!(f, "invalid prefix {s:?}: length must be 0..=128")
            }
            PrefixError::HostBitsSet { input, network } => write!(
                f,
                "invalid prefix {input:?}: bits after the prefix length are set (did you mean {network}?)"
            ),
        }
    }
}

impl std::error::Error for PrefixError {}

/// Bits that belong to the host part of a prefix of length `len`.
#[inline]
pub(crate) const fn host_mask(len: u8) -> u128 {
    if len >= 128 {
        0
    } else {
        u128::MAX >> len
    }
}

impl Ipv6Prefix {
    /// The whole IPv6 address space, `::/0`.
    pub const ALL: Ipv6Prefix = Ipv6Prefix { addr: 0, len: 0 };

    /// Creates a prefix, rejecting lengths over 128 and set host bits.
    pub fn new(addr: u128, len: u8) -> Result<Self, PrefixError> {
        if len > 128 {
            return Err(PrefixError::LengthTooLong(format!(
                "{}/{len}",
                Ipv6Addr::from(addr)
            )));
        }
        if addr & host_mask(len) != 0 {
            return Err(PrefixError::HostBitsSet {
                input: format!("{}/{len}", Ipv6Addr::from(addr)),
                network: Ipv6Prefix::truncating(addr, len),
            });
        }
        Ok(Ipv6Prefix { addr, len })
    }

    /// Creates a prefix, clearing host bits (`len` is clamped to 128).
    pub fn truncating(addr: u128, len: u8) -> Self {
        let len = len.min(128);
        Ipv6Prefix {
            addr: addr & !host_mask(len),
            len,
        }
    }

    /// Network address as an integer.
    pub fn bits(&self) -> u128 {
        self.addr
    }

    /// Prefix length.
    pub fn len(&self) -> u8 {
        self.len
    }

    /// `true` for `::/0`.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// First address (the network address).
    pub fn first(&self) -> Ipv6Addr {
        Ipv6Addr::from(self.addr)
    }

    /// Last address.
    pub fn last(&self) -> Ipv6Addr {
        Ipv6Addr::from(self.last_bits())
    }

    pub(crate) fn last_bits(&self) -> u128 {
        self.addr | host_mask(self.len)
    }

    /// Number of prefixes of length `len` inside this prefix, or `None` if
    /// `len` is shorter than this prefix or the count is 2^128.
    pub fn count_of(&self, len: u8) -> Option<u128> {
        if len < self.len || len > 128 {
            return None;
        }
        1u128.checked_shl(u32::from(len - self.len))
    }

    /// `true` if `other` is equal to or inside this prefix.
    pub fn contains(&self, other: &Ipv6Prefix) -> bool {
        self.len <= other.len && other.addr & !host_mask(self.len) == self.addr
    }

    /// `true` if the prefixes share at least one address.
    pub fn overlaps(&self, other: &Ipv6Prefix) -> bool {
        self.contains(other) || other.contains(self)
    }

    /// `true` if the length is a multiple of 4 (a nibble boundary).
    pub fn is_nibble_aligned(&self) -> bool {
        self.len % 4 == 0
    }

    /// The `index`-th sub-prefix of length `len` (0-based), if it exists.
    pub fn subprefix(&self, len: u8, index: u128) -> Option<Ipv6Prefix> {
        let count = self.count_of(len);
        if len < self.len || len > 128 || count.is_some_and(|c| index >= c) {
            return None;
        }
        // `count == None` means 2^128 sub-prefixes (::/0 split into /128s):
        // every u128 index is valid.
        let shift = 128 - u32::from(len);
        let offset = if shift >= 128 { 0 } else { index << shift };
        Some(Ipv6Prefix {
            addr: self.addr | offset,
            len,
        })
    }

    /// Splits into the two halves of length `len + 1`.
    /// Returns `None` for a `/128`.
    pub fn halves(&self) -> Option<(Ipv6Prefix, Ipv6Prefix)> {
        if self.len >= 128 {
            return None;
        }
        let len = self.len + 1;
        let high = Ipv6Prefix {
            addr: self.addr | (1u128 << (128 - u32::from(len))),
            len,
        };
        Some((
            Ipv6Prefix {
                addr: self.addr,
                len,
            },
            high,
        ))
    }

    /// Index of this prefix among the sub-prefixes of the same length of
    /// `parent`. `None` if `parent` does not contain it.
    pub fn index_in(&self, parent: &Ipv6Prefix) -> Option<u128> {
        if !parent.contains(self) {
            return None;
        }
        let shift = 128 - u32::from(self.len);
        let offset = self.addr - parent.addr;
        Some(if shift >= 128 { 0 } else { offset >> shift })
    }

    /// The reverse-DNS zone names (`ip6.arpa`) that exactly cover this
    /// prefix. A nibble-aligned prefix needs one zone; otherwise the prefix
    /// is expanded to the next nibble boundary, which gives 2, 4 or 8 zones.
    pub fn reverse_zones(&self) -> Vec<String> {
        let nibble_len = self.len.div_ceil(4) * 4;
        let count = self.count_of(nibble_len).unwrap_or(1);
        (0..count)
            .filter_map(|i| self.subprefix(nibble_len, i))
            .map(|p| p.reverse_zone_name())
            .collect()
    }

    /// The `ip6.arpa` name of a nibble-aligned prefix (the length is rounded
    /// down to a nibble boundary).
    fn reverse_zone_name(&self) -> String {
        let nibbles = usize::from(self.len / 4);
        let mut labels: Vec<String> = (0..nibbles)
            .map(|i| format!("{:x}", (self.addr >> (124 - 4 * i)) & 0xf))
            .collect();
        labels.reverse();
        labels.push("ip6.arpa.".to_string());
        labels.join(".")
    }
}

impl fmt::Display for Ipv6Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", Ipv6Addr::from(self.addr), self.len)
    }
}

impl FromStr for Ipv6Prefix {
    type Err = PrefixError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let text = s.trim();
        let (addr, len) = text
            .split_once('/')
            .ok_or_else(|| PrefixError::Syntax(s.to_string()))?;
        let len = len.strip_prefix('/').unwrap_or(len);
        if len.is_empty() || len.len() > 3 || !len.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PrefixError::Syntax(s.to_string()));
        }
        let addr: Ipv6Addr = match addr.parse() {
            Ok(a) => a,
            Err(_) if addr.parse::<std::net::Ipv4Addr>().is_ok() => {
                return Err(PrefixError::NotIpv6(s.to_string()));
            }
            Err(_) => return Err(PrefixError::Syntax(s.to_string())),
        };
        let len: u16 = len
            .parse()
            .map_err(|_| PrefixError::Syntax(s.to_string()))?;
        let len = u8::try_from(len)
            .ok()
            .filter(|l| *l <= 128)
            .ok_or_else(|| PrefixError::LengthTooLong(s.to_string()))?;
        Ipv6Prefix::new(u128::from(addr), len)
    }
}

impl serde::Serialize for Ipv6Prefix {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Ipv6Prefix {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Parses a prefix length written as `48` or `/48`.
pub fn parse_length(s: &str) -> Result<u8, String> {
    let t = s.trim();
    let t = t.strip_prefix('/').unwrap_or(t);
    t.parse::<u8>()
        .ok()
        .filter(|l| *l <= 128 && !t.starts_with('+'))
        .ok_or_else(|| format!("invalid prefix length {s:?}: expected 0..=128, e.g. /48"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Ipv6Prefix {
        s.parse().unwrap()
    }

    #[test]
    fn parse_and_display() {
        assert_eq!(p("2001:db8::/32").to_string(), "2001:db8::/32");
        assert_eq!(p("2001:DB8:0:0::/48").to_string(), "2001:db8::/48");
        assert_eq!(p("::/0"), Ipv6Prefix::ALL);
        assert_eq!(p("::1/128").len(), 128);
        assert!(p("::/0").is_empty());
    }

    #[test]
    fn parse_errors() {
        assert!(matches!(
            "192.0.2.0/24".parse::<Ipv6Prefix>(),
            Err(PrefixError::NotIpv6(_))
        ));
        assert!(matches!(
            "2001:db8::/129".parse::<Ipv6Prefix>(),
            Err(PrefixError::LengthTooLong(_))
        ));
        assert!(matches!(
            "2001:db8::/999".parse::<Ipv6Prefix>(),
            Err(PrefixError::LengthTooLong(_))
        ));
        match "2001:db8::1/64".parse::<Ipv6Prefix>() {
            Err(PrefixError::HostBitsSet { network, .. }) => {
                assert_eq!(network, p("2001:db8::/64"))
            }
            other => panic!("unexpected {other:?}"),
        }
        for bad in [
            "2001:db8::",
            "2001:db8::/",
            "2001:db8::/+4",
            "x/32",
            "/32",
            "2001:db8::/1000",
        ] {
            assert!(bad.parse::<Ipv6Prefix>().is_err(), "{bad}");
        }
    }

    #[test]
    fn edges_zero_and_128() {
        let all = Ipv6Prefix::ALL;
        assert_eq!(all.first(), Ipv6Addr::UNSPECIFIED);
        assert_eq!(all.last(), Ipv6Addr::from(u128::MAX));
        assert_eq!(all.count_of(0), Some(1));
        assert_eq!(all.count_of(64), Some(1u128 << 64));
        assert_eq!(all.count_of(127), Some(1u128 << 127));
        assert_eq!(all.count_of(128), None);
        assert!(all.contains(&p("2001:db8::/32")));

        let host = p("2001:db8::1/128");
        assert_eq!(host.first(), host.last());
        assert_eq!(host.count_of(128), Some(1));
        assert_eq!(host.count_of(64), None);
        assert_eq!(host.halves(), None);
        assert_eq!(host.subprefix(128, 0), Some(host));
        assert_eq!(host.subprefix(128, 1), None);
        assert_eq!(host.reverse_zones().len(), 1);

        let last = all.subprefix(128, u128::MAX).unwrap();
        assert_eq!(
            last.to_string(),
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128"
        );
        assert_eq!(all.subprefix(1, 1).unwrap().to_string(), "8000::/1");
        assert_eq!(all.reverse_zones(), vec!["ip6.arpa.".to_string()]);
    }

    #[test]
    fn containment_and_subprefixes() {
        let parent = p("2001:db8::/32");
        assert!(parent.contains(&p("2001:db8:ffff::/48")));
        assert!(!parent.contains(&p("2001:db9::/48")));
        assert!(!p("2001:db8::/48").contains(&parent));
        assert!(parent.overlaps(&p("2001:db8::/48")));
        assert!(p("2001:db8::/48").overlaps(&parent));
        assert!(!p("2001:db8::/48").overlaps(&p("2001:db8:1::/48")));

        assert_eq!(parent.subprefix(48, 0), Some(p("2001:db8::/48")));
        assert_eq!(parent.subprefix(48, 1), Some(p("2001:db8:1::/48")));
        assert_eq!(parent.subprefix(48, 0xffff), Some(p("2001:db8:ffff::/48")));
        assert_eq!(parent.subprefix(48, 0x10000), None);
        assert_eq!(parent.subprefix(16, 0), None);
        assert_eq!(p("2001:db8:ffff::/48").index_in(&parent), Some(0xffff));
        assert_eq!(p("2001:db9::/48").index_in(&parent), None);

        let (lo, hi) = parent.halves().unwrap();
        assert_eq!((lo, hi), (p("2001:db8::/33"), p("2001:db8:8000::/33")));
        assert_eq!(
            p("2001:db8::/32").last().to_string(),
            "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff"
        );
    }

    #[test]
    fn reverse_zones() {
        assert_eq!(
            p("2001:db8::/32").reverse_zones(),
            vec!["8.b.d.0.1.0.0.2.ip6.arpa."]
        );
        assert_eq!(
            p("2001:db8:abcd::/48").reverse_zones(),
            vec!["d.c.b.a.8.b.d.0.1.0.0.2.ip6.arpa."]
        );
        // /31 needs two /32 zones, /30 four, /29 eight.
        assert_eq!(
            p("2001:db8::/31").reverse_zones(),
            vec!["8.b.d.0.1.0.0.2.ip6.arpa.", "9.b.d.0.1.0.0.2.ip6.arpa."]
        );
        assert_eq!(p("2001:db8::/30").reverse_zones().len(), 4);
        assert_eq!(p("2001:db8::/29").reverse_zones().len(), 8);
        assert_eq!(
            p("2001:db8::/29").reverse_zones()[7],
            "f.b.d.0.1.0.0.2.ip6.arpa."
        );
        assert!(p("2001:db8::/32").is_nibble_aligned());
        assert!(!p("2001:db8::/31").is_nibble_aligned());
    }

    #[test]
    fn lengths() {
        assert_eq!(parse_length("/48"), Ok(48));
        assert_eq!(parse_length("64"), Ok(64));
        assert_eq!(parse_length("/0"), Ok(0));
        assert!(parse_length("/129").is_err());
        assert!(parse_length("+4").is_err());
        assert!(parse_length("abc").is_err());
    }
}
