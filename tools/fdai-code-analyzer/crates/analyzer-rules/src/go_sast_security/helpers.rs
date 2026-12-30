// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

pub(super) fn is_go_remote_source(edb: &CodeEdb, node_id: u32) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.language != Language::Go {
        return false;
    }
    let sn = edb.sym(n.code_snippet);
    let sl = sn.to_ascii_lowercase();
    let ql = edb.sym(n.qual_name).to_ascii_lowercase();
    let ty = edb.sym(n.type_name).to_ascii_lowercase();
    // gRPC protobuf request struct parameters (`req *SearchUsersRequest`, `req *GetUserRequest`)
    if n.kind == NodeKind::Param
        && ty.contains("request")
        && !ty.contains("http.request")
        && !ty.contains("responsewriter")
    {
        return true;
    }
    // Tier-2 Exported Go Service/Repository/Channel method string & notification parameters
    if n.kind == NodeKind::Param
        && !ty.contains("context")
        && !ty.contains("http.responsewriter")
        && !ty.contains("int")
        && !ty.contains("bool")
        && !ty.contains("float")
        && !ty.contains("sql.db")
        && !ty.contains("gorm.db")
        && edb
            .nodes
            .get(n.enclosing_fn as usize)
            .is_some_and(|fn_n| {
                crate::service_param_taint_oracle::is_go_exported_service_method_sig(
                    edb.sym(fn_n.code_snippet),
                )
            })
    {
        return true;
    }
    if n.kind == NodeKind::FieldAccess
        && sl.starts_with("req.")
        && !sl.starts_with("req.context")
        && edb
            .nodes
            .get(n.enclosing_fn as usize)
            .is_some_and(|fn_n| {
                let fs = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                fs.contains("context.context") && fs.contains("request)")
            })
    {
        return true;
    }
    sl.contains("r.url.query().get(")
        || sl.contains("r.url.path")
        || sl.contains("r.url.rawquery")
        || sl.contains("r.formvalue(")
        || sl.contains("r.postformvalue(")
        || sl.contains("r.form[")
        || sl.contains("r.postform[")
        || sl.contains("r.header.get(")
        || sl.contains("r.cookie(")
        || sl.contains("r.formfile(")
        || sl.contains("r.multipartform")
        || sl.contains("r.pathvalue(")
        || sl.contains("r.body")
        || sl.contains("parsejsonbody(")
        || sl.contains("json.newdecoder(r.body)")
        || ql.contains("r.url.query")
        || ql.contains("r.formvalue")
        || ql.contains("r.header.get")
        || sl.contains("ctx.queryparam(")
        || sl.contains("ctx.param(")
        || sl.contains("ctx.formvalue(")
        || sl.contains("chi.urlparam(")
        || sl.contains("c.query(")
        || sl.contains("c.defaultquery(")
        || sl.contains("c.param(")
        || sl.contains("c.params(")
        || sl.contains("c.body()")
        || sl.contains("c.formvalue(")
        || sl.contains("c.postform(")
        || sl.contains("c.shouldbind")
        || sl.contains("c.bind(")
        || sl.contains("c.bindjson(")
        || sl.contains("c.getheader(")
        || sl.contains("c.getstring(")
        || sl.contains("c.input().query(")
        || sl.contains("c.ctx.input.param(")
        || sl.contains("c.ctx.input.query(")
        || sl.contains("c.ctx.input.requestbody")
        || sl.contains("mux.vars(")
        || ql.contains("c.query")
        || ql.contains("c.param")
        || ql.contains("c.getstring")
}

