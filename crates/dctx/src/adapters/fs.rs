// SPDX-License-Identifier: Apache-2.0
//! Filesystem source rooted at a caller-supplied directory.
//! Implements contracts/API-PORTS-v1.md `Source`: confined paths, metadata before content.
//! Depends on [`crate::ports::Source`] and the standard library. The session does not open a path itself.
//! Symlinks are not followed. A symlink read is [`dctx_core::DctxError::PolicyDenied`].
//! Unix operations resolve one component at a time relative to an open directory handle,
//! with kernel no-follow guards.

use std::path::Path;

#[cfg(test)]
use dctx_core::datatypes::NodeType;
use dctx_core::error::DctxError as CoreError;
#[cfg(test)]
use dctx_core::facts::EntryStamp;
#[cfg(test)]
use dctx_ports::Source;

use crate::domain::DctxError;

mod unix;

/// A read-only directory source. Link and race defenses depend on the platform (see `docs/SECURITY-MODEL.md`).
#[derive(Debug, Clone)]
pub struct FsSource {
    directory: std::sync::Arc<std::fs::File>,
}

impl FsSource {
    /// Canonicalizes `path` and requires a directory. An empty path is [`DctxError::InvalidRequest`].
    /// # Errors
    /// Refuses an empty/non-directory source root or canonicalization/metadata I/O failures.
    pub fn open(path: &Path) -> Result<Self, DctxError> {
        if path.as_os_str().is_empty() {
            return Err(DctxError::invalid("source path is empty"));
        }
        let root =
            std::fs::canonicalize(path).map_err(|error| DctxError::from_core(map_io(error)))?;
        let meta = std::fs::metadata(&root).map_err(|error| DctxError::from_core(map_io(error)))?;
        if !meta.is_dir() {
            return Err(DctxError::invalid("source root must be a directory"));
        }
        let directory = unix::open_root(&root).map_err(DctxError::from_core)?;
        Ok(Self {
            directory: std::sync::Arc::new(directory),
        })
    }

    /// Check that the selected root still names this opened directory.
    /// Unix compares the live directory descriptor with the named object.
    #[must_use]
    pub fn matches_root(&self, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (self.directory.metadata(), std::fs::metadata(path)) {
            (Ok(opened), Ok(current)) => {
                opened.dev() == current.dev() && opened.ino() == current.ino()
            }
            _ => false,
        }
    }
}

/// A stamp is trusted only when the file's mtime is at least this far behind the clock of the stat (git's racy-entry rule).
const RACY_WINDOW_NS: u128 = 2_000_000_000;

fn now_ns() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}

/// The stat identity of a regular file whose mtime is settled: at least [`RACY_WINDOW_NS`] before `now_ns`.
/// `None` for anything else (a symlink, a recent or future mtime, no inode on this platform), and the caller hashes.
#[cfg(test)]
fn settled_stamp(meta: &std::fs::Metadata, now_ns: u128, inode: Option<u64>) -> Option<EntryStamp> {
    if !meta.file_type().is_file() {
        return None;
    }
    let modified_ns = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    if modified_ns == 0 || modified_ns.saturating_add(RACY_WINDOW_NS) > now_ns {
        return None;
    }
    Some(EntryStamp {
        size: meta.len(),
        modified_ns,
        inode: inode?,
    })
}

