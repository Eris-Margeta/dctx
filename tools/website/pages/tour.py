"""The home showcase: four ways to use dctx, each a plain-language step beside the real command and its output.

Every terminal line is captured data from data/demo.json (capture.py on sample/); long outputs are cut to
excerpts with an exact "… N lines" marker, never retyped. The page carries every step and every panel in
full: without JS the steps read as a list and the panels follow one another; with JS (src/hero.js) the
panels share one cell of a grid, so the tallest one sets the height and switching never moves the page."""
from __future__ import annotations

import json

import highlight
from common import VERSION, e, rec
from components import command_html, meta_line
from pages.paths import md_inline


def _lines(record: dict, keep: list[tuple[int, int]] | None = None, stdout: str | None = None,
           lang: str | None = None) -> list[str]:
    """The command, the kept stdout ranges (inclusive, highlighted over the whole text), a marker for each gap,
    and the facts line. Without ranges the whole stdout is shown."""
    text = record["stdout"] if stdout is None else stdout
    body = text[:-1] if text.endswith("\n") else text
    out = highlight.lines(body, lang or highlight.output_lang(record["argv"], body))
    keep = keep or [(0, len(out) - 1)]
    rows = [("cmd", command_html(record))]
    at = 0
    for a, b in keep:
        if a > at:
            rows.append(("gap", f"… {a - at} lines"))
        rows += [("out", t) for t in out[a:b + 1]]
        at = b + 1
    if at < len(out):
        rows.append(("gap", f"… {len(out) - at} more lines"))
    return [f'<span class="ln {c}">{t or " "}</span>' if c != "gap" else f'<span class="ln out hdrl">{e(t)}</span>'
            for c, t in rows] + [meta_line(record)]


def _pack() -> list[str]:
    return _lines(rec("pack"), [(0, 1), (11, 14), (28, 30)])


def _task() -> list[str]:
    return _lines(rec("pack-for"), [(0, 3), (14, 18), (26, 26)])


def _agent() -> list[str]:
    return _lines(rec("find")) + ['<span class="ln gap"></span>'] + _lines(rec("read"))


def _library() -> list[str]:
    r = rec("read-json")
    pretty = json.dumps(json.loads(r["stdout"]), ensure_ascii=False, indent=1) + "\n"
    rows = _lines(r, [(0, 3), (13, 17), (29, 29), (38, 38)], stdout=pretty, lang="json")
    return rows[:1] + ['<span class="ln out hdrl"># one JSON line; pretty-printed here</span>'] + rows[1:]


# (id, short label, title, one plain sentence (backticks become code), link, link text, panel lines)
STEPS = [
    ("chat", "Project pack", "Package selected files",
     "Render a folder as one document for review or for a prompt. Ignore rules and sensitive-file protections apply.",
     "/cli/#pack-a-project", "Pack a project", _pack),
    ("task", "Task pack", "Gather context for a query",
     "Give the task pack a few search terms and an estimated-token budget. It ranks lexical matches and includes "
     "their source and related records as space allows.", "/cli/#pack-for-a-task", "Pack for a task", _task),
    ("agent", "Map", "Find a symbol and read its source",
     "Search by name, then use an ID from the results to request the corresponding source. Scope the search to "
     "the part of the project you are working on.", "/docs/map-mode/", "Map mode guide", _agent),
    ("lib", "Integration", "Consume structured source records",
     "The CLI can emit JSON for scripts. Use the Rust facade for an embedded engine, or the Go, Python and Node "
     "wrappers for the RPC transport.",
     "/docs/modalities/#python-node-and-go-wrappers", "Integrate dctx", _library),
]


def tour() -> str:
    tabs, panels = [], []
    for i, (sid, label, title, line, link, link_text, lines) in enumerate(STEPS):
        on = i == 0
        tabs.append(
            f'<li class="tour-step{" on" if on else ""}"><button class="tour-tab" type="button" role="tab" id="tour-t-{sid}" '
            f'aria-controls="tour-p-{sid}" aria-selected="{"true" if on else "false"}"{"" if on else " tabindex=\"-1\""}>'
            f'<span class="tour-n" aria-hidden="true">{i + 1}</span><span class="tour-k">{e(label)}</span>'
            f'<span class="tour-title">{e(title)}</span><span class="tour-bar" aria-hidden="true"><i></i></span></button>'
            f'<p class="tour-line">{md_inline(line)} <a href="{link}">{e(link_text)}</a></p></li>')
        body = "".join(lines())
        panels.append(
            f'<div class="tour-panel{" on" if on else ""}" role="tabpanel" id="tour-p-{sid}" aria-labelledby="tour-t-{sid}" tabindex="0">'
            f'<p class="tour-cap"><b>{e(title)}</b> {md_inline(line)}</p>'
            f'<div class="term tour-term"><div class="term-bar"><span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>'
            f'<span class="title">~/kiosk &middot; dctx {VERSION}</span><span class="tour-of">{i + 1}/{len(STEPS)}</span></div>'
            f'<pre>{body}</pre></div></div>')
    return f"""<div class="tour" data-tour>
 <div class="tour-side">
  <p class="eyebrow tour-eyebrow" id="tour-h">Captured examples</p>
  <ol class="tour-steps" role="tablist" aria-labelledby="tour-h">{"".join(tabs)}</ol>
 </div>
 <div class="tour-screen">{"".join(panels)}</div>
 <p class="tour-note">Real commands and output, recorded from the dctx {VERSION} binary on the <a href="/examples/">kiosk sample project</a>; long output is cut where it says &hellip;</p>
</div>"""