pub(super) fn go_node_sanitizes_domain(edb: &CodeEdb, node_id: u32, domain: &str) -> bool {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return false;
    };
    if n.is_constant_literal {
        return true;
    }
    let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
    let ql = edb.sym(n.qual_name).to_ascii_lowercase();

    // Numeric conversion & base64 encoding sanitize string-injection domains (not integer/index domains)
    if (ql.contains("strconv.atoi")
        || ql.contains("strconv.itoa")
        || ql.contains("strconv.parseint")
        || ql.contains("strconv.parseuint")
        || ql.contains("strconv.parsefloat")
        || sl.contains("strconv.atoi(")
        || sl.contains("strconv.itoa(")
        || sl.contains("strconv.parseint("))
        && matches!(
            domain,
            "sql" | "xss" | "cmd" | "path" | "ldap" | "nosql" | "log" | "ssrf" | "redirect" | "codeinj"
        )
    {
        return true;
    }
    if domain == "xss" && (sl.contains("base64.stdencoding.encodetostring") || sl.contains("strings.map(")) {
        return true;
    }
    if domain == "redirect" && sl.contains("filepath.base(") {
        return true;
    }

    match domain {
        "ldap" => ql.contains("ldap.escapefilter") || sl.contains("ldap.escapefilter(") || sl.contains("ldap.escapedn("),
        "xss" => {
            ql.contains("html.escapestring")
                || sl.contains("html.escapestring(")
                || sl.contains("json.newencoder(w)")
                || sl.contains("url.queryescape(")
        }
        "path" | "fileupload" => {
            ql.contains("filepath.base")
                || sl.contains("filepath.base(")
                || sl.contains("uuid.new")
        }
        "log" => {
            (sl.contains("strings.replaceall(") && sl.contains("\\n") && sl.contains("\\r"))
                || (sl.contains("slog.") && !sl.contains(" + "))
        }
        "ssrf" => ql.contains("url.queryescape") || sl.contains("url.queryescape("),
        "redirect" => ql.contains("url.queryescape") || sl.contains("url.queryescape("),
        "sql" => sl.contains("db.prepare("),
        _ => false,
    }
}

pub(super) struct GoDomainGuards {
    pub(super) path: bool,
    pub(super) fileupload: bool,
    pub(super) inputval: bool,
    pub(super) redirect: bool,
    pub(super) ssrf: bool,
    pub(super) cmd: bool,
    pub(super) sql: bool,
    pub(super) ldap: bool,
    pub(super) log: bool,
}

pub(super) fn compute_go_domain_guards(edb: &CodeEdb, file_nodes: &[u32]) -> GoDomainGuards {
    let mut has_clean = false;
    let mut has_prefix_check = false;
    let mut has_ext_allow = false;
    let mut has_uuid = false;
    let mut has_allowlist = false;
    let mut has_index_bounds = false;
    let mut has_redirect_rel_check = false;
    let mut has_ssrf_host_check = false;
    let mut has_log_newline_strip = false;

    for &nid in file_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        if sl.contains("filepath.clean(")
            || sl.contains("filepath.abs(")
            || sl.contains("filepath.rel(")
            || sl.contains("filepath.evalsymlinks(")
        {
            has_clean = true;
        }
        if sl.contains("strings.hasprefix(") || (sl.contains("strings.contains(") && sl.contains("\"..\"")) {
            has_prefix_check = true;
        }
        if sl.contains("filepath.base(") {
            has_uuid = true;
        }
        if sl.contains("allowedexts")
            || sl.contains("allowed_exts")
            || sl.contains("allowedextensions")
        {
            has_ext_allow = true;
        }
        if sl.contains("uuid.new") || sl.contains("github.com/google/uuid") {
            has_uuid = true;
        }
        if ((sl.contains("allowed")
            || sl.contains("knownreturnpaths")
            || sl.contains("known")
            || sl.contains("trusted")
            || sl.contains("whitelist")
            || sl.contains("allowlist")
            || sl.contains("sortcols")
            || sl.contains("valid"))
            && (sl.contains('[') || sl.contains("map[string]")))
            || sl.contains("alphanumericpattern")
            || sl.contains("^[a-za-z0-9")
            || (sl.contains(", ok :=") && sl.contains('[') && !sl.contains("claims[") && !sl.contains(".("))
        {
            has_allowlist = true;
        }
        if (sl.contains("< 0") || sl.contains(">= len(") || sl.contains("< len(")) && sl.contains("len(") {
            has_index_bounds = true;
        }
        if (sl.contains("strings.hasprefix(") && sl.contains("\"//\""))
            || sl.contains("u.path")
            || sl.contains("parsed.path")
            || sl.contains("path.clean(\"/\"")
            || sl.contains("hmac.equal(")
            || (sl.contains("parsed.host != \"\"") && sl.contains("parsed.host != \"") && sl.matches("parsed.host !=").count() >= 2)
            || (sl.contains("url.parse(") && (sl.contains("u.host") || sl.contains("parsed.host")) && (sl.contains("strings.hasprefix(") || sl.contains("u.scheme") || sl.contains("parsed.scheme")))
        {
            has_redirect_rel_check = true;
        }
        if sl.contains("isprivate(")
            || sl.contains("isloopback(")
            || sl.contains("safehosts")
            || sl.contains("allowedhosts")
            || sl.contains("alloweddomains")
            || sl.contains("trustedhosts")
            || sl.contains("trusteddomains")
            || (sl.contains("strings.hassuffix(") && sl.contains("hostname()"))
            || sl.contains("baseurl = \"https://")
        {
            has_ssrf_host_check = true;
        }
        if (sl.contains("strings.replaceall(") && (sl.contains("\\n") || sl.contains("\\r")))
            || (sl.contains("strings.map(") && (sl.contains("'\\n'") || sl.contains("'\\r'")))
            || sl.contains("sha256.sum256(")
            || sl.contains("%q")
        {
            has_log_newline_strip = true;
        }
        for &g in &n.active_guards {
            let gl = edb.sym(g).to_ascii_lowercase();
            if gl.contains("strings.hasprefix(") {
                has_prefix_check = true;
            }
            if gl.contains("len(") && (gl.contains('<') || gl.contains('>')) {
                has_index_bounds = true;
            }
            if gl.contains("allowed") {
                has_allowlist = true;
            }
            if (gl.contains("parsed.scheme") && gl.contains("parsed.host"))
                || (gl.contains("parsed.host != \"\"") && gl.contains("parsed.host != \"") && gl.matches("parsed.host !=").count() >= 2)
                || (gl.contains("u.scheme") && gl.contains("u.host"))
                || (gl.contains("parsed.host == \"") || gl.contains("u.host == \""))
            {
                has_redirect_rel_check = true;
            }
        }
    }

    GoDomainGuards {
        path: (has_clean && has_prefix_check) || has_allowlist,
        fileupload: has_uuid || (has_ext_allow && has_clean && has_prefix_check),
        inputval: has_index_bounds,
        redirect: has_redirect_rel_check || has_allowlist,
        ssrf: has_ssrf_host_check || has_allowlist,
        cmd: has_allowlist,
        sql: has_allowlist,
        ldap: has_allowlist,
        log: has_log_newline_strip,
    }
}

