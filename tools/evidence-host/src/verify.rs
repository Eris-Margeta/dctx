// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
//! Verify the supported v1 full-frame profile against an independent manifest walk.

use std::collections::{BTreeMap, BTreeSet};

use dctx::evidence::{Claim, PacketRequest, Statistics};
use dctx_hash::Sha256;
use dctx_lex_rust::{Completion, Coverage, Declaration, Limits, Precision};
use serde_json::Value;

use crate::authority::{Inner, Permit};
use crate::input::{Object, feed, hex};
use crate::{HostError, InputKey};

pub(crate) struct Verified {
    pub(crate) selected: usize,
    pub(crate) evaluations: u64,
}

pub(crate) fn frame(
    permit: &Permit,
    request: &PacketRequest,
    bytes: &[u8],
    stats: Statistics,
) -> Result<Verified, HostError> {
    let host = &permit.host;
    checkpoint(permit)?;
    let wire = bytes.len() as u64;
    let hard_bytes = host
        .grant
        .limits
        .encoded_bytes
        .unwrap_or(u64::MAX)
        .min(request.limits.wire_bytes)
        .min(request.limits.expanded_bytes);
    let estimated_tokens = request
        .limits
        .estimated_tokens
        .unwrap_or(u64::MAX)
        .min(host.grant.limits.estimated_tokens.unwrap_or(u64::MAX));
    let json = bytes.strip_suffix(b"\n").ok_or(HostError::InvalidAnswer)?;
    accept(
        !json.contains(&b'\n')
            && wire <= hard_bytes
            && wire == stats.wire_bytes
            && wire == stats.expanded_bytes
            && (wire * 2).div_ceil(7) <= estimated_tokens,
    )?;
    let answer: Value = serde_json::from_slice(json).map_err(|_| HostError::InvalidAnswer)?;
    let (pin, projection) = capture_ids(host, permit.epoch, request)?;
    accept(
        answer["v"] == 1
            && answer["id"] == request.id
            && answer["status"] == "ready"
            && answer["pin"] == pin
            && answer["projection"] == projection
            && request
                .source
                .pin
                .as_ref()
                .is_none_or(|expected| expected == &pin)
            && answer["guarantee"] == "sealed"
            && answer["coverage"] == "complete"
            && list(&answer["omissions"])?.is_empty(),
    )?;
    let evaluations = answer["evaluations"]
        .as_u64()
        .ok_or(HostError::InvalidAnswer)?;
    accept(
        evaluations > 0 && evaluations <= u64::from(request.limits.evaluations.unwrap_or(65_536)),
    )?;
    let verified_claims = index(&answer["claims"])?;
    let witnesses = index(&answer["witnesses"])?;
    let fragments = index(&answer["fragments"])?;
    accept(
        verified_claims.len() == request.claims.len() && witnesses.len() == request.claims.len(),
    )?;
    let mut verified_witnesses = BTreeSet::new();
    let mut verified_citations = BTreeSet::new();
    let mut verified_fragments = BTreeSet::new();
    let mut declarations = BTreeMap::new();
    for claim in &request.claims {
        checkpoint(permit)?;
        let result = verified_claims
            .get(claim.id())
            .ok_or(HostError::InvalidAnswer)?;
        accept(result["state"] == "satisfied")?;
        let witness_id = only_id(&result["witness_ids"])?;
        let fragment_id = only_id(&result["fragment_ids"])?;
        accept(verified_witnesses.insert(witness_id))?;
        let witness = witnesses.get(witness_id).ok_or(HostError::InvalidAnswer)?;
        let fragment = fragments.get(fragment_id).ok_or(HostError::InvalidAnswer)?;
        let object = object(host, claim.path())?;
        let text = std::str::from_utf8(&object.value).map_err(|_| HostError::InvalidAnswer)?;
        let facts = if claim.needs_syntax() {
            match declarations.entry(claim.path()) {
                std::collections::btree_map::Entry::Occupied(entry) => Some(&*entry.into_mut()),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    Some(&*entry.insert(extract(text)?))
                }
            }
        } else {
            None
        };
        let occurrence = witness_occurrence(claim, witness, object, facts)?;
        let occurrence_id = occurrence["id"].as_str().ok_or(HostError::InvalidAnswer)?;
        accept(verified_citations.insert((fragment_id, occurrence_id)))?;
        verify_fragment(fragment, occurrence, text)?;
        verified_fragments.insert(fragment_id);
    }
    let total_citations = fragments.values().try_fold(0usize, |total, fragment| {
        total
            .checked_add(list(&fragment["citations"])?.len())
            .ok_or(HostError::Limit)
    })?;
    accept(
        fragments.len() == verified_fragments.len() && total_citations == verified_citations.len(),
    )?;
    checkpoint(permit)?;
    Ok(Verified {
        selected: fragments.len(),
        evaluations,
    })
}

