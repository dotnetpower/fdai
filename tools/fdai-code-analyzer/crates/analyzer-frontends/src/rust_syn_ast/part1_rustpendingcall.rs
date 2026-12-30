// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_rustpendingcall` split from `rust_syn_ast`.

#[allow(unused_imports)]
use super::*;


pub const MAX_AST_DEPTH: usize = 128;

#[derive(Clone, Debug)]
pub struct RustPendingCall {
    pub call_node_id: u32,
    pub call_site_id: u32,
    pub callee_name: String,
    pub arg_nodes: Vec<u32>,
    pub lhs_node: Option<u32>,
    pub enclosing_fn: u32,
}

pub struct RustAstContext<'a> {
    pub edb: &'a mut CodeEdb,
    pub file_id: SymId,
    pub file_path: String,
    pub file_node: u32,
    pub current_fn_node: u32,
    pub current_fn_idx: Option<usize>,
    pub var_env: BTreeMap<String, u32>,
    pub bool_consts: BTreeMap<String, bool>,
    pub int_consts: BTreeMap<String, i64>,
    pub str_consts: BTreeMap<String, String>,
    pub map_key_nodes: BTreeMap<(String, String), u32>,
    pub vec_elem_nodes: BTreeMap<String, Vec<u32>>,
    pub guard_stack: Vec<SymId>,
    pub pending_calls: &'a mut Vec<RustPendingCall>,
    pub fn_by_bare: &'a mut BTreeMap<String, Vec<usize>>,
    pub fn_by_qual: &'a mut BTreeMap<String, usize>,
    pub next_call_site_id: &'a mut u32,
    pub in_test_scope: bool,
    pub ast_depth: usize,
    pub depth_exceeded: bool,
    pub current_impl_type: Option<String>,
    pub current_impl_trait: Option<String>,
}

pub(super) fn has_cfg_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        if a.path().is_ident("test") {
            return true;
        }
        if a.path().is_ident("cfg") {
            let mut is_test = false;
            let _ = a.parse_nested_meta(|meta| {
                if meta.path.is_ident("test") {
                    is_test = true;
                }
                Ok(())
            });
            return is_test;
        }
        false
    })
}

pub(super) fn has_route_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("get")
            || a.path().is_ident("post")
            || a.path().is_ident("put")
            || a.path().is_ident("delete")
            || a.path().is_ident("patch")
            || a.path().is_ident("route")
    })
}

pub(super) fn pat_explicit_type_name(pat: &Pat) -> Option<String> {
    if let Pat::Type(pt) = pat {
        if let syn::Type::Path(tp) = pt.ty.as_ref() {
            if let Some(last) = tp.path.segments.last() {
                let ident = last.ident.to_string();
                if ident == "Vec" {
                    if let syn::PathArguments::AngleBracketed(ab) = &last.arguments {
                        if let Some(syn::GenericArgument::Type(syn::Type::Path(inner))) =
                            ab.args.first()
                        {
                            let inner_s = inner
                                .path
                                .segments
                                .iter()
                                .map(|s| s.ident.to_string())
                                .collect::<Vec<_>>()
                                .join("::");
                            return Some(format!("Vec<{inner_s}>"));
                        }
                    }
                }
            }
            return Some(
                tp.path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            );
        }
    }
    None
}

