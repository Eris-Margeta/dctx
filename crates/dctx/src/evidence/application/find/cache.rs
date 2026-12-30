// SPDX-License-Identifier: Apache-2.0
//! Bounded two-queue admission for immutable file-local syntax only.
use super::Span;
use super::{Reason, locate};
use std::collections::VecDeque;

type Entry = (String, String, Option<Span>);

#[derive(Default)]
pub(super) struct Cache {
    recent: VecDeque<Entry>,
    frequent: VecDeque<Entry>,
    epoch: Option<u64>,
    pub hits: u64,
}

impl Cache {
    pub fn bind(&mut self, epoch: u64) {
        if self.epoch != Some(epoch) {
            *self = Self {
                epoch: Some(epoch),
                ..Self::default()
            };
        }
    }

    pub fn resolve(&mut self, text: &str, name: &str) -> Result<Option<Span>, Reason> {
        let key = crate::object_key(text.as_bytes()).map_err(|_| Reason::Limit)?;
        let take = |queue: &mut VecDeque<Entry>| {
            let index = queue
                .iter()
                .position(|(id, n, _)| id == &key && n == name)?;
            queue.remove(index)
        };
        if let Some(item) = take(&mut self.frequent).or_else(|| take(&mut self.recent)) {
            self.hits = self.hits.saturating_add(1);
            let found = item.2.clone();
            if self.frequent.len() == 96 {
                self.frequent.pop_front();
            }
            self.frequent.push_back(item);
            return Ok(found);
        }
        let span = locate(text, name)?;
        if self.recent.len() == 32 {
            self.recent.pop_front();
        }
        self.recent.push_back((key, name.to_owned(), span.clone()));
        Ok(span)
    }
}

#[cfg(all(test, feature = "syntax-rust"))]
mod tests {
    use super::*;
    #[test]
    fn frequent_results_survive_one_off_scans_until_epoch_change() {
        let mut cache = Cache::default();
        cache.bind(1);
        let source = "pub fn a() {}";
        for _ in 0..2 {
            assert_eq!(
                cache.resolve(source, "a").unwrap(),
                Some(Span {
                    range: 0..source.len(),
                    body_start: 11,
                    parameters: 0,
                    generics: 0
                })
            );
        }
        for i in 0..40 {
            cache
                .resolve(&format!("pub fn other{i}() {{}}"), "a")
                .unwrap();
        }
        assert_eq!((cache.frequent.len(), cache.recent.len()), (1, 32));
        assert_eq!(
            cache.resolve(source, "a").unwrap(),
            Some(Span {
                range: 0..source.len(),
                body_start: 11,
                parameters: 0,
                generics: 0
            })
        );
        assert_eq!(cache.hits, 2);
        assert!(cache.resolve(source, "b").unwrap().is_none());
        cache.bind(2);
        assert!(cache.frequent.is_empty() && cache.recent.is_empty());
        assert_eq!(cache.hits, 0);
    }
}
