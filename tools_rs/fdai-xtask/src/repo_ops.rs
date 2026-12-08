//! Pure-Rust repository automation, hook dispatch, release versioning,
//! cross-path safeguard evidence validation, local-service input digesting,
//! and local broker cleanup commands.
#![forbid(unsafe_code)]

use ring::digest::{Context, SHA256};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

const INITIAL_VERSION: (u64, u64, u64) = (0, 1, 1);

const POLICY_TOOL_NAMES: &[&str] = &[
    "apply_patch",
    "create_file",
    "read_file",
    "run_in_terminal",
    "runTests",
];

const CONTEXT_DOCUMENT_SUFFIXES: &[&str] = &[".json", ".md", ".yaml", ".yml"];

const TERMINAL_POLICY_HINTS: &[&str] = &[
    "make ",
    "scripts/verify.sh",
    "scripts/quality/ci/",
    "gh ",
    "terraform",
    "tofu",
    "azd",
    "docker",
    "podman",
    "az ",
    "scripts/deployment/azure/",
    "scripts/deployment/release/",
];

const EXECUTION_PATHS: &[&str] = &["pr_native", "pr_manual", "direct_api", "tool_call"];
const EXECUTION_ORIGINS: &[&str] = &["core", "workflow"];
const EXECUTION_VENUES: &[&str] = &["core", "isolated_executor"];

const LOCAL_BROKER_GROUP_PREFIX: &str = "fdai-agent-introspection-server.local-";
const MAX_BROKER_CLEANUP_GROUPS: usize = 32;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = b >> 4;
        let lo = b & 0x0f;
        out.push(char::from(if hi < 10 { b'0' + hi } else { b'a' + (hi - 10) }));
        out.push(char::from(if lo < 10 { b'0' + lo } else { b'a' + (lo - 10) }));
    }
    out
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    hex_lower(ctx.finish().as_ref())
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Deterministic canonical JSON (sorted keys, compact separators) matching
/// `json.dumps(payload, sort_keys=True, separators=(",", ":"))`.
pub fn canonical_json_bytes(val: &Value) -> Vec<u8> {
    let mut out = String::new();
    write_canonical_json(val, &mut out);
    out.into_bytes()
}

fn write_canonical_json(val: &Value, out: &mut String) {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            if let Ok(s) = serde_json::to_string(val) {
                out.push_str(&s);
            }
        }
        Value::Array(arr) => {
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let sorted: BTreeMap<&str, &Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (i, (k, v)) in sorted.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Ok(ks) = serde_json::to_string(k) {
                    out.push_str(&ks);
                }
                out.push(':');
                write_canonical_json(v, out);
            }
            out.push('}');
        }
    }
}

// =========================================================================
// 1. next-version (replaces scripts/automation/next-version.py)
// =========================================================================

fn parse_semver_tag(tag: &str) -> Option<(u64, u64, u64)> {
    let rest = tag.strip_prefix('v')?;
    let mut parts = rest.split('.');
    let maj = parts.next()?.parse::<u64>().ok()?;
    let min = parts.next()?.parse::<u64>().ok()?;
    let pat = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((maj, min, pat))
}

#[must_use]
pub fn compute_next_version<'a, I>(tags: I) -> String
where
    I: IntoIterator<Item = &'a str>,
{
    let max_ver = tags.into_iter().filter_map(parse_semver_tag).max();
    match max_ver {
        Some((maj, min, pat)) => format!("{maj}.{min}.{}", pat + 1),
        None => format!("{}.{}.{}", INITIAL_VERSION.0, INITIAL_VERSION.1, INITIAL_VERSION.2),
    }
}

pub fn run_next_version(workspace_root: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .args(["tag", "--list"])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("git tag --list failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git tag --list exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(compute_next_version(text.lines().map(str::trim)))
}

// =========================================================================
// 2. pre-tool-dispatch (replaces scripts/agent/pre_tool_dispatch.py)
// =========================================================================

fn payload_value<'a>(payload: &'a Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|name| payload.get(*name))
}

