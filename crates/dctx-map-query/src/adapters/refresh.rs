// SPDX-License-Identifier: Apache-2.0
//! Coordinates metadata pre-filtering and exclusive incremental refreshes.
//! Implements SPEC-MAP-MODE section 7. Warm readers do not take the writer mutex.
//! The mutex is in-process; segment publication locks only for its own publish call.
use super::{Index, IndexReport};
use crate::{
    Result,
    ports::{Snapshot, Source},
};
use std::time::{Duration, Instant};

impl Index {
    /// Checks metadata first; hashes and reindexes only flagged authorized content.
    /// Disk writers serialize. A warm index returns without taking that mutex.
    ///
    /// # Errors
    /// Refuses cancellation and propagates source capture, parsing, graph/storage and publication errors.
    pub fn refresh(
        &mut self,
        source: &impl Source,
        deadline: Option<Duration>,
    ) -> Result<&IndexReport> {
        if self.cancelled() {
            return Err(crate::Error::Request("cancelled".into()));
        }
        let started = Instant::now();
        let captured = source.snapshot_since(self.snapshot.as_ref())?;
        if !self.needs_refresh(&captured) {
            return Ok(self.fresh_report(captured, started));
        }
        let Some(path) = self.database.clone() else {
            return self.apply_snapshot(captured, started, deadline);
        };
        let _writer = super::database::writer_lock();
        let _ = path;
        self.load()?;
        let mut snapshot = source.snapshot_since(Some(&captured))?;
        for (path, file) in &mut snapshot.files {
            if let Some(captured) = captured.files.get(path)
                && captured.stamp == file.stamp
                && captured.hash == file.hash
            {
                file.bytes.clone_from(&captured.bytes);
            }
        }
        if !self.needs_refresh(&snapshot) {
            return Ok(self.fresh_report(snapshot, started));
        }
        self.writing = true;
        if let Err(error) = self
            .persist()
            .and_then(|()| self.apply_snapshot(snapshot, started, deadline).map(|_| ()))
        {
            self.ready = false;
            self.snapshot = None;
            return Err(error);
        }
        self.writing = false;
        // apply_snapshot has built a usable graph, but a disk-backed reader
        // must never see it as committed if the final publication failed.
        if let Err(error) = self.persist() {
            self.ready = false;
            self.snapshot = None;
            return Err(error);
        }
        Ok(&self.report)
    }

    fn fresh_report(&mut self, snapshot: Snapshot, started: Instant) -> &IndexReport {
        self.snapshot = Some(snapshot);
        self.report = IndexReport {
            scan_time: started.elapsed(),
            diagnostics: self.report.diagnostics.clone(),
            ..IndexReport::default()
        };
        &self.report
    }

    fn needs_refresh(&self, snapshot: &Snapshot) -> bool {
        if !self.ready || !self.report.stale.is_empty() {
            return true;
        }
        let Some(old) = &self.snapshot else {
            return true;
        };
        old.files.len() != snapshot.files.len()
            || !super::inventory::same_directories(&old.directories, &snapshot.directories)
            || snapshot.rules.iter().any(|(path, rule)| {
                old.rules
                    .get(path)
                    .is_none_or(|old| old.stamp != rule.stamp)
            })
            || snapshot.files.iter().any(|(path, file)| {
                old.files.get(path).is_none_or(|old| {
                    old.stamp != file.stamp
                        || old.hash != file.hash
                        || old.readable != file.readable
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, FileSource};
    use dctx_adapter_store::{SegmentStore, StdFs, StoreError, StoreOptions};
    use std::fmt::Write as _;

    #[test]
    fn publication_refusal_never_becomes_a_warm_hit() {
        let project = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let database = cache.path().join("test.sqlite");
        let directory = database.with_extension("segments");
        let source = FileSource::new(project.path()).unwrap();
        let mut code = String::new();
        for i in 0..400 {
            writeln!(code, "pub fn example_{i}() {{}}").unwrap();
        }
        std::fs::write(project.path().join("module.rs"), code).unwrap();
        let mut index = Index::open("test", &database).unwrap();
        index.segments = Some(
            SegmentStore::open(
                StdFs::open(&directory).unwrap(),
                StoreOptions::capped(65536),
            )
            .unwrap(),
        );
        for _ in 0..2 {
            let error = index.refresh(&source, None).unwrap_err();
            assert!(
                matches!(error, Error::Segment(StoreError::CacheLimit { .. })),
                "{error:?}"
            );
            assert!(!index.ready);
            assert!(
                !index.writing,
                "the final publication should be the one refused"
            );
        }
        drop(index);
        let mut retry = Index::open("test", &database).unwrap();
        assert!(!retry.ready);
        retry.refresh(&source, None).unwrap();
        drop(retry);
        assert!(Index::open("test", &database).unwrap().ready);
    }
}
