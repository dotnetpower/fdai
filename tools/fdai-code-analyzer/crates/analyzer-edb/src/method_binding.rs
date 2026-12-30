// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decides whether a method call can bind to a candidate function when only names are known.
//!
//! A bare method name says little: `payload.get("x")` on a JSON value and `Registry::get` share a
//! name and nothing else. Without this check every `.get(..)` in a repository flows into the one
//! `get` that happens to be defined there.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::schema::{CodeEdb, EdbNode, FunctionMeta, Language};

/// Separates the implementing type from the trait in a function node's owner key.
pub const OWNER_TRAIT_SEPARATOR: char = '|';

/// Method names shared by so many std and library types that the name alone never identifies a
/// repository function.
#[must_use]
pub fn is_ubiquitous_method_name(bare: &str) -> bool {
    matches!(
        bare,
        "len" | "is_empty" | "as_str" | "as_bytes" | "as_ref" | "as_mut" | "clone" | "to_string"
            | "to_owned" | "default" | "fmt" | "eq" | "cmp" | "hash" | "iter" | "into_iter" | "push"
            | "pop" | "clear" | "count" | "get" | "get_mut" | "set" | "insert" | "remove" | "contains"
            | "contains_key" | "entry" | "keys" | "values" | "extend" | "append" | "read" | "write"
            | "flush" | "lock" | "send" | "recv" | "next" | "take" | "replace" | "map" | "filter"
            | "find" | "join" | "split" | "trim" | "parse" | "into" | "from" | "new" | "build"
            | "load" | "store" | "status" | "output" | "close"
    )
}

/// Last identifier of a receiver expression, such as `ledger` in `self.ledger` or `store` in
/// `state.store()`.
fn receiver_ident(receiver: &str) -> &str {
    let r = receiver.split('(').next().unwrap_or(receiver).trim();
    r.rsplit(['.', ':', '&', '*', ' ']).next().unwrap_or(r)
}

fn contains_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    haystack.match_indices(word).any(|(at, _)| {
        !haystack[..at].chars().next_back().is_some_and(is_word)
            && !haystack[at + word.len()..].chars().next().is_some_and(is_word)
    })
}

fn receiver_names_owner(receiver: &str, owner: &str) -> bool {
    let ident = receiver_ident(receiver).replace('_', "").to_ascii_lowercase();
    ident.len() >= 4 && owner.to_ascii_lowercase().contains(&ident)
}

/// True when the Rust `call` could reach `candidate`. Calls in other languages and plain function
/// calls always pass: their scoping is decided by the caller. `only_candidate` says no other
/// function of the repository has this name, which settles it for a distinctive name.
#[must_use]
pub fn rust_method_call_may_bind(
    edb: &CodeEdb,
    call: &EdbNode,
    caller_src: &str,
    candidate: &FunctionMeta,
    only_candidate: bool,
) -> bool {
    if call.language != Language::Rust || edb.sym(call.type_name) != "MethodCall" {
        return true;
    }
    let owner_key = edb
        .nodes
        .get(candidate.fn_node_id as usize)
        .map_or("", |n| edb.sym(n.field_key));
    if owner_key.is_empty() {
        // A free function is never the target of `receiver.name(..)`.
        return false;
    }
    let bare = edb.sym(candidate.bare_name);
    let receiver = edb
        .sym(call.qual_name)
        .strip_suffix(bare)
        .and_then(|r| r.strip_suffix('.'))
        .unwrap_or("");
    let same_file = candidate.file_id == call.span.file_id;
    if receiver == "self" {
        return same_file;
    }
    let mut owners = owner_key.split(OWNER_TRAIT_SEPARATOR).filter(|o| !o.is_empty());
    if is_ubiquitous_method_name(bare) {
        return owners.any(|o| receiver_names_owner(receiver, o));
    }
    same_file
        || only_candidate
        || owners.any(|o| contains_word(caller_src, o) || receiver_names_owner(receiver, o))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{NodeKind, SourceSpan};

    #[test]
    fn method_call_binds_only_where_the_owner_type_is_in_play() {
        let mut edb = CodeEdb::new();
        let store_file = edb.intern("store.rs");
        let caller_file = edb.intern("caller.rs");
        let at = |file_id| SourceSpan { file_id, start_line: 1, start_col: 1, end_line: 1, end_col: 1 };
        let method = |edb: &mut CodeEdb, name: &str, owner: &str| {
            let id = edb.add_node(NodeKind::Function, Language::Rust, name, name, "Function", 0, at(store_file), "fn");
            let key = edb.intern(owner);
            if let Some(n) = edb.nodes.get_mut(id as usize) {
                n.field_key = key;
            }
            FunctionMeta {
                fn_node_id: id,
                language: Language::Rust,
                qual_name: edb.intern(name),
                bare_name: edb.intern(name),
                file_id: store_file,
                body_digest: String::new(),
                param_node_ids: Vec::new(),
                return_node_ids: Vec::new(),
                is_route_entry: false,
                has_auth_guard: false,
            }
        };
        let get = method(&mut edb, "get", "PackRegistry");
        let run = method(&mut edb, "run_statement", "PackRegistry|Runner");
        let free = method(&mut edb, "run_statement", "");
        let call = |edb: &mut CodeEdb, qual: &str, name: &str| {
            let id = edb.add_node(NodeKind::CallSite, Language::Rust, name, qual, "MethodCall", 0, at(caller_file), qual);
            edb.nodes[id as usize].clone()
        };
        let json_get = call(&mut edb, "payload.get", "get");
        let registry_get = call(&mut edb, "self.registry.get", "get");
        let run_call = call(&mut edb, "r.run_statement", "run_statement");

        assert!(!rust_method_call_may_bind(&edb, &json_get, "use PackRegistry;", &get, true));
        assert!(rust_method_call_may_bind(&edb, &registry_get, "", &get, true));
        assert!(rust_method_call_may_bind(&edb, &run_call, "fn f(r: &dyn Runner)", &run, false));
        assert!(!rust_method_call_may_bind(&edb, &run_call, "fn f(r: &Other)", &run, false));
        assert!(rust_method_call_may_bind(&edb, &run_call, "fn f(r: &Other)", &run, true));
        assert!(!rust_method_call_may_bind(&edb, &run_call, "PackRegistry", &free, false));
    }
}
