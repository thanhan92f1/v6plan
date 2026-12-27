//! IPv6 addressing plans: nibble-aligned hierarchical allocation, prefix
//! information and free-space computation, all on `u128` arithmetic.
//!
//! ```
//! use v6plan::{build, parse_plan};
//!
//! let spec = parse_plan(
//!     "prefix: 2001:db8::/32\nlevels:\n  - {name: region, count: 4}\n  - {name: site, count: 2}\n",
//!     false,
//! )?;
//! let plan = build(&spec)?;
//! assert_eq!(plan.levels[0].length, 36); // 4 regions -> 2 bits -> one nibble
//! assert_eq!(plan.allocations[0].prefix.to_string(), "2001:db8::/36");
//! assert_eq!(plan.allocations[1].prefix.to_string(), "2001:db8::/64");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod free;
mod plan;
mod prefix;

pub use free::{free_blocks, FreeSpace};
pub use plan::{
    build, parse_plan, Align, Allocation, Diagnostic, Growth, LevelPlan, LevelSpec, Plan,
    PlanError, PlanSpec, Severity, MAX_ALLOCATIONS,
};
pub use prefix::{parse_length, Ipv6Prefix, PrefixError};
