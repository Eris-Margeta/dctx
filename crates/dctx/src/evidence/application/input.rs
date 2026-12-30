// SPDX-License-Identifier: Apache-2.0
//! Capture only the explicitly requested files. A clean byte check precedes all reuse.

use super::super::{EvidenceSource, FILE_LIMIT, Mode, PacketRequest, Reason, adapters::syntax};
use super::Statistics;
use dctx_core::filter::{has_git_segment, is_secret_shaped_name};
use dctx_hash::Sha256;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

pub(super) struct File {
    pub text: String,
    pub object: String,
    pub facts: Arc<[syntax::Declaration]>,
}

pub(super) struct Capture {
    pub files: BTreeMap<String, File>,
    pub pin: String,
    pub projection: String,
}

pub(super) struct Work {
    pub started: Instant,
    pub deadline_ms: u64,
    pub remaining: u64,
    pub file_limit: u64,
    pub units: u64,
    pub epoch: u64,
}

impl Work {
    pub fn checkpoint(&self, source: &impl EvidenceSource) -> Result<(), Reason> {
        if self.started.elapsed().as_millis() >= u128::from(self.deadline_ms) {
            return Err(Reason::Limit);
        }
        if source.epoch()? != self.epoch {
            return Err(Reason::Unavailable);
        }
        Ok(())
    }

    fn read(
        &mut self,
        source: &mut impl EvidenceSource,
        path: &str,
        stats: &mut Statistics,
    ) -> Result<Vec<u8>, Reason> {
        self.checkpoint(source)?;
        self.units = self.units.checked_sub(1).ok_or(Reason::Limit)?;
        if has_git_segment(path) || is_secret_shaped_name(path.rsplit('/').next().unwrap_or(path)) {
            return Err(Reason::Unavailable);
        }
        let cap = self.remaining.min(self.file_limit).min(FILE_LIMIT);
        let bytes = source.read(path, cap)?;
        if bytes.len() as u64 > cap {
            return Err(Reason::Limit);
        }
        self.remaining -= bytes.len() as u64;
        stats.source_reads += 1;
        stats.source_bytes += bytes.len() as u64;
        Ok(bytes)
    }
}

/// Strictly bounded per-authority extraction cache. Never retain source bodies.
/// The parser revision is fixed for the lifetime of this process.
#[derive(Default)]
pub(super) struct Facts {
    pub(super) disk: Option<super::super::ManagedFacts>,
    entries: VecDeque<(String, Arc<[syntax::Declaration]>, usize)>,
    bytes: usize,
}

impl Facts {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    fn lookup(
        &mut self,
        path: &str,
        key: &str,
        text: &str,
        source: &impl EvidenceSource,
        work: &Work,
        stats: &mut Statistics,
    ) -> Result<Arc<[syntax::Declaration]>, Reason> {
        work.checkpoint(source)?;
        if let Some(i) = self.entries.iter().position(|(id, _, _)| id == key)
            && let Some(row) = self.entries.remove(i)
        {
            stats.fact_hits += 1;
            let facts = Arc::clone(&row.1);
            self.entries.push_back(row);
            return Ok(facts);
        }
        let facts: Arc<[syntax::Declaration]> = if let Some(disk) = &self.disk {
            let (slot, identity) = disk.keys(path, key, work.epoch)?;
            if let Some(found) = disk.load(&identity, text)? {
                stats.fact_hits += 1;
                found.into()
            } else {
                let parsed = syntax::parse(text.as_bytes())?;
                stats.parsed_files += 1;
                work.checkpoint(source)?;
                disk.publish(slot, identity, &parsed)?;
                parsed.into()
            }
        } else {
            stats.parsed_files += 1;
            syntax::parse(text.as_bytes())?.into()
        };
        let size = facts
            .iter()
            .map(|d| std::mem::size_of_val(d) + d.name.capacity())
            .sum::<usize>()
            + key.len();
        const CAP: usize = 4 << 20;
        if size <= CAP {
            while self.bytes + size > CAP || self.entries.len() >= 256 {
                let Some((_, _, n)) = self.entries.pop_front() else {
                    return Err(Reason::Corrupt);
                };
                self.bytes -= n;
            }
            self.entries
                .push_back((key.to_owned(), Arc::clone(&facts), size));
            self.bytes += size;
        }
        Ok(facts)
    }
}

fn feed(hash: &mut Sha256, value: &[u8]) -> Result<(), Reason> {
    hash.update(&(value.len() as u64).to_le_bytes())
        .map_err(|_| Reason::Limit)?;
    hash.update(value).map_err(|_| Reason::Limit)
}

fn handle(hash: Sha256) -> String {
    hash.finalize()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Capture {
    pub fn take(
        source: &mut impl EvidenceSource,
        req: &PacketRequest,
        work: &mut Work,
        cache: &mut Facts,
        stats: &mut Statistics,
    ) -> Result<Self, Reason> {
        let mut paths = BTreeMap::new();
        for c in &req.claims {
            let needed = paths.entry(c.path()).or_insert(false);
            *needed |= c.needs_syntax();
        }
        let mut projection = Sha256::new();
        feed(&mut projection, b"dctx.evidence.projection.v1")?;
        feed(&mut projection, &work.epoch.to_le_bytes())?;
        let mut version = Sha256::new();
        feed(&mut version, b"dctx.evidence.capture.v1")?;
        if req.source.mode == Mode::Sealed {
            let revision = source
                .sealed_revision()
                .filter(|s| !s.is_empty())
                .ok_or(Reason::Unsupported)?;
            feed(&mut version, revision.as_bytes())?;
        }
        let mut files = BTreeMap::new();
        for (path, syntax_needed) in paths {
            let bytes = work.read(source, path, stats)?;
            if bytes.contains(&0) {
                return Err(Reason::Unsupported);
            }
            let text = String::from_utf8(bytes).map_err(|_| Reason::Unsupported)?;
            let object = crate::object_key(text.as_bytes()).map_err(|_| Reason::Limit)?;
            feed(&mut projection, path.as_bytes())?;
            feed(&mut version, path.as_bytes())?;
            feed(&mut version, object.as_bytes())?;
            let facts = if syntax_needed {
                cache.lookup(path, &object, &text, source, work, stats)?
            } else {
                Arc::from([])
            };
            files.insert(
                path.to_owned(),
                File {
                    text,
                    object,
                    facts,
                },
            );
            work.checkpoint(source)?;
        }
        let projection = handle(projection);
        feed(&mut version, projection.as_bytes())?;
        let pin = handle(version);
        if req.source.pin.as_ref().is_some_and(|p| p != &pin) {
            return Err(Reason::Stale);
        }
        Ok(Self {
            files,
            pin,
            projection,
        })
    }

    pub fn recheck(
        &self,
        source: &mut impl EvidenceSource,
        work: &mut Work,
        stats: &mut Statistics,
    ) -> Result<(), Reason> {
        for (path, file) in &self.files {
            if work.read(source, path, stats)? != file.text.as_bytes() {
                return Err(Reason::Stale);
            }
        }
        work.checkpoint(source)
    }
}
