// SPDX-License-Identifier: Apache-2.0
//! Facade session for pack, map, template and the persisted cache ledger.
//! Implements ARCHITECTURE-PROPOSAL §2 and §4: the CLI injects the clock, policy and cache root.
//! Depends on the `dctx` facade, `dctx-core` selection and `dctx-adapter-cache`.
//! Pack, map, template, plugin and the TUI call [`piggyback_auto_clean`].
//! A cache edit holds one ledger store across the load and the store.
//! Project ignore and omit texts are loaded here; `DCTX_INDEX_IGNORED=1` skips ignore texts.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dctx::memory::{CancelFlag, FixedClock, MemorySource};
use dctx::{
    AutoCleanConfig, CacheReport, DctxError, FileHandlingDecision, FsSource, GcRequest,
    HostCeiling, HostGrants, PurgeRequest, PurgeScope, RuleSources, RuleTexts, SelectionPolicy,
    Session, Source, StoragePolicy, Timestamp,
};
use dctx_adapter_cache::adapters::FsLedgerStore;
use dctx_adapter_cache::ports::LedgerStore;
use dctx_adapter_cache::{Lifecycle, Quota, HARD_CAP_BYTES};
use dctx_core::settings::APP_NAME;
use dctx_core::ItemContext;

mod cache;
mod evidence_source;
pub use evidence_source::EvidenceDirectory;
mod inventory;
mod outside;
mod policy;
mod roots;
mod rules;
pub use outside::{indexed_name, outside_notice, Imports};
pub(crate) use roots::union_source;
pub use roots::{also_arguments, open_mapped_roots, open_notice_query};

pub use cache::*;

pub use policy::*;

pub(crate) use cache::with_ledger;

/// Resolve one explicit local path to the same numeric namespace as map and evidence.
/// The caller still has to check registration in the active ledger.
pub(crate) fn registered_place_candidate(path: &Path) -> Option<u64> {
    let canonical = path.canonicalize().ok()?;
    if !canonical.is_dir() {
        return None;
    }
    place_root_id(&canonical).ok()
}

pub(crate) use rules::project_rules;

use cache::{place_root_id, MAP_AUTO_CLEAN};

#[cfg(all(test, unix))]
use rules::local_ignore_text;
#[cfg(test)]
use rules::{append_nested, append_text, rewrite_nested_line};

/// Ephemeral session with no source files. Template compile uses it.
/// # Errors
/// Returns session builder or storage/cache setup failures.
pub fn open_memory() -> Result<Session, String> {
    build(
        MemorySource::new(),
        "memory",
        "default",
        RuleSources::default(),
    )
}

/// Opens `path` as a facade source with the product cache ceiling.
/// # Errors
/// Returns source-root, project-rule, session builder, or storage/cache setup failures.
pub fn open_dir(path: &Path) -> Result<Session, String> {
    let (source, place, _) = open_source(path)?;
    let (source, rules) = rules::project_rules_inventory(path, source, None)?;
    build(source, &place, "default", rules)
}

/// Opens `path` for a map query and returns the canonical source key.
///
/// An absolute cache root is attached when one can be created. A relative `DCTX_CACHE_DIR`,
/// or a cache that will not open, falls back to an ephemeral session. Nothing is written
/// inside the scanned project.
/// # Errors
/// Returns source-root, project-rule, managed-cache, or session setup failures.
pub fn open_mapped(path: &Path) -> Result<(Session, String), String> {
    open_mapped_at(path, cache_root_dir().ok().as_deref())
}

/// Same map session with an explicit cache root, including isolated test caches.
/// # Errors
/// Returns source-root, project-rule, managed-cache, or session setup failures.
pub fn open_mapped_at(path: &Path, root: Option<&Path>) -> Result<(Session, String), String> {
    let (source, place, canonical) = open_source(path)?;
    let key = canonical.to_string_lossy().into_owned();
    let (source, rules) = rules::project_rules_inventory(path, source, None)?;
    let Some(root) = root else {
        return Ok((build(source, &place, "default", rules)?, key));
    };
    if ensure_cache_dir(root).is_err() {
        return Ok((build(source, &place, "default", rules)?, key));
    }
    let root_id = place_root_id(&canonical)?;
    if let Ok(session) = build_cached(source, &place, root, root_id, rules.clone(), false) {
        Ok((session, key))
    } else {
        let (source, place, canonical) = open_source(path)?;
        Ok((
            build(source, &place, "default", rules)?,
            canonical.to_string_lossy().into_owned(),
        ))
    }
}

/// Opens a map request with only the rule files that can affect its explicit scope.
/// Scoped requests use an ephemeral session and do not open the persisted cache ledger.
/// # Errors
/// Returns source-root, applicable rule-file or session setup failures.
pub fn open_mapped_query(path: &Path, scope: Option<&str>) -> Result<(Session, String), String> {
    let Some(scope) = scope else {
        return open_mapped(path);
    };
    let (source, place, canonical) = open_source(path)?;
    let (source, rules) = rules::project_rules_inventory(path, source, Some(scope))?;
    Ok((
        build(source, &place, "default", rules)?,
        canonical.to_string_lossy().into_owned(),
    ))
}

/// True when map should print whether the generation was reused. Set `DCTX_REUSE_REPORT=1`.
#[allow(
    clippy::must_use_candidate,
    reason = "Preserve the existing public API's caller lint behavior; adding must_use would change that contract."
)]
pub fn reuse_report_enabled() -> bool {
    std::env::var("DCTX_REUSE_REPORT").ok().as_deref() == Some("1")
}

