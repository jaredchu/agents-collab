# Verify Grok Build native strict startup on macOS

## Status

Open. On December 12, 2026, Grok Build 1.0.106 refused native `strict`
startup in a fresh private workspace on macOS arm64. The packet-free
`inspect` command exited 1 because `/var/run/docker.sock` resolves through
an OrbStack symlink to a socket outside the native deny list.

The December 13 retest on the same version and socket configuration
also exited 1 with empty stdout. It used a new private home and workspace
and sent no review packet.

The [opt-in migration](../plans/grok-build-migration.md#preview13-live-verification)
is complete for the verified macOS host sandbox. Use that
[fallback procedure](../../skills/agents-collab/references/review-protocol.md#verified-macos-host-sandbox-fallback)
for packet-only reviews on the affected setup.

The December 15 packet-free recheck on 1.0.106 reproduced the OrbStack
socket refusal in a fresh private workspace and home. The native inspection
exited 1 with empty stdout. The host socket configuration was not changed.

On December 16, the [release recheck](transport-08-release-regression.md#december-16-grok-build-compatibility-recheck)
reproduced the same packet-free refusal on 1.0.106 with automatic updates
disabled and fresh private directories. Neither the host socket nor client
settings changed. Offline tests and historical replay do not qualify native
startup.

## Next action

Retest packet-free native startup on a newer supported Grok Build release with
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
