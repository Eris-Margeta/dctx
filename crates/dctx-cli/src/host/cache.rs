// SPDX-License-Identifier: Apache-2.0
//! Cache root discovery, the persisted facade ledger and the piggy-back auto-clean slice.
//! The session entry points that use these helpers stay in the host module.

use super::*;

use super::policy::store_policy;

/// Ledger file the facade persists inside the cache root.
const LEDGER_FILE: &str = "ledger.v1";

/// Separate maintenance identity; never used for a source generation.
const MAINTENANCE_ROOT_ID: u64 = 1;

/// Stable, domain-separated identity of the canonical place, including non-Unicode paths.
/// The full source key is still checked before reuse; a truncated digest cannot authorize
/// another place's generation. All identities share the same ledger and aggregate cap.
pub(super) fn place_root_id(canonical: &Path) -> Result<u64, String> {
    let mut hash = dctx_hash::Sha256::new();
    hash.update(b"dctx-cli-place-root-v1\0")
        .and_then(|()| hash.update(canonical.as_os_str().as_encoded_bytes()))
        .map_err(|error| error.to_string())?;
    let digest = hash.finalize();
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&digest.as_bytes()[..8]);
    // Reserve zero and the maintenance identity.
    Ok(u64::from_le_bytes(bytes).max(2))
}

/// Set when this process ran piggy-back auto-clean before the map query.
pub(super) static MAP_AUTO_CLEAN: AtomicBool = AtomicBool::new(false);

/// Which session-ledger operation the cache command mirrors.
pub enum SessionCacheCall {
    /// Read the ephemeral session ledger.
    Status,
    /// Collect unreachable session generations. `apply` deletes them.
    Gc {
        /// False reports and deletes nothing.
        apply: bool,
    },
    /// Confirmed session purge. The managed root purge is a separate adapter call.
    Purge {
        /// False reports and deletes nothing.
        apply: bool,
    },
}

/// Runs one cache operation on a fresh ephemeral session so the CLI calls the facade.
/// # Errors
/// Returns cache-session setup or collection/purge failures.
#[allow(
    clippy::needless_pass_by_value,
    reason = "The public cache dispatcher consumes one command value; preserve its existing ownership contract."
)]
pub fn session_cache(call: SessionCacheCall) -> Result<CacheReport, String> {
    let mut session = build(
        MemorySource::new(),
        "cache",
        "status",
        RuleSources::default(),
    )?;
    match call {
        SessionCacheCall::Status => Ok(session.cache_status()),
        SessionCacheCall::Gc { apply } => session
            .cache_gc(GcRequest { apply })
            .map_err(|error| error.to_string()),
        SessionCacheCall::Purge { apply } => session
            .cache_purge(PurgeRequest {
                confirm: true,
                apply,
                scope: PurgeScope::All,
            })
            .map_err(|error| error.to_string()),
    }
}

/// Engine-major/minor namespace beneath [`cache_base_dir`]. Old unscoped data is ignored.
/// # Errors
/// Returns an invalid explicit cache root or failure to determine a supported system cache path.
pub fn cache_root_dir() -> Result<PathBuf, String> {
    Ok(cache_base_dir()?.join(engine_cache_namespace()))
}

/// The cache parent selected by `DCTX_CACHE_DIR` or the platform default, without creating it.
/// # Errors
/// Returns an invalid cache parent or a missing platform environment variable.
pub fn cache_base_dir() -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var_os("DCTX_CACHE_DIR") {
        if !raw.is_empty() {
            let path = PathBuf::from(raw);
            return validate_cache_base(path);
        }
    }
    validate_cache_base(platform_cache_dir()?)
}

fn validate_cache_base(path: PathBuf) -> Result<PathBuf, String> {
    absolute_root(&path)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("cache parent is not a directory or is a symlink".into());
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("cache parent metadata: {error}"));
        }
        _ => {}
    }
    Ok(path)
}

/// The compatible engine version whose indexes this binary owns. Patch releases share it.
#[must_use]
pub fn engine_cache_namespace() -> &'static str {
    concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR")
    )
}

