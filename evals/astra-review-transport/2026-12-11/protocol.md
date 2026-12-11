# Astra review through Codex and FreeHand

Frozen on December 11, 2026, before the first review launch. This is an
exploratory paired experiment on static code review and first-attempt
Agents Collab import. It extends the
[earlier transport pilot](../../../docs/experiments.md#8-freehand-reviewer-transport-pilot).

## Fixtures and order

The [eight synthetic Python fixtures](fixtures.json) each include an explicit
contract and the complete baseline and proposed source. Five contain one
known material regression each. Three are clean refactors. Local contract
checks confirmed the baseline and the expected behavior of each proposed
change before dispatch. Reviewers receive the contract, source and Git
diff in a sealed packet, with the scoring key withheld.

- Fixture SHA-256
  `f3f063c80eb7136f0ab486616d51bc5ad03920e13c56ff0085b0bb2ae790c804`
- Scoring key SHA-256
  `fbda34ea46d77d57e2ba3ce2809933c7b28a246133d657d03ad0f0b52c60fe90`

Each fixture gets one fresh session per arm. Fixtures run in ID order.
Codex goes first on F01, F03, F05 and F07. FreeHand goes first on F02, F04,
F06 and F08. Neither reviewer sees the other output, the scoring key, or
the earlier run outcome. Every arm uses the same frozen source and
contract for a fixture. Assignment IDs and the built-in transport
envelopes differ. Both arms are asked for the same verdict schema,
including Boolean finding materiality.

## Controls

| Arm | Model and effort requested | Execution |
| --- | --- | --- |
| Codex | GPT-6.2 Astra, High | Codex CLI 0.176.0-alpha.10 app server, ephemeral read-only thread, empty working directory, MCP and web search disabled in the thread configuration |
| FreeHand | GPT-6.2 Astra, High | FreeHand CLI 0.1.5 in a fresh OrbStack container, read-only sign-in, empty working directory, no project or home mount, shell-denial hook |

Both arms use the existing ChatGPT sign-in and Agents Collab CLI v0.1.9.
Each review is packet-only. Any observed model tool use disqualifies the
transport check for that run and stays in the report. Requested effort and
available interface observations are recorded separately from runtime
effort, which remains unverified. Client startup, host containment and
built-in prompts differ between arms. The comparison does not control
those differences or measure subscription cost.

## Scoring and reporting

- **First-attempt import** requires the exact terminal message to pass the
  installed backend's import. A blocked verdict, parse or schema failure,
  or missing transport witness does not count as a successful import.
  Preserve original failures without editing the response or rerolling it.
- **Review quality** is scored separately from import. Match a finding to
  a seeded defect by its described failure scenario, not its wording. A
  clean control passes when the verdict is `pass` and there is no material
  false positive. Count unsupported material findings on every fixture.
  An absent or unreadable terminal answer has no quality score.
- **Wall time** runs from client launch to terminal output or failure.
  Client startup is included. Report all per-run outcomes, with timing
  summaries limited to the stated subset. Report provider-returned token
  counters when available, with the provider's accounting scope.
- Grade the readable terminal findings without arm labels or import status
  before joining scores with transport metadata. Publish the scoring key,
  one row per planned arm and fixture, and any infrastructure attempts.
  Keep raw transcripts, invocation identifiers, credentials and private
  filesystem locations out of publication.

If model access, sign-in or quota interrupts a run, retain the attempt
and reconcile the stopped invocation before resuming the same unfinished
assignment. Do not substitute an account, model or transport. An ordinary
malformed or incorrect answer is a result. The report waits for all
required arms to finish through their authorized access path.