fn checkpoint(permit: &Permit) -> Result<(), HostError> {
    let mut state = permit.host.enter()?;
    permit.host.check(&mut state, Some(permit))?;
    Ok(())
}

fn capture_ids(
    host: &Inner,
    epoch: u64,
    request: &PacketRequest,
) -> Result<(String, String), HostError> {
    let paths: BTreeSet<_> = request.claims.iter().map(Claim::path).collect();
    let mut projection = Sha256::new();
    feed(&mut projection, b"dctx.evidence.projection.v1")?;
    feed(&mut projection, &epoch.to_le_bytes())?;
    let mut capture = Sha256::new();
    feed(&mut capture, b"dctx.evidence.capture.v1")?;
    feed(&mut capture, host.seal.as_bytes())?;
    for path in paths {
        let object = object(host, path)?;
        feed(&mut projection, path.as_bytes())?;
        feed(&mut capture, path.as_bytes())?;
        feed(&mut capture, object.key.as_bytes())?;
    }
    let projection = hex(projection);
    feed(&mut capture, projection.as_bytes())?;
    Ok((hex(capture), projection))
}

fn object<'a>(host: &'a Inner, path: &str) -> Result<&'a Object, HostError> {
    let key = InputKey::parse(path).map_err(|_| HostError::Unavailable)?;
    if !host.grant.paths.contains(&key) {
        return Err(HostError::Unavailable);
    }
    host.revision
        .objects
        .get(&key)
        .ok_or(HostError::Unavailable)
}

fn extract(text: &str) -> Result<Vec<Declaration>, HostError> {
    let result =
        dctx_lex_rust::extract(text.as_bytes(), &Limits::narrowed(text.len(), 256, 10_000))
            .map_err(|_| HostError::InvalidAnswer)?;
    accept(result.coverage == Coverage::Syntax && result.completion == Completion::Complete)?;
    Ok(result.declarations)
}

fn unique<'a>(facts: &'a [Declaration], name: &str) -> Result<(usize, &'a Declaration), HostError> {
    let mut matches = facts.iter().enumerate().filter(|(_, row)| row.name == name);
    let first = matches.next().ok_or(HostError::InvalidAnswer)?;
    accept(matches.next().is_none() && first.1.precision == Precision::Syntax)?;
    Ok(first)
}

fn witness_occurrence<'a>(
    claim: &Claim,
    witness: &'a Value,
    object: &Object,
    facts: Option<&Vec<Declaration>>,
) -> Result<&'a Value, HostError> {
    let path = claim.path();
    let inputs = list(&witness["inputs"])?;
    accept(
        witness["issuer"] == "local"
            && witness["coverage"] == "complete"
            && witness["revision"] == dctx::FACADE_VERSION
            && witness["domain_proof"].is_null()
            && inputs.len() == 1
            && inputs[0] == object.key,
    )?;
    if claim.needs_syntax() {
        accept(
            witness["method"] == "syntax"
                && witness["producer"] == dctx_lex_rust::PARSER_ID
                && witness["parser_revision"] == dctx_lex_rust::PARSER_REVISION
                && witness["environment"] == "file-local-unexpanded",
        )?;
    } else {
        accept(
            witness["method"] == "read"
                && witness["producer"] == "dctx"
                && witness.get("parser_revision").is_none()
                && witness["environment"].is_null(),
        )?;
    }
    let occurrences = list(&witness["occurrences"])?;
    let sites = list(&witness["sites"])?;
    let edges = list(&witness["edges"])?;
    match claim {
        Claim::Range { start, end, .. } => {
            accept(occurrences.len() == 1 && sites.is_empty() && edges.is_empty())?;
            check_occurrence(
                &occurrences[0],
                path,
                &object.key,
                &format!("m:{path}"),
                *start,
                *end,
            )?;
            Ok(&occurrences[0])
        }
        Claim::Declaration { symbol, .. } => {
            accept(occurrences.len() == 1 && sites.is_empty() && edges.is_empty())?;
            let (_, row) = unique(facts.ok_or(HostError::InvalidAnswer)?, symbol)?;
            check_declaration(&occurrences[0], path, &object.key, row)?;
            Ok(&occurrences[0])
        }
        Claim::Relation { from, to, edge, .. } => {
            accept(
                edge == "contains"
                    && occurrences.len() == 2
                    && sites.len() == 1
                    && edges.len() == 1,
            )?;
            let facts = facts.ok_or(HostError::InvalidAnswer)?;
            let (parent, from) = unique(facts, from)?;
            let (_, to) = unique(facts, to)?;
            accept(
                to.parent == Some(parent)
                    && to.span.start >= from.span.start
                    && to.span.end <= from.span.end,
            )?;
            let (parent, child) = if occurrences[0]["target"] == format!("s:{path}#{}", from.name) {
                (&occurrences[0], &occurrences[1])
            } else {
                (&occurrences[1], &occurrences[0])
            };
            check_declaration(parent, path, &object.key, from)?;
            check_declaration(child, path, &object.key, to)?;
            accept(
                edges[0]["kind"] == "contains"
                    && edges[0]["confidence"] == "exact"
                    && edges[0]["from"] == parent["id"]
                    && edges[0]["to"] == child["id"]
                    && sites[0]["id"].as_str().is_some()
                    && edges[0]["site"] == sites[0]["id"]
                    && sites[0]["start"] == to.span.start as u64
                    && sites[0]["end"] == to.span.end as u64,
            )?;
            Ok(parent)
        }
    }
}

