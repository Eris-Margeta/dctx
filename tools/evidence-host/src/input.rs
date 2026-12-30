// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Immutable input membership and identities.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dctx::evidence::FILE_LIMIT;
use dctx_core::filter::{has_git_segment, is_secret_shaped_name};
use dctx_core::ids::RelativePath;
use dctx_hash::Sha256;

use crate::HostError;

const MAX_LABEL: usize = 128;
pub(crate) const MAX_ENTRIES: usize = 4096;
pub(crate) const MAX_SNAPSHOT_BYTES: u64 = 64 << 20;

/// The tenant and project named by trusted host authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    tenant: String,
    project: String,
}

impl Project {
    /// Validate the trusted tenant and project keys.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for empty or malformed keys.
    pub fn new(tenant: &str, project: &str) -> Result<Self, HostError> {
        Ok(Self {
            tenant: label(tenant)?,
            project: label(project)?,
        })
    }

    fn hash(&self, hash: &mut Sha256) -> Result<(), HostError> {
        feed(hash, self.tenant.as_bytes())?;
        feed(hash, self.project.as_bytes())
    }
}

/// Exact audience for one host authorization boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Audience {
    pub(crate) project: Project,
    principal: String,
    recipient: String,
    purpose: String,
}

impl Audience {
    /// Bind an already authenticated recipient, principal and purpose to a project.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for empty or malformed keys.
    pub fn new(
        project: Project,
        principal: &str,
        recipient: &str,
        purpose: &str,
    ) -> Result<Self, HostError> {
        Ok(Self {
            project,
            principal: label(principal)?,
            recipient: label(recipient)?,
            purpose: label(purpose)?,
        })
    }

    pub(crate) fn hash(&self, hash: &mut Sha256) -> Result<(), HostError> {
        self.project.hash(hash)?;
        feed(hash, self.principal.as_bytes())?;
        feed(hash, self.recipient.as_bytes())?;
        feed(hash, self.purpose.as_bytes())
    }
}

/// A plain, confined file key in an opened manifest.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct InputKey(RelativePath);

impl InputKey {
    /// Validate a lexical source key before any reads. Root, secret-shaped and Git metadata keys are refused.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for a malformed or inadmissible key.
    pub fn parse(path: &str) -> Result<Self, HostError> {
        let key = RelativePath::parse(path).map_err(|_| HostError::Invalid)?;
        if key.is_root() || has_git_segment(path) || path.split('/').any(is_secret_shaped_name) {
            return Err(HostError::Invalid);
        }
        Ok(Self(key))
    }

    /// The lexical key from the authenticated manifest.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// A typed identity of the complete manifest within a tenant and project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevisionId(String);

impl RevisionId {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Trusted manifest membership metadata for one file.
#[derive(Clone, Debug)]
pub struct ManifestEntry {
    /// Confined immutable source path.
    pub path: InputKey,
    /// Algorithm-tagged dctx object key supplied by the manifest producer.
    pub object: String,
}

/// An ordered, exact manifest supplied through an authenticated host channel.
#[derive(Clone)]
pub struct Manifest {
    pub(crate) project: Project,
    pub(crate) revision: RevisionId,
    pub(crate) label: String,
    pub(crate) entries: BTreeMap<InputKey, String>,
}

impl Manifest {
    /// Compile authenticated membership metadata into an exact revision identity.
    ///
    /// # Errors
    /// Returns [`HostError::Invalid`] for malformed IDs, duplicate paths or invalid keys,
    /// or [`HostError::Limit`] above the package's structural ceilings.
    pub fn new(
        project: Project,
        revision_label: &str,
        entries: Vec<ManifestEntry>,
    ) -> Result<Self, HostError> {
        if entries.len() > MAX_ENTRIES {
            return Err(HostError::Limit);
        }
        let label = label(revision_label)?;
        let mut paths = BTreeMap::new();
        for entry in entries {
            if !valid_object(&entry.object) || paths.insert(entry.path, entry.object).is_some() {
                return Err(HostError::Invalid);
            }
        }
        let mut hash = manifest_hasher(&project, &label)?;
        for (path, object) in &paths {
            hash_manifest_entry(&mut hash, path, object)?;
        }
        Ok(Self {
            project,
            revision: RevisionId(hex(hash)),
            label,
            entries: paths,
        })
    }

