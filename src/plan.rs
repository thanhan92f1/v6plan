//! Hierarchical addressing plans.
//!
//! A plan describes a parent prefix and a list of levels (for example
//! region -> site -> vlan). Each level has a block count, an optional growth
//! reserve and an optional fixed prefix length. [`build`] derives the prefix
//! length of every level, checks capacity, and allocates blocks
//! deterministically: always the lowest free block, skipping reserved ranges.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Ipv6Prefix;

/// Maximum number of allocations a plan may produce.
pub const MAX_ALLOCATIONS: u64 = 1_000_000;

/// Boundary alignment for derived prefix lengths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// Round every derived level to a multiple of 4 bits (RIPE-690 advice;
    /// each block is then one `ip6.arpa` zone and readable in hex).
    #[default]
    Nibble,
    /// Use the smallest number of bits.
    Bit,
}

/// Growth reserve of a level: extra blocks kept free in every parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Growth {
    /// No reserve.
    #[default]
    None,
    /// A fixed number of extra blocks.
    Extra(u64),
    /// A percentage of `count`, rounded up.
    Percent(u32),
}

impl Growth {
    /// Number of reserve blocks for `count` allocated blocks.
    pub fn reserve(self, count: u64) -> u64 {
        match self {
            Growth::None => 0,
            Growth::Extra(n) => n,
            Growth::Percent(p) => {
                let scaled = u128::from(count) * u128::from(p);
                u64::try_from(scaled.div_ceil(100)).unwrap_or(u64::MAX)
            }
        }
    }
}

impl<'de> Deserialize<'de> for Growth {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Num(u64),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Num(n) => Ok(Growth::Extra(n)),
            Raw::Text(t) => {
                let t = t.trim();
                let parsed = match t.strip_suffix('%') {
                    Some(pct) => pct.trim().parse::<u32>().map(Growth::Percent),
                    None => t.parse::<u64>().map(Growth::Extra),
                };
                parsed.map_err(|_| {
                    serde::de::Error::custom(format!(
                        "invalid growth {t:?}: use a number of blocks (4) or a percentage (\"50%\")"
                    ))
                })
            }
        }
    }
}

/// One level of the hierarchy as written in the plan file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelSpec {
    /// Level name, e.g. `region`.
    pub name: String,
    /// Blocks to allocate in every parent block.
    pub count: u64,
    /// Extra blocks to keep free in every parent block.
    #[serde(default)]
    pub growth: Growth,
    /// Fixed prefix length for this level (otherwise derived; the last level
    /// defaults to /64).
    #[serde(default)]
    pub length: Option<u8>,
    /// Names for the first blocks; the rest are called `<name>-<n>`.
    #[serde(default)]
    pub names: Vec<String>,
}

/// A plan file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSpec {
    /// The prefix to divide, e.g. `2001:db8::/32`.
    pub prefix: Ipv6Prefix,
    /// Optional plan name, shown in output.
    #[serde(default)]
    pub name: Option<String>,
    /// Alignment of derived lengths (default `nibble`).
    #[serde(default)]
    pub align: Align,
    /// Ranges that must not be allocated (infrastructure, loopbacks, ...).
    #[serde(default)]
    pub reserved: Vec<Ipv6Prefix>,
    /// The hierarchy, top level first.
    pub levels: Vec<LevelSpec>,
}

/// Diagnostic severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The plan works but deviates from best practice.
    Warning,
    /// The plan cannot be allocated.
    Error,
}

/// A validation message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Severity.
    pub severity: Severity,
    /// Stable code: `exhausted`, `non-nibble`, `longer-than-64`,
    /// `reserved-outside`, `reserved-overlap`, `names`, `count`, `length`,
    /// `too-large`.
    pub code: &'static str,
    /// Explanation.
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        write!(f, "{sev}[{}]: {}", self.code, self.message)
    }
}

/// The derived layout of one level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LevelPlan {
    /// Level name.
    pub name: String,
    /// Prefix length of every block of this level.
    pub length: u8,
    /// Blocks allocated per parent block.
    pub count: u64,
    /// Reserve blocks kept free per parent block.
    pub reserve: u64,
    /// Blocks of this length that fit in one parent block (`None` = 2^128).
    /// Serialized as a number when it fits in 64 bits, otherwise as a
    /// decimal string.
    #[serde(serialize_with = "serialize_capacity")]
    pub capacity: Option<u128>,
}