/// True when this argv and `DCTX_AUTO_CLEAN` allow a piggy-back slice.
#[allow(
    clippy::must_use_candidate,
    reason = "Preserve the existing public API's caller lint behavior; adding must_use would change that contract."
)]
pub fn auto_clean_allowed(args: &[String]) -> bool {
    auto_clean_enabled(args, std::env::var("DCTX_AUTO_CLEAN").ok().as_deref())
}

/// Pure form of [`auto_clean_allowed`]. `env_value` of `"0"` disables the slice.
/// Option values and words after `--` are opaque, even when equal to the flag.
#[allow(
    clippy::must_use_candidate,
    reason = "Preserve the existing public API's caller lint behavior; adding must_use would change that contract."
)]
pub fn auto_clean_enabled(args: &[String], env_value: Option<&str>) -> bool {
    if auto_flags(args).any(|is_flag| is_flag) {
        return false;
    }
    env_value != Some("0")
}

/// Drops `--no-auto-clean` so command parsers keep their existing flag sets.
/// Preserves opaque option values and everything after `--`. Repeated calls are
/// idempotent; the same option boundaries are used by [`auto_clean_enabled`].
#[allow(
    clippy::must_use_candidate,
    reason = "Preserve the existing public API's caller lint behavior; adding must_use would change that contract."
)]
pub fn without_auto_flag(args: Vec<String>) -> Vec<String> {
    let flags: Vec<_> = auto_flags(&args).collect();
    args.into_iter()
        .zip(flags)
        .filter_map(|(arg, is_flag)| (!is_flag).then_some(arg))
        .collect()
}

fn auto_flags(args: &[String]) -> impl Iterator<Item = bool> + '_ {
    let mut literal = false;
    let mut value = false;
    args.iter().map(move |arg| {
        if literal || std::mem::take(&mut value) {
            return false;
        }
        if arg == "--" {
            literal = true;
            return false;
        }
        value = super::roots::takes_value(arg)
            || matches!(
                arg.as_str(),
                "--also"
                    | "--root"
                    | "--ttl-days"
                    | "--url"
                    | "--file"
                    | "--id"
                    | "--project"
                    | "--version"
                    | "--publisher-key"
                    | "--artifact-digest"
            );
        arg == "--no-auto-clean"
    })
}

/// Creates the cache root when it is missing. A symlink root is refused.
/// # Errors
/// Refuses relative/unsafe/non-directory roots or directory creation/metadata failures.
pub fn ensure_cache_dir(root: &Path) -> Result<(), String> {
    absolute_root(root)?;
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            Err("cache root is not a directory".to_string())
        }
        Ok(_) => FsLedgerStore::open(root)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            create_private_dir(root)?;
            FsLedgerStore::open(root)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        Err(_) => Err("cache root metadata failed".to_string()),
    }
}

/// Open the opt-in evidence store only outside the selected source.
/// # Errors
/// Fail closed on overlapping paths, policy errors and storage failures.
pub fn evidence_store(
    place: &Path,
    requested: Option<u64>,
) -> Result<dctx::evidence::ManagedFacts, dctx::evidence::Reason> {
    use dctx::evidence::{ManagedFacts, Reason};
    let place = place.canonicalize().map_err(|_| Reason::Unavailable)?;
    let root = cache_root_dir().map_err(|_| Reason::Unavailable)?;
    let ancestor = root
        .ancestors()
        .find(|p| p.symlink_metadata().is_ok())
        .ok_or(Reason::Unavailable)?;
    let resolved = ancestor
        .canonicalize()
        .map_err(|_| Reason::Unavailable)?
        .join(
            root.strip_prefix(ancestor)
                .map_err(|_| Reason::Unavailable)?,
        );
    if resolved.starts_with(&place) || place.starts_with(&resolved) || !place.is_dir() {
        return Err(Reason::Unavailable);
    }
    ensure_cache_dir(&root).map_err(|_| Reason::Unavailable)?;
    if root.canonicalize().map_err(|_| Reason::Unavailable)? != resolved {
        return Err(Reason::Unavailable);
    }
    let policy = load_policy(&root).map_err(|_| Reason::Corrupt)?;
    let cap = requested
        .unwrap_or(HARD_CAP_BYTES)
        .min(policy.auto.system_cap_bytes)
        .min(HARD_CAP_BYTES);
    ManagedFacts::open(
        &root,
        place_root_id(&place).map_err(|_| Reason::Unavailable)?,
        place.as_os_str().as_encoded_bytes(),
        cap,
    )
    .map(|facts| facts.with_overlay_ttl_ms(policy.auto.overlay_ttl_ms))
}

