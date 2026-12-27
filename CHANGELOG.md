# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-27

### Added

- Library: `Ipv6Prefix` with `u128` arithmetic (containment, sub-prefixes,
  halves, indices) and `ip6.arpa` zone names, including the 2/4/8 zones of
  non-nibble prefixes.
- Library: `free_blocks`, the minimal CIDR list of a prefix minus used
  prefixes, reporting outside and overlapping entries.
- Library: plan files (YAML, JSON or TOML) with levels, counts, growth
  reserves, fixed lengths, names and reserved ranges; `build` derives
  nibble- or bit-aligned lengths, validates capacity and allocates
  deterministically (lowest free block first).
- Property tests (proptest): splits partition the parent, free space is the
  exact complement of the used space, plan allocations never overlap, stay
  inside their parent and never touch reserved ranges.
- CI: rustfmt, clippy, rustdoc, tests on Linux/macOS/Windows, MSRV 1.89 and
  gitleaks.
- CLI: `v6plan plan FILE` prints the allocation table as text, CSV, JSON or
  Markdown (`--depth`, `--deny-warnings`); `v6plan check FILE` validates only.
- CLI: `v6plan split PREFIX --into LEN [--count N] [--offset N]`,
  `v6plan info PREFIX` (first/last address, address and /64 and /48 counts,
  nibble alignment, reverse zones) and `v6plan free PARENT [USED...]
  [--used-file FILE]`.
- Example plans (`examples/`) with golden-file tests of the CLI output.
- Release workflow building static Linux (x86_64, aarch64 musl), macOS
  (x86_64, arm64) and Windows (x86_64) binaries with `SHA256SUMS`.

[Unreleased]: https://github.com/thanhan92f1/v6plan/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/thanhan92f1/v6plan/releases/tag/v0.1.0