fn serialize_capacity<S: serde::Serializer>(c: &Option<u128>, s: S) -> Result<S::Ok, S::Error> {
    match c.map(u64::try_from) {
        Some(Ok(small)) => s.serialize_u64(small),
        Some(Err(_)) => s.collect_str(&c.unwrap_or_default()),
        None => s.serialize_str("340282366920938463463374607431768211456"),
    }
}

/// One allocated block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Allocation {
    /// Slash-separated path of names, e.g. `north/site-2/vlan-7`.
    pub path: String,
    /// Level index (0 = top level).
    pub depth: usize,
    /// Level name.
    pub level: String,
    /// The block.
    pub prefix: Ipv6Prefix,
}

/// A successfully built plan.
#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    /// Plan name, if given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The parent prefix.
    pub prefix: Ipv6Prefix,
    /// Derived levels.
    pub levels: Vec<LevelPlan>,
    /// All allocations in depth-first order (each block followed by its
    /// children).
    pub allocations: Vec<Allocation>,
    /// Warnings (a built plan never has errors).
    pub diagnostics: Vec<Diagnostic>,
}

/// A plan that could not be built.
#[derive(Clone, Debug)]
pub struct PlanError {
    /// All diagnostics, errors and warnings.
    pub diagnostics: Vec<Diagnostic>,
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let errors: Vec<String> = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(ToString::to_string)
            .collect();
        f.write_str(&errors.join("\n"))
    }
}

impl std::error::Error for PlanError {}

/// Smallest `b` with `2^b >= n` (0 for n <= 1).
fn bits_for(n: u128) -> u32 {
    if n <= 1 {
        0
    } else {
        128 - (n - 1).leading_zeros()
    }
}

struct Diags(Vec<Diagnostic>);

impl Diags {
    fn error(&mut self, code: &'static str, message: String) {
        self.0.push(Diagnostic {
            severity: Severity::Error,
            code,
            message,
        });
    }

    fn warn(&mut self, code: &'static str, message: String) {
        self.0.push(Diagnostic {
            severity: Severity::Warning,
            code,
            message,
        });
    }

    fn has_errors(&self) -> bool {
        self.0.iter().any(|d| d.severity == Severity::Error)
    }
}

