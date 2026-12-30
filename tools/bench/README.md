<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Benchmarks

The default workloads run locally. Only the explicit cloud experiment
below invokes a hosted model.

## Function discovery, recovery and local inference

Start with the `out`, `py` and `cases` setup in the next section. Use a
fresh output directory for each run. These experiments never time Git,
fixture setup, integrity checks or copying the tools between machines.
Use the same ripgrep executable throughout one comparison.

```sh
rev=2d585c8e25179666dcd648a2560cd33540a131bf
mkdir "$out/$rev"
git archive "$rev" | tar -xf - -C "$out/$rev"
(cd "$out/$rev" && DCTX_GIT_SHA="$rev" cargo build --locked --offline --release -p dctx-cli)
bin="$out/$rev/target/release/dctx-cli"
rg_bin=$(command -v rg)
"$py" tools/bench/agent_cases.py "$out/cases" > "$out/extra.json"
"$py" tools/bench/find_compare.py --dctx "$bin" --rg "$rg_bin" --cases "$out/cases" \
  --manifest docs/research/real-v1/macos.json --stream --signature --single --output "$out/ten.json"
"$py" tools/bench/find_compare.py --dctx "$bin" --rg "$rg_bin" --cases "$out/cases" \
  --manifest "$out/extra.json" --stream --single --facts --blocks 3 --warm 3 --output "$out/thirty.json"
"$py" tools/bench/peer_replay.py --binary "$bin"
python3 -B -m unittest discover -s tools/bench/tests -p test_finder.py
```

`peer_replay.py` uses two temporary projects. For distinct machines append
`--peer` and a trusted stdio command that runs the same script with
`--binary PATH --serve` on the second host. Pin the remote executable and
authenticate the transport first. Never substitute untrusted model text.
The drop operation discards a completed reply and terminates the child. No
host network settings are changed. This does not simulate a TCP partition.

For the earlier runs, the release builds used revisions `5009c42b`,
`9e6ce6f6`, `b0b79421` and `d895a176` in that order. Use the script at the
matching revision for step samples. Each step adds one of `--stream`,
`--signature` and `--single` to the initial two methods. For the first
fleet comparison use `b0b79421` without `--single` for ten, then the
`d895a176` harness for thirty. The first two fleet passes omit `--facts`.
From `57094691` onward the same five methods run on each suite, with the
signature method on the ten and facts on the thirty. Repeat with `667db404`
for the directory policy checks, then `2d585c8e` for exact rule reuse.
The same runner may have different load across
passes. Inspect the raw before/after fields before drawing conclusions.

### Local release rehearsal

[The rehearsal data](../../docs/research/finder-v1/rehearsal.json) separates
the four executable hashes, packet comparisons, peer interruption, two
lookup suites and hosted sessions. The executable base is `7bd318a4`.
The isolated source export used `VERSION` set to `1.4.0`, a dated release
heading in place of Unreleased and `sh tools/sync-version.sh --write`.
Use the pinned Rust toolchain from `tools/release/toolchain.env`, the base
commit as `DCTX_GIT_SHA` and its UTC commit time as `SOURCE_DATE_EPOCH`.
The version string identifies an unsigned rehearsal. Do not fetch a tag
or install a registry version to reproduce it.

Use the commands above with that engine. Move `--signature` from the ten
to the thirty so that the latter covers both parsed facts and signatures.
For packet comparisons group the thirty in registered order by project.
Send the names as LF-terminated lines to one `evidence --find-stdio src`
process per project, repeating with `--signature` and `--facts`. Within
each mode hash the concatenated response lines including their trailing
LF, preserving first project occurrence. Check each answer against the
source before comparing digests. The CLI shell experiment below uses the
native Apple Silicon executable. Keep its counters separate from those of
the earlier build. Run both `test_finder.py` and `test_sol_integration.py`
to verify the checked-in measurements offline.

### Scoped connection interruption

Run `"$py" tools/bench/partition_replay.py --binary "$bin" --partition-seconds 30`
for two local workers. To run against a physical peer, add
`--peer-sha256 "$digest" --peer ssh -T -o BatchMode=yes "$peer" "$command"`.
Use a trusted login, an independently verified remote executable digest,
and a fixed remote command that runs `python3 -B tools/bench/partition_replay.py
--binary PATH --serve-stdio` in the peer checkout. Only relay frames on the
test link are dropped. No network configuration changes are required.

### Optional hosted agent experiment

Review the [Sol protocol](sol-plan.md). The following command checks the
public inputs, full bodies, signatures and deterministic answers offline.

```sh
"$py" tools/bench/sol_integration.py "$out/cases" "$bin" "$out/sol.json"
```

