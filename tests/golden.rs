//! Golden-file tests: the CLI output for the example plans must match the
//! reviewed files in `tests/golden/` byte for byte.
//!
//! To regenerate after an intentional change, run
//! `UPDATE_GOLDEN=1 cargo test --test golden` and review the diff.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_v6plan"))
        .args(args)
        .current_dir(root())
        .output()
        .expect("run v6plan");
    assert!(
        output.status.code().is_some_and(|c| c <= 1),
        "v6plan {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

fn check(name: &str, args: &[&str]) {
    let actual = run(args);
    let path = root().join("tests/golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::write(&path, &actual).expect("write golden file");
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing golden file {}; output was:\n{actual}",
            path.display()
        )
    });
    // Tolerate CRLF checkouts.
    let expected = expected.replace("\r\n", "\n");
    assert!(
        expected == actual,
        "output of v6plan {args:?} differs from {}\n--- expected\n{expected}\n--- actual\n{actual}",
        path.display()
    );
}

#[test]
fn isp_text() {
    check("isp.txt", &["plan", "examples/isp.yaml"]);
}

#[test]
fn isp_csv_two_levels() {
    check(
        "isp-depth2.csv",
        &[
            "plan",
            "examples/isp.yaml",
            "--format",
            "csv",
            "--depth",
            "2",
        ],
    );
}

#[test]
fn enterprise_markdown() {
    check(
        "enterprise.md",
        &["plan", "examples/enterprise.toml", "--format", "markdown"],
    );
}

#[test]
fn enterprise_json() {
    check(
        "enterprise.json",
        &["plan", "examples/enterprise.toml", "--format", "json"],
    );
}

#[test]
fn info_non_nibble() {
    check("info-31.txt", &["info", "2001:db8::/31"]);
}

#[test]
fn free_after_allocations() {
    check(
        "free.txt",
        &[
            "free",
            "2001:db8::/32",
            "2001:db8::/48",
            "2001:db8:1::/48",
            "2001:db8:8000::/33",
        ],
    );
}