/// Derives level lengths, validates the plan and allocates every block.
pub fn build(spec: &PlanSpec) -> Result<Plan, PlanError> {
    let mut diags = Diags(Vec::new());
    let parent = spec.prefix;

    if spec.levels.is_empty() {
        diags.error("count", "the plan has no levels".to_string());
    }

    // Reserved ranges.
    let mut reserved: Vec<Ipv6Prefix> = Vec::new();
    for r in &spec.reserved {
        if parent.contains(r) {
            reserved.push(*r);
        } else if r.contains(&parent) {
            diags.error(
                "reserved-outside",
                format!("reserved range {r} covers the whole plan prefix {parent}"),
            );
        } else {
            diags.warn(
                "reserved-outside",
                format!("reserved range {r} is outside {parent} and is ignored"),
            );
        }
    }
    reserved.sort();
    reserved.dedup();
    for (i, a) in reserved.iter().enumerate() {
        for b in &reserved[i + 1..] {
            if a.overlaps(b) {
                diags.warn(
                    "reserved-overlap",
                    format!("reserved ranges {a} and {b} overlap"),
                );
            }
        }
    }

    // Level lengths.
    let mut levels: Vec<LevelPlan> = Vec::new();
    let mut prev = parent.len();
    for (i, level) in spec.levels.iter().enumerate() {
        let last = i + 1 == spec.levels.len();
        let name = &level.name;
        if level.count == 0 {
            diags.error("count", format!("level {name:?}: count must be at least 1"));
            break;
        }
        let names: HashSet<&str> = level.names.iter().map(String::as_str).collect();
        if names.len() != level.names.len() {
            diags.error("names", format!("level {name:?}: names must be unique"));
        }
        if level.names.len() as u64 > level.count {
            diags.error(
                "names",
                format!(
                    "level {name:?}: {} names given but count is {}",
                    level.names.len(),
                    level.count
                ),
            );
        }
        let reserve = level.growth.reserve(level.count);
        let needed = u128::from(level.count) + u128::from(reserve);
        let min_bits = bits_for(needed);

        let length: u32 = match level.length {
            Some(l) => {
                let l = u32::from(l);
                if l <= u32::from(prev) || l > 128 {
                    diags.error(
                        "length",
                        format!(
                            "level {name:?}: length /{l} must be longer than /{prev} and at most /128"
                        ),
                    );
                    break;
                }
                if spec.align == Align::Nibble && l % 4 != 0 {
                    diags.warn(
                        "non-nibble",
                        format!(
                            "level {name:?}: /{l} is not on a nibble boundary; reverse DNS \
                             needs {} zones per block",
                            1u32 << (4 - l % 4)
                        ),
                    );
                }
                l
            }
            None if last => {
                let min = u32::from(prev) + min_bits;
                if min > 64 {
                    diags.error(
                        "exhausted",
                        format!(
                            "level {name:?}: {needed} blocks do not fit as /64s below /{prev}; \
                             set an explicit length"
                        ),
                    );
                    break;
                }
                64
            }
            None => {
                let bits = match spec.align {
                    Align::Nibble => min_bits.div_ceil(4) * 4,
                    Align::Bit => min_bits,
                };
                u32::from(prev) + bits
            }
        };
        if length > 128 {
            diags.error(
                "exhausted",
                format!(
                    "level {name:?}: {needed} blocks need {min_bits} bits, but only {} are left below /{prev}",
                    128 - u32::from(prev)
                ),
            );
            break;
        }
        let capacity = 1u128.checked_shl(length - u32::from(prev));
        if capacity.is_some_and(|c| c < needed) {
            diags.error(
                "exhausted",
                format!(
                    "level {name:?}: needs {needed} blocks ({} + {reserve} growth) per /{prev}, \
                     but only {} /{length} blocks fit",
                    level.count,
                    capacity.unwrap_or_default()
                ),
            );
        }
        if length > 64 && !(last && length >= 127) {
            diags.warn(
                "longer-than-64",
                format!(
                    "level {name:?}: /{length} is longer than /64; SLAAC and many other \
                     features need /64 subnets (RFC 7421)"
                ),
            );
        }
        levels.push(LevelPlan {
            name: name.clone(),
            length: length as u8,
            count: level.count,
            reserve,
            capacity,
        });
        prev = length as u8;
    }

    let rows: u64 = {
        let mut product = 1u64;
        let mut sum = 0u64;
        for l in &levels {
            product = product.saturating_mul(l.count);
            sum = sum.saturating_add(product);
        }
        sum
    };
    if rows > MAX_ALLOCATIONS {
        diags.error(
            "too-large",
            format!("the plan would list {rows} blocks; the maximum is {MAX_ALLOCATIONS}"),
        );
    }

    if diags.has_errors() {
        return Err(PlanError {
            diagnostics: diags.0,
        });
    }

    let mut allocations = Vec::new();
    allocate(
        spec,
        &levels,
        &reserved,
        parent,
        0,
        "",
        &mut allocations,
        &mut diags,
    );
    if diags.has_errors() {
        return Err(PlanError {
            diagnostics: diags.0,
        });
    }
    Ok(Plan {
        name: spec.name.clone(),
        prefix: parent,
        levels,
        allocations,
        diagnostics: diags.0,
    })
}

