<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Preregistered local tool-use experiment

Freeze this plan before the first inference. Reuse the four pinned trees in
[the original experiment](../../docs/REAL-PROJECTS.md). Use these 30 additional
functions across three projects, excluding every tuning question. The integer
after each name is the hand-checked number of named arguments. The expected
path comes from the unique header in the frozen archive. Each answer must
give both the exact project-relative path and the count.

| Crate | Cases in order |
|---|---|
| dctx | validate_segment 1, parse_count_ceiling 3, records_ceiling 0, entries_ceiling 0, parse_source_ceiling 1, source_ceiling 0, encode_answer_with 3, encode_text 3, by_tag 1, schema 0 |
| memchr | is_prefix 2, is_suffix 2, is_equal 2, memrchr 2, memchr2 3, memrchr2 3, memrchr3 4, memchr_iter 2, memrchr_iter 2, memchr2_iter 3 |
| serde_json | from_reader 1, from_str 1, nonzero 2, parse_concise_float 2, parse_truncated_float 3, to_raw_value 1, to_writer 2, to_writer_pretty 2, to_vec_pretty 1, to_string 1 |

Use Qwen3-0.6B Q8_0 locally with thinking off, greedy decoding and no prompt
reuse. A constrained agent issues one name lookup then answers from the tool
result in an isolated conversation. Use the same instructions and encoding
for every route. No arbitrary model command may execute. Charge both calls
including the second turn's repeated prompt. A wrong tool request fails that
attempt. No repair turns. Compare full ripgrep plus sed, full resident dctx
and signature-only resident dctx. Three cyclic orderings per task. Stop at
270 attempts or an infrastructure failure. Keep all failures, including
unanswered questions. Disclose missing usage and withhold cost claims if
usage is incomplete. Keep the model resident and start fresh tool sessions
per task. These are narrow lookup tasks, not project-completion benchmarks.

Use the [model-specific reference rate](https://www.boardwalk.cloud/docs/models/Qwen/Qwen3-0.6B)
of USD 0.05 per million input tokens and USD 0.15 per million generated
tokens. No prompt-cache discount. This is a fixed conversion for comparison
only. A local quantized model has no provider invoice, and electricity and
equipment amortization are separate. Report the exact weights, runtime,
mode, token counts, elapsed time, cost per attempt and per accepted answer.
Use paired bootstrap sampling within project per the
[existing criteria](../../docs/design/evidence-v1/ACCEPTANCE.md#b4-quality-and-economics).
No automatic default or integration change follows from this sample.