pub(super) fn build_go_adj_from_edge_indices(
    edb: &CodeEdb,
    file_nodes: &[u32],
    edge_indices: &[usize],
) -> BTreeMap<u32, Vec<u32>> {
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    // Field-sensitive projection: when a struct base has explicit `FieldStore` edges (`cfg.Dirty` vs `cfg.Safe`),
    // propagate strictly per matching field key; when a base is an opaque external struct (`cookie`, `header`,
    // `req` from JSON/FormFile/Cookie with NO `FieldStore` edges), propagate `base -> base.Field`!
    let mut stores: BTreeMap<(u32, SymId), Vec<u32>> = BTreeMap::new();
    let mut bases_with_stores: BTreeSet<u32> = BTreeSet::new();
    let mut loads: Vec<(u32, SymId, u32)> = Vec::new();
    for &eidx in edge_indices {
        let e = &edb.edges[eidx];
        match e.kind {
            EdgeKind::FieldStore => {
                bases_with_stores.insert(e.dst);
                // Strong-update overwrite when an unconditional store replaces an earlier field value
                // (e.g. `req := FileReq{Path: param}; req.Path = "default.txt"`).
                let is_uncond = edb
                    .nodes
                    .get(e.src as usize)
                    .is_some_and(|n| n.active_guards.is_empty());
                if is_uncond {
                    stores.insert((e.dst, e.field_key), vec![e.src]);
                } else {
                    stores.entry((e.dst, e.field_key)).or_default().push(e.src);
                }
            }
            EdgeKind::FieldLoad => {
                loads.push((e.src, e.field_key, e.dst));
            }
            EdgeKind::DefUse
            | EdgeKind::ArgToParam
            | EdgeKind::ReturnToCall
            | EdgeKind::ClosureCapture => {
                adj.entry(e.src).or_default().push(e.dst);
            }
            _ => {}
        }
    }
    for (base, fld, dst) in loads {
        if bases_with_stores.contains(&base) {
            if let Some(vals) = stores.get(&(base, fld)) {
                for &v in vals {
                    adj.entry(v).or_default().push(dst);
                }
            }
        } else {
            adj.entry(base).or_default().push(dst);
        }
    }
    // Intra-file Go `context.WithValue(ctx, k, val)` -> `ctx.Value(k)` propagation
    let mut ctx_val_sources: Vec<u32> = Vec::new();
    let mut ctx_val_loads: Vec<u32> = Vec::new();
    for &nid in file_nodes {
        if let Some(n) = edb.nodes.get(nid as usize) {
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            if ql.contains("context.withvalue") {
                ctx_val_sources.push(nid);
            } else if ql.ends_with(".value") && edb.sym(n.code_snippet).to_ascii_lowercase().contains(".value(") {
                ctx_val_loads.push(nid);
            }
        }
    }
    for &src in &ctx_val_sources {
        for &dst in &ctx_val_loads {
            adj.entry(src).or_default().push(dst);
        }
    }
    adj
}