/// Allocates the children of `block` at `depth` and recurses.
#[allow(clippy::too_many_arguments)]
fn allocate(
    spec: &PlanSpec,
    levels: &[LevelPlan],
    reserved: &[Ipv6Prefix],
    block: Ipv6Prefix,
    depth: usize,
    path: &str,
    out: &mut Vec<Allocation>,
    diags: &mut Diags,
) {
    let Some(level) = levels.get(depth) else {
        return;
    };
    let names = &spec.levels[depth].names;
    let needed = u128::from(level.count) + u128::from(level.reserve);
    let mut found: Vec<Ipv6Prefix> = Vec::new();
    let mut index: u128 = 0;
    let mut available: u128 = 0;
    while available < needed {
        let Some(candidate) = block.subprefix(level.length, index) else {
            break;
        };
        match reserved.iter().find(|r| r.overlaps(&candidate)) {
            Some(r) if r.len() < candidate.len() => {
                // The reserved range spans several candidates: jump past it.
                let next = r.last_bits().checked_add(1);
                // `r` contains `candidate`, so the jump target is aligned and
                // strictly after it.
                match next.and_then(|n| Ipv6Prefix::truncating(n, level.length).index_in(&block)) {
                    Some(i) => index = i,
                    None => break,
                }
                continue;
            }
            Some(_) => {}
            None => {
                available += 1;
                if (found.len() as u64) < level.count {
                    found.push(candidate);
                }
            }
        }
        index = match index.checked_add(1) {
            Some(i) => i,
            None => break,
        };
    }
    if available < needed {
        diags.error(
            "exhausted",
            format!(
                "level {:?} in {block}: only {available} of {needed} /{} blocks are free \
                 after excluding reserved ranges",
                level.name, level.length
            ),
        );
        return;
    }
    for (k, prefix) in found.into_iter().enumerate() {
        let own = names
            .get(k)
            .cloned()
            .unwrap_or_else(|| format!("{}-{}", level.name, k + 1));
        let full = if path.is_empty() {
            own
        } else {
            format!("{path}/{own}")
        };
        out.push(Allocation {
            path: full.clone(),
            depth,
            level: level.name.clone(),
            prefix,
        });
        allocate(spec, levels, reserved, prefix, depth + 1, &full, out, diags);
        if diags.has_errors() {
            return;
        }
    }
}

