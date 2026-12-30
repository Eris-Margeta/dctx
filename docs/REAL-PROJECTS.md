<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Real-project source lookups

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
`context` also searches documents and includes neighbors. Use a typed symbol
and path when possible. A source-only discovery path is a priority for
further work.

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
lost replies and recovery. These checks cover local process boundaries.
Network partitions between physical hosts, authenticated remote transport,
production persistence and fleet performance remain unqualified.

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
