// SPDX-License-Identifier: Apache-2.0
//! Managed evidence lifecycle through the CLI and its shared ledger.
#![forbid(unsafe_code)]

mod common;

use dctx_adapter_cache::adapters::FsLedgerStore;
use dctx_adapter_cache::{CacheError, ClockSample, Lifecycle, Quota, DAY_MS};
use dctx_core::ids::Timestamp;
use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

struct Fixture {
    temp: TempDir,
    alpha: PathBuf,
    bravo: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("isolated cache fixture");
        let alpha = temp.path().join("alpha");
        let bravo = temp.path().join("bravo");
        for place in [&alpha, &bravo] {
            fs::create_dir(place).expect("project");
            write(place, "lib.rs", "pub fn a() {}\n");
        }
        Self { temp, alpha, bravo }
    }

    fn scoped_cache(&self) -> PathBuf {
        self.temp
            .path()
            .join("store")
            .join(dctx_cli::host::engine_cache_namespace())
    }

    fn command(&self, place: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dctx-cli"));
        command
            .current_dir(place)
            .env_clear()
            .env("DCTX_CACHE_DIR", self.temp.path().join("store"))
            .env("DCTX_AUTO_CLEAN", "0")
            .env("DCTX_REUSE_REPORT", "1")
            .env("NO_COLOR", "1");
        common::isolated_dirs(&mut command, self.temp.path());
        command
    }

    fn evidence(&self, place: &Path, path: &str, symbol: &str) -> Output {
        self.command(place)
            .args([
                "evidence",
                "--place",
                ".",
                "--declaration",
                path,
                symbol,
                "--storage",
                "managed",
                "--explain",
            ])
            .output()
            .expect("managed declaration")
    }

    fn map(&self, place: &Path) -> Output {
        self.command(place)
            .args(["map", "find", "a", "--place", ".", "--json"])
            .output()
            .expect("map lookup")
    }

    fn fact_index(&self) -> PathBuf {
        self.objects()
            .into_iter()
            .find(|path| {
                fs::read(path)
                    .expect("fixture object")
                    .starts_with(b"dctx-evidence-facts-1\0")
            })
            .expect("fact index")
    }

    fn newest_object(&self) -> u64 {
        self.objects()
            .iter()
            .filter_map(|path| path.file_name()?.to_str()?.parse::<u64>().ok())
            .max()
            .expect("published object IDs")
    }

    fn objects(&self) -> Vec<PathBuf> {
        fs::read_dir(self.scoped_cache().join("objects"))
            .expect("object store")
            .map(|entry| entry.expect("object entry").path())
            .collect()
    }
}

fn write(place: &Path, path: &str, content: &str) {
    let path = place.join(path);
    fs::write(&path, content).expect("test source");
    File::options()
        .write(true)
        .open(path)
        .expect("source for timestamps")
        .set_times(FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(30)))
        .expect("stable source timestamp");
}

fn frame(output: &Output, code: i32) -> serde_json::Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("one JSON frame")
}

fn evidence_read(output: &Output, warm: bool) {
    assert_eq!(frame(output, 0)["status"], "ready");
    let metrics = if warm {
        "parsed=0 fact_hits=1"
    } else {
        "parsed=1 fact_hits=0"
    };
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(metrics),
        "{output:?}"
    );
}

fn map_read(output: &Output, warm: bool) {
    frame(output, 0);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).contains("generation reused"),
        warm,
        "{output:?}"
    );
}

