// SPDX-License-Identifier: Apache-2.0
//! Bounded top-level candidate lookup. Tokenize the file but build an AST only
//! for the selected item. Discovery must never imply complete module coverage.
use super::{WORKER_STACK_BYTES, blank_preamble, nesting};
use crate::{Limits, Refusal};
use proc_macro2::{Delimiter, TokenStream, TokenTree, token_stream::IntoIter};
use std::ops::Range;

const MAX_CANDIDATE_BRACES: usize = 8;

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
        let (function, end, open) = parse_candidate(&mut tokens, head, limits)?;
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

fn parse_candidate(
    tokens: &mut IntoIter,
    head: TokenTree,
    limits: Limits,
) -> Result<(syn::ItemFn, usize, usize), Refusal> {
    let mut item = TokenStream::from(head);
    let mut remaining_braces = MAX_CANDIDATE_BRACES;
    let mut could_start_header_group = false;
    for token in tokens {
        if let TokenTree::Group(group) = &token
            && group.delimiter() == Delimiter::Brace
        {
            let end = group.span_close().byte_range().end;
            let open = group.span_open().byte_range().start;
            item.extend([token]);
            nesting::check(&item, limits.max_nesting())?;

            remaining_braces -= 1;
            let retry = (could_start_header_group && remaining_braces > 0).then(|| item.clone());
            if let Ok(function) = syn::parse2(item) {
                return Ok((function, end, open));
            }
            item = retry.ok_or(Refusal::Syntax { line: 0 })?;
            could_start_header_group = false;
            continue;
        }

        // A semicolon outside a group cannot occur in a function signature.
        // Stop before crossing into a following item after a missing body.
        if matches!(&token, TokenTree::Punct(p) if p.as_char() == ';') {
            return Err(Refusal::Syntax { line: 0 });
        }
        // These can introduce const arguments or defaults and type macros.
        // Keep a retry prefix only when the brace could be part of the header.
        could_start_header_group =
            matches!(&token, TokenTree::Punct(p) if matches!(p.as_char(), '<' | ',' | '=' | '!'));
        item.extend([token]);
    }
    Err(Refusal::Syntax { line: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_body_after_const_argument_and_type_macro() {
        for header in [
            "pub fn f()",
            "pub fn f() -> Wrapper<{ 3 }>",
            "pub fn f<T>(value: T) -> Wrapper<ty! { T }, { 3 }> where T: Copy,",
            "pub fn f() -> ty! { u8 }",
        ] {
            let body = "{ loop {} }";
            let source = format!("// café\n{header} {body}\npub fn unrelated() {{}}\n");
            let hits = plain_function_details(&source, "f", Limits::default()).unwrap();
            let [hit] = hits.as_slice() else {
                panic!("expected one function, got {hits:?}");
            };
            assert_eq!(&source[hit.range.clone()], format!("{header} {body}"));
            assert_eq!(&source[hit.body_start..hit.range.end], body);
        }
    }

    #[test]
    fn refuses_incomplete_and_excessively_many_candidate_braces() {
        let limits = Limits::default();
        for incomplete in [
            "pub fn f() -> Wrapper<{ 3 }>",
            "pub fn f() -> Wrapper<{ 3 }>;\npub fn unrelated() {}",
            "pub fn f() -> Wrapper<{ 3 }> { let }\npub fn unrelated() {}",
        ] {
            assert_eq!(
                plain_function_details(incomplete, "f", limits),
                Err(Refusal::Syntax { line: 0 })
            );
        }

        let arguments = "{ 3 }, ".repeat(MAX_CANDIDATE_BRACES);
        let over_limit = format!("pub fn f() -> Wrapper<{arguments}> {{ loop {{}} }}");
        assert_eq!(
            plain_function_details(&over_limit, "f", limits),
            Err(Refusal::Syntax { line: 0 })
        );
    }

    #[test]
    fn checks_nesting_after_retrying_a_header_group() {
        let nested = format!("{}3{}", "(".repeat(40), ")".repeat(40));
        let source = format!("pub fn f() -> Wrapper<{{ 3 }}> {{ {nested} }}");
        let limits = Limits::narrowed(source.len(), 32, 2);
        assert_eq!(
            plain_function_details(&source, "f", limits),
            Err(Refusal::TooDeep { line: 1, limit: 32 })
        );
    }
}
