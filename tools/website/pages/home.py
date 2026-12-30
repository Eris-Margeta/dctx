"""The evidence-first home page and captured workflow showcase."""
from __future__ import annotations

import datetime
import importlib
import importlib.util
import re

import data
import facts as factsrc
from common import PRODUCT_NAME, REPO, VERSION, e, line_of, read, src
from components import code, output_examples
from pages.paths import PATHS_INTRO, md_inline, notice, responsibilities, scopes, selector
from pages.tour import tour
from routes import has_why

# The first commit of the repository. The age shown on the home page is counted from here to the release
# date in facts.json, never to the clock, so the build stays reproducible and the number moves with each release.
FIRST_COMMIT = datetime.date(2026, 1, 8)


def age_at_release(released: str) -> int:
    """Whole months (rounded) from the first commit to the release date."""
    days = (datetime.date.fromisoformat(released) - FIRST_COMMIT).days
    return round(days / 30.4375)


def status(f: dict) -> str:
    """Show the release timeline and where to check compatibility."""
    months = age_at_release(f["released"])
    started = FIRST_COMMIT.strftime("%B %Y")
    first = f"{FIRST_COMMIT.day} {FIRST_COMMIT.strftime('%B %Y')}"
    timeline = [
        ("tl-done", started, f"First commit {first}"),
        ("tl-now", f"{VERSION} &middot; today", f"{months} months in development at the {VERSION} release; not yet stable"),
        ("tl-way", "denoising", "Breaking changes are expected often until 2.0"),
        ("tl-goal", "2.0 &middot; stable", "Stability is the goal of version 2.0, and the project is working toward it."),
    ]
    tl = '<ol class="timeline" aria-label="Project timeline">' + "".join(
        f'<li class="{c}"><b>{a}</b><span>{e(b)}</span></li>' for c, a, b in timeline) + "</ol>"
    more = """<p>Pin the dctx version and review the documented contracts before using its output
    in scripts or tooling. <a href="/changelog/">See the release history</a>.</p>"""
    return f"""<aside class="sec-status" id="status" aria-labelledby="status-h">
 <div class="wrap">
  <div class="status-panel">
   <div class="status-main">
    <p class="eyebrow status-eyebrow">Project status &middot; in development since {started}</p>
    <h2 id="status-h">Not yet stable. Working toward 2.0.</h2>
    <p>dctx is <strong>not yet stable</strong> and <strong>not enterprise-ready</strong>. Until version 2.0, expect breaking changes often.</p>
    {tl}
   </div>
   <div class="status-more status-wide">{more}</div>
   <details class="status-more status-narrow"><summary><svg class="disclosure" width="10" height="10" viewBox="0 0 10 10" fill="currentColor" aria-hidden="true" focusable="false"><path d="m2 1 6 4-6 4z"/></svg>Version and compatibility</summary>{more}</details>
  </div>
 </div>
</aside>"""


def facts() -> tuple[str, int]:
    r7 = data.run7()
    stab = data.stability()
    langs = data.languages()
    net, net_line = data.network_zero()
    lo, hi, n = r7["cold"]["dctx"]
    rows = [
        ("grep + read", 'the baseline for choosing a mode; count startup and every agent turn. '
         + '<a class="src" href="/docs/modalities/">Choosing how to use dctx</a>'),
        (f"{lo:.2f}&ndash;{hi:.2f}&nbsp;s", f"cold index of {n} benchmark corpora, median of 3 runs. " + src(data.RUN7, "run 7")),
        (f'{langs["total"]}', f'language families: {langs["tiers"]["full"]} full, {langs["tiers"]["outline"]} outline, '
         f'{langs["tiers"]["docs"]} docs. <a class="src" href="/languages/">dctx languages</a>'),
        (stab["text"], f'text and {stab["json"]} JSON answers byte-identical after unrelated edits. ' + src(data.STAB, "report", stab["line"])),
        (str(net), "socket attempts by dctx in every traced benchmark variant. " + src(data.BENCH, "network", net_line)),
    ]
    html = '<dl class="facts">' + "".join(f"<div><dt>{a}</dt><dd>{b}</dd></div>" for a, b in rows) + "</dl>"
    return html, len(rows)


def bench_table() -> str:
    report = read("docs/BENCHMARK-20261111.md")
    summary = data.section(report, "Round two verdict").lstrip().split("\n\n", 1)[0]
    return (f'<p>{e(summary)} '
            '<a href="/benchmarks/#grep-read">Whole-session benchmark and method</a></p>')