/// Reads an included file through the engine source for CLI preflight checks.
/// Returns raw bytes, including non-UTF-8 content. `None` means selection rules
/// denied the file; it does not mean an empty file. Paths are place-relative and
/// cannot escape the source root. The inclusive content limit is 8 MiB.
/// No bytes are returned for a path excluded by its own or an ancestor's policy.
/// # Errors
/// Returns invalid paths, source/rule failures, or a read above the 8 MiB source ceiling.
pub fn read_included_file(place: &Path, relative: &str) -> Result<Option<Vec<u8>>, String> {
    read_included_file_bounded(place, relative, 8 * 1024 * 1024)
}

/// Read a selected file within the caller's remaining source budget.
/// # Errors
/// Refuses invalid paths, broken policy inputs and reads over the ceiling.
fn read_included_file_bounded(
    place: &Path,
    relative: &str,
    cap: u64,
) -> Result<Option<Vec<u8>>, String> {
    use dctx_core::ids::RelativePath;
    let path = RelativePath::parse(relative).map_err(|error| error.to_string())?;
    if dctx_core::filter::has_git_segment(relative)
        || dctx_core::filter::is_secret_shaped_name(path.name())
    {
        return Ok(None);
    }
    let source = FsSource::open(place).map_err(|error| error.to_string())?;
    // Only rule files that can affect this path: its ancestors' and its own. Loading the whole
    // project's nested rules here walked every directory on each targeted read.
    let policy = rules::project_rules_scoped(place, Some(path.as_str()))?.policy();
    read_selected(&source, &path, &policy, cap)
}

fn read_selected(
    source: &FsSource,
    path: &dctx_core::ids::RelativePath,
    policy: &SelectionPolicy,
    cap: u64,
) -> Result<Option<Vec<u8>>, String> {
    use dctx_core::{facts::ReadGrant, ids::RelativePath};
    let mut cursor = RelativePath::root();
    for name in path.as_str().split('/') {
        let child = cursor.child(name).map_err(|error| error.to_string())?;
        let decision = policy.decide(&ItemContext {
            relative_path: child.as_str(),
            name,
            is_directory: child != *path,
            debug_mode: false,
        });
        if decision != FileHandlingDecision::Include {
            return Ok(None);
        }
        cursor = child;
    }
    let Some(grant) = ReadGrant::authorize(path, FileHandlingDecision::Include, true) else {
        return Ok(None);
    };
    source
        .read(&grant, cap)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn open_source(path: &Path) -> Result<(FsSource, String, PathBuf), String> {
    if path.as_os_str().is_empty() {
        return Err("source path is empty".to_string());
    }
    let source = FsSource::open(path).map_err(|error| error.to_string())?;
    let canonical = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
    let place = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("place")
        .to_string();
    Ok((source, place, canonical))
}

/// An explicitly selected file trusts its containing directory, but not its leaf.
/// Resolve that directory once before using the strict, bounded filesystem reader.
/// `cap` is inclusive and counts bytes, not characters. A zero cap accepts only
/// an empty regular file. The result is not decoded or normalized as text.
/// # Errors
/// Refuses missing directories, symlink/non-regular leaves, changed or oversized files,
/// and filesystem I/O failures.
pub fn read_explicit_file(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a file path"))?;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let directory = fs::canonicalize(parent)?;
    dctx_adapter_fs::StdFs.read_file_limited(&directory.join(name), cap)
}

fn facade_error(error: DctxError) -> String {
    match error {
        DctxError::CorruptIndex { reason } => format!("corrupt ledger: {reason}"),
        other => other.to_string(),
    }
}

fn build_cached(
    source: impl Source + Send + 'static,
    place: &str,
    root: &Path,
    root_id: u64,
    rules: RuleSources,
    defer_touch: bool,
) -> Result<Session, String> {
    let mut policy =
        load_policy(root).map_or_else(|_| AutoCleanConfig::default(), |item| item.auto);
    let env_off = std::env::var("DCTX_AUTO_CLEAN").ok().as_deref() == Some("0");
    if !MAP_AUTO_CLEAN.load(Ordering::Relaxed) || env_off {
        policy.enabled = false;
    }
    let selection = rules.policy();
    let builder = Session::builder(source)
        .clock(FixedClock(Timestamp(unix_millis())))
        .cancellation(Arc::new(CancelFlag::new()))
        .selection(selection)
        .rule_sources(rules)
        .ceiling(HostCeiling::base())
        .grants(HostGrants::PermitAll)
        .storage(StoragePolicy::Ephemeral {
            max_bytes: HARD_CAP_BYTES,
        })
        .place(place)
        .view("default")
        .cache_root(root, root_id)
        .auto_clean(policy);
    let builder = if defer_touch {
        builder.defer_cache_touch_until_snapshot()
    } else {
        builder
    };
    builder.build().map_err(facade_error)
}

fn build(
    source: impl Source + Send + 'static,
    place: &str,
    view: &str,
    rules: RuleSources,
) -> Result<Session, String> {
    let selection = rules.policy();
    Session::builder(source)
        .clock(FixedClock(Timestamp(unix_millis())))
        .cancellation(Arc::new(CancelFlag::new()))
        .selection(selection)
        .rule_sources(rules)
        .ceiling(HostCeiling::base())
        .grants(HostGrants::PermitAll)
        .storage(StoragePolicy::Ephemeral {
            max_bytes: HARD_CAP_BYTES,
        })
        .place(place)
        .view(view)
        .build()
        .map_err(|error| error.to_string())
}

/// Unix milliseconds for the injected clock. The facade does not read the clock itself.
#[allow(
    clippy::must_use_candidate,
    reason = "Preserve the existing public API's caller lint behavior; adding must_use would change that contract."
)]
pub fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests;