    /// Identity that the upstream grant and task must each bind.
    #[must_use]
    pub fn revision(&self) -> &RevisionId {
        &self.revision
    }
}

#[derive(Clone)]
pub(crate) struct Object {
    pub(crate) value: Arc<[u8]>,
    pub(crate) key: String,
}

/// A complete immutable byte vector checked against authenticated membership.
pub struct SealedRevision {
    pub(crate) manifest: Manifest,
    pub(crate) objects: BTreeMap<InputKey, Object>,
    pub(crate) bytes: u64,
}

impl SealedRevision {
    /// Open byte objects strictly against the exact manifest. No file system or network access occurs.
    ///
    /// # Errors
    /// Returns [`HostError::ObjectMismatch`] for missing, foreign, duplicated or mismatched objects,
    /// or [`HostError::Limit`] for oversized manifests or files.
    pub fn open(manifest: Manifest, objects: Vec<(InputKey, Vec<u8>)>) -> Result<Self, HostError> {
        if objects.len() != manifest.entries.len() {
            return Err(HostError::ObjectMismatch);
        }
        let mut total = 0u64;
        let mut opened = BTreeMap::new();
        for (path, value) in objects {
            let length = value.len() as u64;
            total = total.checked_add(length).ok_or(HostError::Limit)?;
            if length > FILE_LIMIT || total > MAX_SNAPSHOT_BYTES {
                return Err(HostError::Limit);
            }
            let expected = manifest
                .entries
                .get(&path)
                .ok_or(HostError::ObjectMismatch)?;
            let key = dctx::object_key(&value).map_err(|_| HostError::Limit)?;
            if expected != &key
                || opened
                    .insert(
                        path,
                        Object {
                            value: value.into(),
                            key,
                        },
                    )
                    .is_some()
            {
                return Err(HostError::ObjectMismatch);
            }
        }
        Ok(Self {
            manifest,
            objects: opened,
            bytes: total,
        })
    }

    pub(crate) fn seal_for(
        &self,
        audience: &Audience,
        allowed: &BTreeSet<InputKey>,
    ) -> Result<String, HostError> {
        let mut hash = Sha256::new();
        feed(&mut hash, b"dctx.evidence.host.projection.v1")?;
        audience.hash(&mut hash)?;
        feed(&mut hash, self.manifest.label.as_bytes())?;
        // Invisible entries cannot change the visible projection fingerprint.
        for path in allowed {
            let object = self.objects.get(path).ok_or(HostError::Unavailable)?;
            feed(&mut hash, path.as_str().as_bytes())?;
            feed(&mut hash, object.key.as_bytes())?;
        }
        Ok(hex(hash))
    }
}

pub(crate) fn manifest_hasher(project: &Project, label: &str) -> Result<Sha256, HostError> {
    let mut hash = Sha256::new();
    feed(&mut hash, b"dctx.evidence.host.manifest.v1")?;
    project.hash(&mut hash)?;
    feed(&mut hash, label.as_bytes())?;
    Ok(hash)
}

pub(crate) fn hash_manifest_entry(
    hash: &mut Sha256,
    path: &InputKey,
    object: &str,
) -> Result<(), HostError> {
    feed(hash, path.as_str().as_bytes())?;
    feed(hash, object.as_bytes())
}

pub(crate) fn label(value: &str) -> Result<String, HostError> {
    if !(1..=MAX_LABEL).contains(&value.len())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(HostError::Invalid);
    }
    Ok(value.to_owned())
}

pub(crate) fn valid_object(object: &str) -> bool {
    if object.len() > 96 {
        return false;
    }
    let Some(value) = object.strip_prefix("dctx:object:v1:sha256:") else {
        return false;
    };
    let Some((digest, length)) = value.split_once(':') else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && length
            .parse::<u64>()
            .is_ok_and(|bytes| bytes <= FILE_LIMIT && bytes.to_string() == length)
}

pub(crate) fn feed(hash: &mut Sha256, bytes: &[u8]) -> Result<(), HostError> {
    hash.update(&(bytes.len() as u64).to_le_bytes())
        .map_err(|_| HostError::Limit)?;
    hash.update(bytes).map_err(|_| HostError::Limit)
}

pub(crate) fn hex(hash: Sha256) -> String {
    hash.finalize()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
