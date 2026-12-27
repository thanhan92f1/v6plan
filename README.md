# v6plan

Turn an IPv6 allocation into a nibble-aligned, deterministic addressing plan.

You describe the hierarchy (for example region -> site -> VLAN) with counts
and growth reserves in a small YAML or TOML file; `v6plan` derives the prefix
length of every level, checks that everything fits, and prints the allocation
table as text, CSV, JSON or Markdown. It also answers the everyday questions:
how to split a prefix, what the reverse DNS zones of a prefix are, and which
blocks are still free.

> Status: under development. See the CHANGELOG for what is implemented.

## Why

Every network that receives a /32, /40 or /48 has to write an addressing plan,
and the same questions come up again and again: how many bits for regions vs
sites, how to keep boundaries on nibbles so that the plan is readable and maps
to `ip6.arpa` zones (RIPE-690, the RIPE NCC addressing-plan guide), how much
room to leave for growth, and how to avoid overlaps when the plan lives in a
spreadsheet.

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
* MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