fn extract_tool_name(payload: &Map<String, Value>) -> String {
    let raw = payload_value(payload, &["tool_name", "toolName", "tool"])
        .and_then(Value::as_str)
        .unwrap_or("");
    raw.rsplit('.').next().unwrap_or("").to_string()
}

fn extract_tool_input(payload: &Map<String, Value>) -> Option<&Map<String, Value>> {
    payload_value(payload, &["tool_input", "toolInput", "input"]).and_then(Value::as_object)
}

fn has_git_token(normalized: &str) -> bool {
    normalized.split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ';' | '&' | '|')).any(
        |tok| {
            tok == "git" || tok.ends_with("/git")
        },
    )
}

#[must_use]
pub fn terminal_requires_policy(command_raw: &str) -> bool {
    let normalized = command_raw
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if has_git_token(&normalized) {
        return true;
    }
    if normalized.starts_with("gh run list")
        || normalized.starts_with("gh workflow list")
        || normalized.starts_with("gh workflow view")
        || (normalized.starts_with("gh run view") && !normalized.contains(" --log"))
        || (normalized.starts_with("gh pr checks") && !normalized.contains(" --watch"))
    {
        return false;
    }
    let padded = format!(" {normalized} ");
    TERMINAL_POLICY_HINTS.iter().any(|hint| padded.contains(hint))
}

