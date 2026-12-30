<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Real-project source lookups

## Rust function discovery from a name

The full resident finder in `2d585c8` returned the exact path and body for all
40 name-only lookups on eight environments. Across the eight machine totals,
the median relative latency reduction was **31.2% cold and 71.4% warm**
against default ripgrep plus sed, and **15.2% cold and 64.3% warm** against
single-threaded ripgrep plus sed.

Each timing cell sums the per-task medians in milliseconds for all 40 lookups
and shows cold / warm. Cold is the first request with fresh tool state,
including process startup. Warm repeats the identical request. The resident
finder keeps its process and bounded syntax cache, while the CLI and shell
methods start fresh processes per request. The OS page cache stayed enabled
and was left in its normal state.

| Environment | Resident dctx | dctx CLI | `rg` + sed | `rg1` + sed |
|---|---:|---:|---:|---:|
| mac-a · M3 | 323.94 / 128.42 | 331.09 / 289.43 | 441.49 / 416.63 | 393.95 / 351.01 |
| mac-b · M1 | 360.92 / 138.61 | 361.20 / 289.72 | 1119.20 / 1172.18 | 747.73 / 704.59 |
| mac-c · M1 | 384.21 / 145.18 | 378.18 / 302.40 | 1059.86 / 1196.70 | 704.31 / 706.76 |
| linux-a · VM | 264.13 / 108.81 | 262.95 / 257.84 | 386.45 / 373.65 | 299.52 / 291.15 |
| linux-b · VM | 185.75 / 70.51 | 192.54 / 186.15 | 308.21 / 299.73 | 230.32 / 225.93 |
| linux-c · container | 289.38 / 130.94 | 296.51 / 293.36 | 414.47 / 418.38 | 331.13 / 325.04 |
| linux-d · bare metal | 290.31 / 112.79 | 303.57 / 311.12 | 418.71 / 400.91 | 315.55 / 324.28 |
| linux-e · older desktop | 327.46 / 134.51 | 340.93 / 325.96 | 441.29 / 410.23 | 365.61 / 359.50 |

The Mac environments are arm64 and the Linux environments are x86_64.
`rg1` adds `-j1`. Both shell methods search the same Rust source scope and use
sed to return the body. The resident finder beat both shell methods on both
suite totals in all eight environments, cold and warm. Of the 320 individual
machine-task comparisons, seven cold medians were slower than default ripgrep
and 42 were slower than `rg1`. There were zero individual warm losses
against either baseline.

The suites use ten hand-selected functions from the historical experiments
and 30 additional functions preregistered for the model trial. Performance was
tuned after seeing both suites, so the timings serve as regression evidence.
Each run pins the corpus, manifest, harness and binaries. The harness checks
the answer against the frozen source on every request and times five shuffled
blocks with five warm repeats for the ten, and three blocks with three warm
repeats for the thirty. Fixture setup, verification and teardown are outside
the request timer. Comparisons apply within each environment and to this
small public Rust corpus. The brace-bearing headers and directory omission
cases are covered by targeted regression tests.
[Final validation data](research/finder-v1/rules.json)

### Machine load during the two suites

The table shows logical CPUs and the one-minute load average before and
after each suite. Load includes background work. On virtual machines and
containers, CPU counts describe the environment visible to the test process.

| Environment | CPUs | 10 functions | 30 functions |
|---|---:|---:|---:|
| mac-a · M3 | 8 | 4.26 → 4.30 | 4.30 → 4.25 |
| mac-b · M1 | 8 | 1.96 → 2.07 | 2.06 → 2.17 |
| mac-c · M1 | 8 | 1.22 → 1.12 | 1.19 → 1.45 |
| linux-a · VM | 36 | 9.55 → 9.16 | 7.86 → 7.34 |
| linux-b · VM | 16 | 5.59 → 5.38 | 5.70 → 5.98 |
| linux-c · container | 22 | 17.60 → 19.58 | 20.84 → 22.40 |
| linux-d · bare metal | 48 | 1.08 → 1.30 | 1.32 → 1.42 |
| linux-e · older desktop | 4 | 0.04 → 0.18 | 0.15 → 0.34 |

