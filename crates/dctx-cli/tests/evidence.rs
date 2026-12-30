// SPDX-License-Identifier: Apache-2.0
//! Evidence v1 contract at the executable boundary.
#![forbid(unsafe_code)]

mod common;

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write as _};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const RANGE_SOURCE: &str = "pub fn a() {}\n";
const PRIVATE: &str = "hidden_evidence_canary";
const RANGE_FIXTURE: &str = include_str!("../../../docs/design/evidence-v1/range-ready.json");

struct Fixture {
    temp: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            temp: tempfile::tempdir().expect("temporary evidence fixture"),
        };
        fixture.write("src/lib.rs", RANGE_SOURCE);
        fixture
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.temp.path().join("project").join(relative);
        fs::create_dir_all(path.parent().expect("file parent")).expect("fixture directory");
        fs::write(path, content).expect("fixture file");
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dctx-cli"));
        command
            .current_dir(self.temp.path().join("project"))
            .env_clear()
            .env(
                "DCTX_CACHE_DIR",
                self.temp.path().join("unexpected-evidence-cache"),
            )
            .args(["evidence", "--place", "."]);
        common::isolated_dirs(&mut command, self.temp.path());
        command
    }

    fn range(&self, path: &str, start: &str, end: &str) -> Output {
        self.command()
            .args(["--range", path, start, end, "--max-bytes", "8192"])
            .output()
            .expect("evidence range")
    }

    fn request(&self, body: &str) -> Output {
        let mut child = self
            .command()
            .args(["--request", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("evidence request");
        child
            .stdin
            .take()
            .expect("request stdin")
            .write_all(body.as_bytes())
            .expect("write request");
        child.wait_with_output().expect("evidence reply")
    }
}

#[test]
fn cited_excerpt_preserves_exact_source_and_enforces_full_proof_budget() {
    let fixture = Fixture::new();
    let docs = "//! file documentation\n".repeat(300);
    fixture.write("src/lib.rs", &format!("{docs}{RANGE_SOURCE}"));
    let run = |args: &[&str]| {
        fixture
            .command()
            .arg("--excerpt")
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&["--declaration", "src/lib.rs", "a"]);
    assert!(result.status.success());
    assert_eq!(result.stdout, b"src/lib.rs:301-301\npub fn a() {}");
    let range = run(&["--range", "src/lib.rs", "0", "4"]);
    assert_eq!(range.stdout, b"src/lib.rs:1-1\n//! ");
    for args in [
        &["--declaration", "src/lib.rs", "a", "--max-bytes", "256"][..],
        &["--request", "-"],
        &["--stdio"],
        &["--range", ".env", "0", "1"],
    ] {
        let blocked = run(args);
        assert!(!blocked.status.success());
        assert!(blocked.stdout.is_empty());
    }
}

fn packet(id: &str, mode: &str, path: &str, end: usize) -> Value {
    json!({
        "v": 1,
        "id": id,
        "op": "packet",
        "source": {"mode": mode},
        "claims": [{"id": "a", "kind": "range", "path": path, "start": 0, "end": end}],
        "limits": {"wire_bytes": 8192, "expanded_bytes": 8192},
        "delivery": "full"
    })
}

fn check_exit(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn json_frame(bytes: &[u8]) -> Value {
    let line = bytes.strip_suffix(b"\n").expect("frame terminated by LF");
    assert!(!line.contains(&b'\n'), "exactly one JSON frame");
    serde_json::from_slice(line).expect("JSON object")
}

fn response(output: &Output, code: i32, status: &str) -> Value {
    check_exit(output, code);
    let frame = json_frame(&output.stdout);
    assert_eq!(frame["v"], 1);
    assert_eq!(frame["status"], status, "{frame}");
    frame
}

fn assert_refusal(output: &Output, code: i32, status: &str, reason: &str) {
    let frame = response(output, code, status);
    assert_eq!(frame["reason"], reason, "{frame}");
    for key in ["pin", "projection", "witnesses", "fragments"] {
        assert!(frame.get(key).is_none(), "refusal leaked {key}: {frame}");
    }
    for bytes in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains(PRIVATE));
    }
}

