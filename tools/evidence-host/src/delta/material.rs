// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Validate bounded batch identities and independently recompute the staged manifest.

use std::collections::{BTreeMap, BTreeSet};

use dctx::evidence::FILE_LIMIT;
use dctx_hash::Sha256;

use crate::SealedRevision;
use crate::input::{
    MAX_SNAPSHOT_BYTES, Object, feed, hash_manifest_entry, hex, label, manifest_hasher,
    valid_object,
};

use super::{DeltaBatch, DeltaError, DeltaGrant, DeltaObject};

pub(super) fn validate_batch(
    grant: &DeltaGrant,
    batch: &DeltaBatch,
    work: &mut impl FnMut() -> Result<(), DeltaError>,
) -> Result<String, DeltaError> {
    if batch.edits.len() > grant.limits.edits
        || batch.target.entries.len() > grant.limits.manifest_entries
    {
        return Err(DeltaError::Limit);
    }
    if !batch.complete
        || batch.sequence == 0
        || batch
            .edits
            .windows(2)
            .any(|pair| pair[0].path >= pair[1].path)
    {
        return Err(DeltaError::InvalidBatch);
    }
    let mut total = 0u64;
    for edit in &batch.edits {
        if !grant.editable_paths.contains(&edit.path) {
            return Err(DeltaError::Scope);
        }
        if let Some(DeltaObject::Bytes { bytes, .. }) = &edit.replacement {
            total = total
                .checked_add(bytes.len() as u64)
                .ok_or(DeltaError::Limit)?;
            if total > grant.limits.new_bytes || bytes.len() as u64 > FILE_LIMIT {
                return Err(DeltaError::Limit);
            }
        }
    }
    let mut signature = Sha256::new();
    feed(&mut signature, b"dctx.evidence.host.delta.v1")?;
    feed(&mut signature, batch.root.0.as_bytes())?;
    feed(&mut signature, &batch.source_epoch.to_le_bytes())?;
    feed(&mut signature, &batch.sequence.to_le_bytes())?;
    feed(&mut signature, batch.from.as_str().as_bytes())?;
    feed(&mut signature, batch.target.revision.as_str().as_bytes())?;
    for edit in &batch.edits {
        work()?;
        if edit
            .expected
            .as_deref()
            .is_some_and(|key| !valid_object(key))
            || (edit.expected.is_none() && edit.replacement.is_none())
        {
            return Err(DeltaError::InvalidBatch);
        }
        feed(&mut signature, edit.path.as_str().as_bytes())?;
        hash_optional(&mut signature, edit.expected.as_deref())?;
        if let Some(name) = &edit.rename {
            label(name).map_err(|_| DeltaError::InvalidBatch)?;
        }
        hash_optional(&mut signature, edit.rename.as_deref())?;
        match &edit.replacement {
            None => feed(&mut signature, b"tombstone")?,
            Some(DeltaObject::Moved { key }) => {
                if !valid_object(key) || edit.rename.is_none() {
                    return Err(DeltaError::InvalidBatch);
                }
                feed(&mut signature, b"move")?;
                feed(&mut signature, key.as_bytes())?;
            }
            Some(DeltaObject::Bytes { key, bytes }) => {
                if !valid_object(key) || edit.rename.is_some() {
                    return Err(DeltaError::InvalidBatch);
                }
                let mut object = Sha256::new();
                for block in bytes.chunks(64 << 10) {
                    work()?;
                    object.update(block).map_err(|_| DeltaError::Limit)?;
                }
                if *key != format!("dctx:object:{}", object.finalize()) {
                    return Err(DeltaError::InvalidBatch);
                }
                feed(&mut signature, b"bytes")?;
                feed(&mut signature, key.as_bytes())?;
            }
        }
    }
    Ok(hex(signature))
}

fn hash_optional(hash: &mut Sha256, value: Option<&str>) -> Result<(), DeltaError> {
    feed(hash, &[u8::from(value.is_some())])?;
    if let Some(value) = value {
        feed(hash, value.as_bytes())?;
    }
    Ok(())
}

#[derive(Default)]
struct Rename<'a> {
    source: Option<&'a Object>,
    destination: Option<String>,
}