fn requires_policy(payload: &Map<String, Value>) -> bool {
    let tname = extract_tool_name(payload);
    if !POLICY_TOOL_NAMES.contains(&tname.as_str()) {
        return false;
    }
    let input = extract_tool_input(payload);
    if tname == "run_in_terminal" {
        let cmd = input
            .and_then(|m| m.get("command"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return terminal_requires_policy(cmd);
    }
    if tname != "read_file" {
        return true;
    }
    let raw_path = input
        .and_then(|m| m.get("filePath").or_else(|| m.get("path")))
        .and_then(Value::as_str)
        .unwrap_or("");
    CONTEXT_DOCUMENT_SUFFIXES
        .iter()
        .any(|suf| raw_path.ends_with(suf))
}

fn check_heavy_validation_command(cmd: &str) -> Option<Value> {
    let normalized = cmd
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let is_heavy = normalized.contains("scripts/verify.sh")
        || normalized.contains("make check")
        || normalized.contains("make test")
        || normalized.contains("make gates");
    if is_heavy && !normalized.contains("FDAI_ALLOW_HEAVY_VERIFY=1") {
        return Some(json!({
            "continue": true,
            "systemMessage": "FDAI guidance: prefer narrow crate-scoped `cargo test -p <crate>` checks during edit loops instead of repository-wide verification."
        }));
    }
    None
}

#[must_use]
pub fn evaluate_pre_tool_dispatch(payload: &Value) -> Value {
    let Some(obj) = payload.as_object() else {
        return json!({ "continue": true });
    };
    let tname = extract_tool_name(obj);
    if tname == "parallel" {
        if let Some(uses) = extract_tool_input(obj)
            .and_then(|m| m.get("tool_uses"))
            .and_then(Value::as_array)
        {
            for call in uses {
                if let Some(call_obj) = call.as_object() {
                    let mut nested = Map::new();
                    if let Some(r) = call_obj.get("recipient_name") {
                        nested.insert(String::from("tool_name"), r.clone());
                    }
                    if let Some(p) = call_obj.get("parameters") {
                        nested.insert(String::from("tool_input"), p.clone());
                    }
                    let res = evaluate_pre_tool_dispatch(&Value::Object(nested));
                    if res
                        .get("hookSpecificOutput")
                        .and_then(|h| h.get("permissionDecision"))
                        .and_then(Value::as_str)
                        == Some("deny")
                    {
                        return res;
                    }
                }
            }
        }
        return json!({ "continue": true });
    }
    if !requires_policy(obj) {
        return json!({ "continue": true });
    }
    if tname == "run_in_terminal" {
        if let Some(cmd) = extract_tool_input(obj)
            .and_then(|m| m.get("command"))
            .and_then(Value::as_str)
        {
            if let Some(guidance) = check_heavy_validation_command(cmd) {
                return guidance;
            }
        }
    }
    json!({ "continue": true })
}

pub fn run_pre_tool_dispatch_from_stdin() -> Result<String, String> {
    use std::io::Read;
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .map_err(|e| format!("pre-tool-dispatch: read stdin failed: {e}"))?;
    let payload: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("pre-tool-dispatch: invalid hook JSON: {e}"))?;
    if !payload.is_object() {
        return Err(String::from("pre-tool-dispatch: hook payload must be an object"));
    }
    let out = evaluate_pre_tool_dispatch(&payload);
    serde_json::to_string(&out).map_err(|e| format!("pre-tool-dispatch: serialize failed: {e}"))
}

// =========================================================================
// 3. validate-cross-path-safeguard-evidence
//    (replaces scripts/quality/repository/validate-cross-path-safeguard-evidence.py)
// =========================================================================

pub fn validate_safeguard_contract(contract: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(obj) = contract.as_object() else {
        errors.push(String::from("contract: document MUST be a JSON object"));
        return errors;
    };

    for req_key in [
        "schema_version",
        "status",
        "evidence_level",
        "base_revision",
        "matrix",
        "denial_classes",
        "residuals",
    ] {
        if !obj.contains_key(req_key) {
            errors.push(format!("contract: missing required field `{req_key}`"));
        }
    }
    if !errors.is_empty() {
        return errors;
    }

    let Some(matrix) = obj.get("matrix").and_then(Value::as_array) else {
        errors.push(String::from("contract: matrix MUST be an array"));
        return errors;
    };

    let mut seen = BTreeSet::new();
    for cell in matrix {
        let Some(cobj) = cell.as_object() else {
            errors.push(String::from("matrix: every cell MUST be an object"));
            continue;
        };
        let cell_id = cobj.get("cell_id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(cell_id.to_string()) {
            errors.push(format!("matrix: duplicate cell {cell_id}"));
        }
        let ep = cobj.get("execution_path").and_then(Value::as_str).unwrap_or("");
        let eo = cobj.get("execution_origin").and_then(Value::as_str).unwrap_or("");
        let ev = cobj.get("execution_venue").and_then(Value::as_str).unwrap_or("");
        let expected = format!("{ep}:{eo}:{ev}");
        if cell_id != expected {
            errors.push(format!("matrix: cell id {cell_id} does not match its own axes"));
        }
    }

    let mut expected_ids = BTreeSet::new();
    for p in EXECUTION_PATHS {
        for o in EXECUTION_ORIGINS {
            for v in EXECUTION_VENUES {
                expected_ids.insert(format!("{p}:{o}:{v}"));
            }
        }
    }
    for missing in expected_ids.difference(&seen) {
        errors.push(format!("matrix: missing cell {missing}"));
    }
    for extra in seen.difference(&expected_ids) {
        errors.push(format!("matrix: cell {extra} invents an axis value"));
    }

    let status = obj.get("status").and_then(Value::as_str).unwrap_or("");
    let evidence_level = obj.get("evidence_level").and_then(Value::as_str).unwrap_or("");
    let residuals_empty = obj
        .get("residuals")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty);

    if status == "prepared" && evidence_level != "contract_only" {
        errors.push(String::from("a prepared campaign has produced no live effect"));
    }
    if status == "prepared" && residuals_empty {
        errors.push(String::from("a prepared campaign MUST list what is still missing"));
    }
    if evidence_level == "live_execution" && !residuals_empty {
        errors.push(String::from("a live campaign MUST NOT still carry residuals"));
    }
    errors
}

