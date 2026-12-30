# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Check evidence-layer source boundaries without building or fetching dependencies."""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/engine-contract"))
from check_imports import rust_code, use_paths  # noqa: E402

FACADE = Path("crates/dctx/src/evidence")
CLI = Path("crates/dctx-cli/src")
DOMAIN_CRATES = {"dctx_core", "dctx_hash", "serde", "serde_json"}
EFFECT_MODULES = {"env", "ffi", "fs", "io", "net", "os", "process", "thread"}
EFFECT_MACROS = "print|println|eprint|eprintln|dbg|env|option_env|include_bytes|include_str"
DYNAMIC_SOURCE = re.compile(r"\binclude\s*!|#\s*\[[^\]]*\bpath\s*=")
QUALIFIED = re.compile(r"\b\w+(?:\s*::\s*\w+)+")
USE = re.compile(r"\buse\s+([^;]+);")
EXTERN = re.compile(r"\bextern\s+crate\s+(\w+)")


def dependency_names(manifest):
    document = tomllib.loads(manifest.read_text(encoding="utf-8"))
    return {
        name.replace("-", "_"): spec.get("package", name).replace("-", "_")
        if isinstance(spec, dict) else name.replace("-", "_")
        for table in (document, *document.get("target", {}).values())
        for kind in ("dependencies", "dev-dependencies", "build-dependencies")
        for name, spec in table.get(kind, {}).items()
    }


def path_references(code):
    for match in USE.finditer(code):
        for path in use_paths(match[1]):
            yield match.start(), re.sub(r"\s+", "", path).removeprefix("::")
    remaining = USE.sub(lambda match: re.sub(r"[^\n]", " ", match[0]), code)
    for match in QUALIFIED.finditer(remaining):
        yield match.start(), re.sub(r"\s+", "", match[0])
    for match in EXTERN.finditer(remaining):
        yield match.start(), match[1]


def domain_path_allowed(parts, dependency, relative):
    root, *rest = parts
    if root == "crate":
        return rest[:2] == ["evidence", "domain"]
    if root == "super":
        # Rust's file modules may climb back to domain, and no farther.
        local = relative.relative_to(FACADE)
        depth = len(local.parts) - (2 if local.name == "mod.rs" else 1)
        climb = next((index + 1 for index, part in enumerate(rest) if part != "super"), len(parts))
        return climb <= depth
    if root == "std":
        if not rest or rest[0] == "*" or rest[0] in EFFECT_MODULES:
            return False
        return rest[0] != "time" or rest[1:2] == ["Duration"]
    return dependency is None or dependency in DOMAIN_CRATES


def check_source(relative, source, dependencies, domain=False, cli=False):
    code = rust_code(source)
    # Mask raw identifier prefixes while keeping diagnostic offsets.
    code = re.sub(r"\br#(?=\w)", "  ", code)
    violations = []
    for pos, ref in path_references(code):
        parts = ref.split("::")
        dependency = dependencies.get(parts[0])
        if domain and not domain_path_allowed(parts, dependency, relative):
            violations.append((pos, f"domain boundary forbids {ref}"))
        if cli and dependency and (dependency == "dctx" or dependency.startswith("dctx_")):
            if dependency != "dctx" or parts[1:2] != ["evidence"]:
                violations.append((pos, f"CLI evidence must use dctx::evidence, found {ref}"))
    for match in DYNAMIC_SOURCE.finditer(code):
        violations.append((match.start(), "evidence modules must use ordinary Rust module files"))
    if domain:
        for match in re.finditer(rf"\b(?:{EFFECT_MACROS})\s*!", code):
            violations.append((match.start(), f"domain boundary forbids {match[0].strip()}"))
    return [
        f"{relative}:{code.count(chr(10), 0, pos) + 1}: {message}"
        for pos, message in sorted(set(violations))
    ]


def check(root):
    facade = sorted((root / FACADE).rglob("*.rs"))
    cli = sorted([*(root / CLI / "evidence").rglob("*.rs"), *(root / CLI).glob("evidence.rs")])
    dependencies = {
        layer: dependency_names(root / layer / "Cargo.toml")
        for layer in (Path("crates/dctx"), Path("crates/dctx-cli"))
    }
    errors = []
    for paths, is_cli in ((facade, False), (cli, True)):
        for path in paths:
            relative = path.relative_to(root)
            layer = Path(*relative.parts[:2])
            domain = relative.is_relative_to(FACADE / "domain") or relative == FACADE / "domain.rs"
            errors.extend(check_source(
                relative, path.read_text(encoding="utf-8"), dependencies[layer], domain, is_cli,
            ))
    return len(facade) + len(cli), errors


def main():
    count, errors = check(ROOT)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"Evidence architecture check passed ({count} source files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
