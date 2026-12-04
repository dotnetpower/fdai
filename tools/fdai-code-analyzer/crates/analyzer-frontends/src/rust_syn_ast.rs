//! Real Rust AST Extractor powered by `syn` (`#![forbid(unsafe_code)]`).
//!
//! Parses full Rust syntax trees (`ItemFn`, `ImplItemFn`, `ExprCall`, `ExprMethodCall`,
//! `ExprClosure`, `ExprIf` with negated `else` guards, `ExprField`, `ExprAssign`, `Local`,
//! `#[cfg(test)]` exclusion, and route attributes `#[get]`/`#[post]`) directly into `CodeEdb`.

use std::collections::BTreeMap;

use analyzer_edb::{
    sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId,
};
use syn::visit::{self, Visit};
use syn::{
    Attribute, BinOp, Expr, ExprAssign, ExprBinary, ExprCall, ExprClosure, ExprField, ExprIf,
    ExprIndex, ExprLit, ExprMatch, ExprMethodCall, ExprPath, ExprReturn, ExprStruct, FnArg,
    ImplItemFn, ItemConst, ItemFn, ItemMod, ItemStatic, ItemUse, Lit, Local, Member, Pat, Stmt,
};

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
    pub source_lines: Vec<String>,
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
}

fn has_cfg_test_attr(attrs: &[Attribute]) -> bool {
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

fn has_route_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("get")
            || a.path().is_ident("post")
            || a.path().is_ident("put")
            || a.path().is_ident("delete")
            || a.path().is_ident("patch")
            || a.path().is_ident("route")
    })
}