pub fn validate_safeguard_bundle(contract: &Value, bundle: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(bobj) = bundle.as_object() else {
        errors.push(String::from("bundle: document MUST be a JSON object"));
        return errors;
    };
    let digest = bobj
        .get("bundle_digest")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_sha256_hex(digest) {
        errors.push(String::from("bundle: bundle_digest MUST be a SHA-256 hex digest"));
        return errors;
    }
    let mut body = bobj.clone();
    body.remove("bundle_digest");
    let computed_bundle = sha256_bytes(&canonical_json_bytes(&Value::Object(body)));
    if computed_bundle != digest {
        errors.push(String::from("bundle: digest does not match its own bytes"));
    }
    let computed_contract = sha256_bytes(&canonical_json_bytes(contract));
    if bobj.get("contract_digest").and_then(Value::as_str) != Some(computed_contract.as_str()) {
        errors.push(String::from(
            "bundle: contract digest does not match the current contract",
        ));
    }
    let base_revision = contract
        .get("base_revision")
        .and_then(Value::as_str)
        .unwrap_or("");
    if bobj.get("base_revision").and_then(Value::as_str) != Some(base_revision) {
        errors.push(String::from("bundle: pinned revision differs from the contract"));
    }
    let Some(receipts) = bobj.get("receipts").and_then(Value::as_array) else {
        errors.push(String::from("bundle: receipts MUST be a non-empty list"));
        return errors;
    };
    if receipts.is_empty() {
        errors.push(String::from("bundle: receipts MUST be a non-empty list"));
        return errors;
    }
    let mut observed = BTreeSet::new();
    let mut denied = BTreeSet::new();
    for r in receipts {
        let Some(robj) = r.as_object() else {
            errors.push(String::from("bundle: every receipt MUST be a JSON object"));
            continue;
        };
        let cid = robj.get("cell_id").and_then(Value::as_str).unwrap_or("");
        if robj.get("base_revision").and_then(Value::as_str) != Some(base_revision) {
            errors.push(format!("bundle: receipt {cid} pins another revision"));
        }
        if robj.get("synthetic").and_then(Value::as_bool) != Some(false) {
            errors.push(format!("bundle: receipt {cid} is synthetic"));
        }
        if robj.get("authority_class").and_then(Value::as_str) != Some("no_authority") {
            errors.push(format!("bundle: receipt {cid} claims authority"));
        }
        match robj.get("kind").and_then(Value::as_str) {
            Some("observation") => {
                observed.insert(cid.to_string());
            }
            Some("denial_class") => {
                denied.insert(cid.to_string());
            }
            _ => {}
        }
    }
    if let Some(matrix) = contract.get("matrix").and_then(Value::as_array) {
        for cell in matrix {
            if cell.get("eligibility").and_then(Value::as_str) == Some("eligible") {
                if let Some(cid) = cell.get("cell_id").and_then(Value::as_str) {
                    if !observed.contains(cid) {
                        errors.push(format!(
                            "bundle: eligible cell {cid} has no independent observation"
                        ));
                    }
                }
            }
        }
    }
    if let Some(dc) = contract.get("denial_classes").and_then(Value::as_object) {
        for (group, names_val) in dc {
            if let Some(names) = names_val.as_array() {
                for n in names {
                    if let Some(ns) = n.as_str() {
                        let key = format!("{group}:{ns}");
                        if !denied.contains(&key) {
                            errors.push(format!(
                                "bundle: denial class {key} was never exercised"
                            ));
                        }
                    }
                }
            }
        }
    }
    errors
}

pub fn run_validate_cross_path_safeguard_evidence(
    workspace_root: &Path,
    bundle_path: Option<&Path>,
) -> Result<String, String> {
    let contract_path = workspace_root.join("config/cross-path-safeguard-evidence.json");
    let raw = fs::read_to_string(&contract_path)
        .map_err(|e| format!("read {}: {e}", contract_path.display()))?;
    let contract: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parse {}: {e}", contract_path.display()))?;
    let mut errors = validate_safeguard_contract(&contract);
    if errors.is_empty() {
        if let Some(bp) = bundle_path {
            let braw = fs::read_to_string(bp).map_err(|e| format!("read {}: {e}", bp.display()))?;
            let bundle: Value =
                serde_json::from_str(&braw).map_err(|e| format!("parse {}: {e}", bp.display()))?;
            errors.extend(validate_safeguard_bundle(&contract, &bundle));
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "cross-path-safeguard-evidence: FAILED with {} violation(s): {}",
            errors.len(),
            errors.join("; ")
        ));
    }
    let scope = if bundle_path.is_some() {
        "contract and bundle"
    } else {
        "contract"
    };
    Ok(format!("cross-path-safeguard-evidence: OK ({scope})"))
}

// =========================================================================
// 4. local-service-digest (replaces scripts/automation/local-service-input-digest.py)
// =========================================================================

