// SPDX-License-Identifier: Apache-2.0
//! Bounded stdin and stdout transport. The facade owns evidence decisions and encoding.

use crate::{exit::Failure, host};
use dctx::evidence::{
    Claim, EvidenceSession, EvidenceSource, Limits, PacketRequest, Reason, Reply, Stream,
    FRAME_LIMIT,
};
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

const HELP: &str = "Usage: dctx evidence [--place PATH] --range FILE START END [--max-bytes N]
       dctx evidence [--place PATH] --declaration FILE QUALIFIED_NAME [--max-bytes N]
       dctx evidence [--place PATH] --request -
       dctx evidence [--place PATH] --stdio

Return a verified JSON packet. Ranges are half-open UTF-8 byte offsets.
Use relative file paths inside the project. Rust declarations use qualified names.
--request - reads one v1 packet request. --stdio requires a v1 hello first.
--explain reports bounded local counters on stderr for a one-shot request.
--storage ephemeral (default) or managed retains syntax facts in the managed cache.
--cache-max-bytes N lowers the disk admission ceiling for managed storage.
";

struct Local(PathBuf);

impl EvidenceSource for Local {
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, Reason> {
        host::read_included_file_bounded(&self.0, path, max_bytes)
            .map_err(|_| Reason::Unavailable)?
            .ok_or(Reason::Unavailable)
    }

    fn epoch(&self) -> Result<u64, Reason> {
        // Rule files are reloaded on each file read. Evidence never opts into ignoring exclusions.
        if std::env::var_os("DCTX_INDEX_IGNORED").is_some_and(|s| s == "1") {
            return Err(Reason::Unavailable);
        }
        Ok(0)
    }
}

enum Input {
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

struct Options {
    source: Local,
    input: Input,
    cap: Option<u64>,
    explain: bool,
    managed: bool,
    cache_cap: Option<u64>,
}

fn parse(args: &[String]) -> Result<Options, Failure> {
    let mut args = args.iter();
    let mut place: Option<PathBuf> = None;
    let mut input = None;
    let mut cap = None;
    let mut explain = false;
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
            "--request" if input.is_none() && take()? == "-" => input = Some(Input::Request),
            "--stdio" if input.is_none() => input = Some(Input::Stream),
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
    if (cap.is_some() && !matches!(input, Input::Target(_)))
        || (explain && matches!(input, Input::Stream))
    {
        return Err(usage());
    }
    let managed = managed.unwrap_or(false);
    if cache_cap.is_some() && (!managed || cache_cap == Some(0)) {
        return Err(usage());
    }
    Ok(Options {
        source: Local(place.unwrap_or_else(|| PathBuf::from("."))),
        input,
        cap,
        explain,
        managed,
        cache_cap,
    })
}

fn emit(out: &mut impl Write, reply: &Reply) -> Result<(), Failure> {
    out.write_all(&reply.bytes)
        .and_then(|()| out.flush())
        .map_err(io_failure)
}

fn stream(
    session: EvidenceSession<Local>,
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
        managed,
        cache_cap,
    } = parse(args)?;
    let mut out = io::stdout().lock();
    let mut engine = if managed {
        let store = host::evidence_store(&source.0, cache_cap).map_err(|reason| {
            Failure::new(
                reason.exit_code(),
                format!("evidence storage: {reason:?}"),
                "choose a private cache outside the project",
            )
        })?;
        EvidenceSession::new(source).with_managed_facts(store)
    } else {
        EvidenceSession::new(source)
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
        Input::Stream => return Err(usage()),
    };
    emit(&mut out, &reply)?;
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
