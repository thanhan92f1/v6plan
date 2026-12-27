//! Property tests for the prefix arithmetic and the allocator.

use proptest::prelude::*;
use v6plan::{build, free_blocks, Align, Growth, Ipv6Prefix, LevelSpec, PlanSpec};

fn host_mask(len: u8) -> u128 {
    if len >= 128 {
        0
    } else {
        u128::MAX >> len
    }
}

fn prefix(min_len: u8, max_len: u8) -> impl Strategy<Value = Ipv6Prefix> {
    (any::<u128>(), min_len..=max_len).prop_map(|(a, l)| Ipv6Prefix::truncating(a, l))
}

/// A prefix inside `parent`, between 0 and `max_extra` bits longer.
fn inside(parent: Ipv6Prefix, bits: u128, extra: u8) -> Ipv6Prefix {
    let len = parent.len().saturating_add(extra).min(128);
    Ipv6Prefix::truncating(parent.bits() | (bits & host_mask(parent.len())), len)
}

fn size(p: &Ipv6Prefix) -> u128 {
    // Only used for prefixes of length >= 32, so this never overflows.
    1u128 << (128 - u32::from(p.len()))
}

/// Asserts that the prefixes are pairwise disjoint.
fn assert_disjoint(prefixes: &[Ipv6Prefix]) -> Result<(), TestCaseError> {
    let mut sorted = prefixes.to_vec();
    sorted.sort();
    for pair in sorted.windows(2) {
        prop_assert!(
            !pair[0].overlaps(&pair[1]),
            "{} overlaps {}",
            pair[0],
            pair[1]
        );
    }
    Ok(())
}

proptest! {
    #[test]
    fn split_partitions_the_parent(parent in prefix(0, 124), extra in 0u8..=4) {
        let len = parent.len() + extra;
        let count = parent.count_of(len).unwrap();
        let subs: Vec<Ipv6Prefix> = (0..count).map(|i| parent.subprefix(len, i).unwrap()).collect();
        prop_assert_eq!(subs[0].first(), parent.first());
        prop_assert_eq!(subs[subs.len() - 1].last(), parent.last());
        for s in &subs {
            prop_assert!(parent.contains(s));
            prop_assert_eq!(s.len(), len);
        }
        for pair in subs.windows(2) {
            prop_assert_eq!(u128::from(pair[0].last()) + 1, u128::from(pair[1].first()));
        }
        prop_assert!(parent.subprefix(len, count).is_none());
    }

    #[test]
    fn index_round_trips(parent in prefix(0, 120), bits in any::<u128>(), extra in 0u8..=8) {
        let child = inside(parent, bits, extra);
        let index = child.index_in(&parent).unwrap();
        prop_assert_eq!(parent.subprefix(child.len(), index), Some(child));
    }

    #[test]
    fn free_blocks_complement_used(
        parent in prefix(32, 64),
        raw in prop::collection::vec((any::<u128>(), 0u8..=24), 0..8),
    ) {
        let used: Vec<Ipv6Prefix> = raw.iter().map(|(b, e)| inside(parent, *b, *e)).collect();
        let space = free_blocks(parent, &used);
        prop_assert!(space.outside.is_empty());
        for f in &space.free {
            prop_assert!(parent.contains(f));
            for u in &used {
                prop_assert!(!f.overlaps(u), "free {} overlaps used {}", f, u);
            }
        }
        assert_disjoint(&space.free)?;

        // Size of the union of the used prefixes (nested ones count once).
        let mut sorted = used.clone();
        sorted.sort();
        let mut union: Vec<Ipv6Prefix> = Vec::new();
        for u in sorted {
            if !union.last().is_some_and(|last| last.contains(&u)) {
                union.push(u);
            }
        }
        let used_size: u128 = union.iter().map(size).sum();
        let free_size: u128 = space.free.iter().map(size).sum();
        prop_assert_eq!(used_size + free_size, size(&parent));
    }

    #[test]
    fn plans_never_overlap_and_stay_inside(
        parent_len in prop::sample::select(vec![16u8, 24, 29, 32, 40, 48]),
        parent_bits in any::<u128>(),
        bit_align in any::<bool>(),
        levels in prop::collection::vec((1u64..=6, 0u64..=3), 1..=3),
        reserved_raw in prop::collection::vec((any::<u128>(), 1u8..=12), 0..=2),
    ) {
        let parent = Ipv6Prefix::truncating(parent_bits, parent_len);
        let reserved: Vec<Ipv6Prefix> =
            reserved_raw.iter().map(|(b, e)| inside(parent, *b, *e)).collect();
        let spec = PlanSpec {
            prefix: parent,
            name: None,
            align: if bit_align { Align::Bit } else { Align::Nibble },
            reserved: reserved.clone(),
            levels: levels
                .iter()
                .enumerate()
                .map(|(i, (count, extra))| LevelSpec {
                    name: format!("l{i}"),
                    count: *count,
                    growth: Growth::Extra(*extra),
                    length: None,
                    names: Vec::new(),
                })
                .collect(),
        };
        let Ok(plan) = build(&spec) else {
            // Only small parents or heavy reservations may fail.
            return Ok(());
        };
        prop_assert_eq!(&build(&spec).unwrap().allocations, &plan.allocations);

        let mut stack: Vec<Ipv6Prefix> = Vec::new();
        for a in &plan.allocations {
            prop_assert!(parent.contains(&a.prefix));
            prop_assert_eq!(a.prefix.len(), plan.levels[a.depth].length);
            for r in &reserved {
                prop_assert!(!a.prefix.overlaps(r), "{} overlaps reserved {}", a.prefix, r);
            }
            stack.truncate(a.depth);
            if let Some(up) = stack.last() {
                prop_assert!(up.contains(&a.prefix), "{} not inside {}", a.prefix, up);
            }
            stack.push(a.prefix);
        }
        for depth in 0..plan.levels.len() {
            let same: Vec<Ipv6Prefix> = plan
                .allocations
                .iter()
                .filter(|a| a.depth == depth)
                .map(|a| a.prefix)
                .collect();
            assert_disjoint(&same)?;
        }
        let expected: u64 = {
            let mut product = 1u64;
            let mut sum = 0u64;
            for (count, _) in &levels {
                product *= count;
                sum += product;
            }
            sum
        };
        prop_assert_eq!(plan.allocations.len() as u64, expected);
    }
}
