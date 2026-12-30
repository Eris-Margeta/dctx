// SPDX-License-Identifier: Apache-2.0
//! Construct source-bound evidence. No guessed symbol, partial parse or ranked fallback.

use super::super::{Claim, Reason, adapters::syntax};
use super::input::File;
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Occurrence<'a> {
    pub id: String,
    pub target: String,
    pub path: &'a str,
    pub object: &'a str,
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize)]
pub(super) struct Citation {
    pub occurrence: String,
    pub lines: [usize; 2],
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize)]
pub(super) struct Site {
    pub id: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize)]
pub(super) struct Edge {
    pub kind: &'static str,
    pub from: String,
    pub to: String,
    pub site: String,
    pub confidence: &'static str,
}

#[derive(Serialize)]
pub(super) struct Witness<'a> {
    pub id: String,
    pub method: &'static str,
    pub producer: &'static str,
    pub revision: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parser_revision: Option<u32>,
    pub environment: Option<&'static str>,
    pub inputs: [&'a str; 1],
    pub issuer: &'static str,
    pub coverage: &'static str,
    pub occurrences: Vec<Occurrence<'a>>,
    pub sites: Vec<Site>,
    pub edges: Vec<Edge>,
    pub domain_proof: Option<&'static str>,
}

pub(super) struct Evidence<'a> {
    pub witness: Witness<'a>,
    pub citation: Citation,
    pub payload_id: String,
    pub content: String,
}

pub(super) fn prove<'a>(
    c: &'a Claim,
    file: &'a File,
    n: usize,
    max: usize,
) -> Result<Evidence<'a>, Reason> {
    let name = format!("o{n}");
    let path = c.path();
    let mut witness = Witness {
        id: format!("w{n}"),
        method: "read",
        producer: "dctx",
        revision: crate::FACADE_VERSION,
        parser_revision: None,
        environment: None,
        inputs: [&file.object],
        issuer: "local",
        coverage: "complete",
        occurrences: Vec::new(),
        sites: Vec::new(),
        edges: Vec::new(),
        domain_proof: None,
    };
    let (start, end, target) = match c {
        Claim::Range { start, end, .. } => (*start as usize, *end as usize, format!("m:{path}")),
        Claim::Declaration { symbol, .. } => {
            let (_, d) = syntax::unique(&file.facts, symbol)?;
            (d.start, d.end, format!("s:{path}#{symbol}"))
        }
        Claim::Relation { from, to, .. } => {
            let (idx, parent) = syntax::unique(&file.facts, from)?;
            let (_, child) = syntax::unique(&file.facts, to)?;
            if child.parent != Some(idx) || child.start < parent.start || child.end > parent.end {
                return Err(Reason::Unknown);
            }
            let child_id = format!("o{n}.child");
            let site = format!("s{n}");
            witness.occurrences.push(Occurrence {
                id: child_id.clone(),
                target: format!("s:{path}#{to}"),
                path,
                object: &file.object,
                start: child.start,
                end: child.end,
            });
            witness.sites.push(Site {
                id: site.clone(),
                start: child.start,
                end: child.end,
            });
            witness.edges.push(Edge {
                kind: "contains",
                from: name.clone(),
                to: child_id,
                site,
                confidence: "exact",
            });
            (parent.start, parent.end, format!("s:{path}#{from}"))
        }
    };
    if c.needs_syntax() {
        witness.method = "syntax";
        witness.producer = syntax::PARSER;
        witness.parser_revision = Some(syntax::REVISION);
        witness.environment = Some("file-local-unexpanded");
    }
    if end > file.text.len() {
        return Err(Reason::Unknown);
    }
    let body = file.text.get(start..end).ok_or(Reason::Invalid)?;
    if body.len() > max {
        return Err(Reason::Budget);
    }
    let first = 1 + file.text.as_bytes()[..start]
        .iter()
        .filter(|&&b| b == b'\n')
        .count();
    let last = first
        + body
            .strip_suffix('\n')
            .unwrap_or(body)
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
    let content = format!("{path}:{first}-{last}\n{body}");
    let payload_id =
        crate::context::chunk_id("source", &target, &content).map_err(|_| Reason::Limit)?;
    witness.occurrences.insert(
        0,
        Occurrence {
            id: name.clone(),
            target,
            path,
            object: &file.object,
            start,
            end,
        },
    );
    Ok(Evidence {
        witness,
        citation: Citation {
            occurrence: name,
            lines: [first, last],
            start,
            end,
        },
        payload_id,
        content,
    })
}
