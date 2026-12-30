// SPDX-License-Identifier: Apache-2.0
//! Explicit disk retention for syntax facts. The shared cache ledger owns every byte.
//! One bounded overlay index per root coexists with the existing map view.

use super::super::Reason;
use super::syntax::{Declaration, PARSER};
use dctx_adapter_cache::adapters::{FsLedgerStore, FsObjectStore, LedgerUpdateError};
use dctx_adapter_cache::ports::ObjectStore;
use dctx_adapter_cache::{
    CacheError, ClockSample, Lifecycle, ManifestId, OVERLAY_TTL_MS, ObjectId, Quota, RootId,
};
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
    overlay_ttl_ms: u64,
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

fn wall_time() -> Result<Timestamp, Reason> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Reason::Io)?;
    u64::try_from(elapsed.as_millis())
        .map(Timestamp)
        .map_err(|_| Reason::Limit)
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
            overlay_ttl_ms: OVERLAY_TTL_MS,
        })
    }

    /// Shorten the elapsed wall time before unpinned facts are treated as misses.
    /// Zero disables reuse. A larger value cannot extend the product lifetime.
    #[must_use]
    pub fn with_overlay_ttl_ms(mut self, ttl_ms: u64) -> Self {
        self.overlay_ttl_ms = ttl_ms.min(OVERLAY_TTL_MS);
        self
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
        let length = life.published_object_bytes(id).ok_or(Reason::Corrupt)?;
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

    fn directory(&self, life: &Lifecycle, now: Timestamp) -> Result<Directory, Reason> {
        if now < life.wall() {
            return Err(Reason::Stale);
        }
        let mut overlays = life.fact_overlays(self.root);
        let Some((manifest, object, refs)) = overlays.next() else {
            return Ok(Directory {
                manifest: None,
                rows: Vec::new(),
            });
        };
        if overlays.next().is_some() {
            return Err(Reason::Corrupt);
        }
        if life.overlay_expired_at(manifest, now, self.overlay_ttl_ms) {
            return Ok(Directory {
                manifest: Some(manifest),
                rows: Vec::new(),
            });
        }
        let bytes = self.read(life, object, DIRECTORY_CAP)?;
        let frame = bytes.strip_prefix(MAGIC).ok_or(Reason::Corrupt)?;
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
                .any(|(r, j): &(Row, ObjectId)| r.slot == row.slot || r.key == row.key || j == id)
            {
                return Err(Reason::Corrupt);
            }
            rows_with_ids.push((row, *id));
        }
        Ok(Directory {
            manifest: Some(manifest),
            rows: rows_with_ids,
        })
    }

    pub(crate) fn load(&self, key: &str, text: &str) -> Result<Option<Vec<Declaration>>, Reason> {
        self.load_at(key, text, wall_time)
    }

    fn load_at(
        &self,
        key: &str,
        text: &str,
        now: impl FnOnce() -> Result<Timestamp, Reason>,
    ) -> Result<Option<Vec<Declaration>>, Reason> {
        self.ledger
            .read_within(Quota::product_default(), LOCK_WAIT, |life| {
                let directory = self.directory(life, now()?)?;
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
        self.publish_at(slot, key, facts, wall_time)
    }

    fn publish_at(
        &self,
        slot: String,
        key: String,
        facts: &[Declaration],
        now: impl FnOnce() -> Result<Timestamp, Reason>,
    ) -> Result<(), Reason> {
        let bytes = serde_json::to_vec(facts).map_err(|_| Reason::Corrupt)?;
        if bytes.len() > RECORD_CAP {
            return Err(Reason::Limit);
        }
        let checksum = digest(&bytes)?;
        self.ledger
            .update_reclaiming_within(Quota::product_default(), &self.objects, LOCK_WAIT, |life| {
                let now = now()?;
                let mut directory = self.directory(life, now)?;
                if let Some((found, _)) = directory.rows.iter().find(|(r, _)| r.key == key) {
                    if found.digest != checksum {
                        return Err(Reason::Corrupt);
                    }
                    return Ok(((), false));
                }
                life.observe(ClockSample {
                    wall: now,
                    // This local adapter has wall time only. Preserve the existing
                    // monotonic and boot sample used by cache maintenance.
                    monotonic_ms: 0,
                    boot_id: life.boot_id(),
                });
                if life.last_use(self.root).is_none() {
                    life.register_root(self.root).map_err(error)?;
                }
                let before = life.admitted();
                let cap = self.cap.min(life.status().hard_cap);
                if before.saturating_add(bytes.len() as u64) > cap {
                    return Err(Reason::Limit);
                }
                let id = life
                    .insert_fact(bytes.len() as u64, &[self.root])
                    .map_err(error)?;
                // Never commit simulated eviction while the previous ledger
                // could still name those files. Explicit maintenance can free room.
                if !life.evicted_ids().is_empty() {
                    return Err(Reason::Limit);
                }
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
                if index.len() > DIRECTORY_CAP || before.saturating_add(needed) > cap {
                    return Err(Reason::Limit);
                }
                let generation = life
                    .publish_overlay(self.root, index.len() as u64, &refs)
                    .map_err(error)?;
                let manifest = life
                    .manifest_of(self.root, generation)
                    .and_then(|id| life.manifest_object(id))
                    .ok_or(Reason::Corrupt)?;
                // Admission can simulate synchronous eviction. Leave those files
                // to explicit maintenance so an interrupted commit cannot remove
                // any bytes named by the previous ledger.
                if !life.evicted_ids().is_empty() {
                    return Err(Reason::Limit);
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_expires_at_its_bound_without_maintenance_or_a_clock_sleep() {
        let directory = tempfile::tempdir().expect("isolated managed facts");
        let disk = ManagedFacts::open(directory.path(), 2, b"scope", 1024 * 1024)
            .expect("managed storage");
        let (slot, key) = disk.keys("lib.rs", "byte-id", 1).expect("keys");
        let declarations = [Declaration {
            name: "a".into(),
            start: 0,
            end: 9,
            parent: None,
        }];
        let text = "fn a() {}";
        disk.publish_at(slot.clone(), key.clone(), &declarations, || {
            Ok(Timestamp(1))
        })
        .expect("cold publish");

        assert_eq!(
            disk.load_at(&key, text, || Ok(Timestamp(OVERLAY_TTL_MS)))
                .expect("before expiry"),
            Some(declarations.to_vec()),
        );
        assert_eq!(
            disk.load_at(&key, text, || Ok(Timestamp(OVERLAY_TTL_MS + 1)))
                .expect("at expiry"),
            None,
        );
        assert_eq!(
            disk.load_at(&key, text, || Ok(Timestamp(0))),
            Err(Reason::Stale)
        );
        disk.publish_at(slot, key.clone(), &declarations, || {
            Ok(Timestamp(OVERLAY_TTL_MS + 1))
        })
        .expect("replace aged overlay");
        assert_eq!(
            disk.load_at(&key, text, || Ok(Timestamp(OVERLAY_TTL_MS + 1)))
                .expect("replacement"),
            Some(declarations.to_vec()),
        );
        assert_eq!(
            std::fs::read_dir(directory.path().join("objects"))
                .expect("objects")
                .count(),
            2
        );
    }
}