pub(super) fn compute_go_tainted(
    edb: &CodeEdb,
    file_nodes: &[u32],
    adj: &BTreeMap<u32, Vec<u32>>,
    domain: &str,
) -> BTreeSet<u32> {
    let mut tainted = BTreeSet::new();
    let mut q = VecDeque::new();
    for &nid in file_nodes {
        if is_go_remote_source(edb, nid)
            && !go_node_sanitizes_domain(edb, nid, domain)
            && tainted.insert(nid)
        {
            q.push_back(nid);
        }
    }
    let mut steps = 0usize;
    while let Some(cur) = q.pop_front() {
        steps += 1;
        if steps > 4096 {
            break;
        }
        if let Some(nexts) = adj.get(&cur) {
            for &nxt in nexts {
                if tainted.contains(&nxt) || go_node_sanitizes_domain(edb, nxt, domain) {
                    continue;
                }
                tainted.insert(nxt);
                q.push_back(nxt);
            }
        }
    }
    tainted
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct GoPkgFnSummary {
    pub(super) sql_sink: bool,
    pub(super) cmd_sink: bool,
    pub(super) path_sink: bool,
    pub(super) xss_sink: bool,
    pub(super) ssrf_sink: bool,
}

pub(super) fn build_go_pkg_fn_summaries(edb: &CodeEdb) -> BTreeMap<String, GoPkgFnSummary> {
    let mut by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::Go && n.enclosing_fn != 0 && n.kind != NodeKind::File {
            by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        }
    }
    let mut raw: BTreeMap<String, Option<GoPkgFnSummary>> = BTreeMap::new();
    for (fn_id, nodes) in by_fn {
        let Some(fnode) = edb.nodes.get(fn_id as usize) else {
            continue;
        };
        let fname = edb.sym(fnode.name).to_ascii_lowercase();
        let fsnip = edb.sym(fnode.code_snippet).to_ascii_lowercase();
        // Skip HTTP request handlers themselves; summarize reusable helper/service functions & methods only
        if fname.is_empty()
            || fname == "main"
            || fname == "init"
            || fsnip.contains("http.responsewriter")
            || fsnip.contains("echo.context")
            || fsnip.contains("gin.context")
            || fsnip.contains("fiber.ctx")
        {
            continue;
        }
        let mut s = GoPkgFnSummary::default();
        let mut has_sql_param = false;
        let mut has_path_san = false;
        let mut has_xss_san = false;
        let mut has_ssrf_san = false;
        for &nid in &nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let ql = edb.sym(n.qual_name).to_ascii_lowercase();
            if sl.contains('?') || sl.contains("$1") || sl.contains("strconv.atoi(") || sl.contains("strconv.parseint(") {
                has_sql_param = true;
            }
            if sl.contains("filepath.base(") || sl.contains("strings.hasprefix(") {
                has_path_san = true;
            }
            if sl.contains("html.escapestring(") {
                has_xss_san = true;
            }
            if sl.contains("isloopback(") || sl.contains("isprivate(") {
                has_ssrf_san = true;
            }
            if !ql.contains("url.query")
                && (ql.contains("db.query")
                    || ql.contains("db.exec")
                    || ql.ends_with(".query")
                    || ql.ends_with(".exec")
                    || ql.ends_with(".queryrow"))
                && !sl.contains('?')
                && !sl.contains("$1")
            {
                s.sql_sink = true;
            }
            if (ql.contains("exec.command") || sl.contains("exec.command("))
                && (sl.contains("\"sh\"") || sl.contains("\"/bin/sh\"") || sl.contains("\"bash\"") || sl.contains("\"/bin/bash\""))
            {
                s.cmd_sink = true;
            }
            if ql.contains("os.readfile")
                || ql.contains("os.writefile")
                || ql.contains("os.open")
                || ql.contains("os.create")
                || ql.contains("os.remove")
            {
                s.path_sink = true;
            }
            if sl.contains("template.html(") || (ql.contains("fmt.fprintf") && sl.contains("(w,")) {
                s.xss_sink = true;
            }
            if ql.contains("http.get") || ql.contains("http.post") || ql.contains("client.do") {
                s.ssrf_sink = true;
            }
        }
        if has_sql_param {
            s.sql_sink = false;
        }
        if has_path_san {
            s.path_sink = false;
        }
        if has_xss_san {
            s.xss_sink = false;
        }
        if has_ssrf_san {
            s.ssrf_sink = false;
        }
        if s.sql_sink || s.cmd_sink || s.path_sink || s.xss_sink || s.ssrf_sink {
            let key = fname.rsplit('.').next().unwrap_or(&fname).to_owned();
            raw.entry(key)
                .and_modify(|e| *e = None) // ambiguous duplicate name across files -> disable conservatively
                .or_insert(Some(s));
        }
    }
    raw.into_iter().filter_map(|(k, v)| v.map(|s| (k, s))).collect()
}