Only with approval for cloud inference and an authenticated ChatGPT
session, append `--allow-cloud`. This uses the Codex CLI, sends public
observations and consumes account usage. Use an isolated test account
and environment with no unrelated data or tools. The captured report
omits response prose, source and session identifiers. A partial report
without a summary cannot support a cost claim. Run
`python3 -B -m unittest discover -s tools/bench/tests -p test_sol_integration.py`
to check the committed counters without invoking any model.

### Optional local model experiment

The [frozen plan](agent-plan.md) uses exactly one local model, independent
of the general multi-model protocol. Use the `d895a176` binary for this
trial. Check the [official weights](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/23749fefcc72300e3a2ad315e1317431b06b590a)
against SHA-256 `9465e63a22add5354d9bb4b99e90117043c7124007664907259bd16d043bb031`.
With llama.cpp build 11960 (`8642541b2`), start this local server on a
private machine in a separate terminal. Stop it after the trial. The run
used Metal on Apple Silicon. Keep the weights loaded between calls.

```sh
llama-server -m "$weights" --offline --alias Qwen3-0.6B-Q8_0 --host 127.0.0.1 \
  --port 19279 --no-webui --reasoning off --cache-ram 0 -np 1 -ngl 99 -t 4 -c 4096
```

Set `weights` to the absolute path of `Qwen3-0.6B-Q8_0.gguf` and `agent_bin`
to the earlier dctx build. The runner only addresses loopback. The server
operator must enforce the command and model identity locally. The recorded
server digest hashes the operator-supplied executable. The client also
checks the serving model path, alias and slot count and records the runtime
build string. These checks do not attest the identity of the listening process.

```sh
"$py" tools/bench/local_agent.py --weights "$weights" --server "$(command -v llama-server)" \
  --rg "$rg_bin" --dctx "$agent_bin" --cases "$out/cases" --output "$out/agent.json"
```

The model copies an identifier, then answers with a relative Rust path and
a single decimal digit. Grammar constraints bound the response format.
Only the fixture's exact allowed name can trigger a read. Both generations
are greedy with a 48-token ceiling. Timers include requests, model work,
tool startup, verification and teardown on each attempt. Temporary home
creation, model loading and bootstrap analysis are outside those timers.
Unregistered toy prompts were used to check formatting before freezing the
harness. The agent result includes only the 270 planned attempts. Each
successful tool request receives a second model call in a fresh context
with the first exchange repeated. No KV reuse is credited. The harness
rejects unexpected cache use and retains a separate completed-attempt
journal. Never splice a partial run into the published data.

Report costs in integer billionths of a reference US dollar. Use nearest-rank
percentiles for p95 and paired bootstrap intervals. A resample with zero
accepted tasks makes the ratio interval unavailable. This check is stricter
than dropping failed draws. Neither a low cost estimate nor public evidence
alone approves a default change.

## Real-project source lookups

The [source comparison](real_projects.py) runs two dctx executables against
identical public inputs. It also measures three local reads without dctx.
Use Python 3.13, the repository toolchain, Git and a POSIX host. Fetch the
dependencies and tokenizer once before disconnecting. Use separate build
directories because the binary versions coincide.

```sh
old=ddb18fe578bfdaebc02adb5a8e1af5edaa480f19
new=8f4852a58e0fe1a0c1ca67374252a30ff03548e7
out=$(mktemp -d)
for rev in "$old" "$new"; do
  mkdir "$out/$rev"
  git archive "$rev" | tar -xf - -C "$out/$rev"
  (cd "$out/$rev" && DCTX_GIT_SHA="$rev" CARGO_TARGET_DIR="$out/$rev/target" cargo build --release --locked -p dctx-cli)
done
python3 -m venv "$out/venv"
py="$out/venv/bin/python"
"$py" -m pip install tiktoken==0.12.0
export TIKTOKEN_CACHE_DIR="$out/vocabulary"
"$py" -c 'import tiktoken; tiktoken.get_encoding("o200k_base")'
"$py" tools/bench/real_inputs.py --crate-cache "$HOME"/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f --output "$out/cases"
"$py" tools/bench/real_projects.py --cases "$out/cases" --blocks 5 --warm 5 --excerpt \
  --old "$out/$old/target/release/dctx-cli" --new "$out/$new/target/release/dctx-cli" \
  --revision "$new" --output "$out/result.json"
# Optional name-only discovery test, requires ripgrep on PATH
"$py" tools/bench/real_discovery.py --cases "$out/cases" \
  --old "$out/$old/target/release/dctx-cli" --new "$out/$new/target/release/dctx-cli" \
  --revision "$new" --output "$out/discovery.json"
```

If Cargo uses another registry cache, point `--crate-cache` at the directory
containing the pinned memchr, regex and serde_json archives. The fixture
builder requires a fresh output directory and checks each archive before
extraction. Each suite checks every fixture file path and digest before timing.
Regenerate the archives if a transfer introduced metadata files. On macOS
use `COPYFILE_DISABLE=1 tar --no-xattrs` for source transfers.
The benchmark checks the local vocabulary digest before loading
the tokenizer. It never submits code to a provider. The full report includes
binary and input hashes, raw timings, recovery costs, response sizes and
context reset observations. Run on an idle host and report conditions.

