// SPDX-License-Identifier: Apache-2.0
//! Bounded stdin and stdout transport. The facade owns evidence decisions and encoding.

use crate::{exit::Failure, host};
use dctx::evidence::{Claim, EvidenceSession, Limits, PacketRequest, Reply, Stream, FRAME_LIMIT};
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

const HELP: &str =
    "Usage: dctx evidence [--place PATH] --range FILE START END [--max-bytes N] [--excerpt]
       dctx evidence [--place PATH] --declaration FILE QUALIFIED_NAME [--max-bytes N] [--excerpt]
       dctx evidence [--place PATH] --request -
       dctx evidence [--place PATH] --stdio
       dctx evidence [--place PATH] --find-fn DIR NAME [--max-bytes N] [--signature | --facts]
       dctx evidence [--place PATH] --find-stdio DIR [--max-bytes N] [--signature | --facts]

Return a verified JSON packet. Ranges are half-open UTF-8 byte offsets.
Use relative file paths inside the project. Rust declarations use qualified names.
  --request - reads one v1 packet request. --stdio requires a v1 hello first.
  --explain reports bounded local counters on stderr for a one-shot request.
  --excerpt prints only cited text for one --range or --declaration after verification.
  --storage ephemeral (default) or managed retains syntax facts in the managed cache.
  --cache-max-bytes N lowers the disk admission ceiling for managed storage.
  --find-fn searches included Rust files for one top-level plain public function.
  It prints the relative file and body. Use --declaration for a full proof.
  --facts returns JSON offsets, parameter count and generic count, with no source text.
  --signature returns only the location and declaration header for either finder.
  --find-stdio reads one name per line and returns JSON lines. :reset forgets cached spans.
";

enum Input {
    Finder(String),
    Find(String, String),
    Target(Claim),
    Request,
    Stream,
}

fn usage() -> Failure {
    Failure::usage("invalid evidence arguments", "run dctx evidence --help")
}

fn io_failure(_: io::Error) -> Failure {
    Failure::index("evidence transport failed", "check stdin and stdout")
}

enum Projection {
    Body,
    Header,
    Facts,
}

struct Options {
    source: PathBuf,
    input: Input,
    cap: Option<u64>,
    explain: bool,
    excerpt: bool,
    projection: Projection,
    managed: bool,
    cache_cap: Option<u64>,
}

fn parse(args: &[String]) -> Result<Options, Failure> {
    let mut args = args.iter();
    let mut place: Option<PathBuf> = None;
    let mut input = None;
    let mut cap = None;
    let mut explain = false;
    let mut excerpt = false;
    let mut projection = None;
    let mut managed = None;
    let mut cache_cap = None;
    while let Some(flag) = args.next() {
        let mut take = || args.next().cloned().ok_or_else(usage);
        match flag.as_str() {
            "--storage" if managed.is_none() => {
                managed = Some(match take()?.as_str() {
                    "managed" => true,
                    "ephemeral" => false,
                    _ => return Err(usage()),
                })
            }
            "--cache-max-bytes" if cache_cap.is_none() => {
                cache_cap = Some(take()?.parse().map_err(|_| usage())?)
            }
            "--place" if place.is_none() => place = Some(take()?.into()),
            "--max-bytes" if cap.is_none() => cap = Some(take()?.parse().map_err(|_| usage())?),
            "--explain" if !explain => explain = true,
            "--signature" if projection.is_none() => projection = Some(Projection::Header),
            "--facts" if projection.is_none() => projection = Some(Projection::Facts),
            "--excerpt" if !excerpt => excerpt = true,
            "--request" if input.is_none() && take()? == "-" => input = Some(Input::Request),
            "--stdio" if input.is_none() => input = Some(Input::Stream),
            "--find-fn" if input.is_none() => input = Some(Input::Find(take()?, take()?)),
            "--find-stdio" if input.is_none() => input = Some(Input::Finder(take()?)),
            "--range" if input.is_none() => {
                input = Some(Input::Target(Claim::Range {
                    id: "a".into(),
                    path: take()?,
                    start: take()?.parse().map_err(|_| usage())?,
                    end: take()?.parse().map_err(|_| usage())?,
                }))
            }
            "--declaration" if input.is_none() => {
                input = Some(Input::Target(Claim::Declaration {
                    id: "a".into(),
                    path: take()?,
                    symbol: take()?,
                }))
            }
            _ => return Err(usage()),
        }
    }
    let input = input.ok_or_else(usage)?;
    if (projection.is_some() && !matches!(input, Input::Find(..) | Input::Finder(_)))
        || (excerpt && !matches!(input, Input::Target(_)))
        || (cap.is_some()
            && !matches!(input, Input::Target(_) | Input::Find(..) | Input::Finder(_)))
        || (matches!(input, Input::Find(..) | Input::Finder(_)) && (explain || managed.is_some()))
        || (explain && matches!(input, Input::Stream))
    {
        return Err(usage());
    }
    let managed = managed.unwrap_or(false);
    if cache_cap.is_some() && (!managed || cache_cap == Some(0)) {
        return Err(usage());
    }
    Ok(Options {
        source: place.unwrap_or_else(|| PathBuf::from(".")),
        input,
        cap,
        explain,
        excerpt,
        projection: projection.unwrap_or(Projection::Body),
        managed,
        cache_cap,
    })
}

