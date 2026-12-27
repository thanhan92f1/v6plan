# v6plan

[![CI](https://github.com/thanhan92f1/v6plan/actions/workflows/ci.yml/badge.svg)](https://github.com/thanhan92f1/v6plan/actions/workflows/ci.yml)

Turn an IPv6 allocation into a nibble-aligned, deterministic addressing plan.

You describe the hierarchy (for example region -> site -> VLAN) with counts
and growth reserves in a small YAML or TOML file; `v6plan` derives the prefix
length of every level, checks that everything fits, and prints the allocation
table as text, CSV, JSON or Markdown. It also answers the everyday questions:
how to split a prefix, what the reverse DNS zones of a prefix are, and which
blocks are still free.

## Why

Every network that receives a /32, /40 or /48 has to write an addressing plan,
and the same questions keep coming up:

* How many bits for regions, sites and VLANs, and how much room to leave for
  growth? The [RIPE NCC addressing-plan guide](https://www.ripe.net/publications/ipv6-info-centre/deployment-planning/create-an-addressing-plan)
  recommends starting from the subnets each site needs and working upwards.
* Should boundaries sit on nibbles? [RIPE-690](https://www.ripe.net/publications/docs/ripe-690/)
  and most operator guides (for example
  [LACNIC's subnetting guide](https://blog.lacnic.net/en/?p=21612)) say yes:
  nibble-aligned prefixes are readable in hex and map one-to-one to
  `ip6.arpa` zones.
* /48 per site ([RFC 6177](https://www.rfc-editor.org/rfc/rfc6177)) and /64 per
  LAN ([RFC 7421](https://www.rfc-editor.org/rfc/rfc7421)) are the usual
  defaults; anything else should be a conscious decision.
* Plans kept in spreadsheets drift and overlap. A plan file in version control
  that always produces the same table, and fails loudly when something does
  not fit, avoids that.

## Install

Download a binary for Linux (x86_64/aarch64, static musl), macOS (x86_64/arm64)
or Windows (x86_64) from the
[releases page](https://github.com/thanhan92f1/v6plan/releases) and verify it
against `SHA256SUMS`. Or build from source with Rust 1.89 or newer:

```sh
cargo install --git https://github.com/thanhan92f1/v6plan
```

## Plan files

```yaml
# examples/isp.yaml
name: Example ISP
prefix: 2001:db8::/32
align: nibble            # default; "bit" uses the minimum number of bits
reserved:
  - 2001:db8::/40        # infrastructure, loopbacks, point-to-point links
levels:
  - name: region
    count: 4
    growth: 100%         # room for 4 more regions
    names: [north, south, east, west]
  - name: pop
    count: 3
    growth: 2            # two extra blocks per region
  - name: customer
    count: 2
    length: 48           # fixed length instead of a derived one
```

The same structure works in TOML (`[[levels]]` tables, see
`examples/enterprise.toml`) and JSON.

| key | meaning |
|---|---|
| `prefix` | the allocation to divide |
| `align` | `nibble` (default) rounds derived lengths up to a multiple of 4 bits, `bit` uses the minimum |
| `reserved` | prefixes that must never be allocated; any block overlapping one, even partially, is skipped |
| `levels[].count` | blocks to allocate in every parent block |
| `levels[].growth` | extra blocks to keep free in every parent: a number (`2`) or a percentage of `count` (`"50%"`, rounded up) |
| `levels[].length` | fixed prefix length for the level; otherwise derived from `count + growth` |
| `levels[].names` | names for the first blocks; the rest are called `<level>-<n>` |

How lengths are derived: a level that needs `count + growth` blocks gets the
smallest number of bits that holds them, rounded up to a nibble when
`align: nibble`. The last level defaults to /64. Unused bits therefore end up
in the last level (sites can hold more VLANs than planned); set `length`
explicitly to place them elsewhere, for example `length: 48` for sites.

Allocation is deterministic: blocks are always taken from the lowest free
address, in the order of the file, and children follow their parent.

## Usage

### Build the table

```console
$ v6plan plan examples/isp.yaml --depth 2
Example ISP for 2001:db8::/32
level            length    count   growth     capacity
region              /36        4        4           16
pop                 /40        3        2           16
customer            /48        2        0          256

2001:db8:1000::/36  north
  2001:db8:1000::/40  north/pop-1
  2001:db8:1100::/40  north/pop-2
  ...
```

`--format csv|json|markdown` changes the output; `--depth N` shows only the
first N levels. `v6plan check FILE` validates and prints only the level
summary.

### Split a prefix

```console
$ v6plan split 2001:db8::/32 --into /48 --count 3
2001:db8::/48
2001:db8:1::/48
2001:db8:2::/48
```

`--offset N` starts at the N-th sub-prefix. Without `--count`, at most 65536
prefixes are printed.

### Prefix information

```console
$ v6plan info 2001:db8::/31
prefix:         2001:db8::/31
first address:  2001:db8::
last address:   2001:db9:ffff:ffff:ffff:ffff:ffff:ffff
addresses:      158456325028528675187087900672
/64 subnets:    8589934592
/48 sites:      131072
nibble aligned: no
reverse zones:  8.b.d.0.1.0.0.2.ip6.arpa. 9.b.d.0.1.0.0.2.ip6.arpa.
```

A prefix that is not on a nibble boundary needs several reverse zones: 2, 4
or 8 for one, two or three extra bits.

### Free space

```console
$ v6plan free 2001:db8::/46 2001:db8::/48 2001:db8:2::/48
2001:db8:1::/48
2001:db8:3::/48
$ cut -d' ' -f1 allocations.txt | v6plan free 2001:db8::/32 --used-file -
```

The output is the minimal list of CIDR blocks covering exactly the unused
space. Allocations outside the parent and overlapping allocations are
reported on stderr.

### Diagnostics and exit status

| code | severity | meaning |
|---|---|---|
| `exhausted` | error | a level does not fit (also after skipping reserved ranges) |
| `length` | error | an explicit length is not longer than its parent |
| `count`, `names` | error | invalid count or names |
| `too-large` | error | more than 1,000,000 blocks would be listed |
| `reserved-outside` | warning (error if it covers the whole prefix) | a reserved range outside the plan |
| `reserved-overlap` | warning | two reserved ranges overlap |
| `non-nibble` | warning | an explicit length is not a multiple of 4 under `align: nibble` |
| `longer-than-64` | warning | a level is longer than /64 (except /127 and /128 leaves) |

Exit status: 0 success, 1 invalid plan (or warnings with `--deny-warnings`,
or problems in `free` input), 2 usage, parse or I/O errors.

## Library

```rust
use v6plan::{build, parse_plan};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec = parse_plan(&std::fs::read_to_string("plan.yaml")?, false)?;
    let plan = build(&spec)?;
    for a in &plan.allocations {
        println!("{} {}", a.prefix, a.path);
    }
    Ok(())
}
```

`default-features = false` removes the CLI dependencies.

## Limitations

* IPv6 only.
* Allocation is sequential (lowest free block first). Sparse or bisection
  allocation (RFC 3531) that spreads blocks to leave room in between is not
  implemented yet; use `growth` to reserve room instead.
* All blocks of a level have the same size, and every parent block of a level
  gets the same number of children. Plans with irregular sites can be written
  as separate plan files for different parts of the allocation.
* Reserved ranges are excluded conservatively: a block that overlaps a
  reserved range, even partially, is never allocated.

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
* MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
