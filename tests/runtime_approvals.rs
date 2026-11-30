//! Oracles for SPEC-0024 `runtime-held-approvals`.

mod support;

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::{BIN, Repo, noop_driver, sanitize_env, unique_dir};

/// Stands in for a runtime's directory: outside the repo, like `/run/moor/approvals`.
fn runtime_dir(name: &str) -> PathBuf {
    let dir = unique_dir(&format!("{name}-runtime"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// keel in `r`, under the runtime at `dir`, optionally naming the approver.
fn under(r: &Repo, dir: &Path, approver: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(BIN);
    sanitize_env(&mut cmd);
    cmd.env_remove("KEEL_APPROVER").env("KEEL_RUNTIME_APPROVALS", dir);
    if let Some(name) = approver {
        cmd.env("KEEL_APPROVER", name);
    }
    cmd.args(args).current_dir(&r.dir).output().expect("running keel")
}

fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

/// `under`, which must succeed; its stdout.
fn ok_under(r: &Repo, dir: &Path, approver: Option<&str>, args: &[&str]) -> String {
    let out = under(r, dir, approver, args);
    assert!(out.status.success(), "keel {args:?} failed:\n{}", text(&out));
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// A repo whose spec has passed G0 and has no decision yet.
fn gated(name: &str) -> Repo {
    let r = Repo::bare(name);
    r.write_spec();
    r.ok(&["gate", "g0", "demo"]);
    r
}

fn spec_state(json: &str) -> String {
    let v: Value = serde_json::from_str(json).unwrap();
    v["standing"]["spec"]["state"].as_str().unwrap().to_string()
}

fn lines(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

const WORKSPACE_LOG: &str = ".keel/specs/demo/approvals.jsonl";

/// AC-1 — under a runtime, history is `<dir>/<slug>.jsonl`; a missing file is none.
#[test]
fn history_is_read_from_the_runtime_directory() {
    let r = gated("rt-read");
    let dir = runtime_dir("rt-read");
    assert_eq!(spec_state(&ok_under(&r, &dir, None, &["approvals", "demo", "--json"])), "absent");

    // An approval made without a runtime, moved to where the runtime keeps it.
    r.ok(&["approve", "demo", "--stage", "spec"]);
    std::fs::rename(r.dir.join(WORKSPACE_LOG), dir.join("demo.jsonl")).unwrap();
    assert_eq!(spec_state(&ok_under(&r, &dir, None, &["approvals", "demo", "--json"])), "current");
}

/// AC-2 — a decision in the workspace log does not count under a runtime.
#[test]
fn a_workspace_approval_does_not_count_under_a_runtime() {
    let r = gated("rt-workspace");
    let dir = runtime_dir("rt-workspace");
    r.ok(&["approve", "demo", "--stage", "spec"]);
    assert_eq!(spec_state(&r.ok(&["approvals", "demo", "--json"])), "current");
    assert_eq!(spec_state(&ok_under(&r, &dir, None, &["approvals", "demo", "--json"])), "absent");
}

/// AC-3 — recording appends to the runtime log, leaves the workspace log
/// alone, and still reaches the chain.
#[test]
fn recording_appends_to_the_runtime_log_only() {
    let r = gated("rt-write");
    let dir = runtime_dir("rt-write");
    let chain_before = r.read(".keel/chain.jsonl").lines().count();

    ok_under(&r, &dir, None, &["approve", "demo", "--stage", "spec", "--reject", "--note", "no"]);
    ok_under(&r, &dir, None, &["approve", "demo", "--stage", "spec"]);

    let log = lines(&dir.join("demo.jsonl"));
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0]["decision"], "rejected");
    assert_eq!(log[1]["decision"], "approved");
    assert!(!r.exists(WORKSPACE_LOG), "the workspace log was created");

    // Both decisions are chained in the repository, not lost for want of a
    // `.keel/` above the runtime's directory.
    let chain = r.read(".keel/chain.jsonl");
    let approvals = chain.lines().skip(chain_before).filter(|l| l.contains("\"kind\":\"approval\"")).count();
    assert_eq!(approvals, 2, "{chain}");
}

/// AC-4 — a runtime log that can't be appended to records nothing.
#[test]
fn an_unwritable_runtime_log_records_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let r = gated("rt-closed");
    let dir = runtime_dir("rt-closed");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.join("probe"), "").is_ok() {
        eprintln!("skipped: running as root, so mode bits don't stop a write");
        return;
    }
    let chain_before = r.read(".keel/chain.jsonl");

    let out = under(&r, &dir, None, &["approve", "demo", "--stage", "spec"]);
    assert!(!out.status.success(), "approve succeeded:\n{}", text(&out));
    let log = dir.join("demo.jsonl");
    assert!(text(&out).contains(&log.display().to_string()), "{}", text(&out));
    assert!(!log.exists());
    assert!(!r.exists(WORKSPACE_LOG));
    assert_eq!(r.read(".keel/chain.jsonl"), chain_before, "a chain entry was written");

    // A directory the runtime never made fails closed the same way.
    let missing = dir.join("never-made");
    let out = under(&r, &missing, None, &["approve", "demo", "--stage", "spec"]);
    assert!(!out.status.success(), "approve succeeded:\n{}", text(&out));
    assert!(!missing.exists());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// AC-5 — the runtime names the approver; without a runtime the name is ignored.
#[test]
fn by_comes_from_keel_approver() {
    let r = gated("rt-by");
    let dir = runtime_dir("rt-by");
    ok_under(&r, &dir, Some("Host Operator"), &["approve", "demo", "--stage", "spec"]);
    assert_eq!(lines(&dir.join("demo.jsonl"))[0]["by"], "Host Operator");

    let r = gated("rt-by-no-runtime");
    let mut cmd = Command::new(BIN);
    sanitize_env(&mut cmd);
    let approve = cmd.env("KEEL_APPROVER", "Host Operator").args(["approve", "demo", "--stage", "spec"]);
    assert!(approve.current_dir(&r.dir).status().unwrap().success());
    assert_eq!(lines(&r.dir.join(WORKSPACE_LOG))[0]["by"], "Test Person");
}

/// AC-6 — an export under a runtime carries the runtime log's bytes.
#[test]
fn a_bundle_carries_the_runtime_log() {
    let r = Repo::ready("rt-bundle");
    r.install_driver("noop", &noop_driver());
    r.run(&["run", "demo"]);
    let dir = runtime_dir("rt-bundle");
    std::fs::copy(r.dir.join(WORKSPACE_LOG), dir.join("demo.jsonl")).unwrap();
    ok_under(&r, &dir, None, &["approve", "demo", "--stage", "plan"]);
    let runtime_bytes = std::fs::read(dir.join("demo.jsonl")).unwrap();
    assert_ne!(runtime_bytes, std::fs::read(r.dir.join(WORKSPACE_LOG)).unwrap());

    let archive = PathBuf::from(ok_under(&r, &dir, None, &["export"]).trim());
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(&archive).unwrap()));
    let mut members = tar.entries().unwrap().map(Result::unwrap).filter(|e| {
        e.path().unwrap().to_string_lossy().trim_start_matches("./") == "demo/approvals.jsonl"
    });
    let mut member = Vec::new();
    std::io::Read::read_to_end(&mut members.next().expect("no demo/approvals.jsonl in the bundle"), &mut member).unwrap();
    assert!(members.next().is_none(), "two demo/approvals.jsonl members");
    assert_eq!(member, runtime_bytes);
}

/// AC-8 — `keel approve` says which log it appended to.
#[test]
fn approve_prints_the_runtime_path() {
    let r = gated("rt-print");
    let dir = runtime_dir("rt-print");
    let out = ok_under(&r, &dir, None, &["approve", "demo", "--stage", "spec"]);
    let expected = format!("recorded in {}", dir.join("demo.jsonl").display());
    assert!(out.contains(&expected), "{out}");
}