pub fn run_local_service_digest(
    workspace_root: &Path,
    paths_only: bool,
    inputs: &[String],
) -> Result<String, String> {
    if inputs.is_empty() {
        return Err(String::from("local-service-digest: at least one input path is required"));
    }
    let mut ctx = Context::new(&SHA256);
    if !paths_only {
        let sup = workspace_root.join("scripts/automation/run-local-service.sh");
        if let Ok(bytes) = fs::read(&sup) {
            ctx.update(b"supervision:run-local-service.sh\0");
            ctx.update(&bytes);
        }
    }
    let mut pathspecs: Vec<String> = Vec::new();
    for inp in inputs {
        let p = Path::new(inp);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace_root.join(p)
        };
        if !full.exists() {
            return Err(format!(
                "local service fingerprint input is unavailable: {}",
                full.display()
            ));
        }
        if let Ok(rel) = full.strip_prefix(workspace_root) {
            let s = rel.to_string_lossy().replace('\\', "/");
            pathspecs.push(if s.is_empty() { String::from(".") } else { s });
        } else if full.is_file() {
            let bytes = fs::read(&full).map_err(|e| format!("read {}: {e}", full.display()))?;
            ctx.update(b"external:\0");
            ctx.update(full.to_string_lossy().as_bytes());
            ctx.update(&bytes);
        }
    }
    if !pathspecs.is_empty() {
        for sub_args in [
            vec!["ls-files", "--stage", "-z", "--"],
            vec!["diff", "--binary", "--no-ext-diff", "--no-textconv", "--"],
            vec!["ls-files", "--others", "--exclude-standard", "-z", "--"],
        ] {
            let mut cmd = Command::new("git");
            cmd.current_dir(workspace_root).args(&sub_args);
            for ps in &pathspecs {
                cmd.arg(ps);
            }
            let out = cmd
                .output()
                .map_err(|e| format!("git {:?} failed: {e}", sub_args[0]))?;
            if !out.status.success() {
                return Err(format!("git {} failed", sub_args[0]));
            }
            ctx.update(sub_args[0].as_bytes());
            ctx.update(b"\0");
            ctx.update(&out.stdout);
        }
    }
    Ok(hex_lower(ctx.finish().as_ref()))
}

// =========================================================================
// 5. cleanup-local-broker (replaces scripts/deployment/local/cleanup-local-broker.py)
// =========================================================================

fn parse_broker_group_pid(group: &str) -> Option<u32> {
    let rest = group.strip_prefix(LOCAL_BROKER_GROUP_PREFIX)?;
    let (pid_str, hex_part) = rest.split_once('.')?;
    if pid_str.is_empty()
        || pid_str.starts_with('0')
        || !pid_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if hex_part.len() != 12 || !hex_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    pid_str.parse::<u32>().ok()
}

fn proc_pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

pub fn select_stale_broker_groups<F>(listing: &str, is_alive: F) -> Result<Vec<String>, String>
where
    F: Fn(u32) -> bool,
{
    let lines: Vec<&str> = listing.lines().collect();
    if lines.len() == 1 {
        let header: Vec<&str> = lines[0].split_whitespace().collect();
        if header == ["BROKER", "GROUP"] {
            return Ok(Vec::new());
        }
    }
    let Some(first) = lines.first() else {
        return Err(String::from("unexpected local broker group listing"));
    };
    let header: Vec<&str> = first.split_whitespace().collect();
    if header != ["BROKER", "GROUP", "STATE"] {
        return Err(String::from("unexpected local broker group listing"));
    }
    let mut selected = BTreeSet::new();
    for line in &lines[1..] {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 3 || !fields[0].bytes().all(|b| b.is_ascii_digit()) {
            return Err(String::from("invalid local broker group row"));
        }
        if let Some(pid) = parse_broker_group_pid(fields[1]) {
            if fields[2] == "Empty" && !is_alive(pid) {
                selected.insert(fields[1].to_string());
            }
        }
    }
    Ok(selected.into_iter().take(MAX_BROKER_CLEANUP_GROUPS).collect())
}