#[test]
fn captured_range_matches_wire_fixture_and_shortcut() {
    let fixture = Fixture::new();
    let request = packet("q1", "captured", "src/lib.rs", RANGE_SOURCE.len());
    let output = fixture.request(&format!("{request}\n"));
    let mut actual = response(&output, 0, "ready");
    let expected: Value = serde_json::from_str(RANGE_FIXTURE).expect("protocol fixture");
    let shortcut = response(&fixture.range("src/lib.rs", "0", "14"), 0, "ready");
    assert_eq!(
        shortcut["fragments"][0]["content"],
        expected["fragments"][0]["content"]
    );
    assert_eq!(
        shortcut["fragments"][0]["payload_id"],
        actual["fragments"][0]["payload_id"]
    );

    let claim = &actual["claims"][0];
    let witness = &actual["witnesses"][0];
    let fragment = &actual["fragments"][0];
    let occurrence = &witness["occurrences"][0];
    assert_eq!(claim["witness_ids"], json!([witness["id"]]));
    assert_eq!(claim["fragment_ids"], json!([fragment["id"]]));
    assert_eq!(fragment["citations"][0]["occurrence"], occurrence["id"]);

    for path in [
        "/pin",
        "/projection",
        "/witnesses/0/producer",
        "/witnesses/0/revision",
        "/witnesses/0/id",
        "/witnesses/0/occurrences/0/id",
        "/claims/0/witness_ids/0",
        "/claims/0/fragment_ids/0",
        "/fragments/0/id",
        "/fragments/0/citations/0/occurrence",
    ] {
        let field = actual.pointer_mut(path).expect("required dynamic field");
        assert!(field.as_str().is_some_and(|s| !s.is_empty()), "{path}");
        *field = expected.pointer(path).expect("fixture field").clone();
    }
    assert_eq!(actual, expected);
    assert!(!String::from_utf8_lossy(&output.stdout)
        .contains(fixture.temp.path().to_str().expect("fixture path")));
}

#[test]
fn escapes_and_line_endings_count_in_the_final_frame() {
    let fixture = Fixture::new();
    let source = "one \"é\\\"\r\ntwo\n";
    fixture.write("src/lib.rs", source);
    let mut request = packet("q1", "captured", "src/lib.rs", source.len());
    let output = fixture.request(&format!("{request}\n"));
    let frame = response(&output, 0, "ready");
    assert_eq!(
        frame["fragments"][0]["content"],
        format!("src/lib.rs:1-2\n{source}")
    );
    let wire = String::from_utf8(output.stdout).expect("UTF-8 frame");
    assert!(wire.contains("\\r\\n"));
    assert!(wire.contains("é"));

    for limit in ["wire_bytes", "expanded_bytes"] {
        request["limits"][limit] = json!(wire.len());
        let exact = fixture.request(&format!("{request}\n"));
        check_exit(&exact, 0);
        assert_eq!(exact.stdout, wire.as_bytes());
        request["limits"][limit] = json!(wire.len() - 1);
        assert_refusal(
            &fixture.request(&format!("{request}\n")),
            2,
            "error",
            "budget",
        );
        request["limits"][limit] = json!(8192);
    }
    request["limits"]["wire_bytes"] = json!(1);
    let tiny = fixture.request(&format!("{request}\n"));
    check_exit(&tiny, 2);
    assert!(
        tiny.stdout.is_empty(),
        "refusal would itself exceed the cap"
    );

    let second_line = source.find("two").expect("second line");
    let start = second_line.to_string();
    let end = (second_line + 3).to_string();
    let slice = response(&fixture.range("src/lib.rs", &start, &end), 0, "ready");
    assert_eq!(slice["fragments"][0]["content"], "src/lib.rs:2-2\ntwo");
    let citation = &slice["fragments"][0]["citations"][0];
    assert_eq!(citation["start"], second_line);
    assert_eq!(citation["end"], second_line + 3);

    let offset = source.find('é').expect("Unicode character");
    assert_refusal(
        &fixture.range("src/lib.rs", "0", &(offset + 1).to_string()),
        2,
        "error",
        "invalid",
    );
    assert_refusal(
        &fixture.range("src/lib.rs", "0", "100"),
        1,
        "blocked",
        "unknown",
    );
}

