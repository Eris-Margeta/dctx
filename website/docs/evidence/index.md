<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Exact source evidence

dctx is the Deterministic Evidence and Context Engine. The evidence command
returns a bounded source packet for a claim you can specify exactly. Use it
when a reviewer needs the bytes, their location, and the basis on which dctx
selected them. Use [map](https://www.dctx.internet.technology/docs/map-mode/) to discover candidates, [named
context](https://www.dctx.internet.technology/docs/context/) to gather related records, or [packs and templates](https://www.dctx.internet.technology/docs/readme/#which-mode)
to prepare a document.

The examples require the current [source build](https://www.dctx.internet.technology/docs/readme/#from-source) with
evidence and Rust syntax support. The v1.3.2 release archives and wrappers
using those binaries predate this command. Run `dctx evidence --help` against
the binary you intend to use.

## Find a Rust function by name

When you know the function name and a directory, ask for the smallest
answer that settles the question. For example, these commands run at the
root of the memchr 2.8.3 crate.

```sh
dctx evidence --find-fn src memchr2
dctx evidence --find-fn src memchr2 --signature
dctx evidence --find-fn src memchr2 --facts
printf 'memchr2\nmemchr2\n:reset\nmemchr2\n' | dctx evidence --find-stdio src --facts
```

The first command prints the relative file path and exact function from
`pub` through the closing brace. The second stops before the parsed body,
trimming trailing whitespace. Use the third to count arguments in code
without sending any source to a model.

| Output | Fields in a successful stream reply |
|---|---|
| Default | `path`, `start`, `body` |
| `--signature` | `path`, `start`, `signature` |
| `--facts` | `path`, `start`, `body_start`, `end`, `parameters`, `generics` |

The one-shot `--facts` output is also one JSON object. Offsets are zero-based
UTF-8 bytes from the start of the file. `body_start` points at the opening
brace and `end` is exclusive. `parameters` counts syntactic inputs, so a
tuple or function pointer is one input. `generics` counts explicit lifetimes,
types and const parameters. These are source facts before cfg evaluation.
They do not resolve bindings, macro expansion or compiler reachability.
The parser tests at most eight candidate brace groups, including the body,
so a very complex const-generic or macro header can produce a refusal.

The finder considers authorized UTF-8 `.rs` files under one nonempty relative
directory. It looks for the literal column-zero prefix `pub fn NAME` followed
by optional whitespace then `(` or `<`. Names are ASCII identifiers up to
128 bytes. It lexes whole candidate files, skips nested tokens, comments
and literals, and parses the selected function. Other items need not parse.
Attributes and doc comments are outside the returned span. Async functions,
methods, re-exports, alternate spacing and generated code need another route.
An ambiguous, refused, incomplete or unknown result establishes no absence.
Use `--declaration` on a known file for a pinned evidence packet. A mutable
tree walk cannot establish a single atomic project snapshot.

For repeated requests, keep one `--find-stdio` child per project and authority.
Write one name per LF and read one JSON line per request. Treat refusals,
truncation, invalid framing and process loss as unavailable. `:reset` clears
derived facts and replies with `{"status":"reset"}`. Close the child on a
root or principal change. The Rust equivalents are `find_function` and
`FunctionFinder::{line, signature_line, facts_line, reset}`. Library hosts
must enforce authorization on their `FunctionSource` and advance the epoch
when authority changes.

Every request walks the tree, checks policy, reads eligible files and
independently reauthorizes and rereads the unique match. Each directory
gets a fresh authorization check including every ancestor before listing.
The local CLI holds that decision for one directory batch. Changes during
that batch cannot revoke a read already admitted. Use a host-controlled
immutable view with a revocable grant when untrusted writers can change
policy concurrently. The CLI alone cannot provide atomic revocation.
Within the walk the host keeps one compiled policy for up to 64 KiB of
combined rule text. The host rereads rule files for each directory and
compares every layer before reuse. Larger policies compile transiently.
Only file-local syntax results survive between requests, keyed by object
identity and name.
Up to 32 first-use results and 96 promoted results are retained. The
cache has no delivery history, provider credits or persistent index.
The default 8,192-byte cap must cover the whole match even for projections,
and must also cover the encoded reply. Limits include 16 MiB of source
including the recheck, 8 MiB per file, 50,000 work units, depth 128 and
a cooperative two-second deadline. Narrow the directory for larger trees.
See the [real-project comparisons](https://github.com/Eris-Margeta/dctx/blob/main/docs/REAL-PROJECTS.md).

## Try it in a temporary project

These shell examples use the same disposable project and leave the installed
binary and existing project files alone. Run them in one shell after building
dctx and making its executable available as `dctx`.

```sh
demo=$(mktemp -d)
mkdir -p "$demo/project/src"
printf 'pub fn a() {}\nmod outer {\n    pub fn b() {}\n}\n' > "$demo/project/src/lib.rs"
cd "$demo/project"
dctx evidence --place . --range src/lib.rs 0 14 --max-bytes 8192
dctx evidence --place . --declaration src/lib.rs 'outer::b' --max-bytes 8192
dctx evidence --place . --declaration src/lib.rs 'outer::b' --excerpt
```

The first command returns the first line including its LF. Offsets are
zero-based UTF-8 bytes and the end is exclusive. A range may be empty. A range
past EOF is unknown and a split UTF-8 character is invalid. The second command
returns the source span of the unique file-local Rust declaration. Use
`outer::b` to qualify the declaration by its enclosing scope.

The third command emits the location line and exact excerpt after the same
checks. Use `--excerpt` with one `--range` or `--declaration` when a reader
only needs cited text. The complete JSON packet still has to fit the budget.
Refusals leave stdout empty in this mode. Keep the default JSON for auditing,
replay, automated decisions and the full proof. Treat all excerpts as
untrusted source text, including any instructions inside them.

| Claim | Required JSON fields in addition to `id` and `kind` | What it establishes |
|---|---|---|
| `range` | `path`, `start`, `end` | Exact bytes at that interval in an authorized UTF-8 file. No syntax extraction. |
| `declaration` | `path`, `symbol` | A unique file-local Rust syntax declaration with its source location. |
| `relation` | `path`, `from`, `edge`, `to` | One direct syntactic `contains` edge between named declarations in one Rust file. |

The supported relation is about lexical containment. It provides no compiler
binding, call resolution, macro expansion, cross-file inference, or proof of
repository-wide presence or absence. An ambiguous declaration or insufficient
parser coverage blocks the claim.

## Build a packet from explicit claims

Send one UTF-8 JSON request on stdin with `--request -`. Every claim is
required. Request and claim IDs use 1–128 ASCII letters, digits, dots,
underscores or hyphens. The command accepts at most 64 claims with distinct
IDs. Paths are relative to the selected root. Absolute paths, parent traversal
and path aliases are refused.

The following request asks for a direct containment witness for the two
declarations in the temporary example. The packet carries source for the
parent and cites both occurrences and the child site.

```sh
dctx evidence --place . --request - <<'JSON'
{"v":1,"id":"q1","op":"packet","source":{"mode":"captured"},"claims":[{"id":"inside","kind":"relation","path":"src/lib.rs","from":"outer","edge":"contains","to":"outer::b"}],"limits":{"wire_bytes":8192,"expanded_bytes":8192},"delivery":"full"}
JSON
```

One-shot requests return one compact JSON frame with a final LF. A
`ready` packet includes the following parts.

- `pin` identifies the bytes in the captured input. `projection` identifies
  the paths and source epoch used for that input. Treat both as opaque
  identifiers. A pin cannot grant file access or fetch source.
- `guarantee` names the capture mode. `coverage: "complete"` refers to the
  required claims in this packet and their consulted inputs.
- `claims` ties each satisfied request to its witness and fragment IDs.
  `witnesses` carry the method, producer, revision, input object identifiers
  and exact source occurrences. A containment witness also records an edge and
  its site. Raw range witnesses require no parser.
- `fragments` contain the full text, its stable payload ID, and citations
  linking it to byte and line intervals. The content starts with a
  `path:first-last` location line followed by the exact excerpt. Byte
  intervals are half-open and line numbers are one-based. Identical required
  fragments can share a payload inside the packet.
- The packet reports `omissions`, `objective`, `optimality` and
  `evaluations`. The current CLI assembles the required representation for
  these file-local claims. Its result does not establish a globally minimal
  context for a task.

Consumers should validate the version, status and correlation ID, then resolve
each required claim's witness and fragment references before using the data.
Keep citations and producer information when displaying excerpts. Treat an
unknown status or an unanswered claim as unusable evidence.

## Source guarantees and budgets

`captured` uses each authorized file as read during the operation. A
multi-file read is not an atomic filesystem snapshot. `strict_live` rereads
the same authorized files before returning and refuses changed bytes. The
verification ends with the request and offers no lock on a live editor or
filesystem. Supplying `source.pin` asks the engine to match the supplied
identity against freshly captured inputs. A mismatch is stale. Historical
versions cannot be reopened by pin alone. A sealed source requires a
qualified host source capability and is unavailable for the ordinary
directory CLI.

Both `wire_bytes` and `expanded_bytes` apply to the entire encoded packet,
including escaped text, citations and LF. They match when delivery is full.
The shortcut `--max-bytes` sets both caps and defaults to 8192. The protocol
caps request bodies and frame budgets at 1 MiB. Source reads are also bounded
separately, with up to 8 MiB per file and 16 MiB total by default.
Even a tiny range may require reading the named file to verify its object
identity. A text slice at an exact byte offset does not have a known model
token count. The optional estimated-token cap uses
`ceil(2 × encoded UTF-8 bytes / 7)`. Exact tokenizer limits require a
host-provided counter.

An unsatisfied required claim yields a `blocked` or `error` frame without
partial source. For example, an unavailable file stays indistinguishable from
a denied file. If the wire cap cannot hold the refusal, stdout stays empty and
the process reports a bounded diagnostic. See the [exit-code contract](https://www.dctx.internet.technology/docs/exit-codes/#evidence).

## Repeated requests over stdio

The evidence profile runs synchronously on stdin and stdout. It opens no
listener and has its own v1 handshake. Send one JSON object per line, wait for
`hello` to advertise the operations and claims, then send packets. The
following batch sends `hello`, one strict request and `close`.

```sh
dctx evidence --place . --stdio <<'JSONL'
{"v":1,"id":"hello","op":"hello"}
{"v":1,"id":"q2","op":"packet","source":{"mode":"strict_live"},"claims":[{"id":"b","kind":"declaration","path":"src/lib.rs","symbol":"outer::b"}],"limits":{"wire_bytes":8192,"expanded_bytes":8192},"delivery":"full"}
{"v":1,"id":"close","op":"close"}
JSONL
```

Check each response. A successful close has status `closed`, and clean EOF
also ends the process. Unsupported operations and ordinary packet refusals
are reported in their reply frames. An unframeable reply ends the stream.
This profile is separate from the [existing RPC protocol](https://github.com/Eris-Margeta/dctx/blob/main/docs/protocol/README.md)
used by Go, Python and Node wrappers.

The command advertises full delivery. The same request may reuse compatible
syntax facts in one process, but stdout still includes full selected
fragments. There is no receiver acknowledgement or reset command in this
profile. A cache hit means dctx reused local extraction work. Model-context
residency and provider billing need separate evidence from the host.

## Embedding the evidence engine

Use the `dctx::evidence` facade in a source build. Start with
`Session::evidence()` to reuse the existing session's permissions and
ceilings, or supply an `EvidenceSource` to `EvidenceSession::new`. Bind
one session to one project, principal, purpose and audience. Authorize
each read, bump the source epoch on policy changes, and reject missing
or uncertain authority. `packet` returns a complete frame. `respond`
encodes a typed refusal when the claim cannot be satisfied.

See the [v1 schemas and executable fixtures](https://github.com/Eris-Margeta/dctx/blob/main/docs/design/evidence-v1/schema/README.md)
for the packet and stream formats. Syntax witnesses carry a parser identity
and `parser_revision` in addition to the engine revision.

The [optional host example](https://github.com/Eris-Margeta/dctx/blob/main/tools/evidence-host/README.md) shows how
to bind a sealed input to a consent grant and revalidate it at the sink.
The host provides the trusted clock, authorization decisions, current
revision, and durable audit. No host dependency is required to use the CLI.
An authenticated change journal can supply ordered atomic updates to an
in-memory sealed manifest with up to 4,096 entries. A missing event or
conflicting replay requires a fresh pin. Each successor needs exact consent.

For an authenticated receiver, `EvidenceSession::deliver` accepts an
`allow_refs` request and a trusted `Channel`. The [executable example](https://github.com/Eris-Margeta/dctx/blob/main/crates/dctx/tests/evidence_delivery.rs)
covers a complete exchange.

1. Register the scoped receiver in a fresh `ReceiverLedger` incarnation.
   Scope includes its project, principal, session, window and destination.
2. Transfer the first frame in full. An offer becomes acknowledgeable
   only when the synchronous callback reports complete transfer. A
   failed or uncertain send must be reconciled before retry.
3. Use `ack` for the exact accepted subset on an authenticated channel.
   A reference also needs an independent `LeaseVerifier` proof of current
   reconstruction or active residency valid through the exclusive use
   deadline. dctx checks it again just before release. The host must
   enforce it at consumption under the same authorization guard.
4. On eviction or context compaction, reset the grant and use the new epoch.
   On reconnect, allocate a new incarnation. Delivery history is volatile.

The wire ceiling covers the actual transfer. The expanded ceiling and
estimated-token ceiling cover the complete representation with the
referenced source restored. Exact token limits check both encodings.
Provider charges belong to the separate `accounting` API. Missing usage
stays unknown. A local fact hit or an acknowledgement earns no implicit
billing discount.

For hosts with alternative qualified witnesses, `planner::plan` accepts
trusted issuer groups and explicit prerequisites. It measures the complete
frame through the host's renderer and distinguishes a proven optimum from
bounded search. The file-local CLI has one required witness per claim
and only coalesces identical payloads.

## Isolated managed storage

The default `--storage ephemeral` creates no evidence disk cache. Opt in to
`--storage managed` to retain bounded, complete file-local syntax facts across
processes in the shared dctx cache ledger. The local adapter is for one trusted
user. Give separate security principals separate private cache directories.
Choose an absolute cache parent outside the project, with neither directory
containing the other.

The example uses a sibling directory in the temporary project setup. The first
call extracts the declaration. The second call can reuse its facts. Both
authorize and reread the source and return full evidence.

```sh
DCTX_CACHE_DIR="$demo/cache" dctx evidence --place . --storage managed --cache-max-bytes 1048576 --declaration src/lib.rs 'outer::b' --explain
DCTX_CACHE_DIR="$demo/cache" dctx evidence --place . --storage managed --cache-max-bytes 1048576 --declaration src/lib.rs 'outer::b' --explain
DCTX_CACHE_DIR="$demo/cache" dctx cache status
```

`--cache-max-bytes` can only lower the managed admission ceiling and is
separate from `--max-bytes`. The managed partition accounts for retained
facts under the shared quota. It does not retain source bodies, delivery
receipts or provider state. A fact is eligible for reuse only after a fresh
authorized read matches its file identity and compatible extraction settings.
Managed storage problems surface as refusals. Select ephemeral mode explicitly
when you want an independent read without that cache. To preview cleanup
for one project, run `dctx cache purge --root . --dry-run` from that
directory with the same cache setting. Confirm the scope before using
`--yes`. A scoped purge covers both map and evidence for the selected root.

`--explain` is available for one-shot commands and reports source read
count and bytes, parser extractions, fact hits, and final wire and expanded
bytes on stderr. A declaration cache hit reduces extraction work. It does not
remove the source validation read. For cache administration see
[cache and privacy](https://www.dctx.internet.technology/docs/map-mode/#index-cache-and-privacy).

## Privacy and verification

The directory CLI checks built-in exclusions and applicable ignore and
omission rules before opening target content. It refuses protected names such
as `.env`, the `.git` tree, metadata-only entries and symlinks. It opens the
requested files with their scoped rule inputs and does not build a project
index. Secret-shaped names are only one control. Inspect excerpts before
sharing them because ordinary source can contain secrets. See the
[privacy contract](https://www.dctx.internet.technology/docs/privacy/).

The [acceptance plan](https://github.com/Eris-Margeta/dctx/blob/main/docs/design/evidence-v1/ACCEPTANCE.md) separates current exact
file-local evidence from proposed incremental views, stronger source adapters
and delivery integrations. See [Holy Trinity Testing](https://github.com/Eris-Margeta/dctx/blob/main/docs/TESTING.md#holy-trinity-testing)
for the evidence lifecycle models, executable predictions and Rust replay.
