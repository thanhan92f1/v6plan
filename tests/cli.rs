//! End-to-end tests of the `v6plan` binary.

use assert_cmd::Command;
use predicates::prelude::*;

fn v6plan() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_v6plan"));
    cmd.current_dir(env!("CARGO_MANIFEST_DIR"));
    cmd
}

#[test]
fn split_into_48s() {
    v6plan()
        .args(["split", "2001:db8::/32", "--into", "/48", "--count", "3"])
        .assert()
        .success()
        .stdout("2001:db8::/48\n2001:db8:1::/48\n2001:db8:2::/48\n");
}

#[test]
fn split_with_offset_and_csv() {
    v6plan()
        .args(["split", "2001:db8::/32", "--into", "36", "--offset", "14"])
        .args(["--format", "csv"])
        .assert()
        .success()
        .stdout("index,prefix\n14,2001:db8:e000::/36\n15,2001:db8:f000::/36\n");
}

#[test]
fn split_refuses_huge_output_without_count() {
    v6plan()
        .args(["split", "2001:db8::/32", "--into", "/64"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("4294967296 /64 prefixes"));
    v6plan()
        .args([
            "split", "::/0", "--into", "/128", "--count", "2", "--format", "json",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"::/128\""))
        .stdout(predicate::str::contains("\"::1/128\""));
}

#[test]
fn split_rejects_shorter_length() {
    v6plan()
        .args(["split", "2001:db8::/32", "--into", "/16"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("shorter than"));
}

#[test]
fn info_text_and_json() {
    v6plan()
        .args(["info", "2001:db8:abcd::/48"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "last address:   2001:db8:abcd:ffff:ffff:ffff:ffff:ffff",
        ))
        .stdout(predicate::str::contains("/64 subnets:    65536"))
        .stdout(predicate::str::contains(
            "d.c.b.a.8.b.d.0.1.0.0.2.ip6.arpa.",
        ));
    let out = v6plan()
        .args(["info", "::/0", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["addresses"], "340282366920938463463374607431768211456");
    assert_eq!(json["subnets_64"], "18446744073709551616");
    assert_eq!(json["reverse_zones"][0], "ip6.arpa.");
    v6plan()
        .args(["info", "2001:db8::1/128"])
        .assert()
        .success()
        .stdout(predicate::str::contains("addresses:      1"))
        .stdout(predicate::str::contains("/64 subnets").not());
}

#[test]
fn info_rejects_bad_prefixes() {
    v6plan()
        .args(["info", "192.0.2.0/24"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not an IPv6 prefix"));
    v6plan()
        .args(["info", "2001:db8::1/64"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("did you mean 2001:db8::/64"));
}

#[test]
fn free_from_file_and_stdin() {
    v6plan()
        .args(["free", "2001:db8::/46", "--used-file", "-"])
        .write_stdin("# existing\n2001:db8::/48 office\n2001:db8:2::/48,lab\n\n")
        .assert()
        .success()
        .stdout("2001:db8:1::/48\n2001:db8:3::/48\n");
}

#[test]
fn free_warns_about_outside_and_overlap() {
    v6plan()
        .args([
            "free",
            "2001:db8::/47",
            "2001:db8::/48",
            "2001:db8::/56",
            "2001:db9::/48",
        ])
        .assert()
        .code(1)
        .stdout("2001:db8:1::/48\n")
        .stderr(predicate::str::contains("warning[outside]: 2001:db9::/48"))
        .stderr(predicate::str::contains("warning[overlap]"));
}

#[test]
fn plan_depth_and_check() {
    v6plan()
        .args([
            "plan",
            "examples/isp.yaml",
            "--depth",
            "1",
            "--format",
            "csv",
        ])
        .assert()
        .success()
        .stdout(
            "prefix,level,path\n\
             2001:db8:1000::/36,region,north\n\
             2001:db8:2000::/36,region,south\n\
             2001:db8:3000::/36,region,east\n\
             2001:db8:4000::/36,region,west\n",
        );
    v6plan()
        .args(["check", "examples/enterprise.toml"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "15 blocks allocated, plan is valid",
        ));
}

#[test]
fn exhausted_plan_exits_one() {
    v6plan()
        .args(["plan", "examples/exhausted.yaml"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("error[exhausted]"))
        .stderr(predicate::str::contains("only 256 /40 blocks fit"));
}

#[test]
fn warnings_and_deny_warnings() {
    let plan = "prefix: 2001:db8::/32\nlevels:\n  - {name: site, count: 2, length: 47}\n";
    v6plan()
        .args(["check", "-"])
        .write_stdin(plan)
        .assert()
        .success()
        .stderr(predicate::str::contains("warning[non-nibble]"));
    v6plan()
        .args(["check", "-", "--deny-warnings"])
        .write_stdin(plan)
        .assert()
        .code(1);
}

#[test]
fn parse_errors_exit_two() {
    v6plan()
        .args(["plan", "-"])
        .write_stdin("prefix: 2001:db8::/32\nlevels: []\nunknown_key: 1\n")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid YAML plan"));
    v6plan()
        .args(["plan", "does-not-exist.yaml"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("cannot read"));
}