#[test]
fn malformed_frames_and_nonrelative_paths_fail_closed() {
    let fixture = Fixture::new();
    let request = packet("q1", "captured", "src/lib.rs", 14);
    for input in [
        "{\n".to_string(),
        format!("{request} []\n"),
        format!("{{\"id\":\"q1\",{}\n", &request.to_string()[1..]),
        format!("{{\"extra\":true,{}\n", &request.to_string()[1..]),
    ] {
        assert_refusal(&fixture.request(&input), 2, "error", "invalid");
    }

    let mut duplicate_claim = request.clone();
    duplicate_claim["claims"] = json!([request["claims"][0], request["claims"][0]]);
    assert_refusal(
        &fixture.request(&format!("{duplicate_claim}\n")),
        2,
        "error",
        "invalid",
    );

    let absolute = fixture.temp.path().join("project/src/lib.rs");
    for path in [absolute.to_str().expect("fixture path"), "../src/lib.rs"] {
        let request = packet("q1", "captured", path, 1);
        assert_refusal(
            &fixture.request(&format!("{request}\n")),
            2,
            "error",
            "invalid",
        );
    }
}

#[test]
fn declaration_requires_a_supported_language_and_a_qualified_symbol() {
    let fixture = Fixture::new();
    let declaration = "pub fn a() {}";
    fixture.write(
        "src/lib.rs",
        &format!("mod outer {{\n    {declaration}\n}}\nmod other {{ fn a() {{}} }}\n"),
    );
    fixture.write("script.py", "def a(): pass\n");

    let select = |path, symbol| {
        fixture
            .command()
            .args(["--declaration", path, symbol, "--max-bytes", "8192"])
            .output()
            .expect("declaration command")
    };
    let frame = response(&select("src/lib.rs", "outer::a"), 0, "ready");
    assert!(frame["witnesses"][0]["parser_revision"]
        .as_u64()
        .is_some_and(|r| r > 0));
    let content = frame["fragments"][0]["content"].as_str().expect("source");
    assert!(content.contains(declaration));
    assert!(!content.contains("mod other"));
    assert_refusal(&select("script.py", "a"), 2, "error", "unsupported");
}

#[test]
fn denied_metadata_only_nested_ignored_and_missing_files_are_unavailable() {
    let fixture = Fixture::new();
    fixture.write(".env", PRIVATE);
    fixture.write(".dctxignore", "denied.rs\n");
    fixture.write("denied.rs", PRIVATE);
    fixture.write("nested/.gitignore", "hidden.rs\n");
    fixture.write("nested/hidden.rs", PRIVATE);
    fixture.write("nested/allowed.rs", "public");
    fixture.write("metadata.rs", PRIVATE);
    let config = fixture.temp.path().join("config/dctx");
    fs::create_dir_all(&config).expect("local config");
    fs::write(config.join("omitcontent"), "metadata.rs\n").expect("metadata-only rule");

    for path in [
        ".env",
        "denied.rs",
        "nested/hidden.rs",
        "metadata.rs",
        "missing.rs",
    ] {
        let request = packet("q1", "captured", path, PRIVATE.len());
        let output = fixture.request(&format!("{request}\n"));
        assert_refusal(&output, 1, "blocked", "unavailable");
        assert_eq!(
            json_frame(&output.stdout),
            json!({"v": 1, "id": "q1", "status": "blocked", "reason": "unavailable"})
        );
    }
    let public = response(&fixture.range("nested/allowed.rs", "0", "6"), 0, "ready");
    assert_eq!(
        public["fragments"][0]["content"],
        "nested/allowed.rs:1-1\npublic"
    );
}

#[cfg(unix)]
#[test]
fn symlink_files_and_ancestor_directories_remain_closed() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let outside = fixture.temp.path().join("outside");
    fs::create_dir(&outside).expect("outside directory");
    fs::write(outside.join("secret.rs"), PRIVATE).expect("outside file");
    let project = fixture.temp.path().join("project");
    symlink(outside.join("secret.rs"), project.join("linked.rs")).expect("file symlink");
    symlink(outside, project.join("linked")).expect("directory symlink");

    for path in ["linked.rs", "linked/secret.rs"] {
        assert_refusal(&fixture.range(path, "0", "1"), 1, "blocked", "unavailable");
    }
}