fn map_io(error: std::io::Error) -> CoreError {
    if error.kind() == std::io::ErrorKind::NotFound {
        CoreError::SourceUnavailable
    } else {
        CoreError::io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dctx_core::FileHandlingDecision;
    use dctx_core::facts::ReadGrant;
    use dctx_core::ids::RelativePath;
    use std::fs;

    #[test]
    fn settled_stamp_requires_identity_and_the_full_racy_window() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("stamp");
        fs::write(&path, b"abc").expect("write");
        let meta = fs::symlink_metadata(&path).expect("metadata");
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let settled_at = mtime + RACY_WINDOW_NS;
        assert_eq!(settled_stamp(&meta, settled_at - 1, Some(42)), None);
        assert_eq!(settled_stamp(&meta, mtime - 1, Some(42)), None);
        assert_eq!(settled_stamp(&meta, settled_at, None), None);
        assert_eq!(
            settled_stamp(&meta, settled_at, Some(42)),
            Some(EntryStamp {
                size: 3,
                modified_ns: mtime,
                inode: 42
            })
        );
        let directory = fs::metadata(dir.path()).expect("directory");
        assert_eq!(settled_stamp(&directory, u128::MAX, Some(42)), None);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        assert_eq!(
            settled_stamp(&fs::metadata(&path).unwrap(), settled_at, Some(42)),
            None
        );
    }

    #[test]
    fn stat_stamps_only_a_settled_regular_file() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("a.txt");
        fs::write(&path, b"abc").expect("write");
        let source = FsSource::open(dir.path()).expect("open");
        let rel = RelativePath::parse("a.txt").expect("path");
        let (meta, fresh) = source.stat(&rel).expect("stat");
        assert_eq!(meta.size, 3);
        assert_eq!(
            fresh, None,
            "a file written just now is inside the racy window"
        );
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_modified(old)
            .expect("age");
        let (_, settled) = source.stat(&rel).expect("stat");
        let stamp = settled.expect("settled stamp");
        assert_eq!(stamp.size, 3);
        assert_ne!(stamp.inode, 0);
        assert_eq!(source.stat(&rel).expect("again").1, Some(stamp));
        let future = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_modified(future)
            .expect("future");
        assert_eq!(
            source.stat(&rel).expect("future").1,
            None,
            "a future mtime is never settled"
        );
    }

    #[test]
    fn empty_path_and_missing_root_are_refused() {
        let error = FsSource::open(Path::new("")).expect_err("empty");
        assert_eq!(error.code().as_str(), "InvalidRequest");
        let missing = FsSource::open(Path::new("this-dctx-root-is-not-real")).expect_err("missing");
        assert_eq!(missing.code().as_str(), "SourceUnavailable");
    }

    #[test]
    fn a_directory_lists_and_a_missing_file_is_unavailable() {
        let dir = tempfile::tempdir().expect("temp");
        let source = FsSource::open(dir.path()).expect("open");
        assert_eq!(source.root_kind().expect("root"), NodeType::Directory);
        assert_eq!(
            source.entries(&RelativePath::root()).expect("entries"),
            [] as [dctx_core::facts::SourceEntry; 0]
        );
        let path = RelativePath::parse("missing.txt").expect("path");
        let grant =
            ReadGrant::authorize(&path, FileHandlingDecision::Include, true).expect("grant");
        let error = source.read(&grant, 32).expect_err("read");
        assert_eq!(error, CoreError::SourceUnavailable);
    }

    #[test]
    fn read_stops_at_the_byte_cap_and_a_fitting_file_is_returned() {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("note.txt");
        let mut note = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("note");
        std::io::Write::write_all(&mut note, b"01234567").expect("body");
        drop(note);
        let source = FsSource::open(dir.path()).expect("open");
        let rel = RelativePath::parse("note.txt").expect("path");
        let grant = ReadGrant::authorize(&rel, FileHandlingDecision::Include, true).expect("grant");
        let denied = source.read(&grant, 4).expect_err("over cap");
        assert!(matches!(
            denied,
            CoreError::ResourceLimit {
                resource: dctx_core::error::Resource::FileBytes,
                limit: 4
            }
        ));
        assert_eq!(source.read(&grant, 8).expect("within cap"), b"01234567");
    }

    /// A symlink to a file outside the root, or a symlinked directory, never yields outside bytes.
    #[cfg(unix)]
    #[test]
    fn symlinks_out_of_the_root_are_refused() {
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("secret.txt"), b"OUTSIDE_SENTINEL").expect("secret");
        let dir = tempfile::tempdir().expect("temp");
        fs::write(dir.path().join("kept.txt"), b"kept").expect("kept");
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            dir.path().join("link.txt"),
        )
        .expect("file link");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linkdir")).expect("dir link");
        let source = FsSource::open(dir.path()).expect("open");
        let mut names: Vec<_> = source
            .entries(&RelativePath::root())
            .expect("entries")
            .into_iter()
            .map(|entry| (entry.name.clone(), entry.is_dir()))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ("kept.txt".to_string(), false),
                ("link.txt".to_string(), false),
                ("linkdir".to_string(), false)
            ]
        );
        for target in ["link.txt", "linkdir/secret.txt"] {
            let path = RelativePath::parse(target).expect("path");
            let grant =
                ReadGrant::authorize(&path, FileHandlingDecision::Include, true).expect("grant");
            assert_eq!(
                source.read(&grant, 64).expect_err(target),
                CoreError::PolicyDenied,
                "{target}"
            );
        }
        let linked = RelativePath::parse("linkdir").expect("dir");
        assert_eq!(
            source.entries(&linked).expect_err("dir link"),
            CoreError::PolicyDenied
        );
        let kept = RelativePath::parse("kept.txt").expect("kept");
        let grant =
            ReadGrant::authorize(&kept, FileHandlingDecision::Include, true).expect("grant");
        assert_eq!(source.read(&grant, 64).expect("kept"), b"kept");
    }
}
