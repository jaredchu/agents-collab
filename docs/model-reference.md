# Model reference and routing priorities

Use this reference to shortlist models for a job, then measure them on your
workflow. Model capabilities, availability, effort controls, and quotas depend
on the active interface and account. Provider specifications checked on
30 November 2026, except the Opus 5.6 row checked on 22 December 2026.

## Models and roles

The capabilities column describes the named provider API. For a task in
Agents Collab, check the [transport's supported inputs and tools](#agents-collab-transport-capabilities)
before choosing a model. Profile entries and task requirements determine the
actual assignments.

| Model | Published specification and focus | Published capabilities | Role to evaluate in Agents Collab |
| --- | --- | --- | --- |
| GPT-6.2 Sol | OpenAI API has a 1,050,000-token context window and a 128,000-token output limit. OpenAI positions Sol for everyday coding and workflows. [Model selection](https://developers.openai.com/api/docs/guides/model-selection) | Text and image input, text output, function calling and structured outputs. The Responses API can pass PDF text and page images to image-capable models. [Sol specification](https://developers.openai.com/api/docs/models/gpt-6.2-sol) · [OpenAI file inputs](https://developers.openai.com/api/docs/guides/file-inputs#how-it-works) | Lead an ordinary implementation or integration task when the host uses Sol. Use a fresh reviewer when independent review is required. |
| GPT-6.2 Astra | OpenAI API has a 1,050,000-token context window and a 128,000-token output limit. OpenAI positions Astra for demanding engineering and analysis. [Model selection](https://developers.openai.com/api/docs/guides/model-selection) | Text and image input, text output, function calling and structured outputs. The Responses API can pass PDF text and page images. [Astra specification](https://developers.openai.com/api/docs/models/gpt-6.2-astra) · [OpenAI file inputs](https://developers.openai.com/api/docs/guides/file-inputs#how-it-works) | Review cross-file behavior, regression risks and interacting constraints using native delegation when available. |
| Claude Opus 5.6 | [Claude API specification](https://platform.claude.com/docs/en/models/opus-5-6/overview): `claude-opus-5-6`, 1M-token context, 128K-token maximum output. | Text and image inputs, text output. API tool support not evaluated here. | Evaluate as a packet-only code reviewer. [Synthetic review check](../evals/opus-56-review/2026-12-22/results.md): Claude Code 2.1.346 emitted `unrecognized_model` even though initialization, responses and usage agreed on the requested model. Two [short probes](radar.md) on 2.1.354 showed no warning; these did not repeat the study. |
| Claude Opus 5.5 | Claude API has a 1M-token context window and a 128K-token standard output limit. Anthropic highlights long-running coding and large refactors. [Claude Platform specification](https://platform.claude.com/docs/en/models/opus-5-5/overview) | Text and image input, text output, PDF processing and tool use in the Claude API. [Claude models](https://platform.claude.com/docs/en/models/overview#latest-models) · [PDF support](https://platform.claude.com/docs/en/build-with-claude/pdf-support#supported-platforms-and-models) | Implement or repair substantial changes through Claude CLI, then assign independent review separately. |
| Claude Fable 5.2 | Claude API has a 1M-token context window and a 128K-token standard output limit. Anthropic lists long-running research and finished documents among its uses. [Claude Platform specification](https://platform.claude.com/docs/en/models/fable-5-2/overview) | Text and image input, text output, PDF processing and tool use in the Claude API. [Claude models](https://platform.claude.com/docs/en/models/overview#latest-models) · [PDF support](https://platform.claude.com/docs/en/build-with-claude/pdf-support#supported-platforms-and-models) | Evaluate for demanding synthesis or prose where house style matters. Grade factual accuracy, voice and editing effort on representative samples. |
| Gemini 4 Neon | Google documents a shared 1,048,576-token context for input and output and thinking levels from Low through XHigh. [Google Cloud specification](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/4-neon) | Text output and input for text, images, audio, video, PDFs, and supported Office and OpenDocument files. The Google API supports native video understanding, including video with audio, plus function calling and structured output. [Neon modalities and tools](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/4-neon) | Add a packet-only second opinion through Antigravity. Verify the packet fits the interface and the result passes the import checks. |
| Grok 4.7 | The xAI API lists a 500K-token context window. Grok Build 1.0.96 exposed the same model ID during the pilot. The usable Build packet limit remains unverified. [API model specification](https://docs.x.ai/developers/models/grok-4.7) · [Grok Build CLI](https://docs.x.ai/build/overview) | The xAI API supports text and image input, text output, function calling and structured outputs. [Grok specification](https://docs.x.ai/developers/models/grok-4.7) | Evaluate as an explicit packet-only reviewer for a bounded change through `grok-build-cli`. Check the exact model, effort support and sandbox before sending the packet. [Grok Build pilot](plans/grok-build-migration.md#2-verify-and-add-packet-only-reviews) |

## Agents Collab transport capabilities

Delegated handoffs carry instructions and UTF-8 source text. The workflow has
no attachment field for images, audio, video or binary documents. A transcript
or other text extract can travel in the packet, with its source and limitations
recorded. For authorized supporting files inspected outside the packet, record
their revisions or hashes in the review evidence. CLI-backed reviews prompt
for JSON in the terminal reply and validate it in Agents Collab after delivery.

| Configured transport | Roles | Inputs and tools available to the assignment |
| --- | --- | --- |
| `host` | Current lead and, when selected, writer | Uses the interactive lead's context and tools. Freehand is the primary lead for explicit review of an existing change. An attachment in the lead's session is outside the delegated packet, and the lead does not count as an independent reviewer. [Profile fields](../skills/agents-collab/references/configuration.md#fields) |
| `codex-native` | Writer or independent reviewer | Requires native delegation, unavailable from a Freehand lead. The native host can expose file and shell tools for authorized inspection, focused checks and scoped writer edits. An image-viewing tool, where available and permitted, can inspect a local supporting image. [Native context and permissions](../skills/agents-collab/references/review-protocol.md#context-and-permission-boundary) |
| `claude-cli` | Writer or independent reviewer | Review receives UTF-8 text on stdin. A review can stay packet-only or inspect a frozen snapshot or project. When permitted, Claude Code's `Read` tool can inspect supported local images and PDFs. A writer can use permitted edit and test tools in the assigned checkout. [Claude review](../skills/agents-collab/references/review-protocol.md#fresh-claude-cli-review) · [Claude writer](../skills/agents-collab/references/review-protocol.md#claude-cli-writer) · [Claude Code Read tool](https://code.claude.com/docs/en/tools-reference#read-tool-behavior) |
| `antigravity-cli` | Packet-only reviewer with the CLI backend | Sends one text `content` field in a JSON stdin event and configures per-run denials for file, shell, web and MCP operations. Neon can review source text or a supplied transcript through this path. Native video, audio, image and document inputs are outside the handoff. [Antigravity review](../skills/agents-collab/references/review-protocol.md#fresh-antigravity-cli-review) |
| `grok-build-cli` | Packet-only reviewer with the CLI backend | Sends a UTF-8 prompt file under restricted headless settings. The importer checks the matching session, empty tools and MCP lists, exact terminal result and packet witnesses. [Grok Build review](../skills/agents-collab/references/review-protocol.md#fresh-grok-build-cli-review) |
| `antigravity-cli-writer` | Explicit supervised writer with CLI records | Requires a compatible scope contract, isolated guest, one-time approval, host checks and independent review. [Supervised procedure](cli.md#run-and-complete-a-supervised-antigravity-writer) |
| `grok-build-writer` | Explicit experimental writer with CLI records | The host checks the proposal, approves scoped edits and runs separate checks. [Tested setup](cli.md#run-and-complete-an-authenticated-grok-writer-proposal) |
| `freehand-cli` | Experimental writer or packet-only reviewer with the CLI backend | Reads UTF-8 on stdin. The engine checks host-captured NDJSON, a fresh invocation, the requested model and exact result bytes. The host supplies containment and verifies the writer's changes separately. [FreeHand writer](../skills/agents-collab/references/review-protocol.md#freehand-cli-writer) · [FreeHand review](../skills/agents-collab/references/review-protocol.md#fresh-freehand-cli-review) |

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
2. **Check eligibility.** Confirm the configured transport supports the role
   and the required input types, the model is accessible, the packet can cover
   the relevant source, and the assignment meets any independence and timing
   requirements. The writer's own session does not count as independent review.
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
