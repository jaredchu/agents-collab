# Clarify what the subscription status CLI can verify

## Status

Open. Wording can be reviewed now. Provider-specific claims depend on
[status discovery](subscription-status-discovery.md).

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

## Next action

Review the plan and introductory wording for broad access claims, then use
the discovery results before naming any provider-specific fields.
