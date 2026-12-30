// SPDX-License-Identifier: Apache-2.0
//! Explicit disk retention for syntax facts. The shared cache ledger owns every byte.
//! One bounded overlay index per root coexists with the existing map view.

use super::super::Reason;
use super::syntax::{Declaration, PARSER};
use dctx_adapter_cache::adapters::{FsLedgerStore, FsObjectStore, LedgerUpdateError};
use dctx_adapter_cache::ports::ObjectStore;
use dctx_adapter_cache::{CacheError, ClockSample, Lifecycle, ManifestId, ObjectId, Quota, RootId};
use dctx_core::ids::Timestamp;
use dctx_hash::Sha256;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"dctx-evidence-facts-1\0";
const DIRECTORY_CAP: usize = 128 * 1024;
const RECORD_CAP: usize = 512 * 1024;
const MAX_ENTRIES: usize = 256;
const LOCK_WAIT: Duration = Duration::from_millis(100);

/// Opened private cache for one trusted local user and project. Never stores file bodies.
/// Do not share this local adapter across security principals.
pub struct ManagedFacts {
    ledger: FsLedgerStore,
    objects: FsObjectStore,
    root: RootId,
    binding: String,
    cap: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    slot: String,
    key: String,
    digest: String,
    object: u64,
}
struct Directory {
    manifest: Option<ManifestId>,
    rows: Vec<(Row, ObjectId)>,
}

fn error(e: CacheError) -> Reason {
    match e {
        CacheError::CacheLimit { .. } => Reason::Limit,
        CacheError::Busy => Reason::Busy,
        CacheError::PolicyDenied | CacheError::OutsideCacheRoot => Reason::Unavailable,
        CacheError::CorruptLedger { .. }
        | CacheError::CorruptIndex { .. }
        | CacheError::UnknownLedgerVersion { .. } => Reason::Corrupt,
        CacheError::Cancelled => Reason::Cancelled,
        _ => Reason::Io,
    }
}

fn update_error(e: LedgerUpdateError<Reason>) -> Reason {
    match e {
        LedgerUpdateError::Body(r) => r,
        LedgerUpdateError::Cache(e) => error(e),
    }
}

fn digest(bytes: &[u8]) -> Result<String, Reason> {
    crate::object_key(bytes).map_err(|_| Reason::Limit)
}

fn identity(parts: &[&[u8]]) -> Result<String, Reason> {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(&(part.len() as u64).to_le_bytes())
            .map_err(|_| Reason::Limit)?;
        hash.update(part).map_err(|_| Reason::Limit)?;
    }
    Ok(hash.finalize().to_string())
}

impl ManagedFacts {
    /// Use a validated, private, non-overlapping cache directory and the same project ID
    /// as map. The binding is the caller's full project and authority identity.
    /// # Errors
    /// Unsafe cache root, missing authority binding, or zero capacity.
    pub fn open(root: &Path, project: u64, binding: &[u8], cap: u64) -> Result<Self, Reason> {
        if binding.is_empty() || project < 2 || cap == 0 {
            return Err(Reason::Invalid);
        }
        Ok(Self {
            ledger: FsLedgerStore::open(root).map_err(error)?,
            objects: FsObjectStore::open(root).map_err(error)?,
            root: RootId::new(project),
            binding: identity(&[MAGIC, binding])?,
            cap,
        })
    }

    pub(crate) fn keys(
        &self,
        path: &str,
        object: &str,
        epoch: u64,
    ) -> Result<(String, String), Reason> {
        let slot = identity(&[self.binding.as_bytes(), path.as_bytes()])?;
        #[cfg(feature = "syntax-rust")]
        let revision = dctx_lex_rust::PARSER_REVISION;
        #[cfg(not(feature = "syntax-rust"))]
        let revision = 0u32;
        let key = identity(&[
            slot.as_bytes(),
            object.as_bytes(),
            &epoch.to_le_bytes(),
            PARSER.as_bytes(),
            &revision.to_le_bytes(),
            b"decl-v1-nesting256-records10000",
        ])?;
        Ok((slot, key))
    }

    fn read(&self, life: &Lifecycle, id: ObjectId, cap: usize) -> Result<Vec<u8>, Reason> {
        let length = life.object_bytes(id).ok_or(Reason::Corrupt)?;
        if length > cap as u64 {
            return Err(Reason::Corrupt);
        }
        let file = self
            .objects
            .open_object(id.raw())
            .map_err(error)?
            .ok_or(Reason::Corrupt)?;
        let mut bytes = Vec::with_capacity(length as usize);
        file.take(length + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Reason::Io)?;
        if bytes.len() as u64 != length {
            return Err(Reason::Corrupt);
        }
        Ok(bytes)
    }