### Finder stages and replay

The mac-a stage runs cover the original ten lookups. Each cell reports the
sum of per-task medians in ms, cold / warm. Load varied between runs.

| Revision and change | `rg` + sed | `rg1` + sed | dctx CLI | Full resident | Signature resident |
|---|---:|---:|---:|---:|---:|
| `5009c42` bounded finder | 90.20 / 85.69 | — | 76.67 / 66.77 | — | — |
| `9e6ce6f` resident syntax reuse | 85.57 / 79.79 | — | 70.20 / 60.78 | 69.98 / 29.92 | — |
| `b0b7942` signature output | 86.96 / 80.80 | — | 70.79 / 61.90 | 70.52 / 29.82 | 70.32 / 29.84 |
| `d895a17` fewer bounded source reads | 115.49 / 105.39 | 96.39 / 90.11 | 75.49 / 63.58 | 71.80 / 20.80 | 71.62 / 20.50 |
| `5709469` syntax facts | 103.14 / 96.24 | 95.75 / 84.24 | 68.57 / 59.31 | 67.38 / 19.82 | 66.97 / 19.96 |
| `667db40` directory policy and brace-bearing headers | 95.02 / 89.60 | 91.56 / 79.28 | 77.68 / 67.25 | 75.56 / 30.28 | 75.79 / 30.18 |
| `2d585c8` compiled rules reuse | 101.43 / 99.08 | 94.97 / 83.46 | 75.98 / 66.29 | 74.90 / 29.14 | 75.14 / 29.56 |

`667db40` added a live policy check before opening each directory, including
ancestor omission checks before nested rule files are read. Against
`5709469`, the policy-fix pass took a median 21.6% longer cold and 58.5%
longer warm across the eight combined resident totals. That comparison
includes the parser fix and differences in load. Against the shell methods,
median cold / warm reductions were 25.6% / 65.9% versus `rg` and 9.0% / 58.0%
versus `rg1` for `667db40`. They were 39.5% / 79.3% and 26.8% / 74.1%,
respectively, for `5709469`. Individual cold losses against those baselines
rose from 3 and 34 in `5709469` to 24 and 84 in `667db40`. The latter also
had one cold suite-total loss against `rg1`, by 1.27 ms on linux-e.
[Policy-fix validation data](research/finder-v1/policy.json) · [Earlier validation data](research/finder-v1/validation.json)

`2d585c8` keeps those live checks and reuses one compiled ruleset within a
directory walk only when the rule layers match exactly. The memo holds a
single entry and accepts up to 64 KiB of combined rule text. The finder
still reads the current rules and checks authority per directory, including
on warm requests. Compared with `667db40`, the median reduction across the
eight combined resident totals was 3.6% cold and 11.3% warm. The benchmark
timed whole requests under the respective loads.

A Linux `strace` profile of `encode_text` recorded 1,727 read calls before the
bounded-read optimization and 421 after it. The earlier fleet data labels
the two suites `prior10` and `prior30` for `b0b7942`, and `final10` and `final30`
for `d895a17`. The two M1 runs initially used the wrong binary for the
`d895a17` pass. The `mismatch` entries preserve those runs for audit.
The corrected reruns supply the results for that pass.
[Stage data](research/finder-v1/stages.json) · [Earlier fleet data](research/finder-v1/fleet.json)

Authenticated SSH replay passed on all seven peers. It checked matching pins,
retry after a deliberately discarded reply and worker restart, refusal on
divergent inputs, catch-up, and revocation across restart. The script drops a
completed reply and restarts the worker over the live transport. An actual
link partition remains untested. [Peer replay harness](../tools/bench/peer_replay.py)

### Local inference economics