/// Evaluates all `Language::Go` files in `edb` with generic Go 25-CWE semantic & taint rules.
#[must_use]
pub fn evaluate_go_sast_security(edb: &CodeEdb, lost: &mut Vec<CoverageLimit>) -> Vec<GoSecurityHit> {
    let mut by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::Go {
            by_file.entry(n.span.file_id).or_default().push(n.id);
        }
    }
    if by_file.is_empty() {
        return Vec::new();
    }

    let pkg_summaries = build_go_pkg_fn_summaries(edb);

    // O(E) single-pass intra-file edge index (eliminates O(Files * Edges) quadratic scan!)
    let mut edges_by_file: BTreeMap<SymId, Vec<usize>> = BTreeMap::new();
    for (eidx, e) in edb.edges.iter().enumerate() {
        if let (Some(sn), Some(dn)) = (edb.nodes.get(e.src as usize), edb.nodes.get(e.dst as usize)) {
            if sn.language == Language::Go
                && dn.language == Language::Go
                && sn.span.file_id == dn.span.file_id
            {
                edges_by_file.entry(sn.span.file_id).or_default().push(eidx);
            }
        }
    }

    let file_items: Vec<(SymId, Vec<u32>)> = by_file.into_iter().collect();
    let eval_chunk = |chunk: &[(SymId, Vec<u32>)]| -> Vec<GoSecurityHit> {
        let mut local_hits: Vec<GoSecurityHit> = Vec::new();
        let empty_edges: [usize; 0] = [];
        for (fid, file_nodes) in chunk {
            let e_slice = edges_by_file.get(fid).map_or(&empty_edges[..], Vec::as_slice);
            let adj = build_go_adj_from_edge_indices(edb, file_nodes, e_slice);
            // Function-scoped Pearl barrier isolation for multi-handler Go controllers/services (>= 4 functions)
            let mut fn_buckets: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            let mut file_globals: Vec<u32> = Vec::new();
            for &nid in file_nodes {
                if let Some(n) = edb.nodes.get(nid as usize) {
                    if n.kind == NodeKind::Function {
                        fn_buckets.entry(nid).or_default().push(nid);
                    } else if n.enclosing_fn == 0 {
                        file_globals.push(nid);
                    } else {
                        fn_buckets.entry(n.enclosing_fn).or_default().push(nid);
                    }
                }
            }
            if fn_buckets.len() >= 4 {
                for fn_nodes in fn_buckets.into_values() {
                    let mut scoped = Vec::with_capacity(file_globals.len() + fn_nodes.len());
                    scoped.extend_from_slice(&file_globals);
                    scoped.extend_from_slice(&fn_nodes);
                    eval_go_single_file(edb, &scoped, &adj, &pkg_summaries, &mut local_hits);
                }
            } else {
                eval_go_single_file(edb, file_nodes, &adj, &pkg_summaries, &mut local_hits);
            }
        }
        local_hits
    };

    if file_items.len() < 32 {
        return eval_chunk(&file_items);
    }

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(2, 16);
    let chunk_size = file_items.len().div_ceil(workers).max(1);
    let mut hits: Vec<GoSecurityHit> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for chunk in file_items.chunks(chunk_size) {
            handles.push(s.spawn(move || eval_chunk(chunk)));
        }
        for h in handles {
            match h.join() {
                Ok(mut part) => hits.append(&mut part),
                Err(_) => lost.push(CoverageLimit::new(
                    "engine.worker_panic",
                    String::from("Go rules worker panicked; findings of its files are missing"),
                )),
            }
        }
    });
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits
}

