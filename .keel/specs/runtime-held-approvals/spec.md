---
id: SPEC-0024
slug: runtime-held-approvals
schema: keel.spec/1
status: approved
scope:
- src/approval.rs
- src/cmd/approve.rs
- src/evidence/mod.rs
- src/runtime/mod.rs
- tests/runtime_approvals.rs
- docs/decisions/0003-*.md
budget:
  criteria: 9
  lines: 300
---

# Approvals held by the runtime, where the agent cannot write them

## Context

`approval::record_with` appends every decision to
`.keel/specs/<slug>/approvals.jsonl` in the working tree, and `history`
reads it back from there. Every reader of a decision (`latest`, `standing`,
G1, G3, `next`, `report`, `metrics`) goes through `history`, so that one
file is what decides whether a stage is approved. `by` comes from
`git config user.name`, falling back to `$USER`.

Under a runtime such as moor, the agent that builds the spec shares that
working tree and has a shell (the claude-code and copilot drivers both
allow it). Nothing stops it running `keel approve <slug> --stage plan`
itself: the entry it writes is indistinguishable from the operator's, and
the gates accept it. Reproduced with keel 0.10.0 in a scratch repo, and the
code path is unchanged in 0.14.1. moor's ADR-0018 makes closing this the
first prerequisite for any autonomy.

keel can't stop a process that shares its user and directory. What it can
do is follow `KEEL_RUNTIME_ATTESTATION`'s pattern: read decisions from a
location the runtime names and controls, and leave the permission to write
there to the operating system. The runtime makes the location writable only
by a user the agent isn't.

## Acceptance criteria

### AC-1 a runtime-named directory replaces the workspace log

WHILE `KEEL_RUNTIME_APPROVALS` names a directory THE SYSTEM SHALL read a
spec's approval history only from `<dir>/<slug>.jsonl`, and SHALL treat a
missing file as no decisions.

oracle: cmd `cargo test --test runtime_approvals history_is_read_from_the_runtime_directory` exit 0

### AC-2 a decision written in the workspace is ignored under a runtime

IF `KEEL_RUNTIME_APPROVALS` is set and `.keel/specs/<slug>/approvals.jsonl`
holds an approval for a stage THEN THE SYSTEM SHALL report that stage's
standing as absent, unless the runtime log approves it.

oracle: cmd `cargo test --test runtime_approvals a_workspace_approval_does_not_count_under_a_runtime` exit 0

### AC-3 recording writes to the runtime log and nowhere else

WHEN `keel approve`, `keel approve --reject` or an abandonment records a
decision while `KEEL_RUNTIME_APPROVALS` is set THE SYSTEM SHALL append it
to `<dir>/<slug>.jsonl` and SHALL NOT create or modify
`.keel/specs/<slug>/approvals.jsonl`.

oracle: cmd `cargo test --test runtime_approvals recording_appends_to_the_runtime_log_only` exit 0

### AC-4 an unwritable runtime log fails closed

IF the runtime log cannot be opened for append THEN THE SYSTEM SHALL exit
non-zero naming the path, and SHALL append no decision and no chain entry.

oracle: cmd `cargo test --test runtime_approvals an_unwritable_runtime_log_records_nothing` exit 0

### AC-5 the runtime names the approver

WHERE `KEEL_APPROVER` is set together with `KEEL_RUNTIME_APPROVALS` THE
SYSTEM SHALL record its value as the decision's `by`, in place of
`git config user.name` and `$USER`.

oracle: cmd `cargo test --test runtime_approvals by_comes_from_keel_approver` exit 0

### AC-6 a bundle carries the decisions that counted

WHEN `keel bundle` exports a run while `KEEL_RUNTIME_APPROVALS` is set THE
SYSTEM SHALL write the runtime log's bytes as the member
`<slug>/approvals.jsonl`, not the workspace file's.

oracle: cmd `cargo test --test runtime_approvals a_bundle_carries_the_runtime_log` exit 0

### AC-7 nothing changes without a runtime

WHILE `KEEL_RUNTIME_APPROVALS` is unset THE SYSTEM SHALL read and write
`.keel/specs/<slug>/approvals.jsonl` exactly as before.

oracle: cmd `cargo test --quiet` exit 0

### AC-8 the approval source is visible

WHEN `keel approve` records a decision THE SYSTEM SHALL print the path it
appended to, which is the runtime log when `KEEL_RUNTIME_APPROVALS` is set.

oracle: cmd `cargo test --test runtime_approvals approve_prints_the_runtime_path` exit 0

### AC-9 the decision is recorded

THE SYSTEM SHALL add `docs/decisions/0003-*.md` stating that under a
runtime, approvals are read from and written to a runtime-named location,
and that write permission there is the runtime's to enforce, not keel's.

oracle: cmd `ls docs/decisions/0003-*.md` exit 0

## Out of scope

- Enforcing who may write the runtime directory. That is the runtime's
  job: moor makes it root-owned in a tmpfs.
- Migrating decisions from an existing workspace log into a runtime log.
  The runtime decides whether to carry them over.
- Signing approvals. The chain entry and the runtime's own log already
  attribute them, and signatures belong with `signed-bundles`.
- Gate verdicts and run evidence in the workspace. Those are verified
  against the chain, which the runtime holds.
