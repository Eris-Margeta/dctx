// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Test-only launcher for independently opened immutable input copies.

#![forbid(unsafe_code)]

use dctx::evidence::{Claim, Limits, Mode, PacketRequest};
use dctx_evidence_host::*;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIMIT: usize = 512;
const KEY: &str = "src/lib.rs";
const EPOCH: u64 = 7;
const EXIT_AFTER_AUDIT: i32 = 75;

fn frame(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut buffer = Vec::new();
    if input
        .take((LIMIT + 1) as u64)
        .read_until(b'\n', &mut buffer)?
        == 0
    {
        return Ok(None);
    }
    if buffer.len() > LIMIT || buffer.pop() != Some(b'\n') || !buffer.is_ascii() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid frame"));
    }
    String::from_utf8(buffer)
        .map(Some)
        .map_err(io::Error::other)
}

fn send(output: &mut impl Write, message: &str) -> io::Result<()> {
    assert!(message.len() < LIMIT && message.is_ascii() && !message.contains('\n'));
    writeln!(output, "{message}")?;
    output.flush()
}

fn key() -> InputKey {
    InputKey::parse(KEY).expect("fixture key")
}

fn manifest(tenant: &str, label: &str, object: &str) -> Result<(Audience, Manifest), HostError> {
    let project = Project::new(tenant, "project")?;
    let audience = Audience::new(project.clone(), "reader", "local-test", "review")?;
    let manifest = Manifest::new(
        project,
        label,
        vec![ManifestEntry {
            path: key(),
            object: object.to_owned(),
        }],
    )?;
    Ok((audience, manifest))
}

struct FixtureClock;
impl TrustedClock for FixtureClock {
    fn now_ms(&self) -> Option<u64> {
        Some(100)
    }
}

fn read_small(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(io::Error::other("oversized fixture"));
    }
    Ok(bytes)
}

fn insert(path: &Path, body: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(body)?;
    file.sync_all()
}

struct Audit<'a> {
    journal: &'a Path,
    exit_after_insert: bool,
}

impl AuditWriter for Audit<'_> {
    fn record(&mut self, summary: &AuditSummary) -> AuditRecord {
        if summary.scope.as_str() != "process-fixture" || summary.consent_epoch != EPOCH {
            return AuditRecord::Conflict;
        }
        let path = self.journal.join(format!("audit-{}", summary.sequence));
        let body = format!("{summary:?}");
        match insert(&path, body.as_bytes()) {
            Ok(()) if self.exit_after_insert => std::process::exit(EXIT_AFTER_AUDIT),
            Ok(()) => AuditRecord::Inserted,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => match read_small(&path) {
                Ok(found) if found == body.as_bytes() => AuditRecord::Existing,
                Ok(_) => AuditRecord::Conflict,
                Err(_) => AuditRecord::Unavailable,
            },
            Err(_) => AuditRecord::Unavailable,
        }
    }
}

