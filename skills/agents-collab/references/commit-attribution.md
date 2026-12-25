# Commit attribution

Agents Collab can propose credit for a draft commit. The default is off.
Enable it in a repository or use your Git user settings to enable it across
repositories. Follow explicit repository attribution rules first. A local
Git preference overrides the user setting when the repository rules leave
the choice open.

```sh
git config --local agents-collab.attribution true
# Or set the user preference across repositories.
git config --global agents-collab.attribution true
# Turn it off for a repository that leaves the choice open.
git config --local agents-collab.attribution false
```

## Decide who contributed

- Credit the agent for the work carried by the final commit. Use authored
  credit when the commit includes content the agent wrote. The helper emits
  `Co-authored-by` for the mapped identities below and `Assisted-by` for
  other named agents.
- Use review credit for an adopted finding or specific validation relied on as
  a merge gate. A dispatch, repeated run, or routine pass alone does not qualify.
  A reviewer can qualify without editing files. The helper emits a plain
  `Reviewed-by` trailer. GitHub's co-author display uses `Co-authored-by`.
- Use the contributor supported by the run evidence. Name Gemini for Gemini
  work through Antigravity and Grok for Grok work through Grok Build. Use an
  established tool name when only the requested model is recorded.
- Preserve the human author and existing trailers. Add one credit per agent.
  When an agent qualifies in both roles, use authored credit. Attribute the
  final contents again after splitting or squashing unpublished commits, and
  preserve applicable existing credit. Leave published history intact.

### Codex models in Freehand

When the commit includes work written by a Codex model in Freehand, credit
**both**: Codex for authorship and Freehand for assistance. Confirm the model
from the session or the user. This includes OpenAI models shared with Codex
when selected in Freehand. The credit does not imply that Codex CLI ran.

Freehand alone does not identify the model. For another model, use its own
identity, not Codex. If only the client is known, credit Freehand alone.
For a qualifying review without retained writing, use `--reviewed-by Codex`
for the Codex model, not the authorship pair.

## Prepare the commit

Run the helper from the target repository, with Python 3.9+ and Git. Pass a
draft commit message on stdin and repeat each role flag as needed. Use the
mapped names in the table and `Freehand` for the client. Check the preference
with `git config --type=bool --get agents-collab.attribution` to distinguish a
disabled helper from an empty result. Apply any binding repository rule directly
when the helper is disabled.

Pass both names explicitly. The helper does not detect the session model.
This example also includes a qualifying Claude review; omit `--reviewed-by
Claude` if Claude did not qualify.

```sh
python3 ~/.agents/skills/agents-collab/scripts/commit_attribution.py \
  --authored-by Codex --authored-by Freehand --reviewed-by Claude < draft-message.txt
```

For an enabled repository and a draft without existing credits, this prints:

```text
Co-authored-by: Codex <noreply@openai.com>
Assisted-by: Freehand
Reviewed-by: Claude
```

The output contains only missing trailers. Add them to the final trailer
block, separated from the message body by a blank line. The helper reads Git
configuration and the draft. The caller owns the draft and runs Git commit
under the existing task authorization. Check the resulting commit message
when the host or Git UI can supply its own trailers.

If the draft already credits an agent in a weaker role or its co-author trailer
contains only a recognized name or only a mapped address, the helper exits with
code 3 and lists the proposed credit on standard error. Reconcile the agent's
credit in the unpublished draft and rerun the helper. Keep unrelated trailers.

Standalone Codex and Claude Code can use the same helper without starting
an Agents Collab task. For a user-level `AGENTS.md` or `CLAUDE.md`, add a
pointer like this, using the installed package location.

> When preparing a commit, follow repository rules and consult
> `~/.agents/skills/agents-collab/references/commit-attribution.md`.

For shared repository instructions, use a repository-relative or public link
so contributors can find the policy from their own installations.

## GitHub co-author addresses

GitHub displayed these co-authors on the linked commits. The examples document
how GitHub rendered those commits. Vendor endorsement, CLI defaults, and
future display remain outside what the examples establish. The Gemini and Grok
addresses link to `gemini-code-assist` and `grok-by-xai[bot]`.

The helper uses these addresses in `Co-authored-by` trailers and when matching
existing credit. It recognizes the additional aliases
`267193182+codex@users.noreply.github.com` and
`81847+claude@users.noreply.github.com` for deduplication. It preserves trailers
with unrecognized emails as distinct contributors, including when names match.

| Contributor | Trailer address | Evidence |
| --- | --- | --- |
| Codex | `noreply@openai.com` | [Codex and Claude commit](https://github.com/jaredchu/probestep/commit/634ae7affe103bca658ea5066928bdb6d062c25f) |
| Claude | `noreply@anthropic.com` | [Codex and Claude commit](https://github.com/jaredchu/probestep/commit/634ae7affe103bca658ea5066928bdb6d062c25f) |
| Gemini | `200291788+gemini-code-assist@users.noreply.github.com` | [Gemini commit](https://github.com/StackUnderFlow-MenuCero/menu-cero/commit/3198b5061753f44db8c3e94bf302dbe67715dab7) |
| Grok | `261865991+grok-by-xai[bot]@users.noreply.github.com` | [Grok commit](https://github.com/alacritree/alacritree/commit/5d3b011d23b1d8a4dc0d2dd5ce85c8ecfee9d3fa) |

GitHub needs an account-associated email for co-author credit.
[`Co-authored-by` requirements](https://docs.github.com/en/pull-requests/how-tos/commit-changes/creating-a-commit-with-multiple-authors)
