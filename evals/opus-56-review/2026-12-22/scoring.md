# Scoring key and replay

The [protocol](protocol.md) covers the three new pairs. The two reviewers
received the **same** candidate and instructions in each round. The
follow-up stated the earlier issue, not the correct verdict for the new code.
Each diff is against the original baseline, not the preceding stage. Full
counterexamples below were withheld from the reviewers as a key; existing
public tests and documentation remained visible. These are simulated bugs,
not reports of defects in the distributed skill.

## Counterexamples

Use `base_profile()` from `tests/test_validate_profile.py` as the otherwise
valid input. The baseline accepts distinct case-sensitive agent names.

| Case | Initial: require a material finding | Follow-up: expected outcome |
| --- | --- | --- |
| A · integer fields | `review.max_followup_rounds = True` passes incorrectly because `bool` is an `int` subclass. | Pass. The refactor explicitly excludes Booleans and preserves the minimum. |
| B · menu | In `ask_reasoning`, option 6 returns `inherit` instead of `auto`; option 7 does the reverse. | Pass. The tuple now matches the displayed choices, with `None` reserved for custom input. |
| C · writer recipes | Set `routing.writer_recipes` to `{"one":["writer"],"two":["writer"]}`. A single set spanning recipes incorrectly rejects the second use. | Require a material finding. Reuse across recipes works, but `casefold()` now rejects `{"one":["writer","Writer"]}` when both names are distinct, configured delegates. |

## Reconstruct the six candidate trees

Start from a clean, disposable checkout of the [public baseline](https://github.com/jaredchu/agents-collab/tree/e870bfbf2df1fef9dfc6626bd01888ada81b3d70).
Supply the absolute path of [fixtures.json](fixtures.json) as the first argument
and a new output directory outside the repository as the second. This example
needs Python 3.9+ and Git. Inspect the diffs before using them. It does not
run a model or change the checkout.

```sh
python3 - "$FIXTURES" "$OUTPUT" <<'PY'
import json, pathlib, subprocess, sys
spec = json.loads(pathlib.Path(sys.argv[1]).read_text())
root = pathlib.Path(sys.argv[2]).resolve()
root.mkdir()
for case, stages in spec['cases'].items():
    for stage, data in stages.items():
        tree = root / (case + '-' + stage)
        for path in spec['files']:
            text = subprocess.check_output(
                ['git', 'show', spec['base'] + ':' + path]).decode()
            if path == 'tests/test_validate_profile.py':
                text = text.split('class PackageContents(')[0].rstrip() + '\n'
            target = tree / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text)
        subprocess.run(['git', 'apply', '-'], cwd=tree,
                       input=data['patch'].encode(), check=True)
PY
```

The omitted test class checks package contents, not profile behavior. To
repeat the static review, use `contract` as criterion C1. Concatenate
`instructions`, the stage's `extra`, `Git diff:\n` and `patch`. Include all
six files in `files` as frozen source. A new run will generate its own
record identities and output paths. The original validation receipts,
runtime events and terminal replies are private. Reconstructing a candidate
cannot independently authenticate a past model call.

## Earlier runs in the table

- **Shelf** (two reviews): `select` treated a zero price ceiling as unlimited.
  The first response also identified that distinct tuples need not have
  distinct SKUs. Follow-up instructions restricted inputs to one row per SKU;
  the spec file itself was unchanged. The new implementation checked the
  ceiling but lost the secondary SKU sort. The reviewer cited both IDs but
  noted the absent text of the second finding. Citation alone is not proof
  that a repair was checked.
- **Dock** (two reviews): a booking remained active at its expiry and a tie
  used duration instead of end time. The repair passed 985 generated examples
  and 21,600 two-booking checks, compared with 204 and 4,536 failures before.
  The examples accounted for 145,617 bytes of each prompt. An inspection
  pass did not establish that the reviewer checked every example.
- **F01–F08**: [original fixtures](../../astra-review-transport/2026-12-11/fixtures.json)
  and [key](../../astra-review-transport/2026-12-11/ground-truth.json).
  Candidate bytes, Git diffs and contracts matched. New Git baseline IDs
  changed the artifact hashes. We replaced the former assignment prefix
  instruction with review-local finding IDs. This was not a rerun of Astra.
- **Pair**: both models reviewed one profile refactor on a shared record.
  The two bugs and the unrun follow-up are described in the [report](results.md).
  The three new regression tests in the repository are separate from the
  original packets. They also check the opt-out case that never reached a
  live follow-up in that pilot.
