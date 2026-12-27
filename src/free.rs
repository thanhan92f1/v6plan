//! Free space computation: a parent prefix minus a list of used prefixes.

use crate::Ipv6Prefix;

/// Result of [`free_blocks`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FreeSpace {
    /// The largest possible CIDR blocks that are not used, in address order.
    pub free: Vec<Ipv6Prefix>,
    /// Used prefixes that do not overlap the parent (ignored).
    pub outside: Vec<Ipv6Prefix>,
    /// Pairs of used prefixes that overlap each other.
    pub overlaps: Vec<(Ipv6Prefix, Ipv6Prefix)>,
}

/// Computes the free blocks of `parent` after removing `used`.
///
/// The result is the minimal list of CIDR blocks covering exactly the
/// unused addresses. Used prefixes outside the parent and overlapping used
/// prefixes are reported, not treated as errors.
pub fn free_blocks(parent: Ipv6Prefix, used: &[Ipv6Prefix]) -> FreeSpace {
    let mut inside: Vec<Ipv6Prefix> = Vec::new();
    let mut outside = Vec::new();
    for u in used {
        if parent.contains(u) {
            inside.push(*u);
        } else if u.contains(&parent) {
            // Covers the whole parent: everything is used.
            inside.push(parent);
        } else {
            outside.push(*u);
        }
    }
    inside.sort();
    inside.dedup();
    outside.sort();
    outside.dedup();

    // Sorted by address then length, a prefix can only be overlapped by a
    // later entry it contains; keep a stack of open containers.
    let mut overlaps = Vec::new();
    let mut open: Vec<Ipv6Prefix> = Vec::new();
    for u in &inside {
        while open.last().is_some_and(|o| !o.contains(u)) {
            open.pop();
        }
        if let Some(container) = open.last() {
            overlaps.push((*container, *u));
        }
        open.push(*u);
    }

    let mut free = Vec::new();
    subtract(parent, &inside, &mut free);
    FreeSpace {
        free,
        outside,
        overlaps,
    }
}

fn subtract(block: Ipv6Prefix, used: &[Ipv6Prefix], out: &mut Vec<Ipv6Prefix>) {
    if used.iter().any(|u| u.contains(&block)) {
        return;
    }
    let inner: Vec<Ipv6Prefix> = used.iter().copied().filter(|u| block.contains(u)).collect();
    if inner.is_empty() {
        out.push(block);
        return;
    }
    // Some used prefix lies strictly inside `block`, so `block` is not a /128.
    if let Some((low, high)) = block.halves() {
        subtract(low, &inner, out);
        subtract(high, &inner, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Ipv6Prefix {
        s.parse().unwrap()
    }

    fn strs(v: &[Ipv6Prefix]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn nothing_used() {
        let r = free_blocks(p("2001:db8::/32"), &[]);
        assert_eq!(strs(&r.free), vec!["2001:db8::/32"]);
    }

    #[test]
    fn everything_used() {
        let r = free_blocks(p("2001:db8::/48"), &[p("2001:db8::/32")]);
        assert!(r.free.is_empty());
        assert!(r.outside.is_empty());
        let r = free_blocks(p("2001:db8::/48"), &[p("2001:db8::/48")]);
        assert!(r.free.is_empty());
    }

    #[test]
    fn first_block_used() {
        let r = free_blocks(p("2001:db8::/32"), &[p("2001:db8::/34")]);
        assert_eq!(
            strs(&r.free),
            vec!["2001:db8:4000::/34", "2001:db8:8000::/33"]
        );
    }

    #[test]
    fn scattered_allocations() {
        let used = [
            p("2001:db8:1::/48"),
            p("2001:db8:ff::/48"),
            p("2001:db8:1::/56"),
        ];
        let r = free_blocks(p("2001:db8::/40"), &used);
        assert_eq!(
            strs(&r.free),
            vec![
                "2001:db8::/48",
                "2001:db8:2::/47",
                "2001:db8:4::/46",
                "2001:db8:8::/45",
                "2001:db8:10::/44",
                "2001:db8:20::/43",
                "2001:db8:40::/42",
                "2001:db8:80::/42",
                "2001:db8:c0::/43",
                "2001:db8:e0::/44",
                "2001:db8:f0::/45",
                "2001:db8:f8::/46",
                "2001:db8:fc::/47",
                "2001:db8:fe::/48",
            ]
        );
        assert_eq!(
            r.overlaps,
            vec![(p("2001:db8:1::/48"), p("2001:db8:1::/56"))]
        );
    }

    #[test]
    fn whole_address_space() {
        let r = free_blocks(Ipv6Prefix::ALL, &[p("::/1")]);
        assert_eq!(strs(&r.free), vec!["8000::/1"]);
        let r = free_blocks(Ipv6Prefix::ALL, &[p("::1/128")]);
        assert_eq!(r.free.len(), 128);
        assert_eq!(r.free[0].to_string(), "::/128");
        assert_eq!(r.free[127].to_string(), "8000::/1");
    }
}