fn pat_explicit_type_name(pat: &Pat) -> Option<String> {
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

fn use_tree_to_string(tree: &syn::UseTree) -> String {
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

fn pat_ident_names(pat: &Pat, out: &mut Vec<String>) {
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

fn expr_to_compact_str(expr: &Expr) -> String {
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

fn path_to_string(p: &ExprPath) -> String {
    p.path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

fn rust_sanitizer_domains(callee: &str, full_snip: &str) -> Vec<&'static str> {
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

fn block_always_returns(block: &syn::Block) -> bool {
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

fn pat_is_const_literal_or_wild(pat: &Pat) -> bool {
    match pat {
        Pat::Lit(_) | Pat::Wild(_) => true,
        Pat::Or(po) => po.cases.iter().all(pat_is_const_literal_or_wild),
        Pat::Paren(pp) => pat_is_const_literal_or_wild(&pp.pat),
        Pat::Reference(pr) => pat_is_const_literal_or_wild(&pr.pat),
        _ => false,
    }
}

fn is_pure_const_string_expr(expr: &Expr) -> bool {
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

fn negate_guard(cond: &str) -> String {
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

impl<'a> RustAstContext<'a> {
    fn span_here(&self, line: u32) -> SourceSpan {
        SourceSpan {
            file_id: self.file_id,
            start_line: line.max(1),
            start_col: 1,
            end_line: line.max(1),
            end_col: 1,
        }
    }

    /// Maps a Rust function or call identifier to its real 1-based line number in the source file.
    fn find_line_for_ident(&self, needle: &str, start_from_line: u32) -> u32 {
        if needle.is_empty() {
            return start_from_line.max(1);
        }
        let start_idx = usize::try_from(start_from_line.saturating_sub(1)).unwrap_or(0);
        for (offset, line) in self.source_lines.iter().skip(start_idx).enumerate() {
            if line.contains(needle) {
                return u32::try_from(start_idx + offset + 1).unwrap_or(1);
            }
        }
        start_from_line.max(1)
    }

    fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        match expr {
            Expr::Lit(ExprLit { lit: Lit::Int(li), .. }) => li.base10_parse::<i64>().ok(),
            Expr::Path(p) => self.int_consts.get(&path_to_string(p)).copied(),
            Expr::Paren(p) => self.eval_const_int(&p.expr),
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => {
                self.eval_const_int(&u.expr).and_then(i64::checked_neg)
            }
            Expr::Binary(ExprBinary { left, op, right, .. }) => {
                let l = self.eval_const_int(left)?;
                let r = self.eval_const_int(right)?;
                match op {
                    BinOp::Add(_) => l.checked_add(r),
                    BinOp::Sub(_) => l.checked_sub(r),
                    BinOp::Mul(_) => l.checked_mul(r),
                    BinOp::Div(_) if r != 0 => l.checked_div(r),
                    BinOp::Rem(_) if r != 0 => l.checked_rem(r),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn eval_const_str(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Lit(ExprLit { lit: Lit::Str(s), .. }) => Some(s.value()),
            Expr::Path(p) => self.str_consts.get(&path_to_string(p)).cloned(),
            Expr::Paren(p) => self.eval_const_str(&p.expr),
            Expr::Reference(r) => self.eval_const_str(&r.expr),
            Expr::MethodCall(mc) => {
                let m = mc.method.to_string();
                if matches!(m.as_str(), "to_string" | "to_owned" | "as_str") {
                    self.eval_const_str(&mc.receiver)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn eval_const_bool(&self, expr: &Expr) -> Option<bool> {
        match expr {
            Expr::Lit(ExprLit { lit: Lit::Bool(b), .. }) => Some(b.value),
            Expr::Path(p) => self.bool_consts.get(&path_to_string(p)).copied(),
            Expr::Paren(p) => self.eval_const_bool(&p.expr),
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Not(_)) => {
                self.eval_const_bool(&u.expr).map(|v| !v)
            }
            Expr::Binary(ExprBinary { left, op, right, .. }) => {
                // Short-circuit boolean identities: `x && false == false`, `x || true == true`
                let lb = self.eval_const_bool(left);
                let rb = self.eval_const_bool(right);
                match op {
                    BinOp::And(_) => {
                        if lb == Some(false) || rb == Some(false) {
                            return Some(false);
                        }
                        if let (Some(l), Some(r)) = (lb, rb) {
                            return Some(l && r);
                        }
                    }
                    BinOp::Or(_) => {
                        if lb == Some(true) || rb == Some(true) {
                            return Some(true);
                        }
                        if let (Some(l), Some(r)) = (lb, rb) {
                            return Some(l || r);
                        }
                    }
                    _ => {}
                }
                if let (Some(l), Some(r)) = (self.eval_const_int(left), self.eval_const_int(right)) {
                    return match op {
                        BinOp::Eq(_) => Some(l == r),
                        BinOp::Ne(_) => Some(l != r),
                        BinOp::Lt(_) => Some(l < r),
                        BinOp::Le(_) => Some(l <= r),
                        BinOp::Gt(_) => Some(l > r),
                        BinOp::Ge(_) => Some(l >= r),
                        _ => None,
                    };
                }
                if let (Some(l), Some(r)) = (self.eval_const_str(left), self.eval_const_str(right)) {
                    return match op {
                        BinOp::Eq(_) => Some(l == r),
                        BinOp::Ne(_) => Some(l != r),
                        _ => None,
                    };
                }
                if let (Some(l), Some(r)) = (lb, rb) {
                    return match op {
                        BinOp::Eq(_) => Some(l == r),
                        BinOp::Ne(_) => Some(l != r),
                        _ => None,
                    };
                }
                None
            }
            _ => None,
        }
    }

    fn eval_expr(&mut self, expr: &Expr, line: u32) -> Option<u32> {
        if self.ast_depth >= MAX_AST_DEPTH {
            if !self.depth_exceeded {
                self.depth_exceeded = true;
                self.edb.add_coverage_limit(
                    "frontend.max_ast_depth_exceeded",
                    format!("Rust AST depth exceeded MAX_AST_DEPTH={MAX_AST_DEPTH} in {}", self.file_path),
                );
            }
            return None;
        }
        self.ast_depth += 1;
        let out = self.eval_expr_inner(expr, line);
        self.ast_depth -= 1;
        out
    }

    fn eval_expr_inner(&mut self, expr: &Expr, line: u32) -> Option<u32> {
        match expr {
            Expr::Path(p) => {
                let name = path_to_string(p);
                self.var_env.get(&name).copied()
            }
            Expr::Lit(ExprLit { lit, .. }) => {
                let text = expr_to_compact_str(expr);
                let id = self.edb.add_node(
                    NodeKind::Literal,
                    Language::Rust,
                    "lit",
                    &text,
                    "Literal",
                    self.current_fn_node,
                    self.span_here(line),
                    &text,
                );
                if let Some(n) = self.edb.nodes.get_mut(id as usize) {
                    n.is_constant_literal = true;
                }
                if let Lit::Int(li) = lit {
                    if let Ok(v) = li.base10_parse::<i64>() {
                        if let Some(n) = self.edb.nodes.get_mut(id as usize) {
                            n.int_range = Some((v, v));
                        }
                    }
                }
                Some(id)
            }
            Expr::Field(ExprField { base, member, .. }) => {
                let base_id = self.eval_expr(base, line)?;
                let field_name = match member {
                    Member::Named(id) => id.to_string(),
                    Member::Unnamed(idx) => idx.index.to_string(),
                };
                let snip = expr_to_compact_str(expr);
                let fa = self.edb.add_node(
                    NodeKind::FieldAccess,
                    Language::Rust,
                    &field_name,
                    &snip,
                    "FieldAccess",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(fa as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                self.edb.add_edge(
                    base_id,
                    fa,
                    EdgeKind::FieldLoad,
                    &field_name,
                    0,
                    "",
                    SemanticTier::TierAPureRust,
                );
                Some(fa)
            }
            Expr::Call(ExprCall { func, args, .. }) => {
                let callee = expr_to_compact_str(func);
                let snip = expr_to_compact_str(expr);
                let cs_id = *self.next_call_site_id;
                *self.next_call_site_id = self.next_call_site_id.saturating_add(1);
                let call_node = self.edb.add_node(
                    NodeKind::CallSite,
                    Language::Rust,
                    &callee,
                    &callee,
                    "Call",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                let mut sans: Vec<SymId> = rust_sanitizer_domains(&callee, &snip)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                // If an enclosing early-return/if allowlist guard (`allowed.contains(...)`) is active,
                // mark filesystem/command/sql sinks under that guard as domain-sanitized!
                let has_active_allowlist_guard = self.guard_stack.iter().any(|&g| {
                    let gl = self.edb.sym(g).to_ascii_lowercase();
                    (gl.contains("allowed") && gl.contains(".contains("))
                        || gl.contains("matches!(ext")
                        || gl.contains("canonicalize")
                        || gl.contains("is_alphanumeric")
                        || gl.contains("is_safe")
                        || gl.contains("contains(\"..\")")
                });
                if has_active_allowlist_guard {
                    for d in ["path", "sql", "cmd"] {
                        let ds = self.edb.intern(d);
                        if !sans.contains(&ds) {
                            sans.push(ds);
                        }
                    }
                }
                if let Some(n) = self.edb.nodes.get_mut(call_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }
                let mut arg_nodes = Vec::with_capacity(args.len());
                let is_fs_write_call = callee.ends_with("fs::write") || callee == "write";
                for (a_idx, a) in args.iter().enumerate() {
                    if let Some(aid) = self.eval_expr(a, line) {
                        // For `std::fs::write(path, contents)`, only arg 0 (`path`) controls the
                        // filesystem path; arg 1 (`contents`) must NOT taint path-traversal/upload sinks.
                        if !is_fs_write_call || a_idx == 0 {
                            self.edb.add_edge(
                                aid,
                                call_node,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                            arg_nodes.push(aid);
                        }
                    }
                }
                self.pending_calls.push(RustPendingCall {
                    call_node_id: call_node,
                    call_site_id: cs_id,
                    callee_name: callee,
                    arg_nodes,
                    lhs_node: Some(call_node),
                    enclosing_fn: self.current_fn_node,
                });
                Some(call_node)
            }
            Expr::MethodCall(ExprMethodCall {
                receiver,
                method,
                args,
                ..
            }) => {
                let recv_id = self.eval_expr(receiver, line);
                let mname = method.to_string();
                let snip = expr_to_compact_str(expr);
                let cs_id = *self.next_call_site_id;
                *self.next_call_site_id = self.next_call_site_id.saturating_add(1);
                let call_node = self.edb.add_node(
                    NodeKind::CallSite,
                    Language::Rust,
                    &mname,
                    &format!("{}.{mname}", expr_to_compact_str(receiver)),
                    "MethodCall",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                let mut sans: Vec<SymId> = rust_sanitizer_domains(&mname, &snip)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                // Preserve `is_constant_literal` across `.to_string()`/`.to_owned()`/`.as_str()` on pure string literals!
                let recv_is_const_lit = recv_id
                    .and_then(|rid| self.edb.nodes.get(rid as usize))
                    .is_some_and(|rn| rn.is_constant_literal);
                if recv_is_const_lit
                    && matches!(
                        mname.as_str(),
                        "to_string"
                            | "to_owned"
                            | "as_str"
                            | "as_deref"
                            | "clone"
                            | "into"
                            | "unwrap"
                            | "expect"
                            | "unwrap_or"
                            | "unwrap_or_default"
                    )
                {
                    if let Some(n) = self.edb.nodes.get_mut(call_node as usize) {
                        n.is_constant_literal = true;
                    }
                }
                // Inherit receiver sanitizer domains across Rust Option/Result/String wrapper methods
                // (e.g., `Path::new(&f).file_name().and_then(...).unwrap_or("")`, `raw.parse().unwrap_or(1).max(1)`)
                if matches!(
                    mname.as_str(),
                    "and_then"
                        | "map"
                        | "unwrap"
                        | "unwrap_or"
                        | "unwrap_or_else"
                        | "unwrap_or_default"
                        | "expect"
                        | "ok"
                        | "as_str"
                        | "as_deref"
                        | "to_str"
                        | "to_string"
                        | "to_owned"
                        | "to_lowercase"
                        | "to_uppercase"
                        | "trim"
                        | "clone"
                        | "into"
                        | "max"
                        | "min"
                        | "clamp"
                ) {
                    if let Some(rid) = recv_id {
                        if let Some(rn) = self.edb.nodes.get(rid as usize) {
                            for &d in &rn.sanitizer_domains {
                                if !sans.contains(&d) {
                                    sans.push(d);
                                }
                            }
                        }
                    }
                }
                if let Some(n) = self.edb.nodes.get_mut(call_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }
                let mut arg_nodes = Vec::new();
                let recv_str = expr_to_compact_str(receiver);
                // Key-sensitive HashMap container modeling (`map.insert("k", v)` / `map.get("k")`):
                // prevents unrelated keys in the same HashMap from cross-tainting each other!
                if mname == "insert" && args.len() >= 2 {
                    if let (Some(k), Some(vid)) =
                        (self.eval_const_str(&args[0]), self.eval_expr(&args[1], line))
                    {
                        self.map_key_nodes.insert((recv_str.clone(), k), vid);
                        arg_nodes.push(vid);
                        if let Some(rid) = recv_id {
                            arg_nodes.push(rid);
                        }
                        self.pending_calls.push(RustPendingCall {
                            call_node_id: call_node,
                            call_site_id: cs_id,
                            callee_name: mname,
                            arg_nodes,
                            lhs_node: Some(call_node),
                            enclosing_fn: self.current_fn_node,
                        });
                        return Some(call_node);
                    }
                }
                if mname == "get" && args.len() == 1 {
                    if let Some(k) = self.eval_const_str(&args[0]) {
                        if let Some(&val_nid) = self.map_key_nodes.get(&(recv_str.clone(), k)) {
                            self.edb.add_edge(
                                val_nid,
                                call_node,
                                EdgeKind::ContainerGet,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                            self.edb.add_edge(
                                val_nid,
                                call_node,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                            if let Some(val_n) = self.edb.nodes.get(val_nid as usize).cloned() {
                                if val_n.is_constant_literal {
                                    if let Some(cn) = self.edb.nodes.get_mut(call_node as usize) {
                                        cn.is_constant_literal = true;
                                    }
                                }
                            }
                            return Some(call_node);
                        }
                    }
                    if let Some(idx_i) = self.eval_const_int(&args[0]) {
                        if let Ok(ui) = usize::try_from(idx_i) {
                            if let Some(&val_nid) =
                                self.vec_elem_nodes.get(&recv_str).and_then(|v| v.get(ui))
                            {
                                self.edb.add_edge(
                                    val_nid,
                                    call_node,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                                if let Some(val_n) = self.edb.nodes.get(val_nid as usize).cloned() {
                                    if val_n.is_constant_literal {
                                        if let Some(cn) = self.edb.nodes.get_mut(call_node as usize) {
                                            cn.is_constant_literal = true;
                                        }
                                    }
                                }
                                return Some(call_node);
                            }
                        }
                    }
                }
                // Index-sensitive Vec container modeling (`push`, `pop`, `remove(const_idx)`)
                if mname == "push" && args.len() == 1 {
                    if let Some(aid) = self.eval_expr(&args[0], line) {
                        self.vec_elem_nodes.entry(recv_str.clone()).or_default().push(aid);
                        if let Some(rid) = recv_id {
                            self.edb.add_edge(aid, rid, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                        return Some(call_node);
                    }
                }
                if mname == "pop" && args.is_empty() {
                    if let Some(v) = self.vec_elem_nodes.get_mut(&recv_str) {
                        v.pop();
                    }
                    return Some(call_node);
                }
                if mname == "remove" && args.len() == 1 {
                    if let Some(idx_i) = self.eval_const_int(&args[0]) {
                        if let Ok(ui) = usize::try_from(idx_i) {
                            if let Some(v) = self.vec_elem_nodes.get_mut(&recv_str) {
                                if ui < v.len() {
                                    v.remove(ui);
                                }
                            }
                        }
                    }
                    return Some(call_node);
                }
                if let Some(rid) = recv_id {
                    self.edb.add_edge(
                        rid,
                        call_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                    arg_nodes.push(rid);
                }
                for a in args {
                    if let Some(aid) = self.eval_expr(a, line) {
                        self.edb.add_edge(
                            aid,
                            call_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                        // Container push (`vec.push(tainted)`): propagate element taint onto receiver container
                        if mname == "push" {
                            if let Some(rid) = recv_id {
                                self.edb.add_edge(
                                    aid,
                                    rid,
                                    EdgeKind::DefUse,
                                    "",
                                    0,
                                    "",
                                    SemanticTier::TierAPureRust,
                                );
                            }
                        }
                        arg_nodes.push(aid);
                    }
                }
                self.pending_calls.push(RustPendingCall {
                    call_node_id: call_node,
                    call_site_id: cs_id,
                    callee_name: mname,
                    arg_nodes,
                    lhs_node: Some(call_node),
                    enclosing_fn: self.current_fn_node,
                });
                Some(call_node)
            }
            Expr::Macro(em) => self.eval_macro(&em.mac, line),
            Expr::Binary(ExprBinary { left, op, right, .. }) => {
                let l_id = self.eval_expr(left, line);
                let r_id = self.eval_expr(right, line);
                let snip = expr_to_compact_str(expr);
                let b_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "binop",
                    &snip,
                    "Binary",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(b_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(l) = l_id {
                    self.edb.add_edge(l, b_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(r) = r_id {
                    self.edb.add_edge(r, b_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                // Propagate constant integer addition/subtraction ranges
                if let (Some(li), Some(ri)) = (
                    l_id.and_then(|id| self.edb.nodes.get(id as usize)).and_then(|n| n.int_range),
                    r_id.and_then(|id| self.edb.nodes.get(id as usize)).and_then(|n| n.int_range),
                ) {
                    let range = match op {
                        BinOp::Add(_) => Some((li.0.saturating_add(ri.0), li.1.saturating_add(ri.1))),
                        BinOp::Sub(_) => Some((li.0.saturating_sub(ri.1), li.1.saturating_sub(ri.0))),
                        _ => None,
                    };
                    if let Some(n) = self.edb.nodes.get_mut(b_node as usize) {
                        n.int_range = range;
                    }
                }
                Some(b_node)
            }
            Expr::Reference(r) => self.eval_expr(&r.expr, line),
            Expr::Unary(u) => {
                let inner = self.eval_expr(&u.expr, line);
                match u.op {
                    syn::UnOp::Neg(_) => {
                        let snip = expr_to_compact_str(expr);
                        let un = self.edb.add_node(
                            NodeKind::Expr,
                            Language::Rust,
                            "neg",
                            &snip,
                            "UnaryNeg",
                            self.current_fn_node,
                            self.span_here(line),
                            &snip,
                        );
                        if let Some(n) = self.edb.nodes.get_mut(un as usize) {
                            n.active_guards = self.guard_stack.clone();
                        }
                        if let Some(iid) = inner {
                            self.edb.add_edge(iid, un, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                        Some(un)
                    }
                    syn::UnOp::Deref(_) => {
                        let snip = expr_to_compact_str(expr);
                        if snip.contains("*const") || snip.contains("*mut") {
                            let dn = self.edb.add_node(
                                NodeKind::Expr,
                                Language::Rust,
                                "raw_deref",
                                &snip,
                                "RawPtrDeref",
                                self.current_fn_node,
                                self.span_here(line),
                                &snip,
                            );
                            if let Some(n) = self.edb.nodes.get_mut(dn as usize) {
                                n.active_guards = self.guard_stack.clone();
                            }
                            if let Some(iid) = inner {
                                self.edb.add_edge(iid, dn, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                            }
                            Some(dn)
                        } else {
                            inner
                        }
                    }
                    _ => inner,
                }
            }
            Expr::Paren(p) => self.eval_expr(&p.expr, line),
            Expr::Try(t) => self.eval_expr(&t.expr, line),
            Expr::Await(a) => self.eval_expr(&a.base, line),
            Expr::Cast(c) => {
                let inner = self.eval_expr(&c.expr, line);
                let snip = expr_to_compact_str(expr);
                let cast_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "cast",
                    &snip,
                    "CastExpr",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(cast_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(iid) = inner {
                    self.edb.add_edge(
                        iid,
                        cast_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                Some(cast_node)
            }
            Expr::Closure(ExprClosure { inputs, body, .. }) => {
                let cl_node = self.edb.add_node(
                    NodeKind::Function,
                    Language::Rust,
                    "closure",
                    &format!("{}::closure", self.file_path),
                    "Closure",
                    self.current_fn_node,
                    self.span_here(line),
                    "closure",
                );
                // Capture outer vars into closure
                let saved_env = self.var_env.clone();
                for inp in inputs {
                    let mut names = Vec::new();
                    pat_ident_names(inp, &mut names);
                    for nm in names {
                        let p = self.edb.add_node(
                            NodeKind::Param,
                            Language::Rust,
                            &nm,
                            &nm,
                            "ClosureParam",
                            cl_node,
                            self.span_here(line),
                            &nm,
                        );
                        self.var_env.insert(nm, p);
                    }
                }
                if let Some(body_id) = self.eval_expr(body, line) {
                    self.edb.add_edge(
                        body_id,
                        cl_node,
                        EdgeKind::ClosureCapture,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                self.var_env = saved_env;
                Some(cl_node)
            }
            Expr::If(ExprIf {
                cond,
                then_branch,
                else_branch,
                ..
            }) => {
                // Evaluate `cond` itself so calls, secrets, or `unsafe` blocks inside `if <cond>`
                // are NEVER invisible to security rules (`Project Aegis Core 9.0` / `R2A-09`)!
                let _ = self.eval_expr(cond, line);
                let const_branch = self.eval_const_bool(cond);
                let cond_str = expr_to_compact_str(cond);
                let mut then_val = None;
                let mut else_val = None;
                if const_branch != Some(false) {
                    let g_true = self.edb.intern(&cond_str);
                    self.guard_stack.push(g_true);
                    for (i, st) in then_branch.stmts.iter().enumerate() {
                        then_val = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                    }
                    self.guard_stack.pop();
                }

                if let Some((_, else_expr)) = else_branch {
                    if const_branch != Some(true) {
                        let g_false = self.edb.intern(&negate_guard(&cond_str));
                        self.guard_stack.push(g_false);
                        else_val = self.eval_expr(else_expr, line + 1);
                        self.guard_stack.pop();
                    }
                } else if const_branch.is_none() && block_always_returns(then_branch) {
                    // Early-return guard: `if !valid { return bad_request(...); }` establishes `valid` for subsequent statements!
                    let post_guard = self.edb.intern(&negate_guard(&cond_str));
                    self.guard_stack.push(post_guard);
                }
                match const_branch {
                    Some(true) => then_val,
                    Some(false) => else_val,
                    None => then_val.or(else_val),
                }
            }
            Expr::Block(b) => {
                let mut last = None;
                for (i, st) in b.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::Unsafe(u) => {
                let u_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "unsafe_block",
                    &format!("{}::unsafe", self.file_path),
                    "UnsafeBlock",
                    self.current_fn_node,
                    self.span_here(line),
                    "unsafe { ... }",
                );
                if let Some(n) = self.edb.nodes.get_mut(u_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                let mut last = None;
                for (i, st) in u.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last.or(Some(u_node))
            }
            Expr::Match(ExprMatch { expr: scrut, arms, .. }) => {
                let scrut_id = self.eval_expr(scrut, line);
                // Detect literal-allowlist match (`match x { "a" | "b" => ..., _ => "default" }`):
                // every non-wildcard arm matches only string/int/char literals and wildcard returns a constant.
                let is_literal_allowlist_match = arms.len() >= 2
                    && arms.iter().all(|arm| pat_is_const_literal_or_wild(&arm.pat))
                    && arms.iter().any(|arm| !matches!(arm.pat, Pat::Wild(_)))
                    && arms
                        .iter()
                        .filter(|arm| matches!(arm.pat, Pat::Wild(_)))
                        .all(|arm| {
                            is_pure_const_string_expr(&arm.body)
                                || matches!(arm.body.as_ref(), Expr::Return(_) | Expr::Lit(_) | Expr::Path(_))
                        });
                let mut last = None;
                for (ai, arm) in arms.iter().enumerate() {
                    let arm_line = line.saturating_add(u32::try_from(ai + 1).unwrap_or(1));
                    let saved_env = self.var_env.clone();
                    let mut pnames = Vec::new();
                    pat_ident_names(&arm.pat, &mut pnames);
                    for nm in pnames {
                        let pn = self.edb.add_node(
                            NodeKind::Var,
                            Language::Rust,
                            &nm,
                            &format!("{}::{nm}", self.file_path),
                            "MatchBind",
                            self.current_fn_node,
                            self.span_here(arm_line),
                            &nm,
                        );
                        if let Some(sid) = scrut_id {
                            self.edb.add_edge(
                                sid,
                                pn,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                        self.var_env.insert(nm, pn);
                    }
                    if let Some((_, g)) = &arm.guard {
                        let _ = self.eval_expr(g, arm_line);
                    }
                    let arm_val = self.eval_expr(&arm.body, arm_line);
                    if !matches!(arm.body.as_ref(), Expr::Return(_)) {
                        last = arm_val.or(last);
                    }
                    self.var_env = saved_env;
                }
                if is_literal_allowlist_match {
                    let safe_node = self.edb.add_node(
                        NodeKind::Literal,
                        Language::Rust,
                        "allowlist_match",
                        &format!("{}::allowlist_match", self.file_path),
                        "AllowlistMatch",
                        self.current_fn_node,
                        self.span_here(line),
                        "allowlist_match",
                    );
                    if let Some(n) = self.edb.nodes.get_mut(safe_node as usize) {
                        n.is_constant_literal = true;
                    }
                    return Some(safe_node);
                }
                last.or(scrut_id)
            }
            Expr::Struct(ExprStruct { path, fields, rest, .. }) => {
                let ty = path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::");
                let snip = expr_to_compact_str(expr);
                let s_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    &ty,
                    &ty,
                    "StructLit",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(s_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                for f in fields {
                    let fname = match &f.member {
                        Member::Named(id) => id.to_string(),
                        Member::Unnamed(idx) => idx.index.to_string(),
                    };
                    if let Some(fid) = self.eval_expr(&f.expr, line) {
                        self.edb.add_edge(
                            fid,
                            s_node,
                            EdgeKind::FieldStore,
                            &fname,
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                        self.edb.add_edge(
                            fid,
                            s_node,
                            EdgeKind::DefUse,
                            &fname,
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                if let Some(r) = rest {
                    let _ = self.eval_expr(r, line);
                }
                Some(s_node)
            }
            Expr::Index(ExprIndex { expr: base, index, .. }) => {
                // Index-sensitive Vec lookup (`&vec[0]`) when elements were statically tracked!
                let base_str = expr_to_compact_str(base);
                if let Some(idx_i) = self.eval_const_int(index) {
                    if let Ok(ui) = usize::try_from(idx_i) {
                        if let Some(&elem_id) =
                            self.vec_elem_nodes.get(&base_str).and_then(|v| v.get(ui))
                        {
                            return Some(elem_id);
                        }
                    }
                }
                let b_id = self.eval_expr(base, line);
                let i_id = self.eval_expr(index, line);
                let snip = expr_to_compact_str(expr);
                let ix_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "index",
                    &snip,
                    "IndexExpr",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(ix_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(bid) = b_id {
                    self.edb.add_edge(bid, ix_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(iid) = i_id {
                    self.edb.add_edge(iid, ix_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                Some(ix_node)
            }
            Expr::Let(el) => self.eval_expr(&el.expr, line),
            Expr::Array(ea) => {
                let arr_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "array",
                    "[array]",
                    "ArrayLit",
                    self.current_fn_node,
                    self.span_here(line),
                    "[array]",
                );
                if let Some(n) = self.edb.nodes.get_mut(arr_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                for elem in &ea.elems {
                    if let Some(eid) = self.eval_expr(elem, line) {
                        self.edb.add_edge(
                            eid,
                            arr_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                Some(arr_node)
            }
            Expr::Repeat(er) => {
                let snip = expr_to_compact_str(expr);
                let rep_node = self.edb.add_node(
                    NodeKind::Expr,
                    Language::Rust,
                    "repeat",
                    &snip,
                    "RepeatExpr",
                    self.current_fn_node,
                    self.span_here(line),
                    &snip,
                );
                if let Some(n) = self.edb.nodes.get_mut(rep_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(eid) = self.eval_expr(&er.expr, line) {
                    self.edb.add_edge(eid, rep_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                if let Some(lid) = self.eval_expr(&er.len, line) {
                    self.edb.add_edge(lid, rep_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                }
                Some(rep_node)
            }
            Expr::Async(a) => {
                let mut last = None;
                for (i, st) in a.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::ForLoop(fl) => {
                let iter_id = self.eval_expr(&fl.expr, line);
                let saved_env = self.var_env.clone();
                let mut pnames = Vec::new();
                pat_ident_names(&fl.pat, &mut pnames);
                for nm in pnames {
                    let pn = self.edb.add_node(
                        NodeKind::Var,
                        Language::Rust,
                        &nm,
                        &format!("{}::{nm}", self.file_path),
                        "ForBind",
                        self.current_fn_node,
                        self.span_here(line),
                        &nm,
                    );
                    if let Some(iid) = iter_id {
                        self.edb.add_edge(iid, pn, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                    }
                    self.var_env.insert(nm, pn);
                }
                let mut last = None;
                for (i, st) in fl.body.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                self.var_env = saved_env;
                last
            }
            Expr::While(w) => {
                let _ = self.eval_expr(&w.cond, line);
                let mut last = None;
                for (i, st) in w.body.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::Return(ExprReturn { expr: ret_expr, .. }) => {
                let ret_node = self.edb.add_node(
                    NodeKind::Return,
                    Language::Rust,
                    "return",
                    &format!("{}::ret", self.file_path),
                    "Return",
                    self.current_fn_node,
                    self.span_here(line),
                    "return",
                );
                if let Some(n) = self.edb.nodes.get_mut(ret_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                }
                if let Some(re) = ret_expr {
                    if let Some(vid) = self.eval_expr(re, line) {
                        self.edb.add_edge(
                            vid,
                            ret_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                if let Some(fidx) = self.current_fn_idx {
                    if let Some(fm) = self.edb.functions.get_mut(fidx) {
                        fm.return_node_ids.push(ret_node);
                    }
                }
                Some(ret_node)
            }
            Expr::Assign(ExprAssign { left, right, .. }) => {
                let rhs_id = self.eval_expr(right, line);
                if let Expr::Field(ExprField { base, member, .. }) = left.as_ref() {
                    let field_name = match member {
                        Member::Named(id) => id.to_string(),
                        Member::Unnamed(idx) => idx.index.to_string(),
                    };
                    if let Some(base_id) = self.eval_expr(base, line) {
                        if let Some(rid) = rhs_id {
                            self.edb.add_edge(
                                rid,
                                base_id,
                                EdgeKind::FieldStore,
                                &field_name,
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                } else if let Expr::Path(p) = left.as_ref() {
                    let var_name = path_to_string(p);
                    if let Some(bv) = self.eval_const_bool(right) {
                        self.bool_consts.insert(var_name.clone(), bv);
                    } else {
                        self.bool_consts.remove(&var_name);
                    }
                    if let Some(iv) = self.eval_const_int(right) {
                        self.int_consts.insert(var_name.clone(), iv);
                    } else {
                        self.int_consts.remove(&var_name);
                    }
                    if is_pure_const_string_expr(right)
                        || self.eval_const_int(right).is_some()
                        || self.eval_const_str(right).is_some()
                    {
                        // Kill-set constant override: reassigning `p = "default.txt".to_string()` or `b = 2`
                        // replaces the tainted variable with a fresh constant literal node.
                        let c_text = expr_to_compact_str(right);
                        let c_node = self.edb.add_node(
                            NodeKind::Literal,
                            Language::Rust,
                            &var_name,
                            &format!("{}::{var_name}", self.file_path),
                            "Literal",
                            self.current_fn_node,
                            self.span_here(line),
                            &c_text,
                        );
                        if let Some(n) = self.edb.nodes.get_mut(c_node as usize) {
                            n.is_constant_literal = true;
                        }
                        self.var_env.insert(var_name, c_node);
                        return Some(c_node);
                    }
                    if let Some(rid) = rhs_id {
                        self.var_env.insert(var_name, rid);
                    }
                } else {
                    let _ = self.eval_expr(left, line);
                }
                rhs_id
            }
            _ => None,
        }
    }

    fn eval_stmt(&mut self, stmt: &Stmt, line: u32) -> Option<u32> {
        match stmt {
            Stmt::Local(Local { pat, init, .. }) => {
                let rhs_id = init.as_ref().and_then(|i| self.eval_expr(&i.expr, line));
                let mut names = Vec::new();
                pat_ident_names(pat, &mut names);
                let rhs_compact = init.as_ref().map(|i| expr_to_compact_str(&i.expr));
                // Preserve discarded bindings (`let _ = csrf_token_matches(...)`) as an explicit
                // EDB node so security rules can detect ignored validation results (CWE-352/CWE-252)!
                if names.is_empty() && matches!(pat, Pat::Wild(_)) {
                    if let Some(ref rc) = rhs_compact {
                        let w_node = self.edb.add_node(
                            NodeKind::Var,
                            Language::Rust,
                            "_",
                            &format!("{}::_", self.file_path),
                            "WildBind",
                            self.current_fn_node,
                            self.span_here(line),
                            &format!("let _ = {rc}"),
                        );
                        if let Some(rid) = rhs_id {
                            self.edb.add_edge(rid, w_node, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
                        }
                    }
                }
                let explicit_ty = pat_explicit_type_name(pat);
                let rhs_const_bool = init.as_ref().and_then(|i| self.eval_const_bool(&i.expr));
                let rhs_const_int = init.as_ref().and_then(|i| self.eval_const_int(&i.expr));
                let rhs_const_str = init.as_ref().and_then(|i| self.eval_const_str(&i.expr));
                let rhs_is_const_str =
                    init.as_ref().is_some_and(|i| is_pure_const_string_expr(&i.expr));
                let rhs_is_const_val = rhs_is_const_str || rhs_const_int.is_some() || rhs_const_bool.is_some();
                let is_numeric_ty = explicit_ty.as_deref().is_some_and(|t| {
                    matches!(
                        t,
                        "bool"
                            | "u8"
                            | "u16"
                            | "u32"
                            | "u64"
                            | "usize"
                            | "i8"
                            | "i16"
                            | "i32"
                            | "i64"
                            | "isize"
                            | "f32"
                            | "f64"
                            | "Vec<u8>"
                            | "Vec<u16>"
                            | "Vec<u32>"
                            | "Vec<u64>"
                            | "Vec<usize>"
                            | "Vec<i32>"
                            | "Vec<i64>"
                    )
                });
                for nm in names {
                    if let Some(bv) = rhs_const_bool {
                        self.bool_consts.insert(nm.clone(), bv);
                    } else {
                        self.bool_consts.remove(&nm);
                    }
                    if let Some(iv) = rhs_const_int {
                        self.int_consts.insert(nm.clone(), iv);
                    } else {
                        self.int_consts.remove(&nm);
                    }
                    if let Some(ref sv) = rhs_const_str {
                        self.str_consts.insert(nm.clone(), sv.clone());
                    } else {
                        self.str_consts.remove(&nm);
                    }
                    let var_snip = match (&explicit_ty, rhs_compact.as_deref()) {
                        (Some(t), Some(r)) => format!("let {nm}: {t} = {r}"),
                        (None, Some(r)) => format!("let {nm} = {r}"),
                        (Some(t), None) => format!("let {nm}: {t}"),
                        (None, None) => nm.clone(),
                    };
                    let var_node = self.edb.add_node(
                        NodeKind::Var,
                        Language::Rust,
                        &nm,
                        &format!("{}::{nm}", self.file_path),
                        explicit_ty.as_deref().unwrap_or("Var"),
                        self.current_fn_node,
                        self.span_here(line),
                        &var_snip,
                    );
                    if rhs_is_const_val {
                        if let Some(n) = self.edb.nodes.get_mut(var_node as usize) {
                            n.is_constant_literal = true;
                        }
                    }
                    if is_numeric_ty {
                        let numeric_sans: Vec<SymId> = ["sql", "cmd", "path", "xss", "ldap", "nosql"]
                            .into_iter()
                            .map(|d| self.edb.intern(d))
                            .collect();
                        if let Some(n) = self.edb.nodes.get_mut(var_node as usize) {
                            for d in numeric_sans {
                                if !n.sanitizer_domains.contains(&d) {
                                    n.sanitizer_domains.push(d);
                                }
                            }
                        }
                    }
                    if let Some(rid) = rhs_id {
                        if let Some(rhs_n) = self.edb.nodes.get(rid as usize).cloned() {
                            if let Some(n) = self.edb.nodes.get_mut(var_node as usize) {
                                n.active_guards = self.guard_stack.clone();
                                for d in rhs_n.sanitizer_domains {
                                    if !n.sanitizer_domains.contains(&d) {
                                        n.sanitizer_domains.push(d);
                                    }
                                }
                                if rhs_n.is_constant_literal {
                                    n.is_constant_literal = true;
                                }
                                n.int_range = rhs_n.int_range;
                            }
                        }
                        if !rhs_is_const_str {
                            self.edb.add_edge(
                                rid,
                                var_node,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                    self.var_env.insert(nm, var_node);
                }
                rhs_id
            }
            Stmt::Expr(expr, _) => self.eval_expr(expr, line),
            Stmt::Macro(sm) => self.eval_macro(&sm.mac, line),
            _ => None,
        }
    }

    fn eval_macro(&mut self, mac: &syn::Macro, line: u32) -> Option<u32> {
        let mpath = mac
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
        let tokens_str = mac.tokens.to_string();
        let mac_node = self.edb.add_node(
            NodeKind::Expr,
            Language::Rust,
            &mpath,
            &format!("{mpath}!"),
            "Macro",
            self.current_fn_node,
            self.span_here(line),
            &format!("{mpath}!({tokens_str})"),
        );
        if let Some(n) = self.edb.nodes.get_mut(mac_node as usize) {
            n.active_guards = self.guard_stack.clone();
        }
        // Parse macro argument expressions via `syn` so inline calls like
        // `format!("/data/{}", req.param("f"))` and `format!("<p>{}</p>", html_escape(&name))`
        // emit exact AST DefUse edges WITHOUT bypassing sanitizers via raw outer token scanning!
        let mut parsed_ast_args = false;
        let mut arg_node_ids: Vec<u32> = Vec::new();
        if let Ok(arg_exprs) = syn::parse::Parser::parse2(
            syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
            mac.tokens.clone(),
        ) {
            parsed_ast_args = true;
            for aexpr in &arg_exprs {
                if let Some(aid) = self.eval_expr(aexpr, line) {
                    arg_node_ids.push(aid);
                    self.edb.add_edge(
                        aid,
                        mac_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
            }
        }
        // If ALL dynamic (non-literal) arguments to `format!(...)` carry a sanitizer domain (e.g. `basename`
        // from `Path::file_name()` or `hash` from `DefaultHasher::finish()`), inherit that sanitizer domain
        // onto `mac_node` so downstream IFDS sinks see the barrier!
        if mpath == "format" && arg_node_ids.len() >= 2 {
            let dyn_args: Vec<u32> = arg_node_ids
                .iter()
                .skip(1)
                .copied()
                .filter(|&id| {
                    self.edb
                        .nodes
                        .get(id as usize)
                        .is_some_and(|n| !n.is_constant_literal)
                })
                .collect();
            if dyn_args.is_empty() {
                // Every formatted argument is a compile-time constant literal -> output is constant-safe!
                if let Some(mn) = self.edb.nodes.get_mut(mac_node as usize) {
                    mn.is_constant_literal = true;
                }
                for dom in ["path", "sql", "xss", "cmd"] {
                    let dom_sym = self.edb.intern(dom);
                    if let Some(mn) = self.edb.nodes.get_mut(mac_node as usize) {
                        if !mn.sanitizer_domains.contains(&dom_sym) {
                            mn.sanitizer_domains.push(dom_sym);
                        }
                    }
                }
            } else {
                for dom in ["path", "sql", "xss", "cmd"] {
                    let dom_sym = self.edb.intern(dom);
                    if dyn_args.iter().all(|&id| {
                        self.edb
                            .nodes
                            .get(id as usize)
                            .is_some_and(|n| n.sanitizer_domains.contains(&dom_sym))
                    }) {
                        if let Some(mn) = self.edb.nodes.get_mut(mac_node as usize) {
                            if !mn.sanitizer_domains.contains(&dom_sym) {
                                mn.sanitizer_domains.push(dom_sym);
                            }
                        }
                    }
                }
            }
        }
        // Extract `{var}` inline format captures inside string literals (and fallback outer idents
        // ONLY when `syn` could not parse the macro arguments as comma-separated expressions).
        let mut referenced_idents: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let bytes = tokens_str.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(bytes.len());
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] != b'{' {
                        let start = i + 1;
                        let mut end = start;
                        while end < bytes.len()
                            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                        {
                            end += 1;
                        }
                        if end > start
                            && end < bytes.len()
                            && (bytes[end] == b'}' || bytes[end] == b':')
                        {
                            referenced_idents.insert(tokens_str[start..end].to_owned());
                        }
                    }
                    i += 1;
                }
                continue;
            }
            if b == b'\'' {
                i += 1;
                if i < bytes.len() && bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if i < bytes.len() {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'\'' {
                    i += 1;
                }
                continue;
            }
            if !parsed_ast_args && (b.is_ascii_alphabetic() || b == b'_') {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                referenced_idents.insert(tokens_str[start..i].to_owned());
                continue;
            }
            i += 1;
        }
        for (vname, &vid) in &self.var_env {
            if referenced_idents.contains(vname.as_str()) {
                self.edb.add_edge(
                    vid,
                    mac_node,
                    EdgeKind::DefUse,
                    "",
                    0,
                    "",
                    SemanticTier::TierAPureRust,
                );
            }
        }
        Some(mac_node)
    }

    fn ingest_fn(&mut self, name: &str, attrs: &[Attribute], sig: &syn::Signature, block: &syn::Block, line: u32) {
        if self.in_test_scope || has_cfg_test_attr(attrs) {
            return;
        }
        let is_route = has_route_attr(attrs);
        let qual = format!("{}::{name}", self.file_path);
        let fn_sig_str = {
            fn ty_str(ty: &syn::Type) -> String {
                match ty {
                    syn::Type::Path(tp) => tp
                        .path
                        .segments
                        .iter()
                        .map(|seg| {
                            let id = seg.ident.to_string();
                            match &seg.arguments {
                                syn::PathArguments::AngleBracketed(ab) => {
                                    let args = ab
                                        .args
                                        .iter()
                                        .filter_map(|a| match a {
                                            syn::GenericArgument::Type(t) => Some(ty_str(t)),
                                            _ => None,
                                        })
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    format!("{id}<{args}>")
                                }
                                _ => id,
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("::"),
                    syn::Type::Reference(r) => format!("&{}", ty_str(&r.elem)),
                    syn::Type::ImplTrait(it) => {
                        let b = it
                            .bounds
                            .iter()
                            .filter_map(|b| match b {
                                syn::TypeParamBound::Trait(tb) => Some(
                                    tb.path
                                        .segments
                                        .iter()
                                        .map(|s| s.ident.to_string())
                                        .collect::<Vec<_>>()
                                        .join("::"),
                                ),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" + ");
                        format!("impl {b}")
                    }
                    _ => String::from("_"),
                }
            }
            let route_prefix = if is_route { "#[get(\"/\")] " } else { "" };
            let async_prefix = if sig.asyncness.is_some() { "async " } else { "" };
            let ret_s = match &sig.output {
                syn::ReturnType::Default => String::new(),
                syn::ReturnType::Type(_, ty) => format!(" -> {}", ty_str(ty)),
            };
            let params_s = sig
                .inputs
                .iter()
                .map(|a| match a {
                    FnArg::Typed(pt) => ty_str(&pt.ty),
                    FnArg::Receiver(_) => String::from("self"),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{route_prefix}{async_prefix}fn {name}({params_s}){ret_s}")
        };
        let fn_node = self.edb.add_node(
            NodeKind::Function,
            Language::Rust,
            name,
            &qual,
            "Function",
            self.file_node,
            self.span_here(line),
            &fn_sig_str,
        );
        if let Some(n) = self.edb.nodes.get_mut(fn_node as usize) {
            n.is_route_entry = is_route;
        }

        let prev_fn = self.current_fn_node;
        let prev_fn_idx = self.current_fn_idx;
        let prev_env = std::mem::take(&mut self.var_env);
        let prev_bool_consts = std::mem::take(&mut self.bool_consts);
        let prev_int_consts = std::mem::take(&mut self.int_consts);
        let prev_str_consts = std::mem::take(&mut self.str_consts);
        let prev_map_keys = std::mem::take(&mut self.map_key_nodes);
        let prev_vec_elems = std::mem::take(&mut self.vec_elem_nodes);
        let prev_guards = std::mem::take(&mut self.guard_stack);

        self.current_fn_node = fn_node;
        let mut param_nodes = Vec::new();
        for arg in &sig.inputs {
            match arg {
                FnArg::Receiver(_) => {
                    let p_node = self.edb.add_node(
                        NodeKind::Param,
                        Language::Rust,
                        "self",
                        &format!("{qual}::self"),
                        "SelfParam",
                        fn_node,
                        self.span_here(line),
                        "self",
                    );
                    self.var_env.insert(String::from("self"), p_node);
                    param_nodes.push(p_node);
                }
                FnArg::Typed(pt) => {
                    let mut names = Vec::new();
                    pat_ident_names(&pt.pat, &mut names);
                    let is_axum_extract = matches!(pt.ty.as_ref(), syn::Type::Path(tp) if tp.path.segments.iter().any(|s| {
                        let id = s.ident.to_string();
                        id == "Query" || id == "Path" || id == "Json" || id == "Form"
                    }));
                    let param_ty_str = if is_axum_extract {
                        String::from("HttpExtractor")
                    } else {
                        match pt.ty.as_ref() {
                            syn::Type::Path(tp) => tp
                                .path
                                .segments
                                .iter()
                                .map(|s| s.ident.to_string())
                                .collect::<Vec<_>>()
                                .join("::"),
                            syn::Type::Reference(r) => match r.elem.as_ref() {
                                syn::Type::Path(tp) => tp
                                    .path
                                    .segments
                                    .iter()
                                    .map(|s| s.ident.to_string())
                                    .collect::<Vec<_>>()
                                    .join("::"),
                                _ => String::from("Param"),
                            },
                            _ => String::from("Param"),
                        }
                    };
                    for nm in names {
                        let p_node = self.edb.add_node(
                            NodeKind::Param,
                            Language::Rust,
                            &nm,
                            &format!("{qual}::{nm}"),
                            &param_ty_str,
                            fn_node,
                            self.span_here(line),
                            &nm,
                        );
                        if let Some(n) = self.edb.nodes.get_mut(p_node as usize) {
                            n.is_route_entry = is_route || is_axum_extract;
                        }
                        self.var_env.insert(nm, p_node);
                        param_nodes.push(p_node);
                    }
                }
            }
        }

        let q_sym = self.edb.intern(&qual);
        let b_sym = self.edb.intern(name);
        let f_idx = self.edb.functions.len();
        self.edb.functions.push(FunctionMeta {
            fn_node_id: fn_node,
            language: Language::Rust,
            qual_name: q_sym,
            bare_name: b_sym,
            file_id: self.file_id,
            body_digest: sha256_hex(format!("{qual}:{}", block.stmts.len()).as_bytes()),
            param_node_ids: param_nodes,
            return_node_ids: Vec::new(),
            is_route_entry: is_route,
            has_auth_guard: false,
        });
        self.fn_by_qual.insert(qual, f_idx);
        if let Some(ref ty_name) = self.current_impl_type {
            self.fn_by_qual
                .entry(format!("{ty_name}::{name}"))
                .or_insert(f_idx);
        }
        self.fn_by_bare.entry(name.to_owned()).or_default().push(f_idx);
        self.current_fn_idx = Some(f_idx);

        let mut last_expr_node = None;
        for (idx, stmt) in block.stmts.iter().enumerate() {
            let l = line.saturating_add(u32::try_from(idx + 1).unwrap_or(1));
            last_expr_node = self.eval_stmt(stmt, l);
        }
        // Implicit tail-expression return in Rust!
        if let Some(Stmt::Expr(tail_expr, None)) = block.stmts.last() {
            if let Some(tail_id) = last_expr_node {
                let tail_is_const = is_pure_const_string_expr(tail_expr)
                    || self.eval_const_int(tail_expr).is_some()
                    || self.eval_const_bool(tail_expr).is_some();
                let ret_node = self.edb.add_node(
                    NodeKind::Return,
                    Language::Rust,
                    "implicit_return",
                    &format!("{}::tail_ret", self.file_path),
                    "Return",
                    fn_node,
                    self.span_here(line + u32::try_from(block.stmts.len()).unwrap_or(1)),
                    &expr_to_compact_str(tail_expr),
                );
                if tail_is_const {
                    if let Some(n) = self.edb.nodes.get_mut(ret_node as usize) {
                        n.is_constant_literal = true;
                    }
                }
                self.edb.add_edge(
                    tail_id,
                    ret_node,
                    EdgeKind::DefUse,
                    "",
                    0,
                    "",
                    SemanticTier::TierAPureRust,
                );
                if let Some(fm) = self.edb.functions.get_mut(f_idx) {
                    fm.return_node_ids.push(ret_node);
                }
            }
        }

        self.current_fn_node = prev_fn;
        self.current_fn_idx = prev_fn_idx;
        self.var_env = prev_env;
        self.bool_consts = prev_bool_consts;
        self.int_consts = prev_int_consts;
        self.str_consts = prev_str_consts;
        self.map_key_nodes = prev_map_keys;
        self.vec_elem_nodes = prev_vec_elems;
        self.guard_stack = prev_guards;
    }
}

impl<'ast, 'a> Visit<'ast> for RustAstContext<'a> {
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let prev = self.in_test_scope;
        if has_cfg_test_attr(&node.attrs) || node.ident == "tests" {
            self.in_test_scope = true;
        }
        visit::visit_item_mod(self, node);
        self.in_test_scope = prev;
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let path_str = use_tree_to_string(&node.tree);
        let snip = format!("use {path_str};");
        let line = self.find_line_for_ident(&format!("use {}", path_str.split("::").next().unwrap_or("")), 1);
        let _ = self.edb.add_node(
            NodeKind::Expr,
            Language::Rust,
            &path_str,
            &path_str,
            "UseImport",
            self.file_node,
            self.span_here(line),
            &snip,
        );
    }

    fn visit_item_const(&mut self, node: &'ast ItemConst) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let name = node.ident.to_string();
        let line = self.find_line_for_ident(&format!("const {name}"), 1);
        let rhs = expr_to_compact_str(&node.expr);
        let snip = format!("const {name} = {rhs}");
        let c_node = self.edb.add_node(
            NodeKind::Var,
            Language::Rust,
            &name,
            &format!("{}::{name}", self.file_path),
            "Const",
            self.file_node,
            self.span_here(line),
            &snip,
        );
        self.var_env.insert(name, c_node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if self.in_test_scope || has_cfg_test_attr(&node.attrs) {
            return;
        }
        let name = node.ident.to_string();
        let is_mut = matches!(node.mutability, syn::StaticMutability::Mut(_));
        let needle = if is_mut {
            format!("static mut {name}")
        } else {
            format!("static {name}")
        };
        let line = self.find_line_for_ident(&needle, 1);
        let rhs = expr_to_compact_str(&node.expr);
        let snip = if is_mut {
            format!("static mut {name} = {rhs}")
        } else {
            format!("static {name} = {rhs}")
        };
        let s_node = self.edb.add_node(
            NodeKind::Var,
            Language::Rust,
            &name,
            &format!("{}::{name}", self.file_path),
            if is_mut { "StaticMut" } else { "Static" },
            self.file_node,
            self.span_here(line),
            &snip,
        );
        self.var_env.insert(name, s_node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let name = node.sig.ident.to_string();
        let real_line = self.find_line_for_ident(&format!("fn {name}"), 1);
        self.ingest_fn(&name, &node.attrs, &node.sig, &node.block, real_line);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let prev_ty = self.current_impl_type.clone();
        if let syn::Type::Path(tp) = node.self_ty.as_ref() {
            if let Some(seg) = tp.path.segments.last() {
                self.current_impl_type = Some(seg.ident.to_string());
            }
        }
        visit::visit_item_impl(self, node);
        self.current_impl_type = prev_ty;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let name = node.sig.ident.to_string();
        let real_line = self.find_line_for_ident(&format!("fn {name}"), 1);
        self.ingest_fn(&name, &node.attrs, &node.sig, &node.block, real_line);
    }
}

/// Parses a Rust source file with `syn::parse_file` into `CodeEdb`.
/// Returns `true` if parsed by full `syn` AST, `false` if syntax error (caller records coverage limit).
#[allow(clippy::too_many_arguments)]
pub fn extract_rust_syn_file(
    path: &str,
    content: &str,
    file_id: SymId,
    file_node: u32,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<RustPendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    next_call_site_id: &mut u32,
) -> bool {
    let Ok(parsed) = syn::parse_file(content) else {
        edb.add_coverage_limit(
            "frontend.rust_syn_parse_error",
            format!("syn::parse_file could not parse {path}; fell back to bounded extractor"),
        );
        return false;
    };
    let source_lines: Vec<String> = content.lines().map(ToOwned::to_owned).collect();
    let mut ctx = RustAstContext {
        edb,
        file_id,
        file_path: path.to_owned(),
        source_lines,
        file_node,
        current_fn_node: file_node,
        current_fn_idx: None,
        var_env: BTreeMap::new(),
        bool_consts: BTreeMap::new(),
        int_consts: BTreeMap::new(),
        str_consts: BTreeMap::new(),
        map_key_nodes: BTreeMap::new(),
        vec_elem_nodes: BTreeMap::new(),
        guard_stack: Vec::new(),
        pending_calls,
        fn_by_bare,
        fn_by_qual,
        next_call_site_id,
        in_test_scope: false,
        ast_depth: 0,
        depth_exceeded: false,
        current_impl_type: None,
    };
    ctx.visit_file(&parsed);

    // Pure const-return local function barrier: if a local helper ignores its inputs and only returns
    // compile-time constants (e.g., `fn safe_cmd(_: &str) -> &'static str { "date" }`), cut argument
    // DefUse edges into its CallSites and mark them constant-safe so generic IFDS never false-positives!
    let mut const_ret_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for fm in &edb.functions {
        if fm.return_node_ids.is_empty() {
            continue;
        }
        let Some(fnode) = edb.nodes.get(fm.fn_node_id as usize) else {
            continue;
        };
        if fnode.span.file_id != file_id {
            continue;
        }
        let fname = edb.sym(fnode.name).to_ascii_lowercase();
        let is_sink_stub = fname.contains("deserial")
            || fname.contains("from_str")
            || fname.contains("from_read")
            || fname.contains("from_bytes")
            || fname.contains("no_verify")
            || fname.contains("skip_sig")
            || fname.contains("header_only")
            || fname.contains("decode_claims")
            || fname.contains("authenticate")
            || fname.contains("parse_json")
            || fname.contains("execute_sql")
            || fname.contains("mongo_")
            || fname.contains("ldap_")
            || fname.contains("reqwest_")
            || fname.contains("fetch_")
            || fname.contains("http_");
        if is_sink_stub {
            continue;
        }
        let all_const = fm.return_node_ids.iter().all(|&rnid| {
            edb.nodes
                .get(rnid as usize)
                .is_some_and(|rn| rn.is_constant_literal)
        });
        if all_const {
            const_ret_names.insert(fname);
        }
    }
    if !const_ret_names.is_empty() {
        let barrier_syms: Vec<SymId> = ["path", "sql", "xss", "cmd", "ldap", "ssrf", "redirect"]
            .iter()
            .map(|d| edb.intern(d))
            .collect();
        let const_call_nids: std::collections::BTreeSet<u32> = edb
            .nodes
            .iter()
            .filter(|n| {
                n.span.file_id == file_id
                    && n.kind == NodeKind::CallSite
                    && const_ret_names.contains(
                        &edb.sym(n.name)
                            .rsplit("::")
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                    )
            })
            .map(|n| n.id)
            .collect();
        for &cid in &const_call_nids {
            if let Some(n) = edb.nodes.get_mut(cid as usize) {
                n.is_constant_literal = true;
                for &ds in &barrier_syms {
                    if !n.sanitizer_domains.contains(&ds) {
                        n.sanitizer_domains.push(ds);
                    }
                }
            }
        }
        if !const_call_nids.is_empty() {
            edb.edges
                .retain(|e| !(e.kind == EdgeKind::DefUse && const_call_nids.contains(&e.dst)));
        }
    }
    true
}
