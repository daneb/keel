//! Human approval checkpoints (PLAN.md Phase 1: "explicit, recorded").
//!
//! An approval records **what was approved**, not merely that someone approved.
//! Each entry carries the hash of the artefact as it stood at the moment of
//! sign-off; if the spec changes afterwards, the approval no longer applies and
//! the gate says so. Without that, "approved" degrades into a rubber stamp
//! applied once and inherited forever — which is the audit failure the whole
//! evidence design exists to prevent.

use crate::hashing::short;
use crate::paths::Paths;
use crate::run::Run;
use crate::spec::Spec;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Approved,
    Rejected,
    /// The spec was retired without shipping. Recorded in the same log as
    /// approvals so the decision, its author and its reason are auditable.
    Abandoned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Approval {
    pub schema: String,
    /// `spec` or `plan`.
    pub stage: String,
    pub decision: Decision,
    /// Hash of the artefact at the moment of sign-off.
    pub artefact_hash: String,
    /// The gate verdict that was on the table when the human decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_verdict: Option<String>,
    pub by: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A judgement: the run judged. A merge: the brief shown, when, and its size.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub brief_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub brief_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub reviewable_lines: Option<usize>,
}

pub const APPROVAL_SCHEMA: &str = "keel.approval/1";

/// A directory the runtime holds approval logs in, one `<slug>.jsonl` each,
/// writable only by a user the agent isn't (ADR 0003). While it is set, the
/// workspace log, which the agent can write, is neither read nor written.
#[cfg_attr(test, allow(dead_code))]
pub const RUNTIME_APPROVALS_ENV: &str = "KEEL_RUNTIME_APPROVALS";
/// Who is deciding, as the runtime knows them. Honoured only alongside
/// `RUNTIME_APPROVALS_ENV`: in a sandbox, git's `user.name` is the agent's too.
pub const APPROVER_ENV: &str = "KEEL_APPROVER";

/// Unset for in-crate unit tests, for the reason `chain::sink_path` gives:
/// a moor sandbox always sets it, and fixtures must not write there.
#[cfg(not(test))]
fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os(RUNTIME_APPROVALS_ENV).filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
fn runtime_dir() -> Option<PathBuf> {
    None
}

/// The runtime's log for a spec, when a runtime holds them.
pub fn runtime_log(slug: &str) -> Option<PathBuf> {
    runtime_dir().map(|d| d.join(format!("{slug}.jsonl")))
}

/// The one log a spec's decisions are read from and appended to.
pub fn log_path(paths: &Paths, slug: &str) -> PathBuf {
    runtime_log(slug).unwrap_or_else(|| Spec::dir(paths, slug).join("approvals.jsonl"))
}

/// The artefact a stage signs off on.
pub fn artefact_path(paths: &Paths, slug: &str, stage: &str) -> PathBuf {
    match stage {
        "plan" => crate::plan::Plan::path_for(paths, slug),
        // The review stage signs off on the exact lines G2.5 flagged, not on
        // the spec. Binding it to the flag file is what makes the sign-off
        // precise: acknowledge these doubles, and a newly added one supersedes
        // the acknowledgement instead of inheriting it.
        "review" => review_flags_path(paths, slug),
        // Likewise for security: accepting a HIGH accepts *those* findings, and
        // a different one supersedes the acceptance rather than inheriting it.
        "security" => security_findings_path(paths, slug),
        _ => Spec::path_for(paths, slug),
    }
}

/// Where G2.5 records the security findings the reviewer graded.
///
/// Deliberately holds finding *identity* — category, grade and location — and
/// not the reviewer's prose. A model rewords the same finding between runs, and
/// an approval that hashed the wording would be superseded by a synonym while
/// missing an actual new finding at the same location.
pub fn security_findings_path(paths: &Paths, slug: &str) -> PathBuf {
    Spec::path_for(paths, slug)
        .parent()
        .unwrap_or(&paths.repo)
        .join("security-findings.json")
}

/// Where G2.5 records the lines its test-invalidation heuristic flagged.
pub fn review_flags_path(paths: &Paths, slug: &str) -> PathBuf {
    Spec::path_for(paths, slug)
        .parent()
        .unwrap_or(&paths.repo)
        .join("review-flags.txt")
}

/// Stages a human can sign off on, in pipeline order.
pub const STAGES: &[&str] = &["spec", "plan", "review", "security", "merge"];

/// The stage string used for an abandonment record. A spec-level decision, so
/// `artefact_names` hashes `spec.md` for it via the default arm. Not in
/// `STAGES`: it is not a sign-off gate `keel approve` offers, it is the
/// terminal decision `keel spec abandon` records.
pub const ABANDON_STAGE: &str = "abandon";