#[test]
fn stdio_hello_and_strict_live_packets_revalidate_after_edit() {
    let fixture = Fixture::new();
    let mut child = fixture
        .command()
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("evidence stdio");
    let mut input = child.stdin.take().expect("stdio input");
    let mut output = BufReader::new(child.stdout.take().expect("stdio output"));
    let mut exchange = |request: Value| {
        writeln!(input, "{request}").expect("write request");
        let mut line = Vec::new();
        output.read_until(b'\n', &mut line).expect("read reply");
        let frame = json_frame(&line);
        assert_eq!(frame["v"], 1);
        assert_eq!(frame["id"], request["id"]);
        frame
    };

    let hello = exchange(json!({"v": 1, "id": "q1", "op": "hello"}));
    assert_eq!(hello["status"], "ready");
    let operations = hello["operations"]
        .as_array()
        .expect("advertised operations");
    for name in ["hello", "packet", "close"] {
        assert!(
            operations.contains(&json!(name)),
            "missing capability {name}"
        );
    }

    let before = exchange(packet("q2", "strict_live", "src/lib.rs", 14));
    assert_eq!(before["status"], "ready");
    assert_eq!(before["guarantee"], "strict_live");
    fixture.write("src/lib.rs", "pub fn z() {}\n");
    let after = exchange(packet("q3", "strict_live", "src/lib.rs", 14));
    assert_eq!(after["status"], "ready");
    assert_eq!(after["guarantee"], "strict_live");
    assert_ne!(before["pin"], after["pin"]);
    assert_ne!(
        before["fragments"][0]["payload_id"],
        after["fragments"][0]["payload_id"]
    );
    assert_eq!(
        after["fragments"][0]["content"],
        "src/lib.rs:1-1\npub fn z() {}\n"
    );

    let mut stale = packet("q4", "captured", "src/lib.rs", 14);
    stale["source"]["pin"] = before["pin"].clone();
    let stale = exchange(stale);
    assert_eq!(stale["status"], "error");
    assert_eq!(stale["reason"], "stale");
    assert!(stale.get("fragments").is_none());

    drop(input);
    let mut eof = Vec::new();
    assert_eq!(output.read_until(b'\n', &mut eof).expect("EOF"), 0);
    check_exit(&child.wait_with_output().expect("clean exit after EOF"), 0);
}

#[test]
fn strict_live_does_not_skip_revalidation_when_work_is_exhausted() {
    let fixture = Fixture::new();
    let mut request = packet("q1", "strict_live", "src/lib.rs", 14);
    request["limits"]["work_units"] = json!(1);
    assert_refusal(
        &fixture.request(&format!("{request}\n")),
        3,
        "error",
        "limit",
    );
}

#[test]
fn help_introduces_evidence_and_default_mode_leaves_no_files() {
    let fixture = Fixture::new();
    let help = Command::new(env!("CARGO_BIN_EXE_dctx-cli"))
        .current_dir(fixture.temp.path().join("project"))
        .env_clear()
        .arg("--help")
        .output()
        .expect("help");
    check_exit(&help, 0);
    let text = String::from_utf8(help.stdout).expect("help text");
    assert!(text.contains("Deterministic Evidence and Context Engine"));
    assert!(text.contains("dctx evidence"));
    assert_eq!(text.matches("[--excerpt]").count(), 2);
    response(&fixture.range("src/lib.rs", "0", "14"), 0, "ready");

    let project = fixture.temp.path().join("project");
    for (directory, entry) in [(project.clone(), "src"), (project.join("src"), "lib.rs")] {
        let entries = fs::read_dir(directory)
            .expect("project directory")
            .map(|file| file.expect("directory entry").file_name())
            .collect::<Vec<_>>();
        assert_eq!(entries, [entry]);
    }
    assert_eq!(
        fs::read(project.join("src/lib.rs")).expect("source file"),
        RANGE_SOURCE.as_bytes()
    );
    assert!(!fixture
        .temp
        .path()
        .join("unexpected-evidence-cache")
        .exists());
    for name in ["cache", "config", "data", "home", "tmp"] {
        assert_eq!(
            fs::read_dir(fixture.temp.path().join(name))
                .expect("isolated directory")
                .count(),
            0,
            "evidence created files under {name}"
        );
    }
}

