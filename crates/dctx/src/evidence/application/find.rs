// SPDX-License-Identifier: Apache-2.0
//! Bounded Rust source discovery, separate from packet proofs and ranked context.
use super::super::{EvidenceSource, FILE_LIMIT, FRAME_LIMIT, Reason, domain::READ_LIMIT};
use dctx_core::{budget::estimate_tokens, filter, ids::RelativePath};
use std::time::Instant;
mod cache;
#[derive(Clone, Debug, PartialEq)]
struct Span {
    range: std::ops::Range<usize>,
    body_start: usize,
    parameters: usize,
    generics: usize,
}

enum Projection {
    Body,
    Header,
    Facts,
}

/// A host may opt into subtree search. Every visited file must be authorized before reading.
pub trait FunctionSource: EvidenceSource {
    /// Walk only included directories. Charge each entry before visiting it,
    /// read at most the current cap, and propagate every refusal from the scan.
    /// # Errors
    /// Never report partial traversal as success.
    fn walk_rust(&mut self, root: &str, scan: &mut FunctionScan<'_>) -> Result<(), Reason>;
}

/// A syntax match in the authorized traversal. No claim about compiler resolution.
#[derive(serde::Serialize)]
pub struct FunctionMatch {
    /// Place-relative file path.
    pub path: String,
    /// Zero-based start in the file.
    pub start: usize,
    /// Exact declaration including its closing brace.
    pub body: String,
    #[serde(skip)]
    head: usize,
    /// Number of explicit parameters in the source, before cfg evaluation.
    #[serde(skip)]
    pub parameters: usize,
    /// Count of generic lifetimes, type and const parameters.
    #[serde(skip)]
    pub generics: usize,
}

impl FunctionMatch {
    /// Source before the opening brace, with trailing whitespace removed.
    /// The parser supplies the boundary even when strings or comments include braces.
    #[must_use]
    pub fn signature(&self) -> &str {
        self.body.get(..self.head).unwrap_or_default().trim_end()
    }
}

/// Single-use accumulator. The sole retained candidate is reauthorized at release.
pub struct FunctionScan<'a> {
    needle: String,
    cache: Option<&'a mut cache::Cache>,
    name: &'a str,
    remaining: u64,
    per_file: u64,
    entries: u64,
    depth: u32,
    start: Instant,
    deadline: u64,
    candidate: Option<(String, Vec<u8>, Span)>,
}

impl FunctionScan<'_> {
    /// Reject excessive work before descending or reading.
    /// # Errors
    /// A depleted budget ends discovery, even after an apparent match.
    pub fn visit(&mut self, depth: u32) -> Result<(), Reason> {
        self.entries = self.entries.checked_sub(1).ok_or(Reason::Limit)?;
        if depth > self.depth || self.start.elapsed().as_millis() >= u128::from(self.deadline) {
            return Err(Reason::Limit);
        }
        Ok(())
    }

    /// Maximum bytes still available for the next authorized file.
    #[must_use]
    pub fn file_cap(&self) -> u64 {
        self.remaining.min(self.per_file)
    }

    /// Maximum entries a host can still list, before allocation.
    #[must_use]
    pub fn entries_left(&self) -> u64 {
        self.entries
    }

    /// Submit one complete, approved Rust file. Never use a truncated prefix.
    /// # Errors
    /// Rejects invalid paths, ambiguity, exhausted limits and inconclusive syntax.
    pub fn inspect(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), Reason> {
        if bytes.len() as u64 > self.file_cap() {
            return Err(Reason::Limit);
        }
        self.remaining -= bytes.len() as u64;
        let rel = RelativePath::parse(path).map_err(|_| Reason::Invalid)?;
        if !path.ends_with(".rs")
            || path.chars().any(char::is_control)
            || filter::has_git_segment(path)
            || filter::is_secret_shaped_name(rel.name())
        {
            return Err(Reason::Unavailable);
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| Reason::Incomplete)?;
        if !text.contains(&self.needle)
            || !text
                .match_indices("pub fn ")
                .any(|(i, _)| (i == 0 || bytes[i - 1] == b'\n') && plain(&text[i..], self.name))
        {
            return Ok(());
        }
        let span = match &mut self.cache {
            Some(cache) => cache.resolve(text, self.name)?,
            None => locate(text, self.name)?,
        };
        if let Some(span) = span {
            if self.candidate.is_some() {
                return Err(Reason::Ambiguous);
            }
            self.candidate = Some((path.to_owned(), bytes, span));
        }
        Ok(())
    }
}

