# Clarify what the subscription status CLI can verify

## Status

Completed. The [CLI guide](../cli.md#subscription-status) and
[subscription status plan](../plans/live-subscription-status-cli.md#scope)
now distinguish provider status observations from profile validation,
access to an individual model, and successful model execution.

## Scope

R1-Team found that the phrase “verify live access” could promise more than
the [subscription CLI plan](../plans/live-subscription-status-cli.md) covers.
The [README](../../README.md) already documents the setup wizard and validator
as structural checks. Carry that distinction into the description of the
planned command and its eventual user-facing help.

Use [provider discovery](subscription-status-discovery.md) for interface
capability evidence and [integration verification](subscription-status-verification.md)
for actual command results.

## Done when

- The description distinguishes profile validation, sign-in, entitlement,
  quota, access to an individual model, and successful model execution.
- Available fields are attributed to their provider status surfaces.
  Unverified fields remain explicitly unknown.
- Planned capabilities are labeled as planned until the command is verified.
  The wording preserves the existing implementation and verification scope.

## Outcome

On December 14, Antigravity CLI 1.5.30 authored replacement wording in
one authenticated read-only Gemini 4 Neon review. The lead applied the
wording, reflowed the paragraphs and corrected the plan's reference to
the implemented command. The original terminal response imported with
its byte digest and completed without a tool step. Provider coverage
and command behavior stay defined by the existing verification.
