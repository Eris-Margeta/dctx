// SPDX-License-Identifier: Apache-2.0
//! Segment generations for the query journal and a file-level view.
//! Implements DX-C3 publication and DX-C4 admission for one map root.
//! Cache load pins the latest generation; sqlite remains the comparison backend.
use super::Index;
use super::journal::{self, Journal};
use super::source::digest_bytes;
use crate::{Error, Result, ports::SourceFile};
use dctx_adapter_cache::{Lifecycle, RootId};
use dctx_adapter_store::{
    Pin, PublishRequest, Revisions, SegmentBlob, SegmentRole, SegmentStore, StdFs as StoreFs,
    StoreError, StoreOptions,
};
use dctx_map_segment::{
    Completion, Coverage, DeclarationDraft, DeclarationKind, FactDraft, Language, NodeDraft,
    SegmentBuilder, SummarySource, ViewKeyDraft, decode,
};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// On-disk segment store next to the sqlite comparison file.
pub(crate) type Segments = SegmentStore<StoreFs>;

const BATCH: usize = 8_000_000;
const STORE_CAP: u64 = 512 * 1024 * 1024;

/// Root id accepted by the segment store. Empty and `.git` become `place`.
pub(super) fn root_id(place: &str) -> String {
    let mut id: String = place
        .chars()
        .map(|char| {
            if char.is_ascii_alphanumeric() || matches!(char, '.' | '_' | '-') {
                char
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if id.is_empty() || id == ".git" {
        id = "place".into();
    }
    id
}

pub(super) fn open_store(directory: &Path, _place: &str, _database: &Path) -> Result<Segments> {
    let fs = StoreFs::open(directory)?;
    let store = SegmentStore::open(fs, StoreOptions::capped(STORE_CAP))?;
    // Recovery validates the on-disk pointers even when a journal is remembered.
    store.recover()?;
    Ok(store)
}

pub(super) fn persist(index: &mut Index) -> Result<()> {
    if index.segments.is_none() {
        return Ok(());
    }
    let root = root_id(&index.place);
    let generation = index
        .segments
        .as_ref()
        .ok_or_else(|| Error::Request("missing segment store".into()))?
        .committed(&root)?
        .unwrap_or(0)
        .saturating_add(1)
        .max(1);
    index.generation = generation;
    let journal = Journal::capture(index);
    let text = serde_json::to_string(&journal)?;
    // The journal is stored verbatim in fact summaries. Refuse an impossible
    // generation before copying it into batches and allocating segment blobs.
    check_generation_size(u64::try_from(text.len()).unwrap_or(u64::MAX))?;
    let facts = fact_blobs(&text, generation)?;
    drop(text);
    let view = view_blob(index, &root, generation)?;
    let view_digest = digest_bytes(&view)?;
    let view_bytes = u64::try_from(view.len()).unwrap_or(u64::MAX);
    let mut fact_bytes = 0u64;
    let mut segments = Vec::new();
    for bytes in facts {
        fact_bytes = fact_bytes.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        segments.push(SegmentBlob {
            role: SegmentRole::Fact,
            bytes,
        });
    }
    segments.push(SegmentBlob {
        role: SegmentRole::View,
        bytes: view,
    });
    admit(fact_bytes, view_bytes)?;
    let request = PublishRequest {
        root,
        generation,
        snapshot: snapshot_digest(index)?,
        view: view_digest,
        policy_epoch: generation,
        segments,
        revisions: Revisions::structural(),
    };
    let published = index
        .segments
        .as_ref()
        .ok_or_else(|| Error::Request("missing segment store".into()))?
        .publish(request)?;
    if let Some(database) = index.database.clone() {
        remember(database, published.root, published.manifest, journal);
    }
    Ok(())
}

pub(super) fn read_journal(index: &Index) -> Result<Option<Journal>> {
    let Some(segments) = &index.segments else {
        return Ok(None);
    };
    let root = root_id(&index.place);
    let pin = match segments.pin(&root) {
        Ok(pin) => pin,
        Err(StoreError::InvalidRequest { reason: "empty" }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let manifest = *pin.manifest();
    if let Some(database) = &index.database
        && let Some(journal) = recall(database, &root, manifest)
    {
        segments.release(pin)?;
        return Ok(Some(journal));
    }
    let loaded = decode_pin(segments, &pin);
    let released = segments.release(pin);
    let journal = loaded?;
    released?;
    if let Some(database) = index.database.clone() {
        remember(database, root, manifest, journal.clone());
    }
    Ok(Some(journal))
}

struct Remembered {
    database: std::path::PathBuf,
    root: String,
    manifest: [u8; 32],
    journal: Journal,
}

fn memory() -> MutexGuard<'static, Option<Remembered>> {
    static CACHE: Mutex<Option<Remembered>> = Mutex::new(None);
    CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn remember(database: std::path::PathBuf, root: String, manifest: [u8; 32], journal: Journal) {
    *memory() = Some(Remembered {
        database,
        root,
        manifest,
        journal,
    });
}

fn recall(database: &Path, root: &str, manifest: [u8; 32]) -> Option<Journal> {
    memory().as_ref().and_then(|entry| {
        (entry.database == database && entry.root == root && entry.manifest == manifest)
            .then(|| entry.journal.clone())
    })
}

fn decode_pin(segments: &Segments, pin: &Pin) -> Result<Journal> {
    let mut parts = Vec::new();
    for segment in pin.segments() {
        if segment.role() != SegmentRole::Fact {
            continue;
        }
        let bytes = segments.read_segment(pin, segment.digest())?;
        let decoded =
            decode(&bytes, SegmentRole::Fact).map_err(|error| Error::Request(error.to_string()))?;
        for fact in decoded.facts() {
            for declaration in &fact.declarations {
                let name = decoded
                    .string(declaration.name)
                    .map_err(|error| Error::Request(error.to_string()))?
                    .to_string();
                let summary = decoded
                    .string(declaration.summary)
                    .map_err(|error| Error::Request(error.to_string()))?
                    .to_string();
                parts.push((name, summary));
            }
        }
    }
    parts.sort();
    let text: String = parts.into_iter().map(|(_, summary)| summary).collect();
    if text.is_empty() {
        return Err(Error::Request("segment journal is empty".into()));
    }
    Ok(serde_json::from_str(&text)?)
}

fn fact_blobs(text: &str, generation: u64) -> Result<Vec<Vec<u8>>> {
    let mut blobs = Vec::new();
    let mut batch = Vec::new();
    let mut size = 0usize;
    for (index, part) in journal::chunk(text).into_iter().enumerate() {
        if size + part.len() > BATCH && !batch.is_empty() {
            blobs.push(build_facts(&batch, generation)?);
            batch.clear();
            size = 0;
        }
        size += part.len();
        batch.push((index, part));
    }
    if !batch.is_empty() {
        blobs.push(build_facts(&batch, generation)?);
    }
    Ok(blobs)
}

fn build_facts(batch: &[(usize, String)], generation: u64) -> Result<Vec<u8>> {
    let mut builder = SegmentBuilder::fact();
    for (index, chunk) in batch {
        let len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        builder
            .add_fact(FactDraft {
                digest: digest_bytes(chunk.as_bytes())?,
                byte_length: len,
                language: Language::Opaque,
                dialect: "journal".into(),
                parser_id: "dctx-map-query".into(),
                parser_revision: "1".into(),
                extraction_plan: [0; 32],
                declarations: vec![DeclarationDraft {
                    name: format!("{index:05}"),
                    kind: DeclarationKind::Module,
                    span_start: 0,
                    span_end: len,
                    summary: chunk.clone(),
                    summary_source: SummarySource::Signature,
                    public: false,
                }],
                raw_refs: Vec::new(),
                coverage: Coverage::Opaque,
                completion: Completion::Complete,
                completion_reason: String::new(),
                extractor: "dctx-map-query".into(),
                generation,
                model: None,
                body_fingerprint: None,
            })
            .map_err(|error| Error::Request(error.to_string()))?;
    }
    builder
        .build()
        .map_err(|error| Error::Request(error.to_string()))
}

fn view_blob(index: &Index, root: &str, generation: u64) -> Result<Vec<u8>> {
    let mut builder = SegmentBuilder::view();
    builder
        .set_view_key(ViewKeyDraft {
            trust: "local".into(),
            root: root.into(),
            snapshot: snapshot_digest(index)?,
            overlay_generation: generation,
            policy: policy_digest(index)?,
            resolver_revision: "1".into(),
            environment: [0; 32],
        })
        .map_err(|error| Error::Request(error.to_string()))?;
    if let Some(snapshot) = &index.snapshot {
        for (path, file) in &snapshot.files {
            builder
                .add_node(node_draft(path, file)?)
                .map_err(|error| Error::Request(error.to_string()))?;
        }
    }
    builder
        .build()
        .map_err(|error| Error::Request(error.to_string()))
}

fn node_draft(path: &str, file: &SourceFile) -> Result<NodeDraft> {
    Ok(NodeDraft {
        path: path.into(),
        public_id: path.into(),
        digest: content_digest(&file.hash, path)?,
        byte_length: file.size,
        language: language(path),
        dialect: "source".into(),
        parser_id: "dctx-map-query".into(),
        parser_revision: "1".into(),
        extraction_plan: [0; 32],
        local_fact_id: 0,
        public: false,
        tier0: false,
    })
}

#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "Preserve the existing literal suffix policy for source language dispatch and privacy exclusions; case folding would change which paths are parsed or denied."
)]
fn language(path: &str) -> Language {
    if path.ends_with(".rs") {
        Language::Rust
    } else if path.ends_with(".md") {
        Language::Markdown
    } else if path.ends_with(".js") {
        Language::JavaScript
    } else if path.ends_with(".ts") {
        Language::TypeScript
    } else {
        Language::Opaque
    }
}

fn content_digest(hash: &str, path: &str) -> Result<[u8; 32]> {
    if let Some(bytes) = decode_hex(hash) {
        return Ok(bytes);
    }
    digest_bytes(path.as_bytes())
}

fn snapshot_digest(index: &Index) -> Result<[u8; 32]> {
    let revision = index
        .snapshot
        .as_ref()
        .map_or("", |snapshot| snapshot.revision.as_str());
    if let Some(bytes) = decode_hex(revision) {
        return Ok(bytes);
    }
    digest_bytes(revision.as_bytes())
}

fn policy_digest(index: &Index) -> Result<[u8; 32]> {
    let mut bytes = Vec::new();
    if let Some(snapshot) = &index.snapshot {
        for (name, rule) in &snapshot.rules {
            bytes.extend(name.as_bytes());
            bytes.push(0);
            if let Some(text) = &rule.text {
                bytes.extend(text.as_bytes());
            }
        }
    }
    digest_bytes(&bytes)
}

fn decode_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn check_generation_size(requested: u64) -> Result<()> {
    if requested > STORE_CAP {
        return Err(StoreError::CacheLimit {
            requested,
            available: STORE_CAP,
        }
        .into());
    }
    Ok(())
}

// Model one new generation. Fact segments are charged globally, the view
// references them, and overlay state already lives inside the journal.
// The store checks retained generations and metadata at publication time.
fn admit(fact_bytes: u64, view_bytes: u64) -> Result<u64> {
    check_generation_size(fact_bytes.saturating_add(view_bytes))?;
    let root = RootId::new(1);
    let mut life = Lifecycle::product_default();
    life.register_root(root)?;
    let object = life.insert_segment(fact_bytes, 0, &[root])?;
    life.publish_view(root, view_bytes, &[object])?;
    Ok(life.admitted())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_facts_and_view_once_and_keep_the_physical_limit() {
        assert_eq!(admit(194, 31).unwrap(), 225);
        assert_eq!(admit(STORE_CAP - 1, 1).unwrap(), STORE_CAP);
        for (facts, view) in [(STORE_CAP, 1), (u64::MAX, 1)] {
            let Err(Error::Segment(StoreError::CacheLimit {
                requested,
                available,
            })) = admit(facts, view)
            else {
                panic!("oversized generation must fail closed");
            };
            assert_eq!(requested, facts.saturating_add(view));
            assert_eq!(available, STORE_CAP);
        }
    }
}
