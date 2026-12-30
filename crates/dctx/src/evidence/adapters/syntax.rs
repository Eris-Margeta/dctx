// SPDX-License-Identifier: Apache-2.0
//! Extract exact, file-local declarations through the existing qualified Rust parser.
//! The fallback line scanner and heuristic call resolution cannot prove bindings.

use super::super::Reason;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Declaration {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub parent: Option<usize>,
}

#[cfg(feature = "syntax-rust")]
pub(crate) const PARSER: &str = dctx_lex_rust::PARSER_ID;
#[cfg(not(feature = "syntax-rust"))]
pub(crate) const PARSER: &str = "unavailable";

#[cfg(feature = "syntax-rust")]
pub(crate) const REVISION: u32 = dctx_lex_rust::PARSER_REVISION;
#[cfg(not(feature = "syntax-rust"))]
pub(crate) const REVISION: u32 = 0;

#[cfg(feature = "syntax-rust")]
pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Declaration>, Reason> {
    use dctx_lex_rust::{Completion, Coverage, Limits, Precision, extract};
    let facts = extract(bytes, &Limits::narrowed(bytes.len(), 256, 10_000))
        .map_err(|_| Reason::Incomplete)?;
    if facts.coverage != Coverage::Syntax || facts.completion != Completion::Complete {
        return Err(Reason::Incomplete);
    }
    facts
        .declarations
        .into_iter()
        .map(|d| {
            if d.precision != Precision::Syntax
                || d.span.end > bytes.len()
                || d.span.start >= d.span.end
            {
                return Err(Reason::Incomplete);
            }
            Ok(Declaration {
                name: d.name,
                start: d.span.start,
                end: d.span.end,
                parent: d.parent,
            })
        })
        .collect()
}

#[cfg(not(feature = "syntax-rust"))]
pub(crate) fn parse(_: &[u8]) -> Result<Vec<Declaration>, Reason> {
    Err(Reason::Unsupported)
}

pub(crate) fn unique<'a>(
    facts: &'a [Declaration],
    name: &str,
) -> Result<(usize, &'a Declaration), Reason> {
    let mut matching = facts
        .iter()
        .enumerate()
        .filter(|(_, fact)| fact.name == name);
    let first = matching.next().ok_or(Reason::Unknown)?;
    if matching.next().is_some() {
        return Err(Reason::Ambiguous);
    }
    Ok(first)
}