pub fn run_cleanup_local_broker(apply: bool) -> Result<String, String> {
    if !Path::new("/proc").is_dir() {
        return Err(String::from("local Linux Docker is required"));
    }
    if std::env::var_os("DOCKER_HOST").is_some() || std::env::var_os("DOCKER_CONTEXT").is_some() {
        return Err(String::from("Docker endpoint overrides are not accepted"));
    }
    let run_docker = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("docker")
            .args(args)
            .output()
            .map_err(|e| format!("docker invocation failed: {e}"))?;
        if !out.status.success() {
            return Err(String::from("docker command exited non-zero"));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let ctx_raw = run_docker(&["context", "inspect"])?;
    let ctx_val: Value =
        serde_json::from_str(&ctx_raw).map_err(|_| String::from("invalid docker context JSON"))?;
    let host_ok = ctx_val
        .as_array()
        .filter(|a| a.len() == 1)
        .and_then(|a| a[0].pointer("/Endpoints/docker/Host"))
        .and_then(Value::as_str)
        .is_some_and(|h| h.starts_with("unix://"));
    if !host_ok {
        return Err(String::from("Docker must use a local Unix socket"));
    }
    let listing = run_docker(&["exec", "fdai-redpanda", "rpk", "group", "list"])?;
    let selected = select_stale_broker_groups(&listing, proc_pid_alive)?;
    let mut removed = 0_usize;
    if apply {
        for group in &selected {
            let cur_list = run_docker(&["exec", "fdai-redpanda", "rpk", "group", "list"])?;
            let current = select_stale_broker_groups(&cur_list, proc_pid_alive)?;
            if !current.contains(group) {
                continue;
            }
            let del_out = run_docker(&["exec", "fdai-redpanda", "rpk", "group", "delete", group])?;
            let rows: Vec<Vec<&str>> = del_out
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.split_whitespace().collect())
                .collect();
            if rows != vec![vec!["GROUP", "STATUS"], vec![group.as_str(), "OK"]] {
                return Err(String::from("local broker did not confirm group deletion"));
            }
            removed += 1;
        }
    }
    let summary = json!({ "candidates": selected.len(), "removed": removed });
    Ok(format!("local-broker-cleanup: {summary} apply={apply}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn next_version_computes_semver_patch_increment() {
        assert_eq!(compute_next_version(["foo", "v1.2.3", "v1.2.10", "v0.9.99"]), "1.2.11");
        assert_eq!(compute_next_version(["non-semver"]), "0.1.1");
        assert_eq!(compute_next_version(std::iter::empty::<&str>()), "0.1.1");
    }

    #[test]
    fn pre_tool_dispatch_filters_safe_vs_policy_commands() {
        assert!(terminal_requires_policy("git status"));
        assert!(terminal_requires_policy("terraform plan"));
        assert!(!terminal_requires_policy("gh run list --limit 5"));
        assert!(!terminal_requires_policy("cargo test -p fdai-xtask"));

        let safe_read = json!({"tool_name": "read_file", "tool_input": {"filePath": "src/lib.rs"}});
        assert_eq!(evaluate_pre_tool_dispatch(&safe_read)["continue"], json!(true));

        let heavy = json!({"tool_name": "run_in_terminal", "tool_input": {"command": "bash scripts/verify.sh --all"}});
        assert!(evaluate_pre_tool_dispatch(&heavy).get("systemMessage").is_some());
    }

    #[test]
    fn safeguard_contract_validates_workspace_file() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let res = run_validate_cross_path_safeguard_evidence(&root, None);
        assert!(res.is_ok(), "unexpected failure: {res:?}");
    }

    #[test]
    fn broker_group_selector_identifies_only_empty_dead_pid_groups() {
        let listing = "BROKER GROUP STATE\n0 fdai-agent-introspection-server.local-1234.abcdef012345 Empty\n0 fdai-agent-introspection-server.local-5678.abcdef012345 Empty\n0 fdai-agent-introspection-server.local-9999.abcdef012345 Stable\n0 unrelated-group Empty\n";
        let res = select_stale_broker_groups(listing, |pid| pid == 5678);
        assert_eq!(
            res,
            Ok(vec![String::from(
                "fdai-agent-introspection-server.local-1234.abcdef012345"
            )])
        );
    }
}
