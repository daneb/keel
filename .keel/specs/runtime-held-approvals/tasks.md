---
id: TASKS-0024
slug: runtime-held-approvals
schema: keel.tasks/1
---

# Tasks

### T-1 the approval log moves to the runtime's directory
- criteria: AC-1, AC-2, AC-3, AC-7, AC-8
- files: src/approval.rs, src/cmd/approve.rs, tests/runtime_approvals.rs
- budget: 120
- exit: `cargo test --test runtime_approvals history_is_read_from_the_runtime_directory a_workspace_approval_does_not_count_under_a_runtime recording_appends_to_the_runtime_log_only approve_prints_the_runtime_path` exits 0, and `cargo test --quiet` exits 0

### T-2 an unwritable runtime log fails closed, and the runtime names the approver
- criteria: AC-4, AC-5
- files: src/approval.rs, tests/runtime_approvals.rs
- depends_on: T-1
- budget: 70
- exit: `cargo test --test runtime_approvals an_unwritable_runtime_log_records_nothing by_comes_from_keel_approver` exits 0

### T-3 a bundle carries the runtime log
- criteria: AC-6
- files: src/evidence/mod.rs, tests/runtime_approvals.rs
- depends_on: T-2
- budget: 60
- exit: `cargo test --test runtime_approvals a_bundle_carries_the_runtime_log` exits 0

### T-4 ADR 0003 records the decision
- criteria: AC-9
- files: docs/decisions/0003-runtime-held-approvals.md
- depends_on: T-1
- budget: 40
- exit: `ls docs/decisions/0003-*.md` exits 0