fn plain(text: &str, name: &str) -> bool {
    text.strip_prefix("pub fn ")
        .and_then(|s| s.strip_prefix(name))
        .is_some_and(|s| s.trim_start().starts_with(['(', '<']))
}

#[cfg(feature = "syntax-rust")]
fn locate(text: &str, name: &str) -> Result<Option<Span>, Reason> {
    use dctx_lex_rust::{Limits, plain_function_details};
    let mut matches = plain_function_details(text, name, Limits::narrowed(text.len(), 256, 2))
        .map_err(|_| Reason::Incomplete)?;
    if matches.len() > 1 {
        return Err(Reason::Ambiguous);
    }
    Ok(matches.pop().map(|hit| Span {
        range: hit.range,
        body_start: hit.body_start,
        parameters: hit.parameters,
        generics: hit.generics,
    }))
}

#[cfg(not(feature = "syntax-rust"))]
fn locate(_: &str, _: &str) -> Result<Option<Span>, Reason> {
    Err(Reason::Unsupported)
}

/// Discover a single plain public Rust function, ignoring docs, nested items and private functions.
/// The search domain is column-zero `pub fn NAME` in included .rs files under a relative directory.
/// Rechecks the selected source. A mutable scan is not an atomic repository snapshot.
/// # Errors
/// Returns no partial source on ambiguity, unknown, change, policy or budget failure.
pub fn find_function(
    source: &mut impl FunctionSource,
    root: &str,
    name: &str,
    max_bytes: u64,
) -> Result<FunctionMatch, Reason> {
    search(source, root, name, max_bytes, None)
}

/// One root and authority per resident client. Drop or reset at context boundaries.
/// Each lookup enumerates live policy and files. Only syntax spans survive a request.
pub struct FunctionFinder<S> {
    source: S,
    root: String,
    cache: cache::Cache,
}

impl<S: FunctionSource> FunctionFinder<S> {
    /// Create a confined, ephemeral finder. No process-global state or writes.
    pub fn new(source: S, root: String) -> Self {
        Self {
            source,
            root,
            cache: cache::Cache::default(),
        }
    }

    /// Discard all previously derived spans, including the hit count.
    pub fn reset(&mut self) {
        self.cache = cache::Cache::default();
    }

    /// Number of exact object/name matches in the current authority epoch.
    #[must_use]
    pub fn hits(&self) -> u64 {
        self.cache.hits
    }