pub(super) fn use_tree_to_string(tree: &syn::UseTree) -> String {
    match tree {
        syn::UseTree::Path(p) => format!("{}::{}", p.ident, use_tree_to_string(&p.tree)),
        syn::UseTree::Name(n) => n.ident.to_string(),
        syn::UseTree::Rename(r) => format!("{} as {}", r.ident, r.rename),
        syn::UseTree::Glob(_) => String::from("*"),
        syn::UseTree::Group(g) => {
            let items: Vec<String> = g.items.iter().map(use_tree_to_string).collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

pub(super) fn pat_ident_names(pat: &Pat, out: &mut Vec<String>) {
    match pat {
        Pat::Ident(pi) => out.push(pi.ident.to_string()),
        Pat::Tuple(pt) => {
            for elem in &pt.elems {
                pat_ident_names(elem, out);
            }
        }
        Pat::TupleStruct(pts) => {
            for elem in &pts.elems {
                pat_ident_names(elem, out);
            }
        }
        Pat::Struct(ps) => {
            for f in &ps.fields {
                pat_ident_names(&f.pat, out);
            }
        }
        Pat::Reference(pr) => pat_ident_names(&pr.pat, out),
        Pat::Type(pt) => pat_ident_names(&pt.pat, out),
        _ => {}
    }
}

pub(super) fn expr_to_compact_str(expr: &Expr) -> String {
    match expr {
        Expr::Path(p) => path_to_string(p),
        Expr::Lit(ExprLit { lit, .. }) => match lit {
            Lit::Str(s) => format!("\"{}\"", s.value()),
            Lit::ByteStr(bs) => format!("b\"{}\"", String::from_utf8_lossy(&bs.value())),
            Lit::Char(c) => format!("{:?}", c.value()),
            Lit::Int(i) => i.base10_digits().to_owned(),
            Lit::Float(f) => f.base10_digits().to_owned(),
            Lit::Bool(b) => b.value.to_string(),
            _ => String::from("<lit>"),
        },
        Expr::Field(ExprField { base, member, .. }) => {
            let m = match member {
                Member::Named(id) => id.to_string(),
                Member::Unnamed(idx) => idx.index.to_string(),
            };
            format!("{}.{m}", expr_to_compact_str(base))
        }
        Expr::Binary(ExprBinary { left, op, right, .. }) => {
            let op_s = match op {
                BinOp::Eq(_) => "==",
                BinOp::Ne(_) => "!=",
                BinOp::Lt(_) => "<",
                BinOp::Le(_) => "<=",
                BinOp::Gt(_) => ">",
                BinOp::Ge(_) => ">=",
                BinOp::And(_) => "&&",
                BinOp::Or(_) => "||",
                BinOp::Add(_) => "+",
                BinOp::Sub(_) => "-",
                BinOp::Mul(_) => "*",
                BinOp::Div(_) => "/",
                BinOp::Rem(_) => "%",
                BinOp::AddAssign(_) => "+=",
                BinOp::SubAssign(_) => "-=",
                BinOp::MulAssign(_) => "*=",
                BinOp::Shl(_) => "<<",
                BinOp::Shr(_) => ">>",
                BinOp::BitXor(_) => "^",
                _ => "?",
            };
            format!(
                "{} {op_s} {}",
                expr_to_compact_str(left),
                expr_to_compact_str(right)
            )
        }
        Expr::Unary(u) => {
            let op_s = match u.op {
                syn::UnOp::Deref(_) => "*",
                syn::UnOp::Not(_) => "!",
                syn::UnOp::Neg(_) => "-",
                _ => "!",
            };
            format!("{op_s}{}", expr_to_compact_str(&u.expr))
        }
        Expr::MethodCall(mc) => {
            let arg_s: Vec<String> = mc.args.iter().take(4).map(expr_to_compact_str).collect();
            let tf = mc
                .turbofish
                .as_ref()
                .map(|t| {
                    let args: Vec<String> = t
                        .args
                        .iter()
                        .take(2)
                        .map(|a| match a {
                            syn::GenericArgument::Type(syn::Type::Path(tp)) => tp
                                .path
                                .segments
                                .iter()
                                .map(|s| s.ident.to_string())
                                .collect::<Vec<_>>()
                                .join("::"),
                            _ => "_".to_owned(),
                        })
                        .collect();
                    format!("::<{}>", args.join(", "))
                })
                .unwrap_or_default();
            format!(
                "{}.{}{}({})",
                expr_to_compact_str(&mc.receiver),
                mc.method,
                tf,
                arg_s.join(", ")
            )
        }
        Expr::Call(c) => {
            let arg_s: Vec<String> = c.args.iter().take(4).map(expr_to_compact_str).collect();
            format!("{}({})", expr_to_compact_str(&c.func), arg_s.join(", "))
        }
        Expr::Paren(p) => expr_to_compact_str(&p.expr),
        Expr::Reference(r) => expr_to_compact_str(&r.expr),
        Expr::Let(el) => format!("let _ = {}", expr_to_compact_str(&el.expr)),
        Expr::Repeat(r) => format!(
            "[{}; {}]",
            expr_to_compact_str(&r.expr),
            expr_to_compact_str(&r.len)
        ),
        Expr::Array(a) => {
            let elems: Vec<String> = a.elems.iter().take(8).map(expr_to_compact_str).collect();
            format!("[{}]", elems.join(", "))
        }
        Expr::Cast(c) => {
            let ty_s = match c.ty.as_ref() {
                syn::Type::Path(tp) => tp
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
                syn::Type::Ptr(p) => {
                    if p.mutability.is_some() {
                        String::from("*mut _")
                    } else {
                        String::from("*const _")
                    }
                }
                _ => String::from("_"),
            };
            format!("{} as {ty_s}", expr_to_compact_str(&c.expr))
        }
        Expr::Range(rg) => {
            let start = rg.start.as_deref().map(expr_to_compact_str).unwrap_or_default();
            let end = rg.end.as_deref().map(expr_to_compact_str).unwrap_or_default();
            let sep = match rg.limits {
                syn::RangeLimits::HalfOpen(_) => "..",
                syn::RangeLimits::Closed(_) => "..=",
            };
            format!("{start}{sep}{end}")
        }
        Expr::Index(ix) => format!(
            "{}[{}]",
            expr_to_compact_str(&ix.expr),
            expr_to_compact_str(&ix.index)
        ),
        Expr::Struct(es) => {
            let ty = es
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            let flds: Vec<String> = es
                .fields
                .iter()
                .take(8)
                .map(|f| {
                    let m = match &f.member {
                        Member::Named(id) => id.to_string(),
                        Member::Unnamed(idx) => idx.index.to_string(),
                    };
                    format!("{m}: {}", expr_to_compact_str(&f.expr))
                })
                .collect();
            format!("{ty} {{ {} }}", flds.join(", "))
        }
        Expr::Macro(em) => {
            let mp = em
                .mac
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            format!("{mp}!({})", em.mac.tokens)
        }
        _ => String::from("<expr>"),
    }
}

pub(super) fn path_to_string(p: &ExprPath) -> String {
    p.path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

pub(super) fn rust_sanitizer_domains(callee: &str, full_snip: &str) -> Vec<&'static str> {
    let l = callee.to_ascii_lowercase();
    let s = full_snip.to_ascii_lowercase();
    let mut out = Vec::new();
    if l.contains("bind") || s.contains("sqlx::query") || l.contains("sql_escape") {
        out.push("sql");
    }
    if l.contains("canonicalize")
        || l.contains("starts_with")
        || l == "file_name"
        || l == "finish"
        || l.contains("safe_path")
        || l.contains("safe_upload_path")
    {
        out.push("path");
    }
    if l == "finish" || l.contains("sha256_hex") || l.contains("hash_for_log") {
        out.push("sql");
        out.push("xss");
        out.push("cmd");
    }
    if l.contains("escape_html")
        || l.contains("html_escape")
        || l.contains("encode_text")
        || (l == "replace" && (s.contains("&lt;") || s.contains("&amp;")))
    {
        out.push("xss");
    }
    if l.contains("validate_url")
        || l.contains("allowlist")
        || l.contains("reject_private")
        || l.contains("is_safe_relative")
        || l.contains("is_allowed_host")
    {
        out.push("ssrf");
        out.push("redirect");
    }
    if l.contains("escape_ldap") || l.contains("ldap_escape") {
        out.push("ldap");
    }
    if l.contains("safe_filter") || l.contains("sanitize_mongo") {
        out.push("nosql");
    }
    if l == "replace" && (s.contains("\\n") || s.contains("\\r")) {
        out.push("log");
    }
    if l == "parse"
        && (s.contains("i64")
            || s.contains("u64")
            || s.contains("usize")
            || s.contains("i32")
            || s.contains("u32")
            || s.contains("u16")
            || s.contains("i16")
            || s.contains("f64"))
    {
        out.push("sql");
        out.push("cmd");
        out.push("path");
        out.push("xss");
        out.push("ldap");
        out.push("nosql");
    }
    out
}

pub(super) fn block_always_returns(block: &syn::Block) -> bool {
    block.stmts.iter().any(|st| match st {
        Stmt::Expr(Expr::Return(_), _) => true,
        Stmt::Expr(Expr::Macro(em), _) => {
            em.mac
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "panic" || s.ident == "unreachable")
        }
        _ => false,
    })
}

pub(super) fn pat_is_const_literal_or_wild(pat: &Pat) -> bool {
    match pat {
        Pat::Lit(_) | Pat::Wild(_) => true,
        Pat::Or(po) => po.cases.iter().all(pat_is_const_literal_or_wild),
        Pat::Paren(pp) => pat_is_const_literal_or_wild(&pp.pat),
        Pat::Reference(pr) => pat_is_const_literal_or_wild(&pr.pat),
        _ => false,
    }
}

pub(super) fn is_pure_const_string_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(ExprLit { lit: Lit::Str(_), .. }) => true,
        Expr::Paren(p) => is_pure_const_string_expr(&p.expr),
        Expr::Reference(r) => is_pure_const_string_expr(&r.expr),
        Expr::MethodCall(mc) => {
            let m = mc.method.to_string();
            matches!(m.as_str(), "to_string" | "to_owned" | "into" | "as_str")
                && is_pure_const_string_expr(&mc.receiver)
        }
        Expr::Call(c) => {
            let fn_s = expr_to_compact_str(&c.func);
            (fn_s.ends_with("String::from") || fn_s.ends_with("PathBuf::from"))
                && c.args.len() == 1
                && c.args.first().is_some_and(is_pure_const_string_expr)
        }
        _ => false,
    }
}

pub(super) fn negate_guard(cond: &str) -> String {
    let t = cond.trim();
    if t.eq_ignore_ascii_case("true") {
        return String::from("false");
    }
    if t.eq_ignore_ascii_case("false") {
        return String::from("true");
    }
    if let Some((l, r)) = t.split_once("==") {
        return format!("{} != {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once("!=") {
        return format!("{} == {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once("<=") {
        return format!("{} > {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once(">=") {
        return format!("{} < {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once('<') {
        return format!("{} >= {}", l.trim(), r.trim());
    }
    if let Some((l, r)) = t.split_once('>') {
        return format!("{} <= {}", l.trim(), r.trim());
    }
    if let Some(inner) = t.strip_prefix('!') {
        return inner.trim().to_owned();
    }
    format!("!{t}")
}