For peer parity use a local Docker engine with the pinned Rust image in
[cross_platform.py](cross_platform.py) already cached. Supply executable
paths for the local and matching Linux architecture builds. The script starts
a disposable Linux container with networking disabled. It compares independent
copies over stdio through Docker, simulates divergence, and removes that
container on completion.

```sh
python3 tools/bench/cross_platform.py --local "$LOCAL_BINARY" --linux "$LINUX_BINARY"
```

## Evidence packets

Run the [evidence benchmark](evidence_performance.py) with the source
binary. Each temporary corpus is checked against the pinned manifest.
The runner compares direct reads, fresh CLI calls and a warmed stdio
process before and after edits. It saves raw timings, exact output checks,
available counters and the dimensions it could not measure.

```sh
cargo build --release --locked -p dctx-cli
python3 tools/bench/evidence_performance.py --binary target/release/dctx-cli --source-revision "$(git rev-parse HEAD)" --smoke --output target/evidence-smoke.json
python3 -m unittest discover -s tools/bench/tests -p test_evidence_performance.py
```

The revision check compares the embedded short commit against the supplied
revision. It cannot detect uncommitted changes. The report records the full
binary digest and rejects a different digest at the end of the run.

For a larger run, replace `--smoke` with `--scale-files 16 --scale-files 1000
--scale-files 100000`. This creates 100,000 small files on local disk.
Use `--blocks 3 --warmups 5 --samples 100` for the sampling counts of
these arms in the [acceptance plan](../../docs/design/evidence-v1/ACCEPTANCE.md).
The run covers part of that plan. It cannot establish provider savings,
cross-platform performance or end-to-end task quality.

The [real-project report](../../docs/REAL-PROJECTS.md) also contains a
separate scale check. Reuse the candidate executable from the first example.

```sh
"$py" tools/bench/evidence_performance.py --binary "$out/$new/target/release/dctx-cli" \
  --source-revision "$new" --compiler "$(rustc -V)" --features default \
  --scale-files 1000 --scale-files 100000 --blocks 3 --warmups 5 \
  --samples 100 --edits 2 --output "$out/scale.json"
```

The checked-in scale measurements group the original rows by block, state
and method. Array offsets are sample numbers. All other fields are constant
within a group. For each tree size and state, pool the three blocks and
select the nearest-rank 95th percentile from the 300 elapsed times in ns.
Run `python3 -B -m unittest discover -s tools/bench/tests -p test_real_projects.py`
to verify aggregate calculations, input identity, completeness and pins.

## Presentation and cost experiments

Python 3.11+, standard library only. The build/cost commands do not invoke a
model, subprocess, network, dctx, provider account or API key. No tokenizer
package is required. CLI tests launch local child processes. See the public
[benchmark protocol](../../docs/BENCHMARK-PROTOCOL.md) for the experiment design.
These examples are synthetic fixtures, not measured performance claims.

The separate [synthetic CI guard](PERF-CI.md) measures the actual dctx and catalog
binaries against a committed performance baseline, with an intentional refresh
command. It does not invoke models or estimate whole-session savings.

For informational per-call latency on macOS and Linux, build the
release CLI and run:

```sh
cargo build --release --locked -p dctx-cli
python3 tools/bench/map_find_latency.py --binary target/release/dctx-cli \
  --output target/map-find-latency.json
```

The script creates a fixed two-function Rust fixture and
an isolated cache beside the report, warms the index once, then measures 50
separate `dctx map find latency_probe` processes, including startup and index
freshness checks. It prints p50/p95 milliseconds using nearest-rank percentiles
(samples 25 and 48 of 50) and saves every sample as JSON.

From the repo root:

```sh
python3 -m unittest discover -s tools/bench/tests -v
python3 tools/bench/bench.py build --repo tools/bench/examples/corpus \
  --questions tools/bench/examples/questions.json --out target/bench-demo \
  --models model-a-pinned model-b-pinned --runs 5 --seed 7
python3 tools/bench/bench.py cost --spec tools/bench/examples/projection.json \
  --cached-discount 0.9 --input-price-per-million 1 --output-price-per-million 4
python3 tools/bench/bench.py cost --spec tools/bench/examples/usage.json
```

Prices above are arbitrary arithmetic examples, not provider prices. A 0.9
cached discount means a cached input token costs 10% of an uncached one. Omit both
prices for counts without a currency cost. Reusing an output directory is an
error; choose a new destination for each frozen experiment.

## Question set and outputs

