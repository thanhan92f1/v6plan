# v6plan

Turn an IPv6 allocation into a nibble-aligned, deterministic addressing plan.

You describe the hierarchy (for example region -> site -> VLAN) with counts
and growth reserves in a small YAML or TOML file; `v6plan` derives the prefix
length of every level, checks that everything fits, and prints the allocation
table as text, CSV, JSON or Markdown. It also answers the everyday questions:
how to split a prefix, what the reverse DNS zones of a prefix are, and which
blocks are still free.

## Usage

```console
$ v6plan plan examples/isp.yaml            # allocation table
$ v6plan split 2001:db8::/32 --into /48 --count 4
$ v6plan info 2001:db8::/31                 # sizes and ip6.arpa zones
$ v6plan free 2001:db8::/46 2001:db8::/48     # remaining free blocks
```

See `examples/isp.yaml` and `examples/enterprise.toml` for plan files.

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
