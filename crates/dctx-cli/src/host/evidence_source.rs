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

impl dctx::evidence::FunctionSource for EvidenceDirectory {
    fn walk_rust(
        &mut self,
        root: &str,
        scan: &mut dctx::evidence::FunctionScan<'_>,
    ) -> Result<(), Reason> {
        use dctx_core::{datatypes::NodeType, filter, ItemContext};
        let source = self.checked()?;
        let root = RelativePath::parse(root).map_err(|_| Reason::Invalid)?;
        if root.as_str().split('/').any(filter::is_secret_shaped_name) {
            return Err(Reason::Unavailable);
        }
        // A separate local policy cannot re-include an ancestor forbidden by
        // another file. In that case run the independent ancestor checks.
        let independent = local(source, ".dctxignore")?.is_some();
        let initial = std::rc::Rc::new(policy(source, &format!("{}/_", root.as_str()))?.policy());
        let mut stack = vec![(root, 0, initial)];
        let mut entries = Vec::new();
        while let Some((dir, depth, inherited)) = stack.pop() {
            scan.visit(depth)?;
            let read = source
                .directory_reader(&dir, &mut entries, scan.entries_left())
                .map_err(|error| {
                    if matches!(error, DctxError::ResourceLimit { .. }) {
                        Reason::Limit
                    } else {
                        Reason::Unavailable
                    }
                })?;
            // Share only inside this traversal. Reload when a nested rule file
            // occurs. A selected hit is independently reauthorized on release.
            let rules = if depth > 0 && entries.iter().any(|e| e.name == ".gitignore") {
                std::rc::Rc::new(policy(source, &format!("{}/_", dir.as_str()))?.policy())
            } else {
                inherited
            };
            for item in entries.drain(..) {
                scan.visit(depth)?;
                let directory = item.kind == NodeType::Directory;
                if !directory && !item.name.ends_with(".rs") {
                    continue;
                }
                let path = dir.child(&item.name).map_err(|_| Reason::Incomplete)?;
                if filter::has_git_segment(path.as_str())
                    || filter::is_secret_shaped_name(path.name())
                {
                    continue;
                }
                let decision = rules.decide(&ItemContext {
                    relative_path: path.as_str(),
                    name: &item.name,
                    is_directory: directory,
                    debug_mode: false,
                });
                if decision != FileHandlingDecision::Include {
                    continue;
                }
                if directory {
                    if independent {
                        policy(source, &format!("{}/_", path.as_str()))?;
                    }
                    stack.push((path, depth + 1, std::rc::Rc::clone(&rules)));
                } else {
                    let grant =
                        ReadGrant::authorize(&path, decision, true).ok_or(Reason::Unavailable)?;
                    let bytes = read(&grant, scan.file_cap()).map_err(|_| Reason::Unavailable)?;
                    scan.inspect(path.as_str(), bytes)?;
                }
            }
        }
        self.checked().map(|_| ())
    }
}