pub(super) fn materialize(
    grant: &DeltaGrant,
    base: &SealedRevision,
    batch: DeltaBatch,
    work: &mut impl FnMut() -> Result<(), DeltaError>,
) -> Result<SealedRevision, DeltaError> {
    let mut moves: BTreeMap<String, Rename<'_>> = BTreeMap::new();
    let mut removed = 0u64;
    let mut added = 0u64;
    let mut inserts = 0usize;
    let mut deletes = 0usize;
    for edit in &batch.edits {
        work()?;
        let old = base.objects.get(&edit.path);
        if old.map(|value| &value.key) != edit.expected.as_ref() {
            return Err(DeltaError::InvalidBatch);
        }
        inserts += usize::from(old.is_none() && edit.replacement.is_some());
        deletes += usize::from(old.is_some() && edit.replacement.is_none());
        let target = batch.target.entries.get(&edit.path).map(String::as_str);
        if target != edit.replacement.as_ref().map(DeltaObject::key) {
            return Err(DeltaError::InvalidBatch);
        }
        if let Some(old) = old {
            removed += old.value.len() as u64;
        }
        if let Some(DeltaObject::Bytes { bytes, .. }) = &edit.replacement {
            added += bytes.len() as u64;
        }
        if let Some(name) = &edit.rename {
            let rename = moves
                .entry(label(name).map_err(|_| DeltaError::InvalidBatch)?)
                .or_default();
            match (old, &edit.replacement) {
                (Some(source), None) if rename.source.replace(source).is_none() => {}
                (None, Some(DeltaObject::Moved { key }))
                    if rename.destination.replace(key.clone()).is_none() => {}
                _ => return Err(DeltaError::InvalidBatch),
            }
        }
    }
    let entries = base
        .objects
        .len()
        .checked_sub(deletes)
        .and_then(|retained| retained.checked_add(inserts))
        .ok_or(DeltaError::Limit)?;
    if entries > grant.limits.manifest_entries {
        return Err(DeltaError::Limit);
    }
    if entries != batch.target.entries.len() {
        return Err(DeltaError::InvalidBatch);
    }
    let mut sources = BTreeMap::new();
    for (name, rename) in moves {
        let source = rename.source.ok_or(DeltaError::InvalidBatch)?;
        if rename.destination.as_ref() != Some(&source.key) {
            return Err(DeltaError::InvalidBatch);
        }
        added += source.value.len() as u64;
        sources.insert(name, source);
    }
    let bytes = base
        .bytes
        .checked_sub(removed)
        .and_then(|retained| retained.checked_add(added))
        .ok_or(DeltaError::Limit)?;
    if bytes > MAX_SNAPSHOT_BYTES {
        return Err(DeltaError::Limit);
    }
    let tombstones: BTreeSet<_> = batch
        .edits
        .iter()
        .filter(|edit| edit.replacement.is_none())
        .map(|edit| &edit.path)
        .collect();
    let mut objects = BTreeMap::new();
    for (index, (path, object)) in base.objects.iter().enumerate() {
        if index.is_multiple_of(15) {
            work()?;
        }
        if !tombstones.contains(path) {
            objects.insert(path.clone(), object.clone());
        }
    }
    for edit in batch.edits {
        work()?;
        match edit.replacement {
            None => {}
            Some(DeltaObject::Bytes { key, bytes }) => {
                objects.insert(
                    edit.path,
                    Object {
                        key,
                        value: bytes.into(),
                    },
                );
            }
            Some(DeltaObject::Moved { .. }) => {
                let name = edit.rename.ok_or(DeltaError::InvalidBatch)?;
                let source = sources.get(&name).ok_or(DeltaError::InvalidBatch)?;
                objects.insert(edit.path, (*source).clone());
            }
        }
    }
    if objects.len() != batch.target.entries.len() {
        return Err(DeltaError::InvalidBatch);
    }
    // Check complete target membership and independently recompute its flat identity.
    let mut hash = manifest_hasher(&batch.target.project, &batch.target.label)?;
    for (index, ((path, object), (expected_path, expected_key))) in
        objects.iter().zip(&batch.target.entries).enumerate()
    {
        if index.is_multiple_of(15) {
            work()?;
        }
        if path != expected_path || &object.key != expected_key {
            return Err(DeltaError::InvalidBatch);
        }
        hash_manifest_entry(&mut hash, path, &object.key)?;
    }
    if hex(hash) != batch.target.revision.as_str() {
        return Err(DeltaError::InvalidBatch);
    }
    Ok(SealedRevision {
        manifest: batch.target,
        objects,
        bytes,
    })
}