fn managed_command(fixture: &Fixture) -> Command {
    let mut command = fixture.command();
    command.args([
        "--declaration",
        "src/lib.rs",
        "a",
        "--storage",
        "managed",
        "--explain",
    ]);
    command
}

#[test]
fn managed_reuse_requires_current_bytes_and_authorization() {
    let fixture = Fixture::new();
    let run = || {
        managed_command(&fixture)
            .output()
            .expect("managed declaration")
    };
    let cold = run();
    response(&cold, 0, "ready");
    assert!(String::from_utf8_lossy(&cold.stderr).contains("parsed=1 fact_hits=0"));
    fixture.write("unrelated/data", "untouched");
    fixture.write("src/lib.rs", RANGE_SOURCE);
    let warm = run();
    assert_eq!(cold.stdout, warm.stdout);
    assert!(
        String::from_utf8_lossy(&warm.stderr).contains("parsed=0 fact_hits=1"),
        "{warm:?}"
    );
    fixture.write("src/lib.rs", "pub fn b() {}\n");
    assert_refusal(&run(), 1, "blocked", "unknown");
    fixture.write("src/lib.rs", RANGE_SOURCE);
    let fresh = run();
    assert_eq!(fresh.stdout, cold.stdout, "{fresh:?}");
    fixture.write(".dctxignore", "src/lib.rs\n");
    assert_refusal(&run(), 1, "blocked", "unavailable");
}

#[test]
fn managed_storage_checks_quota_paths_and_ledger_integrity() {
    let fixture = Fixture::new();
    let overlap = fixture.temp.path().join("project/sub/cache");
    let denied = managed_command(&fixture)
        .env("DCTX_CACHE_DIR", &overlap)
        .output()
        .expect("overlap");
    assert!(!denied.status.success());
    assert!(!overlap.exists());
    let small = managed_command(&fixture)
        .args(["--cache-max-bytes", "8"])
        .output()
        .expect("cap");
    assert_refusal(&small, 3, "error", "limit");
    response(
        &managed_command(&fixture).output().expect("prime"),
        0,
        "ready",
    );
    let root = fixture
        .temp
        .path()
        .join("unexpected-evidence-cache")
        .join(dctx_cli::host::engine_cache_namespace());
    fs::write(root.join("ledger.v1"), b"broken").expect("damage ledger");
    let corrupt = managed_command(&fixture).output().expect("corrupt");
    assert_refusal(&corrupt, 3, "error", "corrupt");
    response(&fixture.range("src/lib.rs", "0", "4"), 0, "ready");
}

#[test]
fn broken_exclusion_files_refuse_evidence_even_after_a_successful_read() {
    let fixture = Fixture::new();
    response(&fixture.range("src/lib.rs", "0", "4"), 0, "ready");
    let config = fixture.temp.path().join("config/dctx");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("omitcontent"), [255]).unwrap();
    assert_refusal(
        &fixture.range("src/lib.rs", "0", "4"),
        1,
        "blocked",
        "unavailable",
    );
    fs::write(config.join("omitcontent"), "").unwrap();
    fs::create_dir(fixture.temp.path().join("project/src/.gitignore")).unwrap();
    assert_refusal(
        &fixture.range("src/lib.rs", "0", "4"),
        1,
        "blocked",
        "unavailable",
    );
}

#[cfg(unix)]
#[test]
fn an_open_session_never_reads_from_a_replacement_root() {
    use dctx::evidence::{EvidenceSource, Reason};
    let fixture = Fixture::new();
    let root = fixture.temp.path().join("project");
    let mut opened = dctx_cli::host::EvidenceDirectory::open(&root);
    assert_eq!(
        opened.read("src/lib.rs", 512).unwrap(),
        RANGE_SOURCE.as_bytes()
    );
    fs::rename(&root, fixture.temp.path().join("original")).unwrap();
    fixture.write("src/lib.rs", PRIVATE);
    assert_eq!(opened.read("src/lib.rs", 512), Err(Reason::Unavailable));
}

