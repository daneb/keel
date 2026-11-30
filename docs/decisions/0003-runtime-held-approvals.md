# ADR-0003: Under a runtime, approvals live where the runtime puts them

**Status:** Accepted
**Date:** 2026-11-30

## Context

An approval is only worth what it costs to forge. keel appends every
decision to `.keel/specs/<slug>/approvals.jsonl` in the working tree and
takes `by` from `git config user.name`. Under a runtime such as Moor, the
agent that builds the spec shares that working tree and has a shell, and the
runtime forwards the operator's git identity into the sandbox. So the agent
can run `keel approve <slug> --stage plan` and write an entry that names the
operator and passes every gate. The record says a human decided when none
did.

keel cannot stop this by itself: a process with keel's user and directory
can do anything keel can. ADR-0001 met the same problem for the chain and
answered it by who holds the pen, not by hashing.

## Decision

1. **The runtime names the location.** When `KEEL_RUNTIME_APPROVALS` names a
   directory, keel reads a spec's decisions only from `<dir>/<slug>.jsonl` and
   appends only there. The workspace log is ignored, whatever it holds: under
   a runtime it is exactly what the agent could have written.

2. **Write permission is the runtime's to enforce, not keel's.** keel does not
   create the directory or check who owns it. The runtime makes it writable
   only by a user the agent is not (Moor: a root-owned tmpfs at
   `/run/moor/approvals`, recorded by `docker exec -u root`). If keel can't
   append, it fails, names the path, and writes no chain entry: a decision
   that didn't land must not look as if it did.

3. **The runtime names the approver.** With the directory set,
   `KEEL_APPROVER` is the decision's `by`. Inside a sandbox, git's
   `user.name` is whatever was forwarded, which the agent can claim as well.
   Without the directory, `KEEL_APPROVER` is ignored.

4. **The bundle ships the decisions that counted.** `keel export` writes the
   runtime log's bytes as `<slug>/approvals.jsonl`, so a verifier checks the
   log the gates read, not a workspace file under the same name.

5. **Nothing changes without a runtime.** With the variable unset, keel reads
   and writes the workspace log exactly as before.

## Consequences

- A runtime that sets the variable keeps the log: it persists and restores
  it across restarts, as Moor does from a host copy. One that forgets to
  make the directory gets approvals that always fail, never ones that
  silently succeed.
- Workspace decisions made before a runtime set the variable stop counting.
  Carrying them over is the runtime's call: only it can tell an operator's
  decision from an agent's.
- Integration tests spawn keel with the parent's environment, so
  `tests/support.rs::sanitize_env` must strip both variables before keel's
  own tests run inside a runtime that sets them.
