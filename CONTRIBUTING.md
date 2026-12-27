# Contributing

Thanks for your interest in improving v6plan!

## Ground rules

* Open an issue first for larger changes so the approach can be discussed.
* Allocation must stay deterministic: the same plan file always produces
  the same table. Changing the allocation order is a breaking change.
* Every behaviour change needs a test. Prefix arithmetic changes should come
  with a property test in `tests/properties.rs`.
* Diagnostics have stable `code` values that scripts may depend on.

## Development

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --no-default-features --lib --test properties   # library only
```

The CLI output for the example plans in `examples/` is checked against the
files in `tests/golden/`. After an intentional output change, regenerate them
with `UPDATE_GOLDEN=1 cargo test --test golden` and review the diff.

Use only documentation prefixes (2001:db8::/32, RFC 3849) in tests and
examples.

## Commit and PR style

* Write descriptive commit messages in the imperative mood.
* Update `CHANGELOG.md` under "Unreleased".
* CI (fmt, clippy, tests on Linux/macOS/Windows, MSRV, gitleaks) must be green.

By contributing you agree that your contributions are dual licensed under
MIT OR Apache-2.0, without any additional terms or conditions.