/// Hash of the artefact a stage signs off on. For the plan stage this covers
/// `tasks.md` too — approving a plan whose task list can then change freely
/// would approve nothing.
pub fn artefact_hash(paths: &Paths, slug: &str, stage: &str) -> Result<String> {
    let dir = Spec::dir(paths, slug);
    let mut files = Vec::new();
    for name in artefact_names(stage) {
        let p = dir.join(name);
        let content = std::fs::read(&p)
            .with_context(|| format!("reading {} to hash it", p.display()))?;
        files.push((*name, content));
    }
    Ok(hash_named(files.iter().map(|(n, c)| (*n, c.as_slice()))))
}

/// The files a stage signs off on, by name in the spec directory, in the
/// order they are hashed. Approving a merge approves the whole agreed shape
/// of the work, so a later edit to the plan or tasks supersedes it too.
pub fn artefact_names(stage: &str) -> &'static [&'static str] {
    match stage {
        "plan" => &["plan.md", "tasks.md"],
        "review" => &["review-flags.txt"],
        "security" => &["security-findings.json"],
        "merge" => &["spec.md", "plan.md", "tasks.md"],
        _ => &["spec.md"],
    }
}

/// The approval hash over named contents. Shared by `artefact_hash` and the
/// bundle verifier, so what was signed and what is checked cannot drift.
pub fn hash_named<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut hasher = crate::hashing::SetHasher::new();
    for (name, content) in files {
        hasher.add(name, content);
    }
    hasher.finish()
}

pub fn record(
    paths: &Paths,
    slug: &str,
    stage: &str,
    decision: Decision,
    gate_verdict: Option<String>,
    note: Option<String>,
) -> Result<Approval> {
    record_with(paths, slug, stage, decision, artefact_hash(paths, slug, stage)?, gate_verdict, note, None)
}

#[allow(clippy::too_many_arguments)]
fn record_with(
    paths: &Paths,
    slug: &str,
    stage: &str,
    decision: Decision,
    artefact_hash: String,
    gate_verdict: Option<String>,
    note: Option<String>,
    run: Option<String>,
) -> Result<Approval> {
    let mut approval = Approval {
        schema: APPROVAL_SCHEMA.to_string(),
        stage: stage.to_string(),
        decision,
        artefact_hash,
        gate_verdict,
        by: current_user(paths),
        at: chrono::Local::now().to_rfc3339(),
        note,
        run,
        brief_hash: None,
        brief_at: None,
        reviewable_lines: None,
    };
    if stage == "merge"
        && let Some(id) = latest_run_for(paths, slug)
        && let Ok(run) = Run::load(paths, &id)
        && let Some((hash, at, lines)) = brief(&run)
    {
        (approval.brief_hash, approval.brief_at, approval.reviewable_lines) = (Some(hash), at, lines);
    }
    let path = log_path(paths, slug);
    // A runtime's directory is its own to make: creating it here would turn
    // "never set up" into a log anyone can write.
    if runtime_dir().is_none() {
        std::fs::create_dir_all(path.parent().unwrap())?;
    }
    let line = serde_json::to_string(&approval)?;
    // Append-only: a decision log you can rewrite is not a decision log.
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)
        .with_context(|| format!("appending to {}", path.display()))?;
    writeln!(f, "{line}").with_context(|| format!("appending to {}", path.display()))?;
    let judged = approval.stage.starts_with("judge:");
    // Located by the spec directory, not the log: `chain::record` finds the
    // repository above the path it is given, and a runtime's log has none.
    crate::chain::record(&Spec::dir(paths, slug), if judged { "judgement" } else { "approval" }, serde_json::json!({
        "spec": slug,
        "stage": approval.stage,
        "decision": approval.decision,
        "artefact_hash": approval.artefact_hash,
        "by": approval.by,
        "run": approval.run,
        "brief_hash": approval.brief_hash,
    }))?;
    Ok(approval)
}

pub fn latest_run_for(paths: &Paths, slug: &str) -> Option<String> {
    crate::run::list(paths).ok()?.into_iter().rfind(|id| Run::load(paths, id).is_ok_and(|r| r.meta.spec == slug))
}

pub const BRIEF: &str = "review-brief.md";

/// `(hash, generated, reviewable_lines)` of a run's review brief. The two
/// header lines are read back from the file, so it alone says what was shown.
pub fn brief(run: &Run) -> Option<(String, Option<String>, Option<usize>)> {
    let text = std::fs::read_to_string(run.evidence_dir().join(BRIEF)).ok()?;
    let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    Some((crate::hashing::sha256_hex(text.as_bytes()), field("generated:"), field("reviewable_lines:")?.parse().ok()))
}

/// Hash of what a judgement is bound to: the run's diff and `oracles.json`.
pub fn evidence_hash(run: &Run) -> Result<String> {
    let read = |name: &str| {
        let p = run.evidence_dir().join(name);
        std::fs::read(&p).with_context(|| format!("reading {} to bind a judgement", p.display()))
    };
    Ok(judged_hash(&read("diff.patch")?, &read("oracles.json")?))
}