fn emit(out: &mut impl Write, reply: &Reply) -> Result<(), Failure> {
    out.write_all(&reply.bytes)
        .and_then(|()| out.flush())
        .map_err(io_failure)
}

// Only project a successful, full, single-claim response created in this process.
// The engine already enforced its complete-frame budget and release checks.
fn emit_excerpt(out: &mut impl Write, reply: &Reply) -> Result<(), Failure> {
    let invalid = || Failure::index("missing verified excerpt", "request the full packet");
    let packet: serde_json::Value = serde_json::from_slice(&reply.bytes).map_err(|_| invalid())?;
    let [fragment] = packet["fragments"]
        .as_array()
        .ok_or_else(invalid)?
        .as_slice()
    else {
        return Err(invalid());
    };
    if packet["status"] != "ready" || fragment["mode"] != "full" {
        return Err(invalid());
    }
    let text = fragment["content"].as_str().ok_or_else(invalid)?;
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(io_failure)
}

fn stream(
    session: EvidenceSession<host::EvidenceDirectory>,
    mut input: impl BufRead,
    mut out: impl Write,
) -> Result<(), Failure> {
    let mut engine = Stream::from_engine(session);
    let mut line = Vec::new();
    while !engine.closed() {
        line.clear();
        let n = Read::by_ref(&mut input)
            .take(FRAME_LIMIT as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(io_failure)?;
        if n == 0 {
            break;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        } else if n > FRAME_LIMIT {
            input.skip_until(b'\n').map_err(io_failure)?;
        }
        let reply = engine.frame(&line);
        if reply.bytes.is_empty() {
            return Err(Failure::usage(
                "response ceiling too small",
                "increase wire_bytes",
            ));
        }
        emit(&mut out, &reply)?;
    }
    Ok(())
}

fn find_stream(
    source: host::EvidenceDirectory,
    root: String,
    projection: Projection,
    cap: u64,
    mut out: impl Write,
) -> Result<(), Failure> {
    use dctx::evidence::{FunctionFinder, Reason};
    let mut finder = FunctionFinder::new(source, root);
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = Read::by_ref(&mut input)
            .take(130)
            .read_until(b'\n', &mut line)
            .map_err(io_failure)?;
        if n == 0 {
            return Ok(());
        }
        if line.pop() != Some(b'\n') {
            return Err(usage());
        }
        let reply = match std::str::from_utf8(&line) {
            Ok(":reset") => {
                finder.reset();
                Ok(b"{\"status\":\"reset\"}\n".to_vec())
            }
            Ok(name) if matches!(projection, Projection::Facts) => finder.facts_line(name, cap),
            Ok(name) if matches!(projection, Projection::Header) => {
                finder.signature_line(name, cap)
            }
            Ok(name) => finder.line(name, cap),
            Err(_) => Err(Reason::Invalid),
        };
        let bytes = reply.unwrap_or_else(|reason| Reply::refusal(None, reason, cap).bytes);
        if bytes.is_empty() || bytes.len() as u64 > cap {
            return Err(usage());
        }
        out.write_all(&bytes)
            .and_then(|()| out.flush())
            .map_err(io_failure)?;
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), Failure> {
    if args == ["--help"] {
        print!("{HELP}");
        return Ok(());
    }
    let Options {
        source,
        input,
        cap,
        explain,
        excerpt,
        projection,
        managed,
        cache_cap,
    } = parse(args)?;
    let mut out = io::stdout().lock();
    let mut directory = host::EvidenceDirectory::open(&source);
    if let Input::Finder(root) = input {
        return find_stream(directory, root, projection, cap.unwrap_or(8192), out);
    }
    if let Input::Find(dir, name) = input {
        let cap = cap.unwrap_or(8192);
        if matches!(projection, Projection::Facts) {
            let bytes = dctx::evidence::FunctionFinder::new(directory, dir)
                .facts_line(&name, cap)
                .map_err(|r| {
                    Failure::new(
                        r.exit_code(),
                        format!("find: {r:?}"),
                        "narrow the source directory or use --declaration",
                    )
                })?;
            return out.write_all(&bytes).map_err(io_failure);
        }
        let found =
            dctx::evidence::find_function(&mut directory, &dir, &name, cap).map_err(|r| {
                Failure::new(
                    r.exit_code(),
                    format!("find: {r:?}"),
                    "narrow the source directory or use --declaration",
                )
            })?;
        return writeln!(
            out,
            "{}\n{}",
            found.path,
            if matches!(projection, Projection::Header) {
                found.signature()
            } else {
                &found.body
            }
        )
        .map_err(io_failure);
    }
    let mut engine = if managed {
        let store = host::evidence_store(&source, cache_cap).map_err(|reason| {
            Failure::new(
                reason.exit_code(),
                format!("evidence storage: {reason:?}"),
                "choose a private cache outside the project",
            )
        })?;
        EvidenceSession::new(directory).with_managed_facts(store)
    } else {
        EvidenceSession::new(directory)
    };
    if matches!(input, Input::Stream) {
        return stream(engine, io::stdin().lock(), out);
    }
    let reply = match input {
        Input::Target(c) => engine.respond(&PacketRequest::new(
            "q1",
            vec![c],
            Limits::bytes(cap.unwrap_or(8192)),
        )),
        Input::Request => {
            let mut line = Vec::new();
            io::stdin()
                .lock()
                .take(FRAME_LIMIT as u64 + 2)
                .read_to_end(&mut line)
                .map_err(io_failure)?;
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            engine.request(&line)
        }
        Input::Stream | Input::Find(..) | Input::Finder(_) => return Err(usage()),
    };
    if excerpt {
        if reply.reason.is_none() {
            emit_excerpt(&mut out, &reply)?;
        }
    } else {
        emit(&mut out, &reply)?;
    }
    if explain {
        let s = engine.statistics();
        eprintln!(
            "reads={} source_bytes={} parsed={} fact_hits={} wire_bytes={} expanded_bytes={}",
            s.source_reads,
            s.source_bytes,
            s.parsed_files,
            s.fact_hits,
            s.wire_bytes,
            s.expanded_bytes
        );
    }
    if let Some(reason) = reply.reason {
        return Err(Failure::new(
            reason.exit_code(),
            format!("evidence: {reason:?}"),
            "check the authorized relative paths, required claims and limits",
        ));
    }
    Ok(())
}