Full path and body used 796 `o200k_base` tokens for the ten and 3,535 for the
thirty. Path and signature used 299 and 977. Resident reuse leaves the full
response size unchanged. The trial measured actual model usage separately,
including both calls and the repeated prompt on the second turn.

The preregistered trial ran 270 attempts on `d895a17`, with three repeats of
the 30 additional questions per route. A resident Qwen3-0.6B Q8_0 ran locally
on Apple Silicon using llama.cpp build 11960 (`8642541b2`), greedy decoding,
thinking off and fresh context for each call. Grammar constraints restricted
the tool request and answer format. Success required the exact relative path
and named parameter count. All attempts counted toward cost. In / out counts input and generated
tokens. The USD columns
apply a fixed reference rate of $0.05 per million input tokens and $0.15 per
million generated tokens. No paid calls occurred. These estimates exclude
local electricity and equipment costs.
[Frozen trial plan and Boardwalk rate source](../tools/bench/agent-plan.md)

| Route | Accepted | In / out | Total s | p50 / p95 ms | USD / try | USD / success |
|---|---:|---:|---:|---:|---:|---:|
| `rg` + sed, full | 72/90 | 19,446 / 1,518 | 25.16 | 258.5 / 381.0 | 0.00001333 | 0.00001667 |
| dctx full resident | 72/90 | 19,446 / 1,518 | 25.19 | 262.6 / 394.0 | 0.00001333 | 0.00001667 |
| dctx signature resident | 66/90 | 11,715 / 1,506 | 21.69 | 238.7 / 276.4 | 0.00000902 | 0.00001230 |

