# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

import tempfile
import unittest
from pathlib import Path

from scripts import architecture_health as health


class ArchitectureHealthTests(unittest.TestCase):
    def test_domain_rejects_effects_and_outward_dependencies(self):
        cases = {
            "use std::{path::Path, fs::{self as disk}};": "std::fs",
            "use std as system;": "std",
            "const T: std::time::SystemTime = todo!();": "std::time::SystemTime",
            "fn token() { let _ = ::std::r#env::var(\"TOKEN\"); }": "std::env::var",
            "fn trace() { std::dbg!(1); }": "dbg!",
            "static SOURCE: &str = include_str!(\"../../secret.txt\");": "include_str!",
            "use crate::{evidence::{domain::Pin, adapters::Store}};": "crate::evidence::adapters::Store",
            "type T = super::super::adapters::Store;": "super::super::adapters::Store",
            "extern crate cache;": "cache",
            "type T = cache::Record;": "cache::Record",
            "#[path = \"../adapter.rs\"] mod hidden;": "ordinary Rust module files",
            "#[cfg_attr(unix, path = \"../adapter.rs\")] mod hidden;": "ordinary Rust module files",
        }
        path = health.FACADE / "domain" / "pin.rs"
        for source, expected in cases.items():
            with self.subTest(source=source):
                errors = health.check_source(path, source, {"cache": "dctx_adapter_cache"}, domain=True)
                self.assertIn(expected, "\n".join(errors))

    def test_domain_accepts_pure_dependencies_and_ignores_comments_and_literals(self):
        path = health.FACADE / "domain" / "nested" / "mod.rs"
        source = """
            use std::{path::Path, time::Duration};
            use crate::evidence::domain::Pin;
            use super::Scope;
            use dctx_hash::Digest;
            use serde::{Serialize, Deserialize};
            /* std::fs /* include!(...) */ */
            const DOC: &str = r#"std::env::var; println!(...)"#;
            fn local() { let path = Path::new("x"); }
        """
        dependencies = {name: name for name in health.DOMAIN_CRATES}
        self.assertEqual(health.check_source(path, source, dependencies, domain=True), [])

    def test_domain_file_cannot_reach_parent_layer(self):
        for path in (health.FACADE / "domain.rs", health.FACADE / "domain" / "mod.rs"):
            errors = health.check_source(path, "use super::Port;", {}, domain=True)
            self.assertEqual(len(errors), 1)

    def test_cli_delegates_through_public_evidence_api(self):
        path = health.CLI / "evidence.rs"
        dependencies = {"api": "dctx", "core_alias": "dctx_core", "serde_json": "serde_json"}
        accepted = "use api::evidence::Request; fn output() { serde_json::to_string(&request); }"
        self.assertEqual(health.check_source(path, accepted, dependencies, cli=True), [])
        rejected = "use api::{evidence::Request, Session};\nfn plan() { core_alias::budget::select(); }"
        errors = health.check_source(path, rejected, dependencies, cli=True)
        self.assertEqual(len(errors), 2)
        self.assertIn(":1:", errors[0])
        self.assertIn(":2:", errors[1])

    def test_scopes_and_target_dependency_aliases(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            manifest = "[target.'cfg(unix)'.dependencies]\ncache_alias = { package = 'dctx-adapter-cache' }"
            for crate in ("dctx", "dctx-cli"):
                path = root / "crates" / crate / "Cargo.toml"
                path.parent.mkdir(parents=True)
                path.write_text(manifest, encoding="utf-8")
            self.assertEqual(health.check(root), (0, []))
            for path in (health.FACADE / "adapters" / "local.rs", health.CLI / "legacy.rs"):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("use cache_alias::Store;", encoding="utf-8")
            self.assertEqual(health.check(root), (1, []))
            path = root / health.CLI / "evidence" / "show.rs"
            path.parent.mkdir()
            path.write_text("use cache_alias::Store;", encoding="utf-8")
            count, errors = health.check(root)
            self.assertEqual(count, 2)
            self.assertEqual(len(errors), 1)
            self.assertIn("cache_alias::Store", errors[0])
