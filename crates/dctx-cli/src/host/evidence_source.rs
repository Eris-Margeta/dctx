// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! One opened project per stream. Query only the invoked file's ancestor policy.
//! An unreadable rule cannot be silently reinterpreted as an empty exclusion list.

use super::{read_selected, rules, FsSource, RuleSources, Source};
use dctx::evidence::{EvidenceSource, Reason};
use dctx_core::{error::DctxError, facts::ReadGrant, ids::RelativePath, FileHandlingDecision};
use std::path::{Path, PathBuf};

/// Private local project binding. Unavailable roots stay unavailable for the whole stream.
pub struct EvidenceDirectory {
    source: Option<FsSource>,
    root: PathBuf,
}

impl EvidenceDirectory {
    /// Open one project and keep its handle until the session closes.
    #[must_use]
    pub fn open(path: &Path) -> Self {
        Self {
            source: FsSource::open(path).ok(),
            root: path.to_owned(),
        }
    }
    fn checked(&self) -> Result<&FsSource, Reason> {
        let source = self.source.as_ref().ok_or(Reason::Unavailable)?;
        if !source.matches_root(&self.root)
            || std::env::var_os("DCTX_INDEX_IGNORED").is_some_and(|s| s == "1")
        {
            return Err(Reason::Unavailable);
        }
        Ok(source)
    }
}

fn local(source: &FsSource, file: &str) -> Result<Option<String>, Reason> {
    let path = RelativePath::parse(file).map_err(|_| Reason::Unavailable)?;
    let grant = ReadGrant::authorize(&path, FileHandlingDecision::Include, true)
        .ok_or(Reason::Unavailable)?;
    match source.read(&grant, 1 << 20) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| Reason::Unavailable),
        Err(DctxError::SourceUnavailable) => Ok(None),
        Err(_) => Err(Reason::Unavailable),
    }
}

fn policy(source: &FsSource, path: &str) -> Result<RuleSources, Reason> {
    let config = rules::canonical_config_dir().map_err(|_| Reason::Unavailable)?;
    let global_ignore = rules::required_ignore(config.as_ref().map(|dir| dir.join("ignore")))
        .map_err(|_| Reason::Unavailable)?;
    let global_omit = rules::required_ignore(config.map(|dir| dir.join("omitcontent")))
        .map_err(|_| Reason::Unavailable)?;
    let mut ignore = local(source, ".gitignore")?.unwrap_or_default();
    let extra = local(source, ".dctxignore")?;
    let mut prefix = String::new();
    if let Some((parent, _)) = path.rsplit_once('/') {
        for (depth, part) in parent.split('/').enumerate() {
            if depth >= 256 {
                return Err(Reason::Limit);
            }
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if rules::directory_excluded(global_ignore.as_deref(), &ignore, &prefix, part)
                || extra
                    .as_deref()
                    .is_some_and(|text| rules::directory_excluded(None, text, &prefix, part))
            {
                return Err(Reason::Unavailable);
            }
            if let Some(nested) = local(source, &format!("{prefix}/.gitignore"))? {
                rules::append_nested(&mut ignore, &prefix, &nested).map_err(|_| Reason::Limit)?;
            }
        }
    }
    if let Some(extra) = extra {
        rules::append_text(&mut ignore, &extra).map_err(|_| Reason::Limit)?;
    }
    Ok(RuleSources {
        global_ignore,
        global_omit,
        local_ignore: Some(ignore),
        local_omit: None,
    })
}

impl EvidenceSource for EvidenceDirectory {
    fn read(&mut self, relative: &str, max_bytes: u64) -> Result<Vec<u8>, Reason> {
        let path = RelativePath::parse(relative).map_err(|_| Reason::Invalid)?;
        if path.is_root()
            || dctx_core::filter::has_git_segment(relative)
            || dctx_core::filter::is_secret_shaped_name(path.name())
        {
            return Err(Reason::Unavailable);
        }
        let source = self.checked()?;
        let selection = policy(source, relative)?.policy();
        let bytes = read_selected(source, &path, &selection, max_bytes)
            .map_err(|_| Reason::Unavailable)?
            .ok_or(Reason::Unavailable)?;
        self.checked()?;
        Ok(bytes)
    }
    fn epoch(&self) -> Result<u64, Reason> {
        self.checked().map(|_| 0)
    }
}
