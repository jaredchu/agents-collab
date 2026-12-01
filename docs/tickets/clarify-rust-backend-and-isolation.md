# Clarify the Rust backend and reviewer isolation

## Status

Open. Ready for a documentation check.

## Scope

R1-Team identified two distinctions to preserve in short descriptions of
Agents Collab. The separately packaged Rust backend stores task records and
frozen inputs while the host runs and supervises collaborators. A fresh
reviewer session omits the supplied writer conversation and can still load
automatic context. Filesystem isolation requires separately established
controls.

Use the [CLI guide](../cli.md), [project boundaries](../project-context.md#boundaries),
and [review protocol](../../skills/agents-collab/references/review-protocol.md#context-and-permission-boundary)
as the sources for the documentation check.

## Done when

- Relevant summaries accurately describe the backend's recordkeeping role
  and the host's dispatch and supervision roles.
- Fresh sessions, controlled packets, tool restrictions, and filesystem
  isolation are described according to their actual guarantees.
- The review records affected wording and the evidence for any edits.

## Next action

Compare the README, guide, and public overview against the canonical CLI and
review protocol boundaries.