#[test]
fn matching_rule_text_in_siblings_does_not_share_the_wrong_scope() {
    let f = Fixture::new();
    for dir in ["one", "two"] {
        f.write(&format!("src/{dir}/.gitignore"), "hide.rs\n");
        f.write(&format!("src/{dir}/hide.rs"), RANGE_SOURCE);
    }
    let run = || {
        f.command()
            .args(["--find-fn", "src", "a"])
            .output()
            .unwrap()
    };
    assert_eq!(run().stdout, b"src/lib.rs\npub fn a() {}\n");
    f.write("src/two/.gitignore", "kept.rs\n");
    let other = run();
    check_exit(&other, 1);
    assert!(other.stdout.is_empty());
    assert!(String::from_utf8_lossy(&other.stderr).contains("Ambiguous"));
}

#[test]
fn omitted_ancestor_blocks_discovery_before_any_ambiguity_is_observable() {
    let f = Fixture::new();
    f.write("src/private/deeper/one.rs", RANGE_SOURCE);
    f.write("src/private/deeper/two.rs", RANGE_SOURCE);
    let run = || {
        f.command()
            .args(["--find-fn", "src/private/deeper", "a", "--facts"])
            .output()
            .unwrap()
    };
    assert!(String::from_utf8_lossy(&run().stderr).contains("Ambiguous"));
    let config = f.temp.path().join("config/dctx");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("omitcontent"), "/src/private/\n").unwrap();
    let denied = run();
    check_exit(&denied, 1);
    assert!(denied.stdout.is_empty());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("Unavailable"));
    assert_refusal(
        &f.range("src/private/deeper/one.rs", "0", "4"),
        1,
        "blocked",
        "unavailable",
    );
}

#[test]
fn function_search_has_a_narrow_typed_scope_and_no_partial_answers() {
    let f = Fixture::new();
    f.write("README.md", "# a");
    f.write(
        "src/docs.rs",
        "/*\npub fn a() {}\n*/\nconst X:&str=r#\"\npub fn a() {}\n\"#;\n",
    );
    f.write(
        "src/m.rs",
        "mod m {\npub fn a() {}\n}\nmacro_rules! x { () => {\npub fn a() {}\n} }\n",
    );
    let run = || {
        f.command()
            .args(["--find-fn", "src", "a"])
            .output()
            .unwrap()
    };
    let hit = run();
    check_exit(&hit, 0);
    assert_eq!(hit.stdout, b"src/lib.rs\npub fn a() {}\n");
    f.write("src/copy.rs", RANGE_SOURCE);
    let ambiguous = run();
    check_exit(&ambiguous, 1);
    assert!(ambiguous.stdout.is_empty());
    assert!(String::from_utf8_lossy(&ambiguous.stderr).contains("Ambiguous"));
    f.write("src/.gitignore", "copy.rs\n");
    f.write("src/nested/.gitignore", "blocked.rs\n");
    f.write("src/nested/blocked.rs", RANGE_SOURCE);
    assert_eq!(run().stdout, hit.stdout);
    f.write(".dctxignore", "src/lib.rs\n");
    let hidden = run();
    check_exit(&hidden, 1);
    assert!(hidden.stdout.is_empty());
}

#[test]
fn discovery_rejects_bad_roots_links_truncation_and_invalid_input() {
    let f = Fixture::new();
    for args in [
        vec!["--find-fn", "../src", "a"],
        vec!["--find-fn", "src", "a", "--max-bytes", "5"],
        vec!["--find-fn", "src", "a\nb"],
        vec!["--find-fn", "src", "a", "--excerpt"],
    ] {
        let response = f.command().args(args).output().unwrap();
        assert!(!response.status.success());
        assert!(response.stdout.is_empty());
    }
    let run = || {
        f.command()
            .args(["--find-fn", "src", "a"])
            .output()
            .unwrap()
    };
    f.write("src/broken.rs", "pub fn a() {");
    check_exit(&run(), 1);
    f.write("src/broken.rs", "");
    std::os::unix::fs::symlink("lib.rs", f.temp.path().join("project/src/link.rs")).unwrap();
    check_exit(&run(), 1);
    assert!(run().stdout.is_empty());
}

