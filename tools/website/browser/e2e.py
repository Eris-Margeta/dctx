# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check the staged website on a local URL. Live playground checks are opt-in.

Usage: python tools/website/browser/e2e.py BASE [frontpage,motion,reduced,nojs,search]
Use playground for a live local upstream or offline for an absent upstream.
DCTX_CHROME can select an installed Chrome executable.
"""
import argparse
import json
import os

from playwright.sync_api import sync_playwright

DEFAULT = ("frontpage", "motion", "reduced", "nojs", "search")
GROUPS = (*DEFAULT, "playground", "offline")
TOUR_STEPS = ("chat", "task", "agent", "lib")
EVIDENCE_COMMAND = "dctx evidence --place . --range src/lib.rs 0 14 --max-bytes 8192"

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("base", help="local website origin")
parser.add_argument("groups", nargs="?", help="comma-separated check groups")
args = parser.parse_args()
BASE = args.base.rstrip("/")
only = set(args.groups.split(",")) if args.groups is not None else set(DEFAULT)
if unknown := only.difference(GROUPS):
    parser.error(f"unknown check group(s): {', '.join(sorted(unknown))}")
results = []


def rec(name, ok, detail=""):
    results.append((name, ok, detail))
    print(("ok   " if ok else "FAIL ") + name + (" " + str(detail) if detail else ""), flush=True)


def ctx(p, width=1440, height=900, **kw):
    b = p.chromium.launch(
        executable_path=os.environ.get("DCTX_CHROME") or None,
        args=["--force-color-profile=srgb", "--disable-gpu"],
    )
    c = b.new_context(viewport={"width": width, "height": height}, **kw)
    c.set_default_timeout(8_000)
    return b, c


def want(n):
    return n in only


def check_frontpage(p, width):
    b, c = ctx(p, width=width, reduced_motion="reduce")
    layout = "desktop" if width > 1080 else "mobile"
    try:
        pg = c.new_page()
        pg.goto(BASE + "/")
        pg.evaluate("document.fonts.ready")
        rec(f"{layout}: homepage names the engine",
            pg.get_by_role("heading", level=1).inner_text() == "Deterministic Evidence and Context Engine")

        evidence = pg.get_by_role("region", name="Verify a claim against source")
        trinity = pg.get_by_role("region", name="Holy Trinity Testing")
        rec(f"{layout}: evidence has the exact byte-range command",
            EVIDENCE_COMMAND in evidence.locator("pre").inner_text())
        rec(f"{layout}: evidence links to the guide",
            evidence.get_by_role("link", name="Evidence command, output and limits").get_attribute("href")
            == "/docs/evidence/")
        rec(f"{layout}: Holy Trinity labels and links identify the checks",
            trinity.locator("strong").all_inner_texts() == ["TLA+", "Lean 4", "Bend 2"]
            and trinity.get_by_role("link", name="Holy Trinity Testing", exact=True).get_attribute("href")
            == "https://github.com/Eris-Margeta/holy-trinity-testing"
            and trinity.get_by_role("link", name="Inspect the models and run just trinity",
                                    exact=False).get_attribute("href").endswith("/docs/formal/dctx-evidence"))
        evidence_box = evidence.locator(".measure").bounding_box()
        command_box = evidence.locator(".code").bounding_box()
        widths = pg.evaluate("[document.documentElement.scrollWidth, document.documentElement.clientWidth]")
        rec(f"{layout}: evidence layout fits and uses the expected columns",
            bool(evidence_box and command_box) and widths[0] <= widths[1] and (
                command_box["x"] >= evidence_box["x"] + evidence_box["width"] - 1
                if layout == "desktop" else
                command_box["y"] >= evidence_box["y"] + evidence_box["height"] - 1
            ), {"viewport": width, "widths": widths})

        pg.get_by_role("link", name="Read source evidence", exact=True).click()
        rec(f"{layout}: hero action opens the evidence section", pg.url.endswith("/#evidence"))
        if layout == "mobile":
            pg.locator(".menu summary").click()
            nav_name = "Mobile"
        else:
            nav_name = "Primary"
        pg.get_by_role("navigation", name=nav_name, exact=True).get_by_role(
            "link", name="Evidence", exact=True
        ).click()
        rec(f"{layout}: Evidence navigation opens the exact source guide",
            pg.url.endswith("/docs/evidence/")
            and pg.get_by_role("heading", level=1).inner_text() == "Exact source evidence")
        if layout == "mobile":
            pg.locator(".menu summary").click()
        current = pg.get_by_role("navigation", name=nav_name, exact=True).get_by_role(
            "link", name="Evidence", exact=True,
        )
        rec(f"{layout}: Evidence is marked as the current navigation item",
            current.get_attribute("aria-current") == "page")
    finally:
        b.close()


with sync_playwright() as p:
    if want("frontpage"):
        for width in (1440, 390):
            check_frontpage(p, width)
    if want("motion"):
        b, c = ctx(p, reduced_motion="no-preference")
        pg = c.new_page()
        errs = []
        pg.on("console", lambda m: m.type in ("error", "warning") and errs.append(m.text))
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(BASE + "/")
        pg.locator("[data-tour]").scroll_into_view_if_needed()
        pg.mouse.move(1, 1)
        pg.wait_for_function("document.querySelector('[data-tour].ready:not(.paused)')")
        tour = "(() => { const t = document.querySelector('[data-tour]'); const on = t.querySelector('.tour-panel.on'); return [t.classList.contains('auto'), on.id, on.querySelectorAll('.ln').length, Math.round(t.getBoundingClientRect().height)]; })()"
        first = pg.evaluate(tour)
        rec("showcase: first step complete from the start (never blank)", first[1] == "tour-p-chat" and first[2] > 5, first)
        pg.wait_for_function("document.querySelector('#tour-p-task.on')", timeout=10_000)
        later = pg.evaluate(tour)
        rec("showcase advances by itself, the height stays put", first[0] and later[1] == "tour-p-task" and later[3] == first[3], f"{first} -> {later}")
        pg.locator("#tour-t-lib").click()
        pg.wait_for_timeout(400)
        rec("showcase: a click jumps to that step", pg.evaluate(tour)[1] == "tour-p-lib")
        pg.locator("#tour-t-lib").evaluate("(tab) => tab.blur()")
        pg.hover("[data-tour]")
        pg.wait_for_timeout(8500)
        rec("showcase: hover pauses it", pg.evaluate(tour)[1] == "tour-p-lib")
        pg.click("#motion-toggle")
        pg.wait_for_timeout(300)
        state = pg.evaluate("[document.documentElement.classList.contains('motion'), document.getElementById('motion-toggle').getAttribute('aria-pressed'), localStorage.getItem('dctx-motion')]")
        rec("motion toggle turns motion off and remembers it", state == [False, "false", "off"], state)
        rec("motion off: no auto-advance, every line at full opacity", not pg.evaluate(tour)[0] and pg.evaluate("[...document.querySelectorAll('.tour-panel.on .ln')].every(l => getComputedStyle(l).opacity === '1')"))
        pg.reload()
        pg.wait_for_timeout(1500)
        rec("motion preference survives a reload", not pg.evaluate("document.documentElement.classList.contains('motion')"))
        previous_theme = pg.evaluate("document.documentElement.dataset.theme")
        pg.click("#theme-toggle")
        theme, stored = pg.evaluate("[document.documentElement.dataset.theme, localStorage.getItem('dctx-theme')]")
        rec("theme toggle sets and stores the theme", theme in ("dark", "light") and theme != previous_theme and stored == theme)
        rec("no console errors on the home page", not errs, errs)
        b.close()
    if want("reduced"):
        b, c = ctx(p, reduced_motion="reduce")
        pg = c.new_page()
        pg.goto(BASE + "/")
        pg.wait_for_timeout(2500)
        rec("prefers-reduced-motion: no motion class", not pg.evaluate("document.documentElement.classList.contains('motion')"))
        rec("prefers-reduced-motion: the showcase stands still", not pg.evaluate("document.querySelector('[data-tour]').classList.contains('auto')"))
        tabs = pg.locator("[data-tour] [role=tab]")
        rec("showcase tabs label every captured panel",
            tabs.count() == len(TOUR_STEPS) and
            [tab.get_attribute("aria-controls") for tab in tabs.all()]
            == [f"tour-p-{step}" for step in TOUR_STEPS])
        pg.locator("#tour-t-chat").focus()
        for step in TOUR_STEPS[1:]:
            pg.keyboard.press("ArrowRight")
            tab = pg.locator(f"#tour-t-{step}")
            panel = pg.locator(f"#tour-p-{step}")
            rec(f"reduced motion: keyboard opens the {step} panel without hiding its output",
                tab.get_attribute("aria-selected") == "true"
                and panel.get_attribute("aria-labelledby") == f"tour-t-{step}"
                and panel.is_visible()
                and panel.locator(".ln").evaluate_all(
                    "(lines) => lines.length > 0 && lines.every(l => getComputedStyle(l).opacity === '1')"))
        pg.keyboard.press("Home")
        rec("showcase Home key restores first step", pg.locator("#tour-p-chat").is_visible())
        rec("prefers-reduced-motion: toggle disabled with a reason", pg.evaluate("document.getElementById('motion-toggle').disabled"))
        b.close()
    if want("nojs"):
        b, c = ctx(p, java_script_enabled=False)
        pg = c.new_page()
        pg.goto(BASE + "/")
        txt = pg.inner_text(".tour-screen")
        panels = pg.locator(".tour-panel")
        rec("no JS: all four showcase panels are visible",
            panels.count() == len(TOUR_STEPS) and all(panel.is_visible() for panel in panels.all()))
        rec("no JS: the real commands are in the page", "dctx pack . --for" in txt and "# exit 0" in txt)
        rec("no JS: toggles stay hidden", pg.locator("#motion-toggle").is_hidden() and pg.locator("#theme-toggle").is_hidden())
        b.close()
    if want("playground"):
        b, c = ctx(p)
        pg = c.new_page()
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(BASE + "/playground/")
        pg.wait_for_function("document.getElementById('pg-status').textContent.startsWith('Online')", timeout=5000)
        rec("playground reports the live service", True, pg.inner_text("#pg-status"))
        pg.click("button[data-cmd=\"map neighbors 's:src/util.rs#greet' --edge calls --dir in\"]")
        pg.wait_for_function("document.querySelector('#pg-out pre').textContent.includes('calls:in:s:src/main.rs#main')", timeout=5000)
        rec("playground runs a quick command", True, pg.inner_text("#pg-out pre").split("\n")[1])
        pg.check("input[name=source][value=files]")
        pg.fill("#pg-cmd", "map skeleton src/lib.rs")
        pg.click("#pg-form button[type=submit]")
        pg.wait_for_function("document.querySelector('#pg-out pre').textContent.includes('s:src/lib.rs#add')", timeout=5000)
        rec("playground runs on pasted files", True)
        pg.fill("#pg-cmd", "cache purge --all --yes")
        pg.click("#pg-form button[type=submit]")
        pg.wait_for_function("document.getElementById('pg-status').textContent.startsWith('Refused')", timeout=5000)
        rec("playground shows a refusal", True, pg.inner_text("#pg-status"))
        rec("no page errors on the playground", not errs, errs)
        b.close()
        b, c = ctx(p, java_script_enabled=False)
        pg = c.new_page()
        pg.goto(BASE + "/playground/")
        pg.fill("#pg-cmd", "map find greet")
        pg.click("#pg-form button[type=submit]")
        pg.wait_for_load_state()
        rec("no JS: the playground form posts and shows the result", "s:src/util.rs#greet" in pg.content() and "<h1>dctx map find greet</h1>" in pg.content(), pg.url)
        b.close()
    if want("offline"):
        b, c = ctx(p)
        pg = c.new_page()
        pg.goto(BASE + "/playground/")
        pg.wait_for_timeout(1500)
        rec("backend down: offline notice and recorded runs", pg.locator("#pg-offline").is_visible() and pg.locator("#rec-find").is_visible(), pg.inner_text("#pg-status"))
        b.close()
    if want("search"):
        b, c = ctx(p)
        pg = c.new_page()
        pg.goto(BASE + "/search/?q=neighbors")
        pg.wait_for_timeout(1000)
        rec("search finds pages", pg.locator("#search-results li").count() > 2, pg.inner_text("#search-note"))
        pg.goto(BASE + "/no-such-page/")
        rec("404 page with search", pg.locator("h1").inner_text() == "Page not found." and pg.locator("#search-form").count() == 1)
        b.close()
failed = [name for name, ok, _ in results if not ok]
print(json.dumps({"passed": len(results) - len(failed), "failed": failed}))
raise SystemExit(1 if failed else 0)