Against the shell baseline, the paired 95% bootstrap intervals for the cost
per accepted answer ratio and acceptance-rate difference were 1.000–1.000
and 0.0–0.0 percentage points for full resident, and 0.640–0.866 and
−16.7–0.0 percentage points for signatures. Median citation recall was 1.0
in every arm. The signature arm's upper cost ratio exceeded 0.85 and its
lower acceptance bound fell below −2 points. The full arm missed the cost
threshold as well. The trial ended at the planned sample without retuning.
B4 did not pass and automatic routing stays unchanged. These results cover
one constrained 0.6B model and one type of lookup.
[Attempt data and intervals](research/finder-v1/agent.json) · [B4 criteria](design/evidence-v1/ACCEPTANCE.md#b4-quality-and-economics)

After the trial, `5709469`, `667db40` and `2d585c8` each answered all 30 of
those structural questions on each of the eight environments with `--facts`.
The deterministic regression checks confirmed the exact path, item start,
body start, end offsets and named parameter count without model inference.
[Reproduction commands](../tools/bench/README.md)

### GPT-6.2 Sol with a live shell tool

Build `2d585c8` ran the same 30 questions in batches of ten on dctx,
memchr and serde_json.
Each arm used nine fresh Codex CLI sessions, three per project. Every
session invoked its observation command once and returned ten ordered
answers. GPT-6.2 Sol ran with low reasoning effort. All 180 answers gave
the exact path and argument count. Both routes recorded zero reasoning
tokens. The local facts check solved all 30 without a model call.

| Route | Correct | Input | Cached input | Output | Total s | Median batch s | USD equivalent |
|---|---:|---:|---:|---:|---:|---:|---:|
| `rg` + sed | 90/90 | 258,437 | 213,562 | 1,369 | 70.418 | 7.728 | 0.1247962 |
| dctx signatures | 90/90 | 249,488 | 213,562 | 1,361 | 70.023 | 7.369 | 0.1068182 |

Input includes cached tokens and the agent's instructions. At $2 per
million uncached input tokens, $0.10 cached and $10 output, signatures
saved 14.4% per correct answer. Treating every input token as uncached
would yield $0.530564 versus $0.512586, a 3.4% saving. That calculation
models a different rate mix. Provider cache state was uncontrolled.
These are API equivalents for included access. The 0.395 s total
difference is too small to establish an end-to-end speed advantage.
The same tasks were reused and answers share a session. This integration
check does not qualify a default routing change.
[Session counters](research/finder-v1/sol.json) · [Protocol and rate source](../tools/bench/sol-plan.md)

### Release rehearsal on macOS and Linux

The unsigned 1.4.0 rehearsal used source revision `7bd318a4` with the
release version applied in an isolated export. The table shows sums of
per-task median times across the same 40 lookups on one Apple Silicon
Mac with other tests running. Cold starts a new process and tool state.
The operating system file cache remained enabled.

| Route | Cold ms | Warm ms |
|---|---:|---:|
| `rg` + sed | 453.949 | 428.232 |
| `rg -j1` + sed | 398.830 | 350.475 |
| dctx CLI | 337.466 | 293.356 |
| dctx resident | 330.374 | 141.395 |

The resident finder cut total latency by 27.2% cold and 67.0% warm
against default ripgrep plus sed. It lost four individual cold comparisons
and zero warm ones. Against single-threaded ripgrep it lost three cold
and one warm. These are repeat measurements on a familiar corpus.

The 30 registered cases also returned identical bytes across four binaries
in full, signature and facts modes. Apple Silicon and Linux x64 ran
natively. Intel macOS ran under Rosetta and Linux ARM64 under QEMU.
The two native hosts passed the ten interruption checks below with
application traffic suppressed for 30.002 seconds.

We repeated the GPT-6.2 Sol protocol on the same Apple Silicon binary.
The model used low reasoning effort and recorded zero reasoning tokens.
Each of the 18 fresh sessions ran its observation command exactly once.

| Route | Correct | Input | Cached input | Output | Total s | Median batch s | USD equivalent |
|---|---:|---:|---:|---:|---:|---:|---:|
| `rg` + sed | 90/90 | 258,398 | 217,128 | 1,298 | 68.868 | 7.567 | 0.1172328 |
| dctx signatures | 90/90 | 249,490 | 228,904 | 1,382 | 67.437 | 7.459 | 0.0778824 |

Signatures saved 8,908 input tokens and used 84 more output tokens.
The provider also counted 11,776 more input tokens as cached. That
uncontrolled advantage explains most of the 33.6% lower API equivalent.
Pricing all input as uncached reduces the saving to 3.2% ($0.529776
versus $0.512800). The 1.431 s gap over nine batches per route gives
little evidence of a speed advantage for an entire agent session. Keep
the results separate from the first study. The questions overlap and
the two runs do not establish an independent quality or savings bound.

[Rehearsal measurements](research/finder-v1/rehearsal.json) · [Reproduction steps](../tools/bench/README.md#local-release-rehearsal)

### A 30-second interruption between two machines

A macOS ARM64 client and a Linux x64 peer exercised a dedicated test
connection. A relay suppressed one completed reply and one request for
30.010 seconds while the underlying SSH session stayed connected. Local
reads and edits continued. An exact-pin retry succeeded, the stale peer
refused a divergent pin without exposing content, and explicit catch-up
restored agreement. An ignore rule still blocked the peer after restart.
All ten checks passed. This exercises the application's response to
missing messages. It leaves network infrastructure, external storage and
production grant services outside the test.
[Two-host replay](research/finder-v1/partition.json)

## Historical experiments

**When the file and Rust function are known, keep one evidence process open
and forward just the cited text.** Across ten lookups the text used 843 tokens.
The prior targeted dctx read used 1,006 including one recovery. A precise
shell read used 741. When the path is unknown, narrow the search first.

### Ten functions with known paths

Each time is in milliseconds for ten answers, summed from per-task medians.
Tokens are the total response size for one pass, the same on both platforms
and on every identical repeat. The two columns for each OS compare the first
request with subsequent requests.

| Method | Mac cold | Mac warm | Linux cold | Linux warm | Tokens |
|---|---:|---:|---:|---:|---:|
| Whole file, once per lookup | 23.23 | 18.06 | 5.88 | 11.37 | 89,133 |
| Targeted `sed` | 23.53 | 19.94 | 4.20 | 3.70 | 741 |
| Resident specialized reader | 2.08 | 1.99 | 1.38 | 1.29 | 741 |
| Old `map read` | 73.51 | 70.21 | 37.71 | 36.13 | 1,006 |
| New `map read` | 70.75 | 68.29 | 36.36 | 35.69 | 990 |
| New `evidence --excerpt` | 58.75 | 56.66 | 28.10 | 27.23 | 843 |
| New full evidence | 57.53 | 56.05 | 27.74 | 26.98 | 5,582 |
| New managed evidence | 234.75 | 38.09 | 50.00 | 5.93 | 5,582 |
| Old RPC read | 71.64 | 35.09 | 36.95 | 29.58 | 2,772 |
| New RPC read | 68.78 | 32.93 | 35.81 | 28.87 | 2,780 |
| New captured stream | 57.02 | 2.50 | 27.25 | 1.97 | 5,582 |
| New strict live stream | 59.33 | 3.38 | 27.64 | 2.33 | 5,582 |
| Old `context` with neighbors | 1,377.85 | 219.29 | 1,009.08 | 62.43 | 4,504 |
| New `context` with neighbors | 1,387.38 | 217.33 | 1,010.99 | 61.03 | 4,470 |

The old parser returned a signature without the full body for
`serde_json::to_value`. An independent authorized read supplied the missing body.
The old map, RPC and context totals include both replies and the extra process.
The new parser completed all ten on its first attempt. On the other nine
questions, old and new `map read` each returned **933 tokens**. Simply upgrading
the executable does little for the size of a successful legacy read.

- **Choose the output deliberately.** The excerpt saves 16.2% over the old
  map read and 99.1% over sending entire files. It costs 102 more tokens than
  exact `sed` for ten answers, including file and line labels. The shell
  pattern assumes a particular Rust layout and provides no authorization,
  source pin or syntax guarantee.
- **Keep proofs local when appropriate.** Forwarding the 843 tokens of cited
  fragment content from the full stream saves 84.9% of its 5,582 response
  tokens. The host still receives the full packet and should validate
  and retain it when a decision depends on the proof. Raw RPC and packet
  sizes include JSON. A host can also project legacy RPC responses.
- **Reuse a process for bursts.** Warm strict live reads took 90.4% less
  time than old warm RPC on the Mac and 92.1% less on Linux. A specialized
  resident reader remained faster. It runs a fixture-specific regular
  expression inside the benchmark process. It shows the cost floor for
  finding just these bytes.
- **Measure cache setup.** The managed CLI persisted 62,055 bytes across
  ten independent caches. Its first reads cost more than ephemeral evidence.
  On repeats the harness verified one extraction hit per request.
  Managed storage, process reuse and retaining content in a conversation
  are separate choices.

### When only the name is known

This Mac experiment searched for the same ten functions without giving any
tool the path. Each row includes repairs to return all ten complete bodies.

| Method | Cold ms | Warm ms | Tokens | First-pass bodies |
|---|---:|---:|---:|---:|
| `rg` in Rust sources then `sed` | 106.60 | 96.82 | 796 | 10/10 |
| Old `context NAME` | 1,387.45 | 234.31 | 4,540 | 8/10 |
| New `context NAME` | 1,387.35 | 227.94 | 4,501 | 9/10 |

Both versions selected the README heading named `memchr`. The old version
also missed the body of `to_value`. The benchmark recognizes these errors
using the pinned answers, then charges an independent source search and read.
In a real session an agent may miss the problem or take more turns. The
shell search knows it needs public top-level Rust functions. General
`context` also searches documents and includes neighbors. The source-only
finder was added after this experiment and evaluated above.

### Warm extraction, repeat delivery and resets

An unchanged full answer costs the same number of response tokens after
a cache hit. In a separate `context --dedupe --json` run, a repeated
request in the same process produced references to the original chunks.

| Build | Complete tasks | First | Repeat | After restart |
|---|---:|---:|---:|---:|
| Old | 9/10 | 4,632 | 2,774 | 4,632 |
| New | 10/10 | 5,218 | 3,178 | 5,218 |

Totals here cover complete tasks only. Compare columns within a row.
The repeat saved 39.1% in the new build. References still cost 3,178
tokens. A host can resolve them only while it actually retains the exact
chunks in the proper scope. After restart the full answers returned.
The legacy context experiment does not authorize reference reuse in an
evidence session.

### Separate scale and failure checks

On macOS, 12,000 synthetic operations exercised four methods, two tree
sizes and five source states. Each cell below is the 95th percentile of
300 individual declaration requests, in milliseconds. Fresh CLI and warm
captured streams produced identical frames for the same input.

| State | Fresh 1k | Warm 1k | Fresh 100k | Warm 100k |
|---|---:|---:|---:|---:|
| Unchanged | 3.115 | 0.222 | 4.078 | 0.307 |
| Another file edited | 3.169 | 0.227 | 4.738 | 0.362 |
| Target edited | 2.875 | 0.209 | 3.962 | 0.269 |
| Target reverted | 3.347 | 0.223 | 4.085 | 0.300 |
| Restored, repeated | 3.817 | 0.242 | 3.733 | 0.286 |

These are tiny known-path declarations. Each state includes the first
request and 99 subsequent reads per block. The distribution describes
those reads together. It cannot isolate the first request after an edit.
The test excludes generating the tree, provider work and repo-wide search.
It covers a subset of the performance protocol. The full qualification
still needs page visits, resource ceilings, sustained concurrent work,
more edit patterns and representative end-to-end tasks.

The [peer check](../tools/bench/cross_platform.py) compared independent
copies in macOS and Linux processes. The Linux process accepted a matching
pin, refused it after a local change, matched the Mac again after manual
synchronization and denied an excluded file across restart. The
[process test](../tools/evidence-host/tests/process_boundary.rs) exercises
lost replies and recovery. Those early checks covered local process
boundaries. The SSH replay and fleet timings above extend coverage. Network
partitions between physical hosts and production persistence remain
unqualified.

### What the real-project runs measure

- Both builds report version 1.3.2. The baseline is `ddb18fe5` and the
  candidate is `8f4852a5`. Independent release builds used separate target
  directories. The measurements cover macOS arm64 and a two-CPU Debian
  Linux arm64 container inside Docker Desktop on the same Apple Silicon
  Mac. Compare methods within each environment. Scheduling and filesystem
  caches can move small times in either direction.
- The corpus uses pinned archives of memchr 2.8.3, serde_json 1.0.149,
  regex 1.13.1 and the baseline dctx library crate. The ten named, top-level
  public functions are a small selected sample. A source oracle checks the
  complete expected body on every call. The candidate was improved after
  seeing the old parser miss, so this is a regression set.
- For each platform, five shuffled blocks cover ten tasks, fourteen
  methods and six requests each, or 4,200 lookups. Each task and method
  starts with isolated state. Cold includes process startup and stream
  handshake where applicable. Warm repeats the identical request five
  times. CLI calls start new processes. Streams and RPC reuse one process
  within each task. The operating system's file cache stays enabled.
  Discovery used three shuffled blocks with three warm repeats each.
- Times cover local requests and any recovery. Verification, token counting,
  fixture preparation and session teardown are outside the request timer.
  Counts use `tiktoken 0.12.0` with `o200k_base` on UTF-8 response bytes,
  concatenating a retry when present. No model was called. Tool definitions,
  model reasoning, provider prefix caches, billed input, task acceptance and
  human review time remain unmeasured.

[Reproduction commands](../tools/bench/README.md) ·
[macOS samples](research/real-v1/macos.json) ·
[Linux samples](research/real-v1/linux.json) ·
[Discovery samples](research/real-v1/discovery.json) ·
[Scale samples](research/real-v1/scale.json) ·
[Qualification criteria](design/evidence-v1/ACCEPTANCE.md)