fn check_declaration(
    value: &Value,
    path: &str,
    object: &str,
    row: &Declaration,
) -> Result<(), HostError> {
    check_occurrence(
        value,
        path,
        object,
        &format!("s:{path}#{}", row.name),
        row.span.start as u64,
        row.span.end as u64,
    )
}

fn check_occurrence(
    value: &Value,
    path: &str,
    object: &str,
    target: &str,
    start: u64,
    end: u64,
) -> Result<(), HostError> {
    accept(
        value["id"].as_str().is_some_and(|id| !id.is_empty())
            && value["path"] == path
            && value["target"] == target
            && value["object"] == object
            && value["start"] == start
            && value["end"] == end,
    )
}

fn verify_fragment(fragment: &Value, occurrence: &Value, text: &str) -> Result<(), HostError> {
    accept(
        fragment["role"] == "source"
            && fragment["mode"] == "full"
            && list(&fragment["requires"])?.is_empty(),
    )?;
    let start = offset(&occurrence["start"])?;
    let end = offset(&occurrence["end"])?;
    let raw = text.get(start..end).ok_or(HostError::InvalidAnswer)?;
    let first = 1 + text.as_bytes()[..start]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count();
    let last = first
        + raw
            .strip_suffix('\n')
            .unwrap_or(raw)
            .bytes()
            .filter(|&byte| byte == b'\n')
            .count();
    let path = occurrence["path"]
        .as_str()
        .ok_or(HostError::InvalidAnswer)?;
    let target = occurrence["target"]
        .as_str()
        .ok_or(HostError::InvalidAnswer)?;
    let expected = format!("{path}:{first}-{last}\n{raw}");
    let payload = dctx::context::chunk_id("source", target, &expected)
        .map_err(|_| HostError::InvalidAnswer)?;
    let mut citations = list(&fragment["citations"])?
        .iter()
        .filter(|row| row["occurrence"] == occurrence["id"]);
    let citation = citations.next().ok_or(HostError::InvalidAnswer)?;
    let lines = list(&citation["lines"])?;
    accept(
        citations.next().is_none()
            && lines.len() == 2
            && lines[0] == first as u64
            && lines[1] == last as u64
            && citation["start"] == start as u64
            && citation["end"] == end as u64
            && fragment["content"] == expected
            && fragment["payload_id"] == payload,
    )
}

fn index(value: &Value) -> Result<BTreeMap<&str, &Value>, HostError> {
    let mut rows = BTreeMap::new();
    for row in list(value)? {
        let id = row["id"]
            .as_str()
            .filter(|name| !name.is_empty())
            .ok_or(HostError::InvalidAnswer)?;
        accept(rows.insert(id, row).is_none())?;
    }
    Ok(rows)
}

fn only_id(value: &Value) -> Result<&str, HostError> {
    let rows = list(value)?;
    accept(rows.len() == 1)?;
    rows[0].as_str().ok_or(HostError::InvalidAnswer)
}

fn list(value: &Value) -> Result<&[Value], HostError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or(HostError::InvalidAnswer)
}

fn offset(value: &Value) -> Result<usize, HostError> {
    value
        .as_u64()
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or(HostError::InvalidAnswer)
}

fn accept(check: bool) -> Result<(), HostError> {
    if check {
        Ok(())
    } else {
        Err(HostError::InvalidAnswer)
    }
}
