# Verify Grok Build native strict startup on macOS

## Status

Open. On December 12, 2026, Grok Build 1.0.106 refused native `strict`
startup in a fresh private workspace on macOS arm64. The packet-free
`inspect` command exited 1 because `/var/run/docker.sock` resolves through
an OrbStack symlink to a socket outside the native deny list.

The [opt-in migration](../plans/grok-build-migration.md#preview13-live-verification)
is complete for the verified macOS host sandbox. Use that
[fallback procedure](../../skills/agents-collab/references/review-protocol.md#verified-macos-host-sandbox-fallback)
for packet-only reviews on the affected setup.

## Next action

Retest packet-free native startup on a supported Grok Build release with
the same symlinked runtime socket. If it starts, run the isolation canaries
and one bounded synthetic review through the native sandbox.

## Done when

- Native `strict` startup succeeds on the affected setup and the runtime
  socket remains inaccessible.
- Canaries verify the filesystem and process boundaries, and a tool-free
  review passes the startup check, imports its original stream, and verifies
  the completed record.
- The migration plan records the tested version and outcome so the fallback
  can be retired on the verified setup.
