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
    ExprLit, ExprMethodCall, ExprPath, ExprReturn, FnArg, ImplItemFn, ItemFn, ItemMod, Lit, Local,
    Member, Pat, Stmt,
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
            Lit::Int(i) => i.base10_digits().to_owned(),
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
                BinOp::Div(_) => "/",
                _ => "?",
            };
            format!(
                "{} {op_s} {}",
                expr_to_compact_str(left),
                expr_to_compact_str(right)
            )
        }
        Expr::Unary(u) => format!("!{}", expr_to_compact_str(&u.expr)),
        Expr::MethodCall(mc) => {
            let arg_s: Vec<String> = mc.args.iter().take(4).map(expr_to_compact_str).collect();
            format!(
                "{}.{}({})",
                expr_to_compact_str(&mc.receiver),
                mc.method,
                arg_s.join(", ")
            )
        }
        Expr::Call(c) => {
            let arg_s: Vec<String> = c.args.iter().take(4).map(expr_to_compact_str).collect();
            format!("{}({})", expr_to_compact_str(&c.func), arg_s.join(", "))
        }
        Expr::Paren(p) => expr_to_compact_str(&p.expr),
        Expr::Reference(r) => expr_to_compact_str(&r.expr),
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
                _ => String::from("_"),
            };
            format!("{} as {ty_s}", expr_to_compact_str(&c.expr))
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
    if l.contains("canonicalize") || l.contains("starts_with") || l == "file_name" {
        out.push("path");
    }
    if l.contains("escape_html") || l.contains("encode_text") {
        out.push("xss");
    }
    if l.contains("validate_url") || l.contains("allowlist") || l.contains("reject_private") {
        out.push("ssrf");
    }
    if l == "parse" && (s.contains("i64") || s.contains("u64") || s.contains("usize") || s.contains("i32")) {
        out.push("sql");
        out.push("cmd");
        out.push("path");
    }
    out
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
                let sans: Vec<SymId> = rust_sanitizer_domains(&callee, &snip)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                if let Some(n) = self.edb.nodes.get_mut(call_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }
                let mut arg_nodes = Vec::with_capacity(args.len());
                for a in args {
                    if let Some(aid) = self.eval_expr(a, line) {
                        arg_nodes.push(aid);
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
                let sans: Vec<SymId> = rust_sanitizer_domains(&mname, &snip)
                    .into_iter()
                    .map(|s| self.edb.intern(s))
                    .collect();
                if let Some(n) = self.edb.nodes.get_mut(call_node as usize) {
                    n.active_guards = self.guard_stack.clone();
                    n.sanitizer_domains = sans;
                }
                let mut arg_nodes = Vec::new();
                if let Some(rid) = recv_id {
                    arg_nodes.push(rid);
                }
                for a in args {
                    if let Some(aid) = self.eval_expr(a, line) {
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
            Expr::Paren(p) => self.eval_expr(&p.expr, line),
            Expr::Try(t) => self.eval_expr(&t.expr, line),
            Expr::Await(a) => self.eval_expr(&a.base, line),
            Expr::Cast(c) => self.eval_expr(&c.expr, line),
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
                let cond_str = expr_to_compact_str(cond);
                let g_true = self.edb.intern(&cond_str);
                self.guard_stack.push(g_true);
                let mut then_val = None;
                for (i, st) in then_branch.stmts.iter().enumerate() {
                    then_val = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                self.guard_stack.pop();

                if let Some((_, else_expr)) = else_branch {
                    let g_false = self.edb.intern(&negate_guard(&cond_str));
                    self.guard_stack.push(g_false);
                    let _ = self.eval_expr(else_expr, line + 1);
                    self.guard_stack.pop();
                }
                then_val
            }
            Expr::Block(b) => {
                let mut last = None;
                for (i, st) in b.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::Unsafe(u) => {
                let mut last = None;
                for (i, st) in u.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::Async(a) => {
                let mut last = None;
                for (i, st) in a.block.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
                last
            }
            Expr::ForLoop(fl) => {
                let _ = self.eval_expr(&fl.expr, line);
                let mut last = None;
                for (i, st) in fl.body.stmts.iter().enumerate() {
                    last = self.eval_stmt(st, line + u32::try_from(i).unwrap_or(0));
                }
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
                    if let Some(rid) = rhs_id {
                        self.var_env.insert(var_name, rid);
                    }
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
                for nm in names {
                    let var_snip = rhs_compact
                        .as_deref()
                        .map_or_else(|| nm.clone(), |r| format!("let {nm} = {r}"));
                    let var_node = self.edb.add_node(
                        NodeKind::Var,
                        Language::Rust,
                        &nm,
                        &format!("{}::{nm}", self.file_path),
                        "Var",
                        self.current_fn_node,
                        self.span_here(line),
                        &var_snip,
                    );
                    if let Some(rid) = rhs_id {
                        if let Some(rhs_n) = self.edb.nodes.get(rid as usize).cloned() {
                            if let Some(n) = self.edb.nodes.get_mut(var_node as usize) {
                                n.active_guards = self.guard_stack.clone();
                                n.sanitizer_domains = rhs_n.sanitizer_domains;
                                n.int_range = rhs_n.int_range;
                            }
                        }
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
        // Link referenced identifiers inside `format!(...)`, `sql!(...)`, `println!(...)`, etc.
        for (vname, &vid) in &self.var_env {
            if tokens_str.contains(vname.as_str()) {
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

    fn ingest_fn(&mut self, name: &str, attrs: &[Attribute], inputs: &syn::punctuated::Punctuated<FnArg, syn::token::Comma>, block: &syn::Block, line: u32) {
        if self.in_test_scope || has_cfg_test_attr(attrs) {
            return;
        }
        let is_route = has_route_attr(attrs);
        let qual = format!("{}::{name}", self.file_path);
        let fn_node = self.edb.add_node(
            NodeKind::Function,
            Language::Rust,
            name,
            &qual,
            "Function",
            self.file_node,
            self.span_here(line),
            name,
        );
        if let Some(n) = self.edb.nodes.get_mut(fn_node as usize) {
            n.is_route_entry = is_route;
        }

        let prev_fn = self.current_fn_node;
        let prev_fn_idx = self.current_fn_idx;
        let prev_env = std::mem::take(&mut self.var_env);
        let prev_guards = std::mem::take(&mut self.guard_stack);

        self.current_fn_node = fn_node;
        let mut param_nodes = Vec::new();
        for arg in inputs {
            if let FnArg::Typed(pt) = arg {
                let mut names = Vec::new();
                pat_ident_names(&pt.pat, &mut names);
                let is_axum_extract = matches!(pt.ty.as_ref(), syn::Type::Path(tp) if tp.path.segments.iter().any(|s| {
                    let id = s.ident.to_string();
                    id == "Query" || id == "Path" || id == "Json" || id == "Form"
                }));
                for nm in names {
                    let p_node = self.edb.add_node(
                        NodeKind::Param,
                        Language::Rust,
                        &nm,
                        &format!("{qual}::{nm}"),
                        if is_axum_extract { "HttpExtractor" } else { "Param" },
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
        if let Some(Stmt::Expr(_, None)) = block.stmts.last() {
            if let Some(tail_id) = last_expr_node {
                let ret_node = self.edb.add_node(
                    NodeKind::Return,
                    Language::Rust,
                    "implicit_return",
                    &format!("{}::tail_ret", self.file_path),
                    "Return",
                    fn_node,
                    self.span_here(line + u32::try_from(block.stmts.len()).unwrap_or(1)),
                    "tail_return",
                );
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

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let name = node.sig.ident.to_string();
        let real_line = self.find_line_for_ident(&format!("fn {name}"), 1);
        self.ingest_fn(&name, &node.attrs, &node.sig.inputs, &node.block, real_line);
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
        self.ingest_fn(&name, &node.attrs, &node.sig.inputs, &node.block, real_line);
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
    true
}