#[test]
fn shared_ledger_keeps_map_and_evidence_independent_until_scoped_purge() {
    let fixture = Fixture::new();
    let prime = |place: &Path| {
        evidence_read(&fixture.evidence(place, "lib.rs", "a"), false);
        map_read(&fixture.map(place), false);
        evidence_read(&fixture.evidence(place, "lib.rs", "a"), true);
        map_read(&fixture.map(place), true);
    };
    prime(&fixture.alpha);
    let status = fixture
        .command(&fixture.alpha)
        .args(["cache", "status"])
        .output()
        .expect("project cache status");
    assert!(status.status.success(), "{status:?}");
    let status_text = String::from_utf8_lossy(&status.stdout);
    let roots: Vec<_> = status_text
        .lines()
        .filter_map(|line| line.strip_prefix("root ")?.split_whitespace().next())
        .collect();
    let [alpha_id] = roots.as_slice() else {
        panic!("one registered root expected: {status_text}");
    };
    prime(&fixture.bravo);
    let purge = |flag| {
        fixture
            .command(&fixture.alpha)
            .args(["cache", "purge", "--root", alpha_id, "--json", flag])
            .output()
            .expect("project purge")
    };
    let dry = frame(&purge("--dry-run"), 0);
    assert!(dry["dropped"].as_u64().expect("drop count") >= 2, "{dry:?}");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
    map_read(&fixture.map(&fixture.alpha), true);
    let applied = frame(&purge("--yes"), 0);
    assert_eq!(applied["dropped"], dry["dropped"]);
    evidence_read(&fixture.evidence(&fixture.bravo, "lib.rs", "a"), true);
    map_read(&fixture.map(&fixture.bravo), true);
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    map_read(&fixture.map(&fixture.alpha), false);
}

#[test]
fn purge_by_project_path_matches_the_registered_namespace_only() {
    let fixture = Fixture::new();
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    let purge = |place: &Path, flag: &str| {
        fixture
            .command(&fixture.alpha)
            .args(["cache", "purge", "--root"])
            .arg(place)
            .args(["--json", flag])
            .output()
            .expect("project path purge")
    };
    assert_eq!(purge(&fixture.bravo, "--dry-run").status.code(), Some(1));
    evidence_read(&fixture.evidence(&fixture.bravo, "lib.rs", "a"), false);
    let dry = frame(&purge(Path::new("."), "--dry-run"), 0);
    assert!(dry["dropped"].as_u64().unwrap() > 0);
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
    assert_eq!(
        frame(&purge(&fixture.alpha, "--yes"), 0)["dropped"],
        dry["dropped"]
    );
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    evidence_read(&fixture.evidence(&fixture.bravo, "lib.rs", "a"), true);
}

#[test]
fn unpublished_objects_are_invisible_and_replacing_a_slot_keeps_other_facts() {
    let fixture = Fixture::new();
    write(&fixture.alpha, "other.rs", "pub fn b() {}\n");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    evidence_read(&fixture.evidence(&fixture.alpha, "other.rs", "b"), false);
    let live_objects = fixture.objects();
    assert_eq!(live_objects.len(), 3);
    let newest = fixture.newest_object();
    // Simulate process loss after both immutable files reached disk but before the
    // ledger publication. Neither candidate is readable through the old ledger.
    let directory = fixture.scoped_cache().join("objects");
    for id in [newest + 1, newest + 2] {
        fs::write(directory.join(id.to_string()), b"unpublished candidate").expect("fault fixture");
    }
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
    write(&fixture.alpha, "lib.rs", "pub fn a() { }\n");
    let changed = fixture.evidence(&fixture.alpha, "lib.rs", "a");
    evidence_read(&changed, false);
    assert!(String::from_utf8_lossy(&changed.stdout).contains("pub fn a() { }"));
    evidence_read(&fixture.evidence(&fixture.alpha, "other.rs", "b"), true);
    assert_eq!(fixture.objects().len(), 3);
}

#[test]
fn corrupt_index_identity_is_a_refusal_and_never_admits_a_replacement() {
    let fixture = Fixture::new();
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    let index = fixture.fact_index();
    let mut bytes = fs::read(&index).expect("index");
    bytes[0] ^= 1;
    fs::write(index, bytes).expect("damage format identifier");
    let ledger = fixture.scoped_cache().join("ledger.v1");
    let before = fs::read(&ledger).expect("committed ledger");
    let output = fixture.evidence(&fixture.alpha, "lib.rs", "a");
    assert_eq!(frame(&output, 3)["reason"], "corrupt");
    assert_eq!(fs::read(ledger).expect("unchanged ledger"), before);
    assert_eq!(fixture.objects().len(), 2);
}