/// Loads the facade ledger. A missing file is an empty product ledger. Corruption is returned.
/// # Errors
/// Returns cache-root, lock, ledger I/O, or invalid/corrupt ledger failures.
pub fn load_ledger(root: &Path) -> Result<Lifecycle, String> {
    let store = FsLedgerStore::open(root).map_err(|error| error.to_string())?;
    read_opened(&store)
}

/// Atomically replaces an absent facade ledger.
/// A fresh store has not observed a committed revision, so an existing `ledger.v1` is `stale ledger`.
/// A load-modify-store cycle must reuse the store that observed the revision,
/// so stale writes can be refused.
/// # Errors
/// Returns cache-root, lock, ledger encoding, or durable persistence failures.
pub fn store_ledger(root: &Path, life: &Lifecycle) -> Result<(), String> {
    debug_assert_eq!(LEDGER_FILE, dctx_adapter_cache::adapters::LEDGER_FILE);
    FsLedgerStore::open(root)
        .and_then(|store| store.store(life))
        .map_err(|error| error.to_string())
}

/// Loads, runs `body`, and stores through one [`FsLedgerStore`] while that store holds the cache lock.
/// `body` returns `(value, commit)`. A false `commit` leaves the committed file unchanged.
/// The store observes the revision on load. A different store that missed that observation still gets `stale ledger`.
pub(crate) fn with_ledger<T>(
    root: &Path,
    body: impl FnOnce(&mut Lifecycle) -> Result<(T, bool), String>,
) -> Result<T, String> {
    let store = FsLedgerStore::open(root).map_err(|error| error.to_string())?;
    store
        .update(Quota::product_default(), body)
        .map_err(|error| error.to_string())
}

fn read_opened(store: &FsLedgerStore) -> Result<Lifecycle, String> {
    let loaded = store
        .load(Quota::product_default())
        .map_err(|error| error.to_string())?;
    match loaded.fault {
        Some(error) => Err(error.to_string()),
        None => Ok(loaded.lifecycle),
    }
}

/// One bounded facade auto-clean. Failures are ignored so the command still runs.
pub fn piggyback_auto_clean() {
    MAP_AUTO_CLEAN.store(true, Ordering::Relaxed);
    let Ok(root) = cache_root_dir() else {
        return;
    };
    let _ = piggyback_at(&root, true);
}

/// Runs auto-clean at `root` when `allow` and the persisted policy are both on.
/// Returns bytes reclaimed by this open. Zero when the slice is disabled or not due.
/// # Errors
/// Returns cache-root, policy, ledger, auto-clean/session, or policy persistence failures.
pub fn piggyback_at(root: &Path, allow: bool) -> Result<u64, String> {
    if !allow {
        return Ok(0);
    }
    ensure_cache_dir(root)?;
    let mut policy = load_policy(root)?;
    if !policy.auto.enabled {
        return Ok(0);
    }
    let before = load_ledger(root)?.last_auto_clean().map(|stamp| stamp.0);
    let session = open_cache_session(root, policy.auto)?;
    let view = session
        .cache_ledger()
        .ok_or_else(|| "cache ledger is absent".to_string())?;
    if view.last_auto_clean_ms != before {
        policy.last_reclaimed_bytes = view.reclaimed_bytes;
        store_policy(root, &policy)?;
    }
    if view.reclaimed_bytes > 0 {
        eprintln!("cache auto-clean reclaimed {} bytes", view.reclaimed_bytes);
    }
    Ok(view.reclaimed_bytes)
}

fn open_cache_session(root: &Path, policy: AutoCleanConfig) -> Result<Session, String> {
    Session::builder(MemorySource::new())
        .clock(FixedClock(Timestamp(unix_millis())))
        .cancellation(Arc::new(CancelFlag::new()))
        .selection(SelectionPolicy::from_texts(&RuleTexts::default()))
        .ceiling(HostCeiling::base())
        .grants(HostGrants::PermitAll)
        .storage(StoragePolicy::Ephemeral {
            max_bytes: HARD_CAP_BYTES,
        })
        .place("cache")
        .view("auto")
        .cache_root(root, MAINTENANCE_ROOT_ID)
        .auto_clean(policy)
        .build()
        .map_err(facade_error)
}

