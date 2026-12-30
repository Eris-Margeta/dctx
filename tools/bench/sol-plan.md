<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Sol integration protocol

Reuse the [30 registered Rust questions](agent-plan.md) as an integration
regression set. These are familiar cases. This study cannot establish the
general agent release gate or replace the original local-model result.

Use Codex CLI with ChatGPT authentication, GPT-6.2 Sol, low reasoning effort,
read-only sandbox, no web search, memories or subagents, and a fresh ephemeral
session per batch. Only run with explicit permission for cloud inference on
the pinned public inputs. Never send a project checkout supplied by a caller.
A batch contains all ten questions on one project in registered order. Require
one invocation of a fixed local observation command, no alternatives, then
a JSON list of ordered [relative file path, non-generic argument count] pairs.
No retries. Compare full ripgrep plus sed to one dctx signature stream.
The shell and full dctx answers are byte-identical in the source study, so
skip a duplicate full-body arm. Also evaluate facts locally with zero calls.

Fix three rounds in project order, alternating the first arm by project and
round. Stop after 18 independent sessions (180 answers) or on infrastructure
failure. Charge malformed, wrong and incomplete attempts. Never infer zero
usage when telemetry is missing. Require exact answers and citations and
one successful observation per batch for a clean integration pass. Measure
end-to-end elapsed time including CLI and tool startup. Capture actual
provider input, cached input, output and reasoning tokens for each session.
Reasoning is included in output. Cached input is a subset of input. Report
observed cache economics and a common all-uncached sensitivity calculation.
Use [standard Sol rates](https://openai.com/index/introducing-gpt-6-2-astra-sol/)
of $2 input, $0.10 cached input and $10 output per million tokens, as a
dollar equivalent only. Subscription charges and machine costs are separate.
No inference by the engine. Provider caching is uncontrolled.

Evaluate exactness and report paired batch timings descriptively. A project
batch is the unit of execution. Three projects and one model configuration
do not establish performance across projects, general coding or deployments.