/// Shared with the bundle verifier. Diff sections under `.keel/` are keel's own
/// untracked run evidence, different every run; hashing them would supersede a
/// judgement just because the gates ran again.
pub fn judged_hash(diff: &[u8], oracles: &[u8]) -> String {
    let text = String::from_utf8_lossy(diff);
    let kept: String = text
        .split_inclusive("\ndiff --git ")
        .enumerate()
        .map(|(i, sec)| if i == 0 { sec.to_string() } else { format!("diff --git {sec}") })
        .filter(|sec| !sec.lines().next().is_some_and(|h| h.contains(" b/.keel/")))
        .collect();
    hash_named([("diff.patch", kept.as_bytes()), ("oracles.json", oracles)])
}

/// Record one person's judgement of one criterion against a run's evidence.
pub fn judge(paths: &Paths, run: &Run, criterion: &str, pass: bool, note: Option<String>) -> Result<Approval> {
    let decision = if pass { Decision::Approved } else { Decision::Rejected };
    let stage = format!("judge:{criterion}");
    record_with(paths, &run.meta.spec, &stage, decision, evidence_hash(run)?, None, note, Some(run.meta.id.clone()))
}

/// A judgement's standing against the evidence as it is now.
pub fn judgement_standing(paths: &Paths, run: &Run, criterion: &str) -> Result<Standing> {
    let Some(a) = latest(paths, &run.meta.spec, &format!("judge:{criterion}"))? else { return Ok(Standing::Absent) };
    let current = evidence_hash(run)?;
    Ok(if a.artefact_hash != current {
        Standing::Superseded { approved_hash: short(&a.artefact_hash).into(), current_hash: short(&current).into() }
    } else if a.decision == Decision::Rejected {
        Standing::Rejected { by: a.by, note: a.note }
    } else {
        Standing::Current { by: a.by, at: a.at }
    })
}

pub fn history(paths: &Paths, slug: &str) -> Result<Vec<Approval>> {
    let path = log_path(paths, slug);
    let Ok(raw) = std::fs::read_to_string(&path) else { return Ok(vec![]) };
    let mut out = Vec::new();
    for (n, line) in raw.lines().enumerate() {
        if line.trim().is_empty() { continue; }
        let a: Approval = serde_json::from_str(line)
            .with_context(|| format!("{}:{}", path.display(), n + 1))?;
        out.push(a);
    }
    Ok(out)
}

/// The most recent decision for a stage, whatever it was.
pub fn latest(paths: &Paths, slug: &str, stage: &str) -> Result<Option<Approval>> {
    Ok(history(paths, slug)?.into_iter().rfind(|a| a.stage == stage))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Approved, and the artefact has not changed since.
    Current { by: String, at: String },
    /// Approved, but the artefact has changed — the approval no longer applies.
    Superseded { approved_hash: String, current_hash: String },
    Rejected { by: String, note: Option<String> },
    Absent,
}

/// Whether a stage is approved *as it stands right now*.
pub fn standing(paths: &Paths, slug: &str, stage: &str) -> Result<Standing> {
    let Some(a) = latest(paths, slug, stage)? else { return Ok(Standing::Absent) };
    if a.decision == Decision::Rejected {
        return Ok(Standing::Rejected { by: a.by, note: a.note });
    }
    let current = artefact_hash(paths, slug, stage)?;
    if current == a.artefact_hash {
        Ok(Standing::Current { by: a.by, at: a.at })
    } else {
        Ok(Standing::Superseded {
            approved_hash: short(&a.artefact_hash).to_string(),
            current_hash: short(&current).to_string(),
        })
    }
}

/// A `Standing` as JSON.
///
/// `Standing` is a display type carrying differently-shaped variants, so it is
/// rendered explicitly rather than derived: the wire names here are a schema
/// several outputs share, and a variant rename must not silently change them.
pub fn standing_json(s: &Standing) -> serde_json::Value {
    match s {
        Standing::Current { by, at } => {
            serde_json::json!({ "state": "current", "by": by, "at": at })
        }
        Standing::Absent => serde_json::json!({ "state": "absent" }),
        Standing::Rejected { by, note } => {
            serde_json::json!({ "state": "rejected", "by": by, "note": note })
        }
        Standing::Superseded { approved_hash, current_hash } => serde_json::json!({
            "state": "superseded",
            "approved_hash": approved_hash,
            "current_hash": current_hash,
        }),
    }
}

