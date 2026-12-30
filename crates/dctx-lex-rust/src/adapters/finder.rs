// SPDX-License-Identifier: Apache-2.0
//! Bounded top-level candidate lookup. Tokenize the file but build an AST only
//! for the selected item. Discovery must never imply complete module coverage.
use super::{WORKER_STACK_BYTES, blank_preamble, nesting};
use crate::{Limits, Refusal};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::ops::Range;

/// Byte offsets and syntactic counts for a single parsed public function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlainFunction {
    /// Half-open range from `pub` through the closing brace.
    pub range: Range<usize>,
    /// Absolute byte offset of the opening brace.
    pub body_start: usize,
    /// Explicit arguments before cfg evaluation, independent of generic parameters.
    pub parameters: usize,
    /// Declared lifetimes, type parameters and const parameters.
    pub generics: usize,
}

/// Locate at most two plain public functions with a column-zero `pub fn NAME`
/// header. Return the item byte range and absolute body-opening offset. Two results suffice to report ambiguity. The whole file must lex
/// and each selected function must parse. Other items may be syntactically invalid.
/// No claim is made about module reachability, cfg, generated items or bindings.
/// # Errors
/// Returns a typed refusal on invalid tokens, unsupported heads or exhausted limits.
pub fn plain_functions(
    text: &str,
    name: &str,
    limits: Limits,
) -> Result<Vec<(Range<usize>, usize)>, Refusal> {
    Ok(plain_function_details(text, name, limits)?
        .into_iter()
        .map(|hit| (hit.range, hit.body_start))
        .collect())
}

/// Like [`plain_functions`], with counts from the same parsed syntax tree.
/// # Errors
/// Refuses invalid tokens, unsupported heads or exhausted limits.
pub fn plain_function_details(
    text: &str,
    name: &str,
    limits: Limits,
) -> Result<Vec<PlainFunction>, Refusal> {
    if text.len() > limits.max_bytes() {
        return Err(Refusal::TooLarge {
            bytes: text.len(),
            limit: limits.max_bytes(),
        });
    }
    let source = blank_preamble(text);
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(WORKER_STACK_BYTES)
            .spawn_scoped(scope, || locate(&source, name, limits))
            .map_err(|_| Refusal::Worker)?
            .join()
            .map_err(|_| Refusal::Worker)?
    })
}

fn locate(text: &str, name: &str, limits: Limits) -> Result<Vec<PlainFunction>, Refusal> {
    let stream = text
        .parse::<TokenStream>()
        .map_err(|_| Refusal::Lex { line: 0 })?;
    let mut tokens = stream.into_iter();
    let mut spans = Vec::new();
    while let Some(head) = tokens.next() {
        if !matches!(&head, TokenTree::Ident(id) if id == "pub") {
            continue;
        }
        let start = head.span().byte_range().start;
        if start > 0 && text.as_bytes().get(start - 1) != Some(&b'\n') {
            continue;
        }
        if !text
            .get(start..)
            .and_then(|s| s.strip_prefix("pub fn "))
            .and_then(|s| s.strip_prefix(name))
            .is_some_and(|s| s.trim_start().starts_with(['(', '<']))
        {
            continue;
        }
        let mut item = TokenStream::from(head);
        let mut end = None;
        for token in tokens.by_ref() {
            if let TokenTree::Group(g) = &token
                && g.delimiter() == Delimiter::Brace
            {
                end = Some((
                    g.span_close().byte_range().end,
                    g.span_open().byte_range().start,
                ));
            }
            item.extend([token]);
            if end.is_some() {
                break;
            }
        }
        let (end, open) = end.ok_or(Refusal::Syntax { line: 0 })?;
        nesting::check(&item, limits.max_nesting())?;
        let function: syn::ItemFn = syn::parse2(item).map_err(|_| Refusal::Syntax { line: 0 })?;
        if function.sig.ident != name || spans.len() >= limits.max_records() {
            return Err(Refusal::Syntax { line: 0 });
        }
        spans.push(PlainFunction {
            range: start..end,
            body_start: open,
            parameters: function.sig.inputs.len(),
            generics: function.sig.generics.params.len(),
        });
        if spans.len() == 2 {
            break;
        }
    }
    Ok(spans)
}