ANIMATIONS = ("two_scopes", "calls_times_context", "prefix_stability", "giant_folder", "safe_path")


def anim(name: str) -> str:
    """ANIMATION HOOK: the HTML of pages.animations.<name>() in its slot, or nothing without the module."""
    if name not in ANIMATIONS or importlib.util.find_spec("pages.animations") is None:
        return ""
    fn = getattr(importlib.import_module("pages.animations"), name, None)
    html = fn() if callable(fn) else ""
    return f'<div class="anim-slot" data-anim="{name}">{html}</div>' if html else ""


def rust_dependency() -> str:
    body = data.section(read("docs/MODALITIES.md"), "Rust library")
    return re.search(r"```toml\n(.*?)```", body, re.S).group(1).rstrip("\n")


def modalities() -> str:
    items = "".join(f'<li><h3><a href="{m["link"]}">{e(m["name"])}</a></h3><p>{md_inline(m["line"][:1].upper() + m["line"][1:])}</p>'
                    f'<p class="status">{e(m["status"])}</p></li>' for m in factsrc.load()["ways"])
    return f'<ul class="mods">{items}</ul>'


def body() -> str:
    f = factsrc.load()
    facts_html, _ = facts()
    privacy = [
        ("Ignore rules first.", "<code>.gitignore</code>, <code>.dctxignore</code> and a global ignore exclude files before they are opened.", "Excluded from normal selection"),
        ("A built-in deny with no override.", "Env files, private keys, credential and secret files are listed by name but never read.", "Sensitive files"),
        ("<code>.git</code> is closed.", "Never listed or read by the map verbs, never read by <code>pack</code>.", "at any depth is never listed"),
        ("No symlink escapes.", "Files open with <code>O_NOFOLLOW</code>; symlinked directories are never entered.", "Symlinks"),
        ("Local only.", "No telemetry, no model calls, no network for pack and map.", "have **no telemetry**"),
    ]
    priv = '<ul class="checks">' + "".join(
        f'<li><svg class="privacy-check" width="14" height="12" viewBox="0 0 14 12" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true" focusable="false"><path d="m1 5 4 4 7-7"/></svg><strong>{a}</strong> {b} {src("README.md", "README", line_of("README.md", n))}</li>' for a, b, n in privacy) + "</ul>"
    why = ' <a href="/why/">Why dctx exists, in plain words</a>.' if has_why() else ""
    release = f"{REPO}/releases/tag/v{VERSION}"
    html = f"""
<section class="hero" aria-labelledby="hero-title">
 <div class="wrap">
  <div class="hero-grid">
   <h1 id="hero-title">{PRODUCT_NAME}</h1>
   <div class="hero-copy">
    <p class="lede">dctx retrieves exact source bytes and assembles bounded project context. Use it in your terminal, hand the output to an agent, or embed the engine in your own tool.</p>
    <p>Run it locally on the project scope you choose. Source evidence includes the file and byte range so you can verify what was read.</p>
    <div class="actions">
     <a class="btn btn-primary" href="#evidence">Read source evidence</a><a class="btn" href="#workflows">Explore workflows</a><a class="btn" href="{REPO}">GitHub</a>
    </div>
   </div>
  </div>
 </div>
</section>

<section class="sec" id="evidence" aria-labelledby="evidence-h">
 <div class="wrap cols cols-2">
  <div class="measure">
   <h2 id="evidence-h">Verify a claim against source</h2>
   <p>When you already know the file and offsets, request the exact bytes. This example reads bytes 0 through 13 of <code>src/lib.rs</code>. Use a <a href="/docs/readme/#from-source">source build</a> at a project root where that file has at least 14 bytes.</p>
   <p><a href="/docs/evidence/">Evidence command, output and limits</a></p>
  </div>
  <div>
   {code("Read an exact byte range", "dctx evidence --place . --range src/lib.rs 0 14 --max-bytes 8192", "shell")}
  </div>
 </div>
</section>

<section class="sec" id="workflows" aria-labelledby="workflows-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="workflows-h">Gather context for the task</h2></div>
  <ul class="mods">
   <li><h3><a href="/docs/context/">Named context</a></h3><p>Start from a file, symbol name or stable ID. Get the target source and a bounded set of related records.</p></li>
   <li><h3><a href="/cli/#pack-a-project">Project and task packs</a></h3><p>Collect selected files into one document, or give the task pack a query and estimated-token budget.</p></li>
   <li><h3><a href="/templates/">Templates</a></h3><p>Choose how a project pack is laid out with a built-in or custom template.</p></li>
   <li><h3><a href="/docs/map-mode/">Explore with map</a></h3><p>Find a declaration, inspect its relationships and read the exact source for its ID.</p></li>
  </ul>
  {tour()}
 </div>
</section>

{status(f)}

<section class="sec" id="holy-trinity-testing" aria-labelledby="trinity-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="trinity-h">Holy Trinity Testing</h2>
   <p>Can a receiver still use a fragment after its context resets?</p></div>
  <p>dctx checks this with <a href="https://github.com/Eris-Margeta/holy-trinity-testing">Holy Trinity Testing</a>.
  <strong>TLA+</strong> explores event orderings. <strong>Lean 4</strong> proves reuse and accounting rules.
  <strong>Bend 2</strong> predicts outcomes that tests replay against the Rust engine.</p>
  <p><a href="{REPO}/tree/main/docs/formal/dctx-evidence">Inspect the models and run <code>just trinity</code> &rarr;</a></p>
 </div>
</section>

<section class="sec sec-paths" id="paths" aria-labelledby="paths-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="paths-h">Choose your path</h2><p>{PATHS_INTRO}</p></div>
  {selector(3)}
  {notice("notice-h", level=3, title="Not sure? Take the safe path")}
  {anim("safe_path")}
  <p><a href="/start/">The safe path, the two scopes and every path in full &rarr;</a></p>
 </div>
</section>

<section class="sec" aria-labelledby="what-the-output-looks-like">
 <div class="wrap">{output_examples()}</div>
</section>

<section class="sec" id="proof" aria-labelledby="proof-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="proof-h">What has been measured</h2><p>Each number links to the document it is parsed from.</p></div>
  {facts_html}
  {bench_table()}
  <p class="caveat">Returned bytes do not measure whole-session cost or establish an advantage over grep plus narrow line-range reads. <a href="/docs/modalities/">Choose a mode</a> and count startup context, all model turns and cached input. <a href="/benchmarks/">Evidence and secondary historical tables</a></p>
  {anim("calls_times_context")}
 </div>
</section>

<section class="sec" id="modalities" aria-labelledby="mod-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="mod-h">Ways to use it</h2><p>One binary, several modalities. Each has its own setup, cost and limits.</p></div>
  {modalities()}
  {anim("giant_folder")}
 </div>
</section>

<section class="sec" id="responsibilities" aria-labelledby="resp-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="resp-h">Who is responsible for what</h2><p>Each level of use has its own responsibilities. <a href="/start/#responsibilities">In full</a></p></div>
  {responsibilities()}
 </div>
</section>

<section class="sec" id="philosophy" aria-labelledby="phil-h">
 <div class="wrap cols cols-2">
  <div class="measure">
   <h2 id="phil-h">Philosophy</h2>
   <p>{md_inline(f["philosophy"])}{why}</p>
   {anim("prefix_stability")}
  </div>
  <div>
   <h3 id="privacy">Ignored means never read</h3>
   {priv}
   <p class="note">dctx decides by file name: a secret pasted into an ordinary source file is not detected. {src("README.md", "README", line_of("README.md", "dctx decides by file name only"))}</p>
  </div>
 </div>
</section>

<section class="sec" id="install" aria-labelledby="install-h">
 <div class="wrap">
  <div class="sec-head"><h2 id="install-h">Install</h2><p>Two scopes of the same binary: yours on PATH, and one pinned inside a project.</p></div>
  <div class="cols cols-2">
   <div>
    <h3>System binary <span class="state">available now</span></h3>
    <p>{md_inline(f["install"]["system"])} <a href="{release}">GitHub Releases (v{VERSION})</a> {src("README.md", "README", line_of("README.md", "## Installation"))}</p>
    {code("Quick start (README)", data.readme_block("Quick Start"), "shell")}
    {code("From source (Rust 1.91 or newer)", data.readme_block("From source"), "shell")}
   </div>
   <div>
    <h3>Project libraries <span class="state">Go checkout, Python wheels, Node on npm</span></h3>
    <p>{md_inline(f["install"]["project"])}</p>
    {code("Cargo.toml (Rust facade, from Git today)", rust_dependency())}
    <h4>Two scopes, one binary</h4>
    {scopes()}
    <p class="note"><a href="/docs/modalities/">Compare modes, installs and status</a></p>
   </div>
  </div>
  {anim("two_scopes")}
 </div>
</section>
"""
    return html