    /// Resolve one name and charge the complete JSON line including its LF.
    /// # Errors
    /// No source is emitted on failure, even when a cached span exists.
    pub fn line(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, Reason> {
        self.render(name, cap, Projection::Body)
    }

    /// Return path, byte offset and signature with no function body.
    /// # Errors
    /// Like a full line, requires the complete authorized item to fit first.
    pub fn signature_line(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, Reason> {
        self.render(name, cap, Projection::Header)
    }

    /// Return a JSON line with the location and parsed counts, without source text.
    /// # Errors
    /// Subject to the full match's authorization, work and output limits.
    pub fn facts_line(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, Reason> {
        self.render(name, cap, Projection::Facts)
    }

    fn render(&mut self, name: &str, cap: u64, projection: Projection) -> Result<Vec<u8>, Reason> {
        let epoch = self.source.epoch()?;
        let hit = search(
            &mut self.source,
            &self.root,
            name,
            cap,
            Some(&mut self.cache),
        )?;
        let mut line = match projection {
            Projection::Header => serde_json::to_vec(
                &serde_json::json!({"path":hit.path,"start":hit.start,"signature":hit.signature()}),
            ),
            Projection::Facts => serde_json::to_vec(&serde_json::json!({
                "path":hit.path, "start":hit.start, "end":hit.start + hit.body.len(),
                "body_start":hit.start + hit.head, "parameters":hit.parameters, "generics":hit.generics
            })),
            Projection::Body => serde_json::to_vec(&hit),
        }
        .map_err(|_| Reason::Corrupt)?;
        line.push(b'\n');
        let limits = self.source.limits()?;
        let bytes = line.len() as u64;
        if bytes
            > cap
                .min(FRAME_LIMIT as u64)
                .min(limits.encoded_bytes.unwrap_or(u64::MAX))
            || limits
                .estimated_tokens
                .is_some_and(|n| estimate_tokens(bytes) > n)
        {
            return Err(Reason::Budget);
        }
        if self.source.epoch()? != epoch {
            self.reset();
            return Err(Reason::Stale);
        }
        Ok(line)
    }
}

fn search(
    source: &mut impl FunctionSource,
    root: &str,
    name: &str,
    max_bytes: u64,
    mut cache: Option<&mut cache::Cache>,
) -> Result<FunctionMatch, Reason> {
    let path = RelativePath::parse(root).map_err(|_| Reason::Invalid)?;
    if path.is_root()
        || root.chars().any(char::is_control)
        || filter::has_git_segment(root)
        || name.is_empty()
        || name.len() > 128
        || name.as_bytes()[0].is_ascii_digit()
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Reason::Invalid);
    }
    if !cfg!(feature = "syntax-rust") {
        return Err(Reason::Unsupported);
    }
    let epoch = source.epoch()?;
    if let Some(ref mut cache) = cache {
        cache.bind(epoch);
    }
    let limits = source.limits()?;
    if limits.records == Some(0) {
        return Err(Reason::Limit);
    }
    let mut scan = FunctionScan {
        needle: format!("pub fn {name}"),
        cache,
        name,
        remaining: READ_LIMIT
            .min(limits.source_bytes.unwrap_or(u64::MAX))
            .min(limits.memory_bytes.unwrap_or(u64::MAX)),
        per_file: FILE_LIMIT.min(limits.parse_bytes.unwrap_or(u64::MAX)),
        entries: limits.work_units.unwrap_or(50_000).min(50_000),
        depth: limits.depth.unwrap_or(128).min(128),
        deadline: limits.deadline_ms.unwrap_or(2000).min(2000),
        start: Instant::now(),
        candidate: None,
    };
    source.walk_rust(root, &mut scan)?;
    scan.visit(0)?;
    let (
        path,
        bytes,
        Span {
            range: span,
            body_start: open,
            parameters,
            generics,
        },
    ) = scan.candidate.take().ok_or(Reason::Unknown)?;
    if !path.strip_prefix(root).is_some_and(|p| p.starts_with('/')) {
        return Err(Reason::Unavailable);
    }
    let size = (path.len() + span.len() + 2) as u64;
    if size
        > max_bytes
            .min(FRAME_LIMIT as u64)
            .min(limits.encoded_bytes.unwrap_or(u64::MAX))
        || limits
            .estimated_tokens
            .is_some_and(|n| estimate_tokens(size) > n)
    {
        return Err(Reason::Budget);
    }
    if bytes.len() as u64 > scan.file_cap() {
        return Err(Reason::Limit);
    }
    if source.epoch()? != epoch
        || source.read(&path, scan.file_cap())? != bytes
        || source.epoch()? != epoch
    {
        return Err(Reason::Stale);
    }
    scan.visit(0)?;
    Ok(FunctionMatch {
        path,
        parameters,
        generics,
        start: span.start,
        head: open
            .checked_sub(span.start)
            .filter(|n| *n < span.len())
            .ok_or(Reason::Incomplete)?,
        body: std::str::from_utf8(&bytes[span])
            .map_err(|_| Reason::Incomplete)?
            .to_owned(),
    })
}
