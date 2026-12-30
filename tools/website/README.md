<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# The dctx website generator

`build.py` writes the static site into `website/`; `check.py` rebuilds it in isolation and fails on any
difference or broken rule. No framework, no Node build, no network during generation, no clock.
Builds and checks copy committed social cards and need no browser or media encoders.

The website uses the [upstream Pillow fix](https://github.com/python-pillow/Pillow/pull/10641)
for [GHSA-rr9w-vmjp-9cg9](https://github.com/advisories/GHSA-rr9w-vmjp-9cg9).
The requirements pin the source archive, SHA-256 and development version together.
Use a C/C++ compiler and Python, JPEG, FreeType and zlib development headers.
On Debian these are `build-essential python3-dev libjpeg-dev libfreetype-dev zlib1g-dev`.
On macOS use Command Line Tools, a Python with headers, libjpeg and FreeType.
Return to a stable wheel after verifying the fix and checking the rendered files.
The installed DCTX binary and the static site have no Python requirement.

```sh
python3 -m venv tools/website/.venv
tools/website/.venv/bin/pip install -r tools/website/requirements.txt
cargo build --locked --release -p dctx-cli
tools/website/.venv/bin/python tools/website/build.py
DCTX_BIN=target/release/dctx-cli tools/website/.venv/bin/python tools/website/check.py
```

`just site`, `just site-capture`, `just site-serve` and `just site-fonts` wrap these.

The deployment workflow builds first and uses `check.py --working-tree --no-capture`
to compare that fresh `website/` against an independent rebuild. All content checks
still run; only the reference bytes change from HEAD to the generated working tree.
Normal CI retains the default HEAD comparison and full CLI capture drift check.
For uncommitted documentation changes, run the full check against the generated tree:

```sh
DCTX_BIN=target/release/dctx-cli tools/website/.venv/bin/python tools/website/check.py --working-tree
tools/website/.venv/bin/python tools/website/test_build.py
```

The unit tests check the freshly generated working tree. The default `check.py`
still compares against HEAD for CI. Both checks run `scripts/render_readme.py --check`
to catch drift in the README measurements, output examples and compiled Rust snippet.

To refresh output examples after a CLI or sample change:

```sh
DCTX_BIN=target/release/dctx-cli tools/website/.venv/bin/python tools/website/capture.py
python3 scripts/render_readme.py
python3 scripts/render_readme.py --check
tools/website/.venv/bin/python tools/website/build.py
DCTX_BIN=target/release/dctx-cli tools/website/.venv/bin/python tools/website/check.py --working-tree
```

The README, home page and `/cli/` share `output_examples.py`: the first 40 pack
lines plus an exact `… (N more lines)` count, find/read (including JSON source),
and the full task pack with an 800-token estimated budget. Nothing in those
examples is handwritten. The Rust snippet comes from the workspace doctest in
`examples/library/README.md`; test it with `cargo test --locked -p dctx-library-example --doc`.

## Where everything comes from

| Output | Source |
|---|---|
| `/docs/<slug>/`, `/security/`, `/trademark/`, `/maintenance/`, `/why/` (once `docs/WHY-DCTX.md` exists) | the repository Markdown, rendered at build time (`md.py`); `index.md` next to each page is the file itself with link targets rewritten and decorative symbols spelled in ASCII, and `check.py` fails if it drifts |
| `/cli/`, `/languages/`, `/examples/`, the home showcase | `data/demo.json`, recorded from the real binary by `capture.py` on `sample/`; `check.py` re-records and fails on drift |
| `/templates/` | `crates/dctx-template/templates/*.dctx_template`, ADR-003 and the template captures |
| `/benchmarks/`, the home facts | whole-session results from `docs/BENCHMARK-20261111.md`, historical tables parsed from `docs/BENCHMARK-20261030.md`, the run 7 `aggregate.json` and the stability report (`data.py`) |
| `/how-it-works/` and the explainer animations | `pages/animations.py` (figures, captions, prose fallbacks) and `src/anim.js` (five deterministic canvas scenes, frame-counted, in the `home.js` and `how.js` bundles) |
| `/changelog/` and its feed | `CHANGELOG.md`; the feed links to release notes without copying historical commands |
| the home notice and path selector, `/start/` and its four persona pages, `/for-ai-evaluators/` | `data/facts.json` through `facts.py` (see below); persona runs are records from `data/demo.json` |
| the home showcase (four ways to use dctx: chat, task, agent, library) | `pages/tour.py`: a plain-language step beside the real captured run of each (`data/demo.json`, long output cut with an exact `… N lines` marker); `src/hero.js` turns it into tabs that advance with motion on |
| Social images | committed `website/assets/og/` triplets and `social-manifest.json`, rendered locally by `social.py` using `og.py` artwork, Chromium/CDP, FFmpeg and gifsicle |
| Scene posters, icons | committed `tools/website/static/` images and manifest, rendered by `site_artwork.py` using `og.py` and the captured scene geometry |
| `llms-small.txt`, `llms.txt`, `llms-full.txt` | `llms.py`: facts from `data/facts.json`, every route with its HTML meta description, the shared search/page text extraction, and document captures from `data/llms.json` (see below) |
| sitemap, feeds, robots, `security.txt`, `humans.txt`, manifest, OpenSearch, search index, `build.json` | `llms.py`, from the route table in `routes.py` |
| syntax colours in every code block, terminal transcript, help text and template | `highlight.py`, an in-house highlighter run at build time (no library, no runtime script); `.t-*` classes coloured by the `--hl-*` tokens in `src/site.css` |
| CSS and JS | hand-written in `src/`, published content-hashed (`assets.py`); `theme.js` runs inline and `tools/playground/nginx.conf` allows it by hash |
| fonts | `fonts/` (Geist and JetBrains Mono, SIL OFL 1.1), made once by `fonts.py` |

Every number on a hand-written page carries a small source link to the file it is parsed from.

## Facts and the llms files (AI evaluators)

People ask AI tools to evaluate dctx, and those tools read `/llms-small.txt`, `/llms.txt` and `/llms-full.txt`
first. The three files are built so they cannot fall behind the documentation: dctx produces them itself.

`data/facts.json` is the one facts source. `llms.py` renders it first in all three files (`facts_markdown()`);
the site pages read the same file through `facts.py` (`facts.load()` checks the required keys and the four personas and adds
the measured numbers parsed by `data.py`; numbers are never typed into facts.json). Inline code uses backticks, rendered by
`pages.paths.md_inline`. `check.py` rejects sales wording on these pages (the word "enterprise" is on that list; only the disclaimer "not enterprise-ready" passes). Schema 1, fields in render order:

| Field | Content |
|---|---|
| `version`, `released`, `release_tag` | current version (must equal `VERSION`), release date (must equal the `CHANGELOG.md` heading and the commit date of the tag; never the clock), tag name |
| `is`, `is_not[]` | one sentence; what dctx is not (no RAG, no network, no telemetry, no agent loop) |
| `verify_download` | `available`, `command`, `planned`, `link`: how to check a download today (SHA256SUMS) and what is planned (signatures) |
| `modalities[]` | `name`, `status` (`available`, `available from Git`, `preview`, `publishing soon`, `planned`), `line`, `link` |
| `scopes[]` | the system binary and the project binary, one line each |
| `notice` | the advanced-user notice, verbatim |
| `benchmarks` | `baseline`, `claims[]` with `status` (`measured`, `historical`, `hypothesis`), `text`, `link` |
| `removed` | `since`, `intro`, `items[]` with `was`, `use` and `patterns` (Python regexes that find the old command) |
| `verify[]` | `what`, then `command` (shown as code) or `text`, and `link` |
| `notice_status` | one line under the notice on the site: what is planned and what the interim wording uses |
| `safe_path[]` | `[step, line]` pairs for /start/ |
| `ways[]` | the home modalities grid (usage patterns: CLI, agents short and long session, libraries, CI): `name`, `line`, `status`, `link` |
| `responsibilities` | `head` and four `rows` of level / dctx provides / you are responsible for, planned items marked |
| `personas[]` | the four choose-your-path pages: `id` (the path /start/ID/), `name`, `who`, `gets` (what you get, one plain line), `modality`, `setup[]`, `first_command`, `expect`, `record` (a `data/demo.json` id shown as the real run), `pitfall`, `links[]` |
| `install` | `system` and `project` text for the home install block |
| `philosophy` | the home philosophy paragraph |

Links starting with `/` are site paths. Everything marked planned stays labelled planned (see the honesty rule
in the canonical wording); change a status only when the release has it.

Each llms file starts with an H1 and blockquote summary, capture provenance, the facts block and
sections linking every public HTML route with its meta description. `llms.txt` is the page index;
`llms-small.txt` also adds `dctx map map FILE --depth 2` of the start documents.
`llms-full.txt` retains the document pack (documents, policies and built-in templates),
then includes every HTML page under its absolute URL and title, in route-table order. `extract_page()`
is shared with the search index. Release history is confined to the changelog page; the discovery
files include its description and link, without copying its historical commands. For packed documents, a link identifies the document and only rendered
lines absent verbatim from the pack are added, so formatting changes and page details remain readable
without copying the same prose twice. Search, offline and error pages are included too.

All three files carry the website revision from `build.json` and the newest content timestamp
across the indexable pages. The docs commit identifies only the inputs to the document pack.
It can be older than a benchmark, page or sitemap edit. The engine version identifies the
public release used for captures. Each sitemap URL retains its own modification time.

`routes.llms_tiers()` defines the document capture budgets. Documents are taken in order while the
capture stays within its estimated-token budget; the rest are named as left out. If the engine changes
a document's bytes inside the pack, the file says so and names the documents. Those capture budgets
do not limit HTML page coverage. The full file must fit `LLMS_LIMIT` (1 MiB): if necessary, the largest
supplemental CLI/example listings become one-paragraph summaries linking their pages. The build reports
the byte counts and never drops page prose or the document pack; it fails if those alone exceed the limit.

```sh
DCTX_BIN=target/release/dctx-cli python3 tools/website/capture.py --llms   # rewrite data/llms.json
```

Run it after committing a document change (the docs commit is part of the output, as with `dates.json`).
`build.py` warns when a document differs from the capture. `check.py` fails when a document's sha256 differs
from `data/llms.json`, when the docs commit differs from git (skipped in a shallow clone), when a re-capture
with `DCTX_BIN` differs by one byte, when `facts.json` disagrees with `VERSION`, `CHANGELOG.md` or the tag,
when facts in any llms file differ from `facts.json`, when any built page's extracted lines are absent
from `llms-full.txt`, when a URL or meta description is absent from `llms.txt`, when a page is absent
from the route table, when a link does not resolve, and when a removed command (`removed.items[].patterns`)
appears anywhere except the removed list, a historical source inside a pack (`CHANGELOG.md`, `docs/research/`)
or a line that itself calls it legacy or removed. An HTML page may show the removed list only inside one
element with `data-facts="removed"`.

## Home page order and the animation hook

`pages/home.py` leads with exact source evidence and the evidence command,
then links the four standalone workflows and shows captured pack and map output.
The project status, path selector, benchmarks, modalities, privacy and installation
follow. The footer links the llms files. Five slots call
`pages/animations.py` when that module exists: `two_scopes()`, `calls_times_context()`,
`prefix_stability()`, `giant_folder()` and `safe_path()`, each returning an HTML string placed in a
`<div class="anim-slot" data-anim="NAME">`. Without the module, or when a function returns an empty
string, the slot renders nothing and the build passes.

The selector remembers the last chosen persona in `localStorage` (`dctx-path`, wrapped in try/catch)
only to mark that card; every page works without storage.

## Readability

Base text 18 px (17 px under 600 px), line height 1.6 (headings 1.3), heading scale 1.25 (h1 2rem,
h2 1.56rem, h3 1.25rem, h4 1rem), prose measure 68ch, code 15 px with horizontal scroll, light code
blocks in the light theme, no text under 14 px, tables zebra-striped at a 3 % tint.

## Inputs that are not rebuilt

- `data/dates.json` stores the Git commit timestamps used for sitemap `<lastmod>`.
  Run `build.py --refresh-dates` in a full checkout after committing content changes, then rebuild.
  `page_dates.py` maps each composite page to its content inputs. Keep those inputs current when adding
  features. Each news post follows its own lines in the archive and keeps its original publication date.
  `check.py` checks every sitemap entry and compares the stored dates with Git when history is available.
- `data/removed-paths.json`: hashed names of files the public repository does not contain, so links to them
  become plain text. Rewrite with `build.py --removed-from <list>`.
- `website/assets/tejl-logo-off-black.svg` and `website/.gitignore`.
- Social triplets in `website/assets/og/` and `tools/website/social-manifest.json`: generated locally
  by `social.py`, then copied and validated by builds and checks.
- Scene posters and raster icons in `tools/website/static/`: copied byte for byte with their
  original public URLs on every build. The manifest pins the scene geometry, renderer sources,
  fonts and image bytes. The build rejects stale or invalid artwork before writing output.
  When changing these images or their inputs, run
  `tools/website/.venv/bin/python tools/website/site_artwork.py`, review the images, and commit
  them with `tools/website/static/artwork.json`. This command writes only the source artwork.

## Loading

First visit to `/`: 7 requests (HTML, one stylesheet, one script, four preloaded fonts).
Fonts are preloaded and use `font-display: optional` (a font that misses the first paint is not swapped in,
so a slow font never moves text), with metric-matched fallback faces (`size-adjust` and ascent, descent and
line-gap overrides) for Arial/Helvetica/Liberation Sans and DejaVu Sans, computed from letter-frequency
weighted advance widths of Geist against each fallback. Every showcase panel is complete HTML from the first paint;
with JS the panels share one grid cell, so the tallest sets the height and switching steps never moves the page. With motion
on, the steps advance every 7 s (paused on hover, focus, a hidden tab or off screen) and the lines of the shown panel brighten
in order (never blank); with motion off or reduced motion nothing moves and every step stays one click away. Every page also carries the id of its build
(`<meta name="dctx-build">`). The same ID appears in all three LLM files, the sitemap XML comment,
`robots.txt` and `humans.txt`. The generator hashes the public payload with fixed-width placeholders
before stamping those files. It excludes `build.json` itself to avoid a circular reference.
The `crawler_sha256` entries in `build.json` digest the final bytes after stamping.
`site.js` compares the page ID with `/build.json` (fetched with
`cache: 'no-store'` on load, when the tab becomes visible and every 10 minutes) and offers a reload when they differ.
The CSS is minified at build time (`assets.minify_css`). `check.py` enforces the first-load
budget (requests, bytes, largest asset) of every page.

## Rules check.py enforces

Isolated rebuild equals HEAD; capture drift; `--version` equals `VERSION`; deny-list (`DCTX_DENY_LIST`)
over `website/`, `tools/website/`, `tools/playground/`; one `h1`, no skipped heading levels, `alt` and
`width`/`height` on images, no inline handlers or styles, one inline script (the theme script, by hash);
internal links and fragments; external links only to the allowlist; JSON-LD types and the binding
Person/Organization/SoftwareApplication values; social cards (GIF then PNG at 1200×630, separate Twitter PNG at 1200×600, cache hashes, 2–4 second infinite loops and exact frame-zero fallback); vector SVG accessibility and forbidden Unicode glyphs (including HTML entities and JS/CSS escapes);
the llms files (size limits, facts first, every facts and route-table URL resolving, capture and document drift, removed commands); Markdown twins against their sources with only link and symbol normalization; sitemap equals the
indexable pages; feeds parse; `security.txt` expiry; hashed and referenced assets; CSS, JS, font and
HTML budgets; WCAG contrast of the colour tokens in both themes (body text and links 7:1, secondary text and the nine syntax colours 4.5:1); nginx.conf headers; no legacy commands
or rule files and no sales wording on hand-written pages.

## Vector glyphs and social cards

`glyphs.py` converts decorative symbols, including HTML entities, into inline SVGs
using currentColor, explicit dimensions, aria-hidden and focusable=false. An adjacent
accessible label preserves each symbol's meaning. Published Markdown and LLM text
use readable ASCII equivalents (`->`, `[yes]`, `[no]`, `[pending]`, etc.); repository
sources and recorded CLI captures stay byte-for-byte unchanged. New unmapped symbols
fail generation rather than falling back to a platform font. Prose punctuation stays text.
`check.py` scans every served text file, including encoded HTML, CSS and JS characters.

For each unique page card, `social.py` uses the Pillow artwork in `og.py` with the
captured hero graph. `browser/social.js` draws only when `renderFrame(seconds)` is
called: 24 CDP frames at 8 fps make a seamless three-second loop. Subtle cyan signals
follow the real graph edges; neither randomness nor wall-clock animation is involved.
FFmpeg uses one `palettegen`/`paletteuse` palette for the entire loop, then gifsicle
runs `-O3 --lossy=40`. The static fallback is decoded from the optimized GIF's first
frame so its pixels match exactly. Twitter has its own 1200×600 composition with a
repositioned footer. All image copy comes from page headings and meta descriptions.
Error and offline pages also have their own page copy and image triplets.
Every image reference carries `?v=<sha256 prefix>` calculated from its shipped bytes.

After changing page titles/descriptions or social art run `social.py`, commit the images and manifest.
Install the rendering dependencies locally (they are excluded from CI's `requirements.txt`):

```sh
tools/website/.venv/bin/pip install -r tools/website/requirements-social.txt
tools/website/.venv/bin/playwright install chromium
# Install ffmpeg and gifsicle with the system package manager.
# DCTX_CHROME=/path/to/chrome selects an already installed Chrome instead.
tools/website/.venv/bin/python tools/website/social.py
tools/website/.venv/bin/python tools/website/build.py
```

`social-manifest.json` records each slug's input digest and the file name, SHA-256 and byte
size of its GIF, PNG and Twitter PNG. The input digest covers exactly the title, crumb,
description, route-order seed, scene geometry and raw `og.py`, `browser/social.js` and
`browser/social.css` bytes. Copy and geometry are canonical JSON (sorted keys, UTF-8,
compact separators); it and each source are prefixed by their eight-byte big-endian length.
The manifest records each card’s input digest and its three generated images.

`build.py` validates every card before writing any output, copies the committed bytes and
uses the manifest's file names and hashes in the head tags. Missing or stale cards fail with
`social images stale: run tools/website/social.py`. There is no rendering bypass.
`check.py` independently validates manifest coverage, input digests, file hashes and sizes,
then decodes images with Pillow to check dimensions, GIF budgets/animation and exact
frame-zero fallback pixels. Neither build nor check imports Playwright or runs an encoder.
Temporary rendering frames and browser profiles never enter the served tree.
