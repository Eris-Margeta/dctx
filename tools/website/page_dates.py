# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Git supplies content dates at refresh time. Ordinary builds only read dates.json."""
from __future__ import annotations

import ast
import datetime as dt
from pathlib import Path
import subprocess

import data
from common import BENCHMARK_INPUTS, iso_of
from pages.benchmarks import SAMPLES
from pages.news_content import NEWS
from routes import DOCS, Route, build_routes

PAGES = "tools/website/pages/"
DEMO = "tools/website/data/demo.json"
FACTS = "tools/website/data/facts.json"
NEWS_FILE = PAGES + "news_content.py"
MEASUREMENTS = (DEMO, data.BENCH, data.STAB, data.RUN7)
ANIMATIONS = (PAGES + "animations.py", "tools/website/src/anim.js", DEMO)


def facts(*keys: str) -> tuple[str, ...]:
    return tuple(FACTS + "#" + key for key in keys)


START = (PAGES + "paths.py", "VERSION", *facts("notice", "notice_status", "personas"))
GUIDANCE = (*START, *facts("scopes", "responsibilities"))

# Only page content belongs here. Build IDs, asset hashes, footers and
# regenerated HTML would bump unrelated URLs on every site rebuild.
INPUTS = {
    "/": (PAGES + "home.py", PAGES + "tour.py", *GUIDANCE, *MEASUREMENTS, *ANIMATIONS,
          *facts("released", "ways", "philosophy", "install"), "README.md",
          "docs/MODALITIES.md", "docs/BENCHMARK-20261111.md"),
    "/docs/": (PAGES + "docs.py", "tools/website/routes.py", *(f for _, f, *_ in DOCS)),
    "/start/": (*GUIDANCE, *facts("safe_path")),
    "/for-ai-evaluators/": (PAGES + "paths.py", "VERSION", *MEASUREMENTS,
                            *facts("version", "released", "release_tag", "is", "is_not",
                                   "verify_download", "modalities", "scopes", "notice", "notice_status",
                                   "responsibilities", "benchmarks", "removed", "verify")),
    "/cli/": (PAGES + "reference.py", DEMO, "docs/CLI-EXIT-CODES.md"),
    "/languages/": (PAGES + "reference.py", DEMO, "README.md"),
    "/examples/": (PAGES + "examples.py", DEMO),
    "/templates/": (PAGES + "examples.py", DEMO, "docs/ADR-003-Templating-Engine.md",
                    "crates/dctx-template/templates/default.dctx_template",
                    "crates/dctx-template/templates/stamped.dctx_template"),
    "/playground/": (PAGES + "playground.py", DEMO, "tools/playground/openapi.json",
                     "tools/playground/samples.tsv"),
    "/benchmarks/": (*BENCHMARK_INPUTS, data.BENCH, data.STAB, data.RUN7, *SAMPLES),
    "/news/": (NEWS_FILE,),
    "/how-it-works/": ANIMATIONS,
}


def inputs(route: Route) -> tuple[str, ...]:
    if route.source:
        return (route.source,)
    if route.kind == "post":
        return (NEWS_FILE + "#" + route.extra["post"]["slug"],)
    if route.extra.get("persona"):
        return (*START, DEMO)
    return INPUTS[route.path]


def lastmod(route: Route) -> str:
    stamps = []
    for key in inputs(route):
        value = iso_of(key)
        if not value:
            raise ValueError(f"{route.path} has no commit date for {key}. Run build.py --refresh-dates")
        stamp = dt.datetime.fromisoformat(value.replace("Z", "+00:00"))
        if stamp.tzinfo is None:
            raise ValueError(f"{key} needs a timezone-aware commit date")
        stamps.append(stamp)
    return max(stamps).isoformat()


def latest_update() -> str:
    """Newest indexable content timestamp, comparing instants across zones."""
    return max((lastmod(r) for r in build_routes(NEWS) if r.indexable),
               key=dt.datetime.fromisoformat)


def source_dates(root: Path) -> dict[str, str]:
    def git(*args: str) -> str:
        return subprocess.check_output(["git", "-C", str(root), *args], text=True).rstrip()

    if git("rev-parse", "--is-shallow-repository") == "true":
        raise ValueError("Refresh website dates in a checkout with complete history")
    # Each news article is a literal in one shared list. Follow only the lines
    # of that article, including deletions, without executing historical code.
    tree = ast.parse(git("show", "HEAD:" + NEWS_FILE))
    posts, = [node.value for node in tree.body if isinstance(node, ast.Assign)
              and any(isinstance(t, ast.Name) and t.id == "NEWS" for t in node.targets)]
    ranges = {}
    for post in posts.elts:
        slug, = [ast.literal_eval(v) for k, v in zip(post.keys, post.values)
                 if isinstance(k, ast.Constant) and k.value == "slug"]
        ranges[NEWS_FILE + "#" + slug] = f"{post.lineno},{post.end_lineno}:{NEWS_FILE}"
    # Track fields separately so an evaluator claim cannot change the date of every setup page.
    # The JSON object is parsed for line positions only. No values are executed.
    fields = ast.parse(git("show", "HEAD:" + FACTS), mode="eval").body
    for key, value in zip(fields.keys, fields.values):
        ranges[FACTS + "#" + key.value] = f"{key.lineno},{value.end_lineno}:{FACTS}"
    out = {}
    for key in sorted({p for r in build_routes(NEWS) if r.indexable for p in inputs(r)}):
        args = ("-L", ranges[key]) if key in ranges else ("--", key)
        value = git("log", "-1", "--no-patch", "--format=%cI", *args)
        if not value:
            raise ValueError(f"No Git date for {key}. Commit the page source before refreshing")
        out[key] = value
    return out