fn worker(bundle: &Path, journal: &Path, floor: u64) -> Result<(), Box<dyn std::error::Error>> {
    let spec = String::from_utf8(read_small(&bundle.join("manifest"))?)?;
    let (label, object) = spec.trim_end().split_once(' ').ok_or(HostError::Invalid)?;
    let (audience, local_manifest) = manifest("tenant", label, object)?;
    let revision = local_manifest.revision().clone();
    let source = read_small(&bundle.join("input"))?;
    let end = source.len() as u64;
    let input = SealedRevision::open(local_manifest, vec![(key(), source)])?;
    let profile = HostProfile::new(
        Consent {
            audience: audience.clone(),
            revision: revision.clone(),
            epoch: EPOCH,
            not_before_ms: 100,
            expires_ms: 1_000,
            offline_expires_ms: None,
            sequence_floor: floor,
            paths: BTreeSet::from([key()]),
            limits: dctx::OperationLimits::default(),
            audit_scope: Some(AuditScope::new("process-fixture")?),
        },
        input,
        FixtureClock,
    )?;
    let mut request = PacketRequest::new(
        "process",
        vec![Claim::Range {
            id: "body".into(),
            path: KEY.into(),
            start: 0,
            end,
        }],
        Limits::bytes(8192),
    );
    request.source.mode = Mode::Sealed;
    let mut outstanding: Option<(u64, Prepared)> = None;
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    send(&mut stdout, "ready")?;
    for _ in 0..32 {
        let command = match frame(&mut stdin) {
            Ok(Some(command)) => command,
            Ok(None) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                send(&mut stdout, "Invalid")?;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        let fields: Vec<_> = command.split_ascii_whitespace().collect();
        let reply = match fields.as_slice() {
            ["prepare", sequence, tenant, label, object] => {
                let sequence = sequence.parse::<u64>()?;
                manifest(tenant, label, object).and_then(|(candidate, supplied)| {
                    let prepared =
                        profile.prepare(&candidate, supplied.revision(), sequence, &request)?;
                    outstanding = Some((sequence, prepared));
                    Ok(())
                })
            }
            ["release" | "lose-reply" | "lose-audit-ack"] => {
                let Some((sequence, prepared)) = &mut outstanding else {
                    send(&mut stdout, "Consumed")?;
                    continue;
                };
                let result = profile.release(
                    &audience,
                    &revision,
                    prepared,
                    Some(&mut Audit {
                        journal,
                        exit_after_insert: fields[0] == "lose-audit-ack",
                    }),
                    |body| {
                        let audit = read_small(&journal.join(format!("audit-{sequence}")))?;
                        if audit.is_empty() || body.len() > 8192 || !body.ends_with(b"\n") {
                            return Err(io::Error::other("unverified effect"));
                        }
                        // A second callback would fail at the existing fixture effect.
                        insert(
                            &journal.join(format!("effect-{sequence}")),
                            b"effect after audit\n",
                        )
                    },
                );
                if fields[0] == "lose-reply" && result.is_ok() {
                    return Ok(());
                }
                result
            }
            ["disconnect"] => profile.disconnect(),
            ["reconnect"] => profile.reconnect(EPOCH),
            ["revoke"] => profile.revoke(EPOCH + 1),
            _ => Err(HostError::Invalid),
        };
        match reply {
            Ok(()) => send(&mut stdout, "ok")?,
            Err(error) => send(&mut stdout, &format!("{error:?}"))?,
        }
    }
    Err(io::Error::other("fixture request limit").into())
}

struct Process {
    child: Child,
    input: ChildStdin,
    output: Receiver<io::Result<Option<String>>>,
}

impl Process {
    fn start(bundle: &Path, journal: &Path, floor: u64) -> Self {
        let mut child = Command::new(std::env::current_exe().expect("test executable"))
            .arg("--fixture-worker")
            .arg(bundle)
            .arg(journal)
            .arg(floor.to_string())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn process");
        let input = child.stdin.take().expect("stdin pipe");
        let mut reader = BufReader::new(child.stdout.take().expect("stdout pipe"));
        let (sender, output) = mpsc::sync_channel(1);
        thread::spawn(move || {
            loop {
                let next = frame(&mut reader);
                let end = !matches!(next, Ok(Some(_)));
                if sender.send(next).is_err() || end {
                    break;
                }
            }
        });
        let result = Self {
            child,
            input,
            output,
        };
        assert_eq!(result.receive().as_deref(), Some("ready"));
        result
    }

    fn receive(&self) -> Option<String> {
        self.output
            .recv_timeout(Duration::from_secs(8))
            .expect("bounded response")
            .expect("reply frame")
    }

    fn command(&mut self, command: &str, expected: &str) {
        send(&mut self.input, command).expect("send fixture command");
        assert_eq!(self.receive().as_deref(), Some(expected), "{command}");
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("dctx-host-process-{}-{time}", std::process::id()));
        fs::create_dir(&root).expect("disposable fixture");
        Self(root)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_bundle(parent: &Path, directory: &str, label: &str, bytes: &[u8]) -> (PathBuf, String) {
    let path = parent.join(directory);
    fs::create_dir(&path).expect("bundle directory");
    let object = dctx::object_key(bytes).expect("exact object key");
    fs::write(path.join("manifest"), format!("{label} {object}\n")).expect("independent manifest");
    fs::write(path.join("input"), bytes).expect("independent bytes");
    (path, format!("{label} {object}"))
}

fn scenario() {
    let directory = Directory::new();
    let journal = directory.0.join("journal");
    fs::create_dir(&journal).expect("audit directory");
    let (old_copy, old) = write_bundle(&directory.0, "old", "r1", b"pub fn a() {}\n");
    let (new_copy, new) = write_bundle(&directory.0, "new", "r2", b"pub fn b() {}\n");
    let mut left = Process::start(&old_copy, &journal, 0);
    let mut right = Process::start(&new_copy, &journal, 0);
    assert_ne!(left.child.id(), right.child.id());
    right.command(&format!("prepare 1 tenant {old}"), "Revision");
    left.command(&format!("prepare 1 foreign {old}"), "Scope");

    left.command(&format!("prepare 1 tenant {old}"), "ok");
    left.command("disconnect", "ok");
    left.command("release", "Unavailable");
    left.command("reconnect", "ok");
    left.command("release", "Unavailable");
    left.command(&format!("prepare 2 tenant {old}"), "ok");
    left.command("revoke", "ok");
    left.command("release", "Unavailable");
    assert_eq!(
        fs::read_dir(&journal)
            .expect("no rejected artifacts")
            .count(),
        0
    );

    right.command(&format!("prepare 10 tenant {new}"), "ok");
    let blocked = journal.join("audit-10");
    fs::create_dir(&blocked).expect("audit failure fixture");
    right.command("release", "AuditUnavailable");
    assert!(!journal.join("effect-10").exists());
    fs::remove_dir(blocked).expect("restore audit backend");
    send(&mut right.input, "lose-reply").expect("drop acknowledgement");
    assert_eq!(right.receive(), None);
    assert!(right.child.wait().expect("worker exited").success());
    assert_eq!(
        fs::read(journal.join("effect-10")).expect("effect"),
        b"effect after audit\n"
    );

    let (reopened_copy, reopened) =
        write_bundle(&directory.0, "reopened", "r2", b"pub fn b() {}\n");
    assert_eq!(new, reopened);
    let mut restarted = Process::start(&reopened_copy, &journal, 0);
    restarted.command(&format!("prepare 10 tenant {new}"), "ok");
    restarted.command("release", "AuditExisting");
    assert_eq!(
        fs::read_dir(&journal)
            .expect("one intent and effect")
            .count(),
        2
    );

    let mut with_floor = Process::start(&reopened_copy, &journal, 10);
    with_floor.command(&format!("prepare 10 tenant {new}"), "Sequence");
    with_floor
        .input
        .write_all(&[b'x'; LIMIT])
        .expect("oversized input");
    with_floor
        .input
        .write_all(b"\n")
        .expect("terminate oversized input");
    with_floor.input.flush().expect("send oversized frame");
    assert_eq!(with_floor.receive().as_deref(), Some("Invalid"));
    assert_eq!(with_floor.receive(), None);
    assert_eq!(
        fs::read_dir(&journal)
            .expect("unchanged receipt and effect")
            .count(),
        2
    );
    println!("offline process boundary, revocation and lost-reply replay passed");
}

fn restart_after_lost_audit_acknowledgement() {
    let directory = Directory::new();
    let journal = directory.0.join("journal");
    fs::create_dir(&journal).expect("audit directory");
    let bytes = b"pub fn audit_boundary() {}\n";
    let (original, revision) = write_bundle(&directory.0, "original", "r1", bytes);
    let (reopened, reopened_revision) = write_bundle(&directory.0, "reopened", "r1", bytes);
    assert_eq!(revision, reopened_revision);
    let prepare = format!("prepare 1 tenant {revision}");
    let effect = journal.join("effect-1");

    let mut first = Process::start(&original, &journal, 0);
    first.command(&prepare, "ok");
    send(&mut first.input, "lose-audit-ack").expect("exit before acknowledging audit");
    assert_eq!(first.receive(), None);
    assert_eq!(
        first.child.wait().expect("worker exited").code(),
        Some(EXIT_AFTER_AUDIT)
    );
    let intent = read_small(&journal.join("audit-1")).expect("persisted intent");
    assert!(!intent.is_empty());
    assert!(!effect.try_exists().expect("effect check"));

    let mut without_floor = Process::start(&reopened, &journal, 0);
    without_floor.command(&prepare, "ok");
    without_floor.command("release", "AuditExisting");
    assert!(!effect.try_exists().expect("effect check"));
    assert_eq!(
        read_small(&journal.join("audit-1")).expect("unchanged intent"),
        intent
    );

    let mut with_floor = Process::start(&reopened, &journal, 1);
    with_floor.command(&prepare, "Sequence");
    with_floor.command(&format!("prepare 2 tenant {revision}"), "ok");
    with_floor.command("release", "ok");
    assert_eq!(
        read_small(&journal.join("effect-2")).expect("fresh effect"),
        b"effect after audit\n"
    );
    assert!(!effect.try_exists().expect("effect check"));
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    match args.as_slice() {
        [_] => {
            scenario();
            restart_after_lost_audit_acknowledgement();
        }
        [_, mode, bundle, journal, floor] if mode == "--fixture-worker" => {
            worker(
                Path::new(bundle),
                Path::new(journal),
                floor.to_str().expect("floor").parse().expect("sequence"),
            )
            .expect("fixture worker");
        }
        _ => panic!("invalid fixture invocation"),
    }
}