#[test]
fn a_reader_refuses_a_held_coordinator_lock_then_recovers() {
    let fixture = Fixture::new();
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    let store = FsLedgerStore::open(&fixture.scoped_cache()).expect("shared ledger");
    store
        .update(Quota::product_default(), |_| {
            let output = fixture.evidence(&fixture.alpha, "lib.rs", "a");
            assert_eq!(frame(&output, 3)["reason"], "busy");
            Ok::<_, CacheError>(((), false))
        })
        .expect("hold coordinator lock across child lookup");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
}

#[test]
fn refused_manifest_publication_keeps_the_previous_generation_readable() {
    let fixture = Fixture::new();
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    let newest = fixture.newest_object();
    let cache = fixture.scoped_cache();
    let ledger = cache.join("ledger.v1");
    let previous = fs::read(&ledger).expect("previous ledger");
    let blocked_manifest = cache.join("objects").join((newest + 2).to_string());
    fs::create_dir(&blocked_manifest).expect("refuse candidate manifest file");

    write(&fixture.alpha, "lib.rs", "pub fn a() { }\n");
    let refused = fixture.evidence(&fixture.alpha, "lib.rs", "a");
    assert_eq!(frame(&refused, 1)["reason"], "unavailable");
    assert!(cache
        .join("objects")
        .join((newest + 1).to_string())
        .is_file());
    assert_eq!(
        fs::read(&ledger).expect("unmodified ledger after refusal"),
        previous
    );
    write(&fixture.alpha, "lib.rs", "pub fn a() {}\n");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);

    fs::remove_dir(blocked_manifest).expect("clear the injected failure");
    write(&fixture.alpha, "lib.rs", "pub fn a() { }\n");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
    assert_eq!(fixture.objects().len(), 2);
}

#[test]
fn configured_shorter_ttl_expires_facts_before_maintenance() {
    let fixture = Fixture::new();
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);

    // Rebuild only the fixture ledger with the same IDs and an earlier clock.
    // No production clock mutation or dependency on real time elapsing.
    let index = fixture.fact_index();
    let record = fixture
        .objects()
        .into_iter()
        .find(|path| *path != index)
        .expect("fact object");
    let store = FsLedgerStore::open(&fixture.scoped_cache()).expect("store");
    let age = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("millisecond clock")
        - 2 * DAY_MS;
    store
        .update(Quota::product_default(), |life| {
            let root = life.status().roots[0].id;
            let mut aged = Lifecycle::product_default();
            aged.observe(ClockSample {
                wall: Timestamp(age),
                monotonic_ms: 0,
                boot_id: 0,
            });
            aged.register_root(root)?;
            let fact =
                aged.insert_fact(fs::metadata(&record).expect("fact length").len(), &[root])?;
            aged.publish_overlay(
                root,
                fs::metadata(&index).expect("directory length").len(),
                &[fact],
            )?;
            assert_eq!(life.object_ids(), aged.object_ids());
            *life = aged;
            Ok::<_, CacheError>(((), true))
        })
        .expect("publish aged fixture ledger");
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);

    let config = fixture
        .command(&fixture.alpha)
        .args(["cache", "config", "--ttl-days", "1", "--json"])
        .output()
        .expect("shorter configured TTL");
    assert_eq!(frame(&config, 0)["ttl_days"], 1);
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), false);
    evidence_read(&fixture.evidence(&fixture.alpha, "lib.rs", "a"), true);
    assert!(dctx_cli::host::load_ledger(&fixture.scoped_cache())
        .expect("ledger")
        .last_auto_clean()
        .is_none());
}