/// Parses a plan from YAML (which also accepts JSON) or TOML text.
pub fn parse_plan(text: &str, toml: bool) -> Result<PlanSpec, String> {
    if toml {
        toml::from_str(text).map_err(|e| format!("invalid TOML plan: {e}"))
    } else {
        serde_saphyr::from_str(text).map_err(|e| format!("invalid YAML plan: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Ipv6Prefix {
        s.parse().unwrap()
    }

    fn level(name: &str, count: u64) -> LevelSpec {
        LevelSpec {
            name: name.to_string(),
            count,
            growth: Growth::None,
            length: None,
            names: Vec::new(),
        }
    }

    fn spec(prefix: &str, levels: Vec<LevelSpec>) -> PlanSpec {
        PlanSpec {
            prefix: p(prefix),
            name: None,
            align: Align::Nibble,
            reserved: Vec::new(),
            levels,
        }
    }

    fn lengths(plan: &Plan) -> Vec<u8> {
        plan.levels.iter().map(|l| l.length).collect()
    }

    #[test]
    fn growth_reserve() {
        assert_eq!(Growth::None.reserve(10), 0);
        assert_eq!(Growth::Extra(3).reserve(10), 3);
        assert_eq!(Growth::Percent(50).reserve(3), 2);
        assert_eq!(Growth::Percent(100).reserve(4), 4);
        assert_eq!(Growth::Percent(0).reserve(4), 0);
        assert_eq!(bits_for(1), 0);
        assert_eq!(bits_for(2), 1);
        assert_eq!(bits_for(5), 3);
        assert_eq!(bits_for(16), 4);
        assert_eq!(bits_for(17), 5);
    }

    #[test]
    fn derives_nibble_aligned_lengths() {
        let mut region = level("region", 4);
        region.growth = Growth::Percent(100);
        let plan = build(&spec(
            "2001:db8::/32",
            vec![region, level("site", 20), level("vlan", 10)],
        ))
        .unwrap();
        // 8 regions -> 3 bits -> 4; 20 sites -> 5 bits -> 8; vlans /64.
        assert_eq!(lengths(&plan), vec![36, 44, 64]);
        assert_eq!(plan.allocations.len(), 4 + 4 * 20 + 4 * 20 * 10);
        assert!(plan.diagnostics.is_empty());
        assert_eq!(plan.allocations[0].prefix, p("2001:db8::/36"));
        assert_eq!(plan.allocations[0].path, "region-1");
        assert_eq!(plan.allocations[1].prefix, p("2001:db8::/44"));
        assert_eq!(plan.allocations[1].path, "region-1/site-1");
        assert_eq!(plan.allocations[2].prefix, p("2001:db8::/64"));
        assert_eq!(plan.allocations[3].prefix, p("2001:db8:0:1::/64"));
        assert_eq!(plan.allocations[2].path, "region-1/site-1/vlan-1");
    }

    #[test]
    fn bit_alignment_uses_fewer_bits() {
        let mut s = spec("2001:db8::/32", vec![level("region", 5), level("site", 3)]);
        s.align = Align::Bit;
        let plan = build(&s).unwrap();
        assert_eq!(lengths(&plan), vec![35, 64]);
        assert_eq!(plan.allocations[0].prefix, p("2001:db8::/35"));
        assert_eq!(plan.allocations[4].prefix, p("2001:db8:2000::/35"));
    }

    #[test]
    fn explicit_lengths_and_names() {
        let mut site = level("site", 3);
        site.length = Some(48);
        site.names = vec!["hq".into(), "lab".into()];
        let mut vlan = level("vlan", 2);
        vlan.length = Some(64);
        let plan = build(&spec("2001:db8::/40", vec![site, vlan])).unwrap();
        let paths: Vec<&str> = plan.allocations.iter().map(|a| a.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "hq",
                "hq/vlan-1",
                "hq/vlan-2",
                "lab",
                "lab/vlan-1",
                "lab/vlan-2",
                "site-3",
                "site-3/vlan-1",
                "site-3/vlan-2",
            ]
        );
        assert_eq!(plan.allocations[3].prefix, p("2001:db8:1::/48"));
        assert_eq!(plan.allocations[8].prefix, p("2001:db8:2:1::/64"));
    }

    #[test]
    fn reserved_ranges_are_skipped() {
        let mut s = spec("2001:db8::/32", vec![level("pop", 3), level("lan", 1)]);
        // pops are /36 (3 -> 2 bits -> 4); reserve the second /36 and a
        // /40 inside the third.
        s.reserved = vec![p("2001:db8:1000::/36"), p("2001:db8:2000::/40")];
        let plan = build(&s).unwrap();
        let pops: Vec<String> = plan
            .allocations
            .iter()
            .filter(|a| a.depth == 0)
            .map(|a| a.prefix.to_string())
            .collect();
        assert_eq!(
            pops,
            vec!["2001:db8::/36", "2001:db8:3000::/36", "2001:db8:4000::/36"]
        );

        // A reserved range larger than the blocks is skipped in one jump.
        let mut s = spec("2001:db8::/32", vec![level("site", 2)]);
        s.levels[0].length = Some(48);
        s.reserved = vec![p("2001:db8::/33")];
        let plan = build(&s).unwrap();
        assert_eq!(plan.allocations[0].prefix, p("2001:db8:8000::/48"));
        assert_eq!(plan.allocations[1].prefix, p("2001:db8:8001::/48"));
    }

    #[test]
    fn exhaustion_is_an_error() {
        // 17 blocks need 5 bits -> 8 with nibble alignment: /40, fine.
        assert!(build(&spec("2001:db8::/32", vec![level("a", 17)])).is_ok());
        // A /60 cannot hold 17 /64s.
        let err = build(&spec("2001:db8::/60", vec![level("vlan", 17)])).unwrap_err();
        assert!(
            err.diagnostics.iter().any(|d| d.code == "exhausted"),
            "{err}"
        );
        // Explicit length too small for the count.
        let mut l = level("site", 300);
        l.length = Some(40);
        let err = build(&spec("2001:db8::/32", vec![l])).unwrap_err();
        assert!(err.to_string().contains("only 256 /40 blocks fit"), "{err}");
        // Reserved ranges eat the capacity.
        let mut s = spec("2001:db8::/32", vec![level("half", 2)]);
        s.align = Align::Bit;
        s.levels[0].length = Some(33);
        s.reserved = vec![p("2001:db8::/34")];
        let err = build(&s).unwrap_err();
        assert!(err.to_string().contains("only 1 of 2"), "{err}");
    }

    #[test]
    fn warnings() {
        let mut l = level("site", 2);
        l.length = Some(47);
        let mut p2p = level("link", 2);
        p2p.length = Some(127);
        let plan = build(&spec("2001:db8::/32", vec![l, p2p])).unwrap();
        let codes: Vec<&str> = plan.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["non-nibble", "non-nibble"]);

        let mut l = level("tiny", 2);
        l.length = Some(96);
        let plan = build(&spec("2001:db8::/32", vec![l, level("x", 1)]));
        // The last level defaults to /64, which is not longer than /96.
        assert!(plan.is_err());

        let mut l = level("tiny", 2);
        l.length = Some(96);
        let mut leaf = level("host", 2);
        leaf.length = Some(120);
        let plan = build(&spec("2001:db8::/32", vec![l, leaf])).unwrap();
        let codes: Vec<&str> = plan.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["longer-than-64", "longer-than-64"]);
    }

    #[test]
    fn invalid_specs() {
        assert!(build(&spec("2001:db8::/32", vec![])).is_err());
        assert!(build(&spec("2001:db8::/32", vec![level("a", 0)])).is_err());
        let mut l = level("a", 1);
        l.names = vec!["x".into(), "y".into()];
        assert!(build(&spec("2001:db8::/32", vec![l])).is_err());
        let mut l = level("a", 2);
        l.names = vec!["x".into(), "x".into()];
        assert!(build(&spec("2001:db8::/32", vec![l])).is_err());
        let mut l = level("a", 2);
        l.length = Some(32);
        assert!(build(&spec("2001:db8::/32", vec![l])).is_err());
        let mut s = spec("2001:db8::/32", vec![level("a", 1)]);
        s.reserved = vec![p("2001::/16")];
        assert!(build(&s).is_err());
        // Too many rows.
        let s = spec(
            "2001:db8::/32",
            vec![level("a", 1000), level("b", 1000), level("c", 2)],
        );
        let err = build(&s).unwrap_err();
        assert!(err.diagnostics.iter().any(|d| d.code == "too-large"));
    }

    #[test]
    fn edge_parents() {
        // The whole address space.
        let plan = build(&spec("::/0", vec![level("rir", 5), level("lir", 2)])).unwrap();
        assert_eq!(lengths(&plan), vec![4, 64]);
        assert_eq!(plan.allocations[0].prefix, p("::/4"));
        // A /64 parent with /128 hosts.
        let mut host = level("host", 3);
        host.length = Some(128);
        let plan = build(&spec("2001:db8::/64", vec![host])).unwrap();
        assert_eq!(plan.allocations[2].prefix, p("2001:db8::2/128"));
        // A /128 parent cannot be divided.
        let mut host = level("host", 1);
        host.length = Some(128);
        assert!(build(&spec("2001:db8::1/128", vec![host])).is_err());
    }

    #[test]
    fn deterministic() {
        let mut region = level("region", 3);
        region.growth = Growth::Extra(1);
        let s = spec("2001:db8::/32", vec![region, level("site", 7)]);
        let a = build(&s).unwrap();
        let b = build(&s).unwrap();
        assert_eq!(a.allocations, b.allocations);
    }

    #[test]
    fn parses_yaml_and_toml() {
        let yaml = r#"
prefix: 2001:db8::/32
name: example
reserved: ["2001:db8:ff00::/40"]
levels:
  - name: region
    count: 4
    growth: 100%
    names: [north, south]
  - name: site
    count: 3
    growth: 2
    length: 48
"#;
        let s = parse_plan(yaml, false).unwrap();
        assert_eq!(s.prefix, p("2001:db8::/32"));
        assert_eq!(s.levels[0].growth, Growth::Percent(100));
        assert_eq!(s.levels[1].growth, Growth::Extra(2));
        assert_eq!(s.levels[1].length, Some(48));
        assert_eq!(s.align, Align::Nibble);

        let toml_text = r#"
prefix = "2001:db8:1234::/48"
align = "bit"

[[levels]]
name = "vlan"
count = 10
growth = "25%"
"#;
        let s = parse_plan(toml_text, true).unwrap();
        assert_eq!(s.align, Align::Bit);
        assert_eq!(s.levels[0].growth, Growth::Percent(25));

        assert!(parse_plan("prefix: 2001:db8::/32\nlevels: []\nbogus: 1\n", false).is_err());
        assert!(parse_plan("prefix: 192.0.2.0/24\nlevels: []\n", false).is_err());
        assert!(parse_plan(
            "prefix: 2001:db8::/32\nlevels:\n  - {name: a, count: 1, growth: lots}\n",
            false
        )
        .is_err());
    }
}