    fn directory(&self, life: &Lifecycle) -> Result<Directory, Reason> {
        for (i, (manifest, object, refs)) in life.overlays(self.root).enumerate() {
            if i >= 16 {
                return Err(Reason::Limit);
            }
            if life
                .object_bytes(object)
                .is_some_and(|n| n > DIRECTORY_CAP as u64)
            {
                continue;
            }
            let bytes = self.read(life, object, DIRECTORY_CAP)?;
            let Some(frame) = bytes.strip_prefix(MAGIC) else {
                continue;
            };
            let (checksum, body) = frame.split_at_checked(32).ok_or(Reason::Corrupt)?;
            if Sha256::digest(body)
                .map_err(|_| Reason::Corrupt)?
                .as_bytes()
                != checksum
            {
                return Err(Reason::Corrupt);
            }
            let rows: Vec<Row> = serde_json::from_slice(body).map_err(|_| Reason::Corrupt)?;
            if rows.len() != refs.len() || rows.len() > MAX_ENTRIES {
                return Err(Reason::Corrupt);
            }
            let mut rows_with_ids = Vec::with_capacity(rows.len());
            for row in rows {
                let id = refs
                    .iter()
                    .find(|id| id.raw() == row.object)
                    .ok_or(Reason::Corrupt)?;
                if rows_with_ids
                    .iter()
                    .any(|(r, j): &(Row, ObjectId)| r.slot == row.slot || j == id)
                {
                    return Err(Reason::Corrupt);
                }
                rows_with_ids.push((row, *id));
            }
            return Ok(Directory {
                manifest: Some(manifest),
                rows: rows_with_ids,
            });
        }
        Ok(Directory {
            manifest: None,
            rows: Vec::new(),
        })
    }

    pub(crate) fn load(&self, key: &str, text: &str) -> Result<Option<Vec<Declaration>>, Reason> {
        self.ledger
            .read_within(Quota::product_default(), LOCK_WAIT, |life| {
                let directory = self.directory(life)?;
                let Some((row, id)) = directory.rows.iter().find(|(r, _)| r.key == key) else {
                    return Ok(None);
                };
                let bytes = self.read(life, *id, RECORD_CAP)?;
                if digest(&bytes)? != row.digest {
                    return Err(Reason::Corrupt);
                }
                let facts: Vec<Declaration> =
                    serde_json::from_slice(&bytes).map_err(|_| Reason::Corrupt)?;
                if facts.len() > 10_000
                    || facts.iter().enumerate().any(|(i, f)| {
                        f.name.is_empty()
                            || f.start >= f.end
                            || text.get(f.start..f.end).is_none()
                            || f.parent.is_some_and(|j| {
                                j >= i || facts[j].start > f.start || facts[j].end < f.end
                            })
                    })
                {
                    return Err(Reason::Corrupt);
                }
                Ok(Some(facts))
            })
            .map_err(update_error)
    }

    pub(crate) fn publish(
        &self,
        slot: String,
        key: String,
        facts: &[Declaration],
    ) -> Result<(), Reason> {
        let bytes = serde_json::to_vec(facts).map_err(|_| Reason::Corrupt)?;
        if bytes.len() > RECORD_CAP {
            return Err(Reason::Limit);
        }
        let checksum = digest(&bytes)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Reason::Io)?
            .as_millis() as u64;
        self.ledger
            .update_reclaiming_within(Quota::product_default(), &self.objects, LOCK_WAIT, |life| {
                let mut directory = self.directory(life)?;
                if let Some((found, _)) = directory.rows.iter().find(|(r, _)| r.key == key) {
                    if found.digest != checksum {
                        return Err(Reason::Corrupt);
                    }
                    return Ok(((), false));
                }
                life.observe(ClockSample {
                    wall: Timestamp(now),
                    monotonic_ms: now,
                    boot_id: 1,
                });
                if life.last_use(self.root).is_none() {
                    life.register_root(self.root).map_err(error)?;
                }
                let before = life.admitted();
                let id = life
                    .insert_fact(bytes.len() as u64, &[self.root])
                    .map_err(error)?;
                directory.rows.retain(|(row, _)| row.slot != slot);
                if directory.rows.len() >= MAX_ENTRIES {
                    directory.rows.remove(0);
                }
                directory.rows.push((
                    Row {
                        slot,
                        key,
                        digest: checksum,
                        object: id.raw(),
                    },
                    id,
                ));
                let (rows, refs): (Vec<_>, Vec<_>) = directory.rows.into_iter().unzip();
                let body = serde_json::to_vec(&rows).map_err(|_| Reason::Corrupt)?;
                let mut index = MAGIC.to_vec();
                index.extend_from_slice(
                    Sha256::digest(&body).map_err(|_| Reason::Limit)?.as_bytes(),
                );
                index.extend_from_slice(&body);
                let needed = (bytes.len() + index.len()) as u64;
                if index.len() > DIRECTORY_CAP
                    || before.saturating_add(needed) > self.cap.min(life.status().hard_cap)
                {
                    return Err(Reason::Limit);
                }
                let generation = life
                    .publish_overlay(self.root, index.len() as u64, &refs)
                    .map_err(error)?;
                let manifest = life
                    .manifest_of(self.root, generation)
                    .and_then(|id| life.manifest_object(id))
                    .ok_or(Reason::Corrupt)?;
                if let Some(old) = directory.manifest
                    && !life.retire_overlay(self.root, old)
                {
                    return Err(Reason::Busy);
                }
                self.put_fresh(id, &bytes)?;
                self.put_fresh(manifest, &index)?;
                Ok(((), true))
            })
            .map_err(update_error)?;
        Ok(())
    }

    /// The caller holds the exclusive coordinator lock and allocated a fresh ID.
    /// A file remaining from a crash before ledger publication is unreachable.
    fn put_fresh(&self, id: ObjectId, bytes: &[u8]) -> Result<(), Reason> {
        match self.objects.put_object(id.raw(), bytes) {
            Err(CacheError::InvalidRequest {
                reason: "object already published",
            }) => {
                self.objects.unlink_object(id).map_err(error)?;
                self.objects.put_object(id.raw(), bytes).map_err(error)
            }
            result => result.map_err(error),
        }
    }
}
