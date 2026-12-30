// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! One opened project per stream. Query only the invoked file's ancestor policy.
//! An unreadable rule cannot be silently reinterpreted as an empty exclusion list.

use super::{read_selected, rules, FsSource, ItemContext, RuleTexts, SelectionPolicy, Source};
use dctx::evidence::{EvidenceSource, Reason};
use dctx_core::{error::DctxError, facts::ReadGrant, ids::RelativePath, FileHandlingDecision};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::OnceLock,
};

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

const MAX_MEMO_RULE_BYTES: usize = 64 * 1024;

// Reuse compilation within a single walk or read only. The caller still loads
// live rule files and checks ancestors before making each selection decision.
#[derive(Default)]
struct PolicyMemo {
    entry: Option<([Option<String>; 4], SelectionPolicy)>,
}

impl PolicyMemo {
    fn compile(&mut self, texts: &RuleTexts<'_>) -> Cow<'_, SelectionPolicy> {
        static BUILTINS: OnceLock<SelectionPolicy> = OnceLock::new();
        let layers = [
            texts.global_ignore,
            texts.global_omit,
            texts.local_ignore,
            texts.local_omit,
        ];
        if layers.iter().flatten().all(|text| text.is_empty()) {
            return Cow::Borrowed(
                BUILTINS.get_or_init(|| SelectionPolicy::from_texts(&RuleTexts::default())),
            );
        }
        if layers
            .iter()
            .flatten()
            .map(|text| text.len())
            .sum::<usize>()
            > MAX_MEMO_RULE_BYTES
        {
            return Cow::Owned(SelectionPolicy::from_texts(texts));
        }
        if self
            .entry
            .as_ref()
            .is_some_and(|(key, _)| !key.iter().map(Option::as_deref).eq(layers))
        {
            self.entry = None;
        }
        let (_, compiled) = self.entry.get_or_insert_with(|| {
            (
                layers.map(|text| text.map(str::to_owned)),
                SelectionPolicy::from_texts(texts),
            )
        });
        Cow::Borrowed(compiled)
    }
}

fn policy<'a>(
    source: &FsSource,
    path: &str,
    memo: &'a mut PolicyMemo,
) -> Result<Cow<'a, SelectionPolicy>, Reason> {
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
            // Metadata-only directories cannot be opened for evidence. Apply
            // all ancestor rules before reading even their nested rule files.
            let ancestor = memo.compile(&RuleTexts {
                global_ignore: global_ignore.as_deref(),
                global_omit: global_omit.as_deref(),
                local_ignore: Some(&ignore),
                ..RuleTexts::default()
            });
            if ancestor.decide(&ItemContext {
                relative_path: &prefix,
                name: part,
                is_directory: true,
                debug_mode: false,
            }) != FileHandlingDecision::Include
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
    Ok(memo.compile(&RuleTexts {
        global_ignore: global_ignore.as_deref(),
        global_omit: global_omit.as_deref(),
        local_ignore: Some(&ignore),
        local_omit: None,
    }))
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
        let mut memo = PolicyMemo::default();
        let selection = policy(source, relative, &mut memo)?;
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
        use dctx_core::{datatypes::NodeType, filter};
        let source = self.checked()?;
        let root = RelativePath::parse(root).map_err(|_| Reason::Invalid)?;
        if root.as_str().split('/').any(filter::is_secret_shaped_name) {
            return Err(Reason::Unavailable);
        }
        // A directory batch holds one short-lived policy grant. Never pass a
        // parent's compiled authority to a directory waiting on the stack.
        let mut stack = vec![(root, 0)];
        let mut entries = Vec::new();
        let mut memo = PolicyMemo::default();
        while let Some((dir, depth)) = stack.pop() {
            scan.visit(depth)?;
            self.checked()?;
            let rules = policy(source, &format!("{}/_", dir.as_str()), &mut memo)?;
            let read = source
                .directory_reader(&dir, &mut entries, scan.entries_left())
                .map_err(|error| {
                    if matches!(error, DctxError::ResourceLimit { .. }) {
                        Reason::Limit
                    } else {
                        Reason::Unavailable
                    }
                })?;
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
                    stack.push((path, depth + 1));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_length_global_omit_edit_recompiles_policy() {
        let mut memo = PolicyMemo::default();
        let item = ItemContext {
            relative_path: "src/hide.rs",
            name: "hide.rs",
            is_directory: false,
            debug_mode: false,
        };
        let mut texts = RuleTexts {
            global_omit: Some("hide.rs\n"),
            local_ignore: Some("*.tmp\n"),
            ..RuleTexts::default()
        };
        assert_eq!(
            memo.compile(&texts).decide(&item),
            FileHandlingDecision::OmitContent
        );

        texts.global_omit = Some("keep.rs\n");
        assert_eq!(
            memo.compile(&texts).decide(&item),
            FileHandlingDecision::Include
        );
    }

    #[test]
    fn memo_caps_total_rule_bytes_across_layers() {
        let mut memo = PolicyMemo::default();
        let half = format!("#{}", "x".repeat(MAX_MEMO_RULE_BYTES / 2 - 1));
        let overflow = format!("{half}\n");
        let mut texts = RuleTexts {
            global_ignore: Some(&half),
            local_ignore: Some(&overflow),
            ..RuleTexts::default()
        };
        assert!(matches!(memo.compile(&texts), Cow::Owned(_)));
        assert!(memo.entry.is_none());

        texts.local_ignore = Some(&half);
        assert!(matches!(memo.compile(&texts), Cow::Borrowed(_)));
        assert!(memo.entry.is_some());
    }
}