/// Whoever git thinks is working here; the record needs a name against it.
/// Under a runtime, the runtime's name for them comes first.
fn current_user(paths: &Paths) -> String {
    if runtime_dir().is_some()
        && let Some(name) = std::env::var(APPROVER_ENV).ok().filter(|n| !n.trim().is_empty())
    {
        return name;
    }
    let out = std::process::Command::new("git")
        .args(["config", "user.name"])
        .current_dir(&paths.repo)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let name = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if name.is_empty() { fallback_user() } else { name }
        }
        _ => fallback_user(),
    }
}

fn fallback_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(Paths);

    /// Unique per call, not merely per nanosecond: `SystemTime::now()` is coarse
    /// enough on some platforms that two threads starting together get the same
    /// value, and two tests sharing a directory is a flake that costs an
    /// afternoon to diagnose.
    fn unique_dir(prefix: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ))
    }

    impl Tmp {
        fn new() -> Self {
            let dir = unique_dir("keel-approval");
            std::fs::create_dir_all(dir.join(".keel/specs/demo")).unwrap();
            std::fs::write(dir.join(".keel/specs/demo/spec.md"), "---\nid: SPEC-1\nslug: demo\n---\n\n# S\n").unwrap();
            Self(Paths { repo: dir })
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0.repo); }
    }

    #[test]
    fn an_absent_approval_is_absent_not_approved() {
        let t = Tmp::new();
        assert_eq!(standing(&t.0, "demo", "spec").unwrap(), Standing::Absent);
    }

    #[test]
    fn approval_holds_while_the_artefact_is_unchanged() {
        let t = Tmp::new();
        record(&t.0, "demo", "spec", Decision::Approved, Some("pass".into()), None).unwrap();
        assert!(matches!(standing(&t.0, "demo", "spec").unwrap(), Standing::Current { .. }));
    }

    #[test]
    fn editing_the_spec_supersedes_its_approval() {
        let t = Tmp::new();
        record(&t.0, "demo", "spec", Decision::Approved, Some("pass".into()), None).unwrap();
        std::fs::write(
            t.0.repo.join(".keel/specs/demo/spec.md"),
            "---\nid: SPEC-1\nslug: demo\n---\n\n# S\n\nA new criterion appeared.\n",
        )
        .unwrap();
        match standing(&t.0, "demo", "spec").unwrap() {
            Standing::Superseded { approved_hash, current_hash } => {
                assert_ne!(approved_hash, current_hash);
            }
            other => panic!("expected superseded, got {other:?}"),
        }
    }

    #[test]
    fn rejection_is_recorded_and_wins_until_superseded() {
        let t = Tmp::new();
        record(&t.0, "demo", "spec", Decision::Rejected, Some("fail".into()), Some("too vague".into())).unwrap();
        match standing(&t.0, "demo", "spec").unwrap() {
            Standing::Rejected { note, .. } => assert_eq!(note.as_deref(), Some("too vague")),
            other => panic!("expected rejected, got {other:?}"),
        }
    }

    #[test]
    fn the_log_is_append_only_and_ordered() {
        let t = Tmp::new();
        record(&t.0, "demo", "spec", Decision::Rejected, None, Some("first".into())).unwrap();
        record(&t.0, "demo", "spec", Decision::Approved, None, Some("second".into())).unwrap();
        let h = history(&t.0, "demo").unwrap();
        assert_eq!(h.len(), 2, "an approval overwrote its predecessor");
        assert_eq!(h[0].note.as_deref(), Some("first"));
        assert_eq!(latest(&t.0, "demo", "spec").unwrap().unwrap().note.as_deref(), Some("second"));
    }

    #[test]
    fn a_review_acknowledgement_is_superseded_by_a_new_mock() {
        let t = Tmp::new();
        let flags = review_flags_path(&t.0, "demo");
        std::fs::write(&flags, "test.ts: const stubGateway = ...\n").unwrap();

        // Nothing signed off yet.
        assert!(matches!(standing(&t.0, "demo", "review").unwrap(), Standing::Absent));

        record(&t.0, "demo", "review", Decision::Approved, None, Some("stubs the LLM, not the unit".into())).unwrap();
        assert!(
            matches!(standing(&t.0, "demo", "review").unwrap(), Standing::Current { .. }),
            "an acknowledgement should stand while the flagged lines are unchanged"
        );

        // A newly added double changes the flags, so the sign-off no longer applies.
        std::fs::write(&flags, "test.ts: const stubGateway = ...\ntest.ts: jest.mock('./db')\n").unwrap();
        assert!(
            matches!(standing(&t.0, "demo", "review").unwrap(), Standing::Superseded { .. }),
            "a new mock must supersede the previous acknowledgement, not inherit it"
        );
    }

    #[test]
    fn review_signs_off_on_the_flags_not_the_spec() {
        let t = Tmp::new();
        assert!(artefact_path(&t.0, "demo", "review").ends_with("review-flags.txt"));
        assert!(STAGES.contains(&"review"));
    }
}
