# Model reference and routing priorities

Use this reference to shortlist models for a job, then measure them on your
workflow. Model capabilities, availability, effort controls, and quotas depend
on the active interface and account. Provider specifications checked on
30 November 2026.

## Models and roles

The last column suggests roles to evaluate with an eligible transport. Profile
entries and task requirements determine the actual assignments.

| Model | Published specification and focus | Role to evaluate in Agents Collab |
| --- | --- | --- |
| GPT-6.2 Sol | OpenAI API has a 1,050,000-token context window and a 128,000-token output limit. OpenAI positions Sol for everyday coding and workflows. [Model documentation](https://developers.openai.com/api/docs/models/gpt-6.2-sol) · [Model selection](https://developers.openai.com/api/docs/guides/model-selection) | Lead an ordinary implementation or integration task when the host uses Sol. Use a fresh reviewer when independent review is required. |
| GPT-6.2 Astra | OpenAI API has a 1,050,000-token context window and a 128,000-token output limit. OpenAI positions Astra for demanding engineering and analysis. [Model documentation](https://developers.openai.com/api/docs/models/gpt-6.2-astra) · [Model selection](https://developers.openai.com/api/docs/guides/model-selection) | Review cross-file behavior, regression risks and interacting constraints using native delegation when available. |
| Claude Opus 5.5 | Claude API has a 1M-token context window and a 128K-token standard output limit. Anthropic highlights long-running coding and large refactors. [Claude Platform specification](https://platform.claude.com/docs/en/models/opus-5-5/overview) | Implement or repair substantial changes through Claude CLI, then assign independent review separately. |
| Claude Fable 5.2 | Claude API has a 1M-token context window and a 128K-token standard output limit. Anthropic lists long-running research and finished documents among its uses. [Claude Platform specification](https://platform.claude.com/docs/en/models/fable-5-2/overview) | Evaluate for demanding synthesis or prose where house style matters. Grade factual accuracy, voice and editing effort on representative samples. |
| Gemini 4 Neon | Google documents a shared 1,048,576-token context for input and output and thinking levels from Low through XHigh. [Google Cloud specification](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/4-neon) | Add a packet-only second opinion through Antigravity. Verify the packet fits the interface and the result passes the import checks. |
| Grok 4.7 | Cursor lists a 256K standard context and a 500K long-context option. Cursor Plus uses the 256K variant at fixed Medium and standard speed, with shared included usage across Cursor and Grok. [Cursor model specification](https://cursor.com/docs/models/grok-4-7) · [Plan and usage details](https://cursor.com/docs/models-and-pricing#included-usage) | Evaluate as an explicit packet-only reviewer for a bounded change. Use the account's exact available model ID and `interface-default` reasoning for `cursor-cli`. |

API context windows and output limits describe the documented interface. A CLI
can impose tighter controls or deliver a smaller packet. Agents Collab tracks
transport behavior separately, including one successful synthetic Cursor import
and observed prompt truncation in Antigravity. [Transport evidence](project-context.md#antigravity-and-cursor-reviewer-transports)

## Selected published benchmarks

Each row reflects a published report. Reports can combine results from different
harnesses. Keep the benchmark version, model version, effort and harness in
view when using these numbers. For review assignments, measure the accuracy
and incremental value of findings on your own packets.

| Benchmark | Published result | Report |
| --- | --- | --- |
| FrontierCode 2.0 | GPT-6.2 Sol came within 0.5 points of GPT-6.2 Astra, both at Max effort. | [OpenAI release evaluation](https://openai.com/index/introducing-gpt-6-2-astra-sol/) |
| FrontierSWE v2 | Claude Fable 5.2 scored 69.9% and Claude Opus 5.5 scored 62.3%. Anthropic used each model's highest available effort with safeguards on. | [Anthropic benchmarks](https://www.anthropic.com/claude/fable#benchmarks) |
| Terminal-Bench 4.1 | Cheating-adjusted accuracy was 65.2% for Gemini 4 Neon, 65.8% for Claude Opus 5.5, and 61.5% for GPT-6.2 Sol. The report sources Neon from Artificial Analysis using Antigravity CLI 1.5.9 and the other two scores from the official leaderboard. | [Google DeepMind model card](https://deepmind.google/models/model-cards/gemini-4-neon/) · [Evaluation methodology](https://deepmind.google/models/evals-methodology/gemini-4-neon/) |
| CursorBench 4.0 | Grok 4.7 scored 46.3% at XHigh and Grok 4.6 scored 40.4% at High. The Grok 4.7 result uses a different effort from Cursor Plus. | [Grok 4.7 release evaluation](https://x.ai/news/grok-4-7#model-improvements) |

## How a lead uses priorities

1. **Classify the work.** Identify the writer or reviewer job, the scope and
   the required checks. Apply binding requirements and explicit assignments or
   recipes before using profile defaults.
2. **Check eligibility.** Confirm the configured transport supports the role,
   the model is accessible, the packet can cover the relevant source, and the
   assignment meets any independence and timing requirements. The writer's
   own session does not count as independent review.
3. **Choose among eligible models.** Use first choice and alternate within each
   job, with opt-in for an explicit assignment or recipe. In v1, keep the
   default order in `review.candidates` and put deliberate pairs in
   `review.recipes`. A pair gets the same frozen artifact and separate initial
   reviews. Profile v1 uses an ordered list, and the lead applies discretion
   where the profile leaves a choice. A quota interruption preserves the
   unfinished assignment for an authorized decision. [Selection rules](../skills/agents-collab/references/configuration.md#choice-resolution)
4. **Update priorities from comparable runs.** Compare reviewers on the same
   clean change, single-file bug and cross-file regression. Record confirmed
   material findings, false alarms, successful imports, elapsed time and
   observable quota use. Hold one reviewer constant when comparing pairs and
   measure the second reviewer's added findings. Repeat on representative work
   before moving an opt-in reviewer into the default order.

For example, comparing Astra–Neon with Astra–Grok requires an Astra review and
separate Neon and Grok reviews of the same frozen packet. Use the Astra result
as the shared baseline for counting added findings.