Use the versioned JSON shape in [questions.json](examples/questions.json).
Scenarios are `short`, `long`, `huge`, and `windows`. Each question names explicit
UTF-8 files, optional inclusive `start_line` and `end_line`, and a withheld list
of gold facts with unique IDs and plain-language `fact` text. IDs are portable,
case-insensitively unique filename components. Paths always use root-relative
forward slashes. Duplicate file selections, invalid spans,
non-UTF-8 input, NULs, paths outside the root and oversize files fail loudly.
An empty file is allowed as distractor evidence; its range is 1–0. Multiple spans
of one file must be combined into a single selection before building.

Only named files are read; the builder does not walk the tree or apply ignore
rules. Supply the same approved selection in both experiments. The default
16 MiB **per source file** guard is adjustable with `--max-source-bytes`; exceeding
it never silently drops evidence. This is a harness memory guard, unrelated to
dctx's source limit or disk cache cap. Avoid naming entire huge trees: select
bounded evidence for template trials. Use real agent sessions for cap testing.

The builder writes `QUESTION.dctx.txt`, `QUESTION.plain.txt`, `pairs.json`, and
`gold.json`. Keep gold separate from model requests and blinded graders' treatment
labels. The pair manifest records source and selected-byte hashes, line ranges,
template and question-set hashes, byte counts, estimated token counts, padding,
and the randomized, balanced-within-one trial order. Record the repo revision,
OS and model settings alongside it before running. Whitespace padding occurs
only at the end; no source text is trimmed or truncated. CRLF and Unicode source
bytes survive in both arms. The shared question and answer instructions match.

The template arm uses the repository's bundled
[default v1 template](../../crates/dctx-core/templates/default.dctx_template),
including its format instructions, manifest, file IDs and preorder of sorted
paths. The renderer supports this template's section/variable subset; it is not
a general DTS compiler. It omits the CLI's changing snapshot/version envelope
and uses the constant project name `benchmark`. The plain arm retains the same
paths, selected text and order, with simple path headings and no ID manifest.
The selected file contents occur once per arm. An owner using another template
must validate the supported subset and record its hash via `--template`.
These are controlled rendering prompts, not captured dctx tool output.

## Token and cost limits

The default token counter is **ceil(UTF-8 bytes / 4)**. `--bytes-per-token` changes
the denominator. It is a deterministic estimate, not a real model tokenizer, a
bound, or provider usage. Equal UTF-8 byte lengths guarantee equal values under
this estimator; they do **not** guarantee equal model token counts. The manifest
states this limitation. Before a token-matched paid trial, use a local tokenizer
through the [TokenCounter interface](adapter.py), adjust neutral padding, and
verify equality for each model separately. Keep byte-matched and token-matched
results in separate strata; retain unpadded counts as a padding sensitivity test.
The CLI currently builds the byte-matched stratum only.

The `projection` cost shape is illustrated in [projection.json](examples/projection.json).
For call index `i` starting at zero, total input is
`startup_tokens + context_tokens + i * history_growth_tokens`. The initial request
is cold. Later requests have expected cached input
`cached_prefix_tokens * cache_hit_share`; this share is conditional on the declared
eligible prefix, **not** the final whole-task cache hit share. It may represent
fractional expected tokens. History growth should include retained tool results
and previous assistant output; startup is never added again to that growth.
All calls reuse the declared prefix; prefix changes or eviction require actual
per-call usage records instead. No context-window limit or cache policy is simulated.

The `usage` shape in [usage.json](examples/usage.json) instead sums complete
per-model-call provider usage: input includes cached tokens, output includes all
billed reasoning tokens exactly once. Include failed attempts, retries and
compaction calls that were charged. Cached usage must be known and in range; an
unknown value fails rather than becoming a fabricated zero. Report unavailable
cache usage separately until the adapter can supply it. Different price tiers
or cache-write charges need separate pricing strata or an extended owner adapter.
The simple calculator covers input, discounted cached input and output prices.

Output separates raw `total_billed_tokens` from
`effective_input_tokens_at_uncached_rate` and `modeled_cost`. The prompt-cache hit
share is summed cached input divided by summed total input, not the average of
call percentages. Zero input yields an undefined (`null`) hit share. The calculator
counts **model requests**; tool operations can be batched, and must be logged and
reported separately. Wall time and answer accuracy require the actual experiment;
the offline tool never manufactures them.

## Model adapter boundary

[adapter.py](adapter.py) defines `ModelAdapter`, request/response/usage records,
and `TokenCounter`. There is deliberately no provider implementation or CLI
switch to call one. A future owner-run adapter must implement the protocol,
persist usage and transcripts, freeze configuration, and return results for blind
gold-fact grading. The schedule requires two distinct model labels and at least
three paired runs per question/model; labels alone do not prove different models.
For the full session experiment, implement the agent/tool loop and usage capture
as a separate runner. The pair builder does not approximate that loop.