fn platform_cache_dir() -> Result<PathBuf, String> {
    platform_cache_dir_from_env(std::env::consts::OS, |key| std::env::var_os(key))
}

fn platform_cache_dir_from_env(
    os: &str,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    if os == "windows" {
        let base = env("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "LOCALAPPDATA is not set or is empty".to_string())?;
        return Ok(PathBuf::from(base).join("dctx").join("Cache").join("v2"));
    }
    if os == "macos" {
        let home = env("HOME").ok_or_else(|| "HOME is not set".to_string())?;
        return Ok(PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join("dctx")
            .join("v2"));
    }
    if let Some(xdg) = env("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return Ok(PathBuf::from(xdg).join("dctx").join("v2"));
        }
    }
    let home = env("HOME").ok_or_else(|| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join(".cache").join("dctx").join("v2"))
}

fn absolute_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err("cache root must be absolute".to_string());
    }
    if root
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("cache root must not contain ..".to_string());
    }
    Ok(())
}

fn create_private_dir(root: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        builder.mode(0o700);
        builder
            .create(root)
            .map_err(|_| "failed to create the cache root".to_string())
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(root).map_err(|_| "failed to create the cache root".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, ffi::OsString};

    #[cfg(unix)]
    #[test]
    fn place_ids_preserve_non_unicode_path_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let a = PathBuf::from(OsString::from_vec(b"/project/\xff".to_vec()));
        let b = PathBuf::from(OsString::from_vec(b"/project/\xfe".to_vec()));
        assert_eq!(a.to_string_lossy(), b.to_string_lossy());
        let id = place_root_id(&a).expect("id");
        assert_eq!(place_root_id(&a).expect("stable id"), id);
        assert_ne!(place_root_id(&b).expect("distinct id"), id);
        assert_ne!(id, MAINTENANCE_ROOT_ID);
    }

    #[test]
    fn namespace_and_parent_validation_preserve_unscoped_data() {
        let parent = tempfile::tempdir().expect("cache parent");
        fs::write(parent.path().join("ledger.v1"), b"legacy").expect("legacy");
        assert_eq!(
            validate_cache_base(parent.path().to_path_buf()).expect("parent"),
            parent.path()
        );
        assert_eq!(
            engine_cache_namespace(),
            concat!(
                env!("CARGO_PKG_VERSION_MAJOR"),
                ".",
                env!("CARGO_PKG_VERSION_MINOR")
            )
        );
        assert!(!parent.path().join(engine_cache_namespace()).exists());
        assert_eq!(
            fs::read(parent.path().join("ledger.v1")).expect("unchanged"),
            b"legacy"
        );
        assert!(validate_cache_base(parent.path().join("ledger.v1")).is_err());
        assert!(validate_cache_base(PathBuf::from("relative")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_parent_cannot_redirect_versioned_cache_writes() {
        let parent = tempfile::tempdir().expect("parent");
        let link = parent.path().join("link");
        std::os::unix::fs::symlink(parent.path(), &link).expect("link");
        assert!(validate_cache_base(link).is_err());
    }

    #[test]
    fn windows_cache_uses_localappdata_and_refuses_missing_or_empty_values() {
        let mut env = BTreeMap::from([
            ("APPDATA", OsString::from("config")),
            ("XDG_CACHE_HOME", OsString::from("cache")),
            ("HOME", OsString::from("home")),
        ]);
        let resolve = |env: &BTreeMap<_, _>| {
            platform_cache_dir_from_env("windows", |key| env.get(key).cloned())
        };
        assert_eq!(
            resolve(&env),
            Err("LOCALAPPDATA is not set or is empty".to_string())
        );
        env.insert("LOCALAPPDATA", OsString::new());
        assert_eq!(
            resolve(&env),
            Err("LOCALAPPDATA is not set or is empty".to_string())
        );
        env.insert("LOCALAPPDATA", OsString::from("local-app-data"));
        assert_eq!(
            resolve(&env),
            Ok(PathBuf::from("local-app-data")
                .join("dctx")
                .join("Cache")
                .join("v2"))
        );
    }
}