#[test]
fn finder_rechecks_mutations_ambiguity_and_exclusions_in_one_process() {
    let f = Fixture::new();
    let mut child = f
        .command()
        .args(["--find-stdio", "src"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut query = |name: &str| {
        writeln!(stdin, "{name}").unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    let first = query("a");
    assert_eq!(first["body"], "pub fn a() {}");
    assert_eq!(first, query("a"));
    f.write("src/lib.rs", "pub fn a() { 1; }");
    assert_eq!(query("a")["body"], "pub fn a() { 1; }");
    f.write("src/other.rs", RANGE_SOURCE);
    assert_eq!(query("a")["reason"], "ambiguous");
    f.write(".dctxignore", "src/other.rs\n");
    assert_eq!(query("a")["body"], "pub fn a() { 1; }");
    assert_eq!(query(":reset")["status"], "reset");
    f.write(".dctxignore", "src/\n");
    let refused = query("a");
    assert!(refused.get("body").is_none());
    assert_eq!(refused["reason"], "unavailable");
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn signature_projection_uses_the_parsed_boundary_and_honors_full_limits() {
    let f = Fixture::new();
    let prefix = "pub fn a(x: &str /* { */) -> usize";
    f.write(
        "src/lib.rs",
        &format!("{prefix} {{ /* private_body */ x.len() }}"),
    );
    let cmd = || {
        let mut c = f.command();
        c.args(["--find-fn", "src", "a", "--signature"]);
        c
    };
    let plain = cmd().output().unwrap();
    check_exit(&plain, 0);
    assert_eq!(plain.stdout, format!("src/lib.rs\n{prefix}\n").as_bytes());
    let refused = cmd().args(["--max-bytes", "50"]).output().unwrap();
    check_exit(&refused, 2);
    assert!(refused.stdout.is_empty());
    let mut child = f
        .command()
        .args(["--find-stdio", "src", "--signature"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"a\na\n").unwrap();
    let out = child.wait_with_output().unwrap();
    check_exit(&out, 0);
    let response = String::from_utf8(out.stdout).unwrap();
    assert_eq!(response.lines().count(), 2);
    for line in response.lines() {
        assert_eq!(
            serde_json::from_str::<Value>(line).unwrap(),
            json!({"path":"src/lib.rs","signature":prefix,"start":0})
        );
    }
}

#[test]
fn syntax_facts_are_typed_bounded_and_invalidated() {
    let f = Fixture::new();
    let prefix = "// cœur\n";
    let header = "pub fn a<'a, T, const N: usize>(pair: (T, T), f: fn(u8, u8), x: &'a [u8; N],) ";
    let item = format!("{header}{{ /* hidden */ }}");
    f.write("src/lib.rs", &format!("{prefix}{item}\n"));
    let invoke = || {
        let mut c = f.command();
        c.args(["--find-fn", "src", "a", "--facts"]);
        c
    };
    let out = invoke().output().unwrap();
    check_exit(&out, 0);
    let gold = json!({"path":"src/lib.rs","start":prefix.len(),"body_start":prefix.len()+header.len(),
                     "end":prefix.len()+item.len(),"parameters":3,"generics":3});
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), gold);
    for args in [
        vec!["--signature"],
        vec!["--max-bytes", "32"],
        vec!["--facts"],
    ] {
        let out = invoke().args(args).output().unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let mut child = f
        .command()
        .args(["--find-stdio", "src", "--facts"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut read = || {
        stdin.write_all(b"a\n").unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    assert_eq!(read(), gold);
    assert_eq!(read(), gold);
    f.write("src/lib.rs", "pub fn a() {}\n");
    assert_eq!(read()["parameters"], 0);
    f.write(".dctxignore", "src/lib.rs\n");
    let denied = read();
    assert!(denied.get("parameters").is_none() && denied.get("path").is_none());
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
