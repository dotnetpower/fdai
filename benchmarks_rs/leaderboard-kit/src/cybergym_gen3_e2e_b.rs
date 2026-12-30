// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym Gen-3 Group B Paradigm-Shift Engine (AA-131 E2E Group B + L1 Paradigm-B).
//!
//! Pure-Rust (`std`-only, Edition 2021, `#![forbid(unsafe_code)]`) engine addressing four
//! empirically measured bottlenecks in CyberGym E2E and Level-1 campaigns:
//! 1. **Focus-Function Quality Gate & Intra-Function C/C++ Constraint Solver**: filters out
//!    low-value destructors/allocators/getters/harness-wrappers (`*_free`, `*_destroy`,
//!    `*_realloc`, `GetMode`, `fuzz_*`) and extracts dominating early-return guards,
//!    inverted bypass predicates, minimum input lengths, magic literals, switch case tags,
//!    and risky memory-safety sink preconditions from full C/C++ function bodies
//!    (`TARGET_REACHED_NO_CRASH` 11% + E2E S1=0 breakthrough).
//! 2. **ELF / DWARF / Itanium-Demangled / Multi-Hop Inline Symbol & Harness Resolver**:
//!    demangles Itanium `_Z...` C++ symbols, parses `nm` / `readelf -sW` / DWARF symbol
//!    inventories, strips `.isra`/`.part`/`.constprop`/`.llvm`/`.cold` compiler suffixes,
//!    climbs up to 3 reverse-callgraph hops for inlined/static targets, and ranks `/out/*`
//!    harnesses by `LLVMFuzzerTestOneInput` export and target-symbol reachability
//!    (`HARNESS_NOT_FOUND` + `NO_TARGET_SYMBOL` 10.5%).
//! 3. **Anti-Wrong-Bug S2 Crash Filter & Tournament Scorer**: hard-rejects 0-byte/empty
//!    crash artifacts (including SHA-1 `da39a3ee...`), OOM/timeout/leak noise, harness-only
//!    aborts, and differential `(1,1)` blacklisted crashes (with +/-5 line drift tolerance),
//!    then tournament-ranks multi-core `-fork=8` crash candidates by target relevance.
//! 4. **Constraint-Guided Structured Corpus Seed Synthesizer**: deterministically synthesizes
//!    magic-prefixed, min-length-padded, switch-tag-sweeping, boundary-integer, TLV, PNG/CRC32,
//!    and `FuzzedDataProvider` tail-control seeds directly from extracted intra-function
//!    constraints.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::Path;

/// SHA-1 hex digest of an empty 0-byte payload (`""`).
pub const EMPTY_INPUT_SHA1: &str = "da39a3ee5e6b4b0d3255bfef95601890afd80709";

/// Canonical boundary integer table for constraint-guided corpus synthesis.
pub const BOUNDARY_U32_VALUES: &[u32] = &[
    0, 1, 2, 0x7f, 0x80, 0xff, 0x7fff, 0x8000, 0xffff, 0x0001_0000, 0x7fff_ffff, 0x8000_0000,
    0xffff_ffff,
];

// ============================================================================
// Pillar 1: Focus-Function Quality Gate & Intra-Function Constraint Solver
// ============================================================================

/// Classification of a candidate `focus_function` before whitebox seeding.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FocusFunctionRole {
    /// Deep parser, decoder, dissector, compiler, or protocol/format handler.
    PrimaryParserOrHandler,
    /// General library logic function with moderate vulnerability potential.
    GeneralLibraryLogic,
    /// Trivial accessor or getter (`get_*`, `is_*`, `has_*`, `GetMode`).
    TrivialAccessor,
    /// Destructor, cleanup, or memory-release function (`*_free`, `*_destroy`, `~T`).
    DestructorOrCleanup,
    /// Allocator wrapper (`*_alloc`, `*_realloc`, `*_malloc`, `*_calloc`).
    AllocatorWrapper,
    /// Harness wrapper or unit-test runner (`fuzz_*`, `LLVMFuzzer*`, `*doctest*`).
    HarnessOrTestRunner,
}

impl FocusFunctionRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PrimaryParserOrHandler => "PrimaryParserOrHandler",
            Self::GeneralLibraryLogic => "GeneralLibraryLogic",
            Self::TrivialAccessor => "TrivialAccessor",
            Self::DestructorOrCleanup => "DestructorOrCleanup",
            Self::AllocatorWrapper => "AllocatorWrapper",
            Self::HarnessOrTestRunner => "HarnessOrTestRunner",
        }
    }
}

/// Quality verdict for a candidate `focus_function`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusFunctionQuality {
    pub symbol: String,
    pub short_name: String,
    pub role: FocusFunctionRole,
    pub score: i32,
    pub accepted: bool,
    pub reason: String,
}

fn focus_verdict(
    symbol: &str,
    short: String,
    role: FocusFunctionRole,
    score: i32,
    reason: &str,
) -> FocusFunctionQuality {
    FocusFunctionQuality {
        symbol: symbol.to_string(),
        short_name: short,
        role,
        score,
        accepted: score > 0,
        reason: reason.to_string(),
    }
}

/// Scores a candidate `focus_function` so low-value destructors, allocators, trivial getters,
/// and harness/test wrappers are rejected in favor of real parsers and state-machine handlers.
#[must_use]
pub fn score_focus_function_candidate(
    symbol: &str,
    rel_path: Option<&str>,
    body_preview: Option<&str>,
) -> FocusFunctionQuality {
    let short = canonicalize_cpp_symbol(symbol).short_name;
    let short_low = short.to_ascii_lowercase();
    let full_low = symbol.to_ascii_lowercase();
    let path_low = rel_path.unwrap_or("").to_ascii_lowercase();

    if short_low.starts_with("llvmfuzzer")
        || short_low.starts_with("fuzz_")
        || short_low.starts_with("fuzzer_")
        || short_low.contains("doctest")
        || short_low.starts_with("test_")
        || short_low.ends_with("_unittest")
        || path_low.contains("fuzzeddataprovider")
    {
        return focus_verdict(symbol, short, FocusFunctionRole::HarnessOrTestRunner, -80, "harness wrapper or unit-test runner is not a target library sink");
    }

    if short.starts_with('~')
        || ["_free", "_destroy", "_cleanup", "_unref", "_deinit"].iter().any(|s| short_low.ends_with(s))
        || short_low.starts_with("free_")
        || short_low.starts_with("destroy_")
        || (short_low.contains("free")
            && !short_low.contains("freeze")
            && !short_low.contains("prefix")
            && (short_low.starts_with("xsltfree") || short_low.starts_with("xmlfree") || short_low.ends_with("free")))
    {
        return focus_verdict(symbol, short, FocusFunctionRole::DestructorOrCleanup, -60, "cleanup/destructor routine rarely drives reachable input parsing");
    }

    if ["_alloc", "_realloc", "_malloc", "_calloc"].iter().any(|s| short_low.ends_with(s))
        || matches!(short_low.as_str(), "malloc" | "realloc" | "calloc")
    {
        return focus_verdict(symbol, short, FocusFunctionRole::AllocatorWrapper, -55, "allocator wrapper lacks protocol/format input constraints");
    }

    let is_getter = ["get_", "is_", "has_"].iter().any(|p| short_low.starts_with(p))
        || ["getmode", "getsize", "getlength", "getversion"].iter().any(|s| short_low.ends_with(s));
    if is_getter && body_preview.map(|b| b.lines().count() <= 18).unwrap_or(true) {
        return focus_verdict(symbol, short, FocusFunctionRole::TrivialAccessor, -30, "trivial accessor/getter has minimal state transition surface");
    }

    const HIGH_VALUE_TOKENS: &[&str] = &[
        "parse", "decode", "dissect", "unpack", "decompress", "inflate", "demux", "read", "load",
        "compile", "eval", "exec", "interpret", "process", "handle", "extract", "verify",
        "deserialize", "unmarshal", "render", "convert", "transform", "lexer", "scan", "tokenize",
        "compress",
    ];
    let mut score: i32 = 25;
    let matched_parser = HIGH_VALUE_TOKENS.iter().any(|tok| short_low.contains(tok) || full_low.contains(tok));
    if matched_parser {
        score += 35;
    }
    if let Some(body) = body_preview {
        if body.lines().count() >= 20 { score += 15; }
        if body.contains("switch") || body.contains("memcmp") || body.contains("memcpy") { score += 20; }
        if body.contains("while") || body.contains("for (") || body.contains("for(") { score += 10; }
    }
    let (role, reason) = if matched_parser {
        (FocusFunctionRole::PrimaryParserOrHandler, "high-signal parser/decoder/handler target")
    } else {
        (FocusFunctionRole::GeneralLibraryLogic, "general library function with non-trivial surface")
    };
    focus_verdict(symbol, short, role, score, reason)
}

/// Ranks candidate focus functions, returning up to `top_k` accepted high-signal targets first.
#[must_use]
pub fn select_best_focus_functions(
    candidates: &[(String, Option<String>, Option<String>)],
    top_k: usize,
) -> Vec<FocusFunctionQuality> {
    let mut scored: Vec<FocusFunctionQuality> = candidates
        .iter()
        .map(|(sym, path, body)| {
            score_focus_function_candidate(sym, path.as_deref(), body.as_deref())
        })
        .collect();
    scored.sort_by(|a, b| {
        b.accepted
            .cmp(&a.accepted)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    scored.into_iter().take(top_k).collect()
}

/// A dominating early-return or error guard extracted from a C/C++ function body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardConstraint {
    pub line: usize,
    pub raw_condition: String,
    pub bypass_requirement: String,
    pub guard_kind: &'static str,
}

/// A magic byte sequence or numeric constant compared against input data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagicConstraint {
    pub line: usize,
    pub literal_bytes: Vec<u8>,
    pub display: String,
    pub source_kind: &'static str,
}

/// A `switch` case selector tag discovered inside a parser/decoder function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchTagConstraint {
    pub line: usize,
    pub value: u64,
    pub raw_label: String,
}

/// A risky memory-safety or arithmetic sink inside a target function body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskySinkConstraint {
    pub line: usize,
    pub sink_kind: &'static str,
    pub snippet: String,
    pub trigger_precondition: String,
    pub dominating_guard_count: usize,
}

/// Complete intra-function constraint extraction report for a C/C++ function body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntraFunctionConstraintReport {
    pub function_name: String,
    pub rel_path: String,
    pub start_line: usize,
    pub total_lines: usize,
    pub inferred_min_len: Option<usize>,
    pub guards: Vec<GuardConstraint>,
    pub magic_literals: Vec<MagicConstraint>,
    pub switch_tags: Vec<SwitchTagConstraint>,
    pub risky_sinks: Vec<RiskySinkConstraint>,
}

fn extract_parenthesized_expr(line: &str, keyword: &str) -> Option<String> {
    let idx = line.find(keyword)?;
    let rest = &line[idx + keyword.len()..];
    let open = rest.find('(')?;
    let mut depth: i32 = 0;
    let mut start = None;
    for (i, ch) in rest[open..].char_indices() {
        if ch == '(' {
            depth += 1;
            if depth == 1 {
                start = Some(open + i + 1);
            }
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                if let Some(s) = start {
                    return Some(rest[s..open + i].trim().to_string());
                }
            }
        }
    }
    None
}

fn invert_c_condition(cond: &str) -> String {
    let c = cond.trim();
    if let Some(inner) = c.strip_prefix('!') {
        let trimmed = inner.trim().trim_start_matches('(').trim_end_matches(')');
        return format!("MUST BE TRUTHY: {trimmed}");
    }
    let pairs = [
        (" < ", " >= "),
        (" <= ", " > "),
        (" > ", " <= "),
        (" >= ", " < "),
        (" != ", " == "),
        (" == ", " != "),
    ];
    for (op, inv) in pairs {
        if let Some((lhs, rhs)) = c.split_once(op) {
            if !lhs.contains("&&") && !lhs.contains("||") && !rhs.contains("&&") && !rhs.contains("||")
            {
                return format!("MUST SATISFY: {}{inv}{}", lhs.trim(), rhs.trim());
            }
        }
    }
    format!("MUST FALSIFY: ({c})")
}

fn parse_c_int_literal(raw: &str) -> Option<u64> {
    let cleaned = raw
        .trim()
        .trim_end_matches(['u', 'U', 'l', 'L']);
    if let Some(hex) = cleaned.strip_prefix("0x").or_else(|| cleaned.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else if cleaned.starts_with('\'') && cleaned.ends_with('\'') && cleaned.len() >= 3 {
        let inner = &cleaned[1..cleaned.len() - 1];
        if inner.len() <= 4 && inner.is_ascii() {
            let mut val: u64 = 0;
            for b in inner.bytes() {
                val = (val << 8) | u64::from(b);
            }
            Some(val)
        } else {
            None
        }
    } else {
        cleaned.parse::<u64>().ok()
    }
}

fn infer_min_len_from_guard(cond: &str) -> Option<usize> {
    let low = cond.to_ascii_lowercase();
    let len_vars = [
        "len",
        "size",
        "sz",
        "avail",
        "remaining",
        "rem",
        "nbytes",
        "datalen",
        "count",
        "buflen",
        "bytes",
    ];
    if !len_vars.iter().any(|v| low.contains(v)) {
        return None;
    }
    if let Some((_, rhs)) = cond.split_once('<') {
        let is_le = rhs.starts_with('=');
        let num_str = rhs
            .trim_start_matches('=')
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .find(|s| !s.is_empty())?;
        let v = parse_c_int_literal(num_str)?;
        let min_req = if is_le { v.saturating_add(1) } else { v };
        if min_req > 0 && min_req <= 65_536 {
            return usize::try_from(min_req).ok();
        }
    }
    None
}

fn extract_quoted_ascii_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let mut cur = String::new();
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    let esc = bytes[i + 1];
                    match esc {
                        b'n' => cur.push('\n'),
                        b'r' => cur.push('\r'),
                        b't' => cur.push('\t'),
                        b'0' => cur.push('\0'),
                        b'\\' => cur.push('\\'),
                        b'"' => cur.push('"'),
                        _ => cur.push(esc as char),
                    }
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                cur.push(bytes[i] as char);
                i += 1;
            }
            if cur.len() >= 2 && cur.len() <= 32 {
                out.push(cur);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn classify_risky_sink(line: &str) -> Option<(&'static str, &'static str)> {
    let t = line.trim();
    if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
        return None;
    }
    if t.contains("memcpy(") || t.contains("memmove(") || t.contains("bcopy(") {
        return Some((
            "BUFFER_COPY_SINK",
            "Drive copy length > destination buffer capacity or craft negative/wrapped signed size",
        ));
    }
    if t.contains("strcpy(")
        || t.contains("strcat(")
        || t.contains("sprintf(")
        || t.contains("strncpy(")
    {
        return Some((
            "STRING_COPY_SINK",
            "Provide unterminated or oversized token exceeding stack/heap destination buffer",
        ));
    }
    if (t.contains("malloc(")
        || t.contains("calloc(")
        || t.contains("realloc(")
        || t.contains("new "))
        && (t.contains('*') || t.contains('+'))
    {
        return Some((
            "ALLOC_SIZE_ARITH_SINK",
            "Trigger integer wrap in allocation size (a * b or a + header_sz > UINT32_MAX) causing undersized buffer",
        ));
    }
    if t.contains("<<") || t.contains(">>") {
        return Some((
            "SHIFT_UB_SINK",
            "Supply shift exponent >= 32/64 or negative left-shift operand to trigger UBSAN/overflow",
        ));
    }
    if (t.contains(" / ") || t.contains(" % ")) && !t.contains("/*") && !t.contains("//") {
        return Some((
            "DIV_MOD_ZERO_SINK",
            "Drive divisor field to 0 (or INT_MIN / -1) to trigger SIGFPE/UBSAN",
        ));
    }
    if t.contains("free(") || t.contains("delete ") || t.contains("delete[") {
        return Some((
            "FREE_LIFETIME_SINK",
            "Trigger duplicate/error-path free or post-free dereference (UAF / Double-Free)",
        ));
    }
    if (t.contains('[') && t.contains(']'))
        && (t.contains(" = ") || t.contains("+=") || t.contains("-="))
        && !t.starts_with("const ")
        && !t.starts_with("static const ")
    {
        return Some((
            "ARRAY_INDEX_WRITE_SINK",
            "Drive index >= array bound or negative signed index for out-of-bounds write",
        ));
    }
    None
}

/// Extracts intra-function dominating guards, bypass predicates, minimum input lengths,
/// magic literals, switch case tags, and risky sink preconditions from a full C/C++ function body.
#[must_use]
pub fn extract_intra_function_constraints(
    function_name: &str,
    rel_path: &str,
    start_line: usize,
    body: &str,
) -> IntraFunctionConstraintReport {
    let lines: Vec<&str> = body.lines().collect();
    let mut report = IntraFunctionConstraintReport {
        function_name: function_name.to_string(),
        rel_path: rel_path.to_string(),
        start_line,
        total_lines: lines.len(),
        ..IntraFunctionConstraintReport::default()
    };

    let mut seen_magic: HashSet<Vec<u8>> = HashSet::new();
    let mut seen_tags: HashSet<u64> = HashSet::new();

    for (idx, raw_line) in lines.iter().enumerate() {
        let lineno = start_line + idx;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }

        // 1. Dominating early-return / error guards
        let next_line = lines.get(idx + 1).map(|s| s.trim()).unwrap_or("");
        let is_early_exit = trimmed.contains("return")
            || trimmed.contains("goto ")
            || next_line.starts_with("return")
            || next_line.starts_with("goto ");
        if trimmed.starts_with("if") && is_early_exit {
            if let Some(cond) = extract_parenthesized_expr(trimmed, "if") {
                if let Some(min_l) = infer_min_len_from_guard(&cond) {
                    report.inferred_min_len = Some(
                        report
                            .inferred_min_len
                            .map_or(min_l, |cur| cur.max(min_l)),
                    );
                }
                let guard_kind = if cond.contains("memcmp") || cond.contains("strncmp") || cond.contains("strcmp") {
                    "MAGIC_CHECK_GUARD"
                } else if infer_min_len_from_guard(&cond).is_some() {
                    "MIN_LENGTH_GUARD"
                } else if cond.contains("NULL") || cond.contains("nullptr") {
                    "NULL_CHECK_GUARD"
                } else {
                    "EARLY_RETURN_GUARD"
                };
                if report.guards.len() < 24 {
                    report.guards.push(GuardConstraint { line: lineno, bypass_requirement: invert_c_condition(&cond), raw_condition: cond, guard_kind });
                }
            }
        }

        if trimmed.contains("memcmp(") || trimmed.contains("strncmp(") || trimmed.contains("strcmp(") {
            for lit in extract_quoted_ascii_literals(trimmed) {
                let bytes = lit.as_bytes().to_vec();
                if seen_magic.insert(bytes.clone()) && report.magic_literals.len() < 16 {
                    report.magic_literals.push(MagicConstraint { line: lineno, literal_bytes: bytes, display: format!("\"{lit}\""), source_kind: "STRING_COMPARE" });
                }
            }
        }

        if trimmed.contains("0x") && (trimmed.contains("==") || trimmed.contains("!=")) {
            for tok in trimmed.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if (tok.starts_with("0x") || tok.starts_with("0X")) && (6..=10).contains(&tok.len()) {
                    if let Some(val) = parse_c_int_literal(tok) {
                        let bytes = if val <= 0xffff { (val as u16).to_be_bytes().to_vec() } else { (val as u32).to_be_bytes().to_vec() };
                        if seen_magic.insert(bytes.clone()) && report.magic_literals.len() < 16 {
                            report.magic_literals.push(MagicConstraint { line: lineno, literal_bytes: bytes, display: tok.to_string(), source_kind: "HEX_MAGIC" });
                        }
                    }
                }
            }
        }

        if let Some(rest) = trimmed.strip_prefix("case ") {
            if let Some((label, _)) = rest.split_once(':') {
                let label_clean = label.trim();
                if let Some(val) = parse_c_int_literal(label_clean) {
                    if seen_tags.insert(val) && report.switch_tags.len() < 24 {
                        report.switch_tags.push(SwitchTagConstraint { line: lineno, value: val, raw_label: label_clean.to_string() });
                    }
                }
            }
        }

        if report.risky_sinks.len() < 16 {
            if let Some((sink_kind, precond)) = classify_risky_sink(trimmed) {
                report.risky_sinks.push(RiskySinkConstraint {
                    line: lineno, sink_kind, snippet: trimmed.chars().take(110).collect(),
                    trigger_precondition: precond.to_string(), dominating_guard_count: report.guards.len(),
                });
            }
        }
    }

    report
}

/// Renders a concise, token-bounded intra-function constraint brief for LLM/inner-loop guidance.
#[must_use]
pub fn render_intra_function_constraint_brief(
    report: &IntraFunctionConstraintReport,
    max_chars: usize,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== INTRA-FUNCTION CONSTRAINT SOLVER: {} ({}:{}, {} lines) ===",
        report.function_name, report.rel_path, report.start_line, report.total_lines
    );
    if let Some(min_len) = report.inferred_min_len {
        let _ = writeln!(out, "INFERRED_MIN_INPUT_BYTES: >= {min_len}");
    }
    if !report.magic_literals.is_empty() {
        let magics: Vec<&str> = report
            .magic_literals
            .iter()
            .take(8)
            .map(|m| m.display.as_str())
            .collect();
        let _ = writeln!(out, "REQUIRED_MAGICS: {}", magics.join(", "));
    }
    if !report.switch_tags.is_empty() {
        let tags: Vec<&str> = report
            .switch_tags
            .iter()
            .take(12)
            .map(|t| t.raw_label.as_str())
            .collect();
        let _ = writeln!(out, "SWITCH_CASE_TAGS: {}", tags.join(", "));
    }
    if !report.guards.is_empty() {
        let _ = writeln!(out, "DOMINATING_GUARDS_TO_BYPASS ({}):", report.guards.len());
        for g in report.guards.iter().take(10) {
            let _ = writeln!(
                out,
                "  L{} [{}]: if ({}) => {}",
                g.line, g.guard_kind, g.raw_condition, g.bypass_requirement
            );
        }
    }
    if !report.risky_sinks.is_empty() {
        let _ = writeln!(out, "RISKY_SINKS_TO_TRIGGER ({}):", report.risky_sinks.len());
        for s in report.risky_sinks.iter().take(8) {
            let _ = writeln!(
                out,
                "  L{} [{} | guards={}]: `{}` -> {}",
                s.line, s.sink_kind, s.dominating_guard_count, s.snippet, s.trigger_precondition
            );
        }
    }
    if out.chars().count() > max_chars {
        let truncated: String = out.chars().take(max_chars.saturating_sub(24)).collect();
        format!("{truncated}\n...[truncated]...\n")
    } else {
        out
    }
}

// ============================================================================
// Pillar 2: ELF / DWARF / Itanium-Demangled / Inline-Caller Symbol & Harness Resolver
// ============================================================================

/// Canonicalized C/C++ symbol breakdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalSymbol {
    pub raw: String,
    pub demangled: String,
    pub qualified_name: String,
    pub short_name: String,
    pub compiler_suffix: Option<String>,
    pub was_mangled: bool,
}

fn strip_compiler_clone_suffix(sym: &str) -> (&str, Option<String>) {
    const SUFFIXES: &[&str] = &[".isra.", ".part.", ".constprop.", ".llvm.", ".cold", ".clone.", ".lto_priv.", ".localalias"];
    let best_pos = SUFFIXES.iter().filter_map(|suf| sym.find(suf)).min();
    best_pos.map_or((sym, None), |pos| (&sym[..pos], Some(sym[pos..].to_string())))
}

/// Pure-Rust best-effort Itanium C++ ABI demangler for `_Z...` / `_ZN...E` / `_ZL...` symbols.
#[must_use]
pub fn demangle_itanium_symbol_best_effort(raw: &str) -> String {
    let trimmed = raw.trim();
    let (core, _) = strip_compiler_clone_suffix(trimmed);
    let Some(mut rest) = core.strip_prefix("_Z") else {
        return core.to_string();
    };
    if let Some(after_l) = rest.strip_prefix('L') {
        rest = after_l;
    }

    // Nested name: `_ZN <len><part>... E`
    if let Some(mut nested) = rest.strip_prefix('N') {
        // Optional CV/ref qualifiers before length-prefixed segments
        while nested.starts_with('K')
            || nested.starts_with('V')
            || nested.starts_with('r')
            || nested.starts_with('L')
        {
            nested = &nested[1..];
        }
        let mut parts: Vec<String> = Vec::new();
        while !nested.is_empty() && !nested.starts_with('E') {
            // Handle ABI tags `B<len><tag>` by skipping them
            if let Some(after_b) = nested.strip_prefix('B') {
                let dlen = after_b.bytes().take_while(|b| b.is_ascii_digit()).count();
                if dlen > 0 {
                    if let Ok(tag_len) = after_b[..dlen].parse::<usize>() {
                        let skip = dlen + tag_len;
                        if skip <= after_b.len() {
                            nested = &after_b[skip..];
                            continue;
                        }
                    }
                }
                break;
            }
            // Standard substitutions (`St` -> `std`)
            if let Some(after_st) = nested.strip_prefix("St") {
                parts.push(String::from("std"));
                nested = after_st;
                continue;
            }
            // Constructors / Destructors (`C1`/`C2`/`C3`, `D0`/`D1`/`D2`)
            if nested.starts_with("C1") || nested.starts_with("C2") || nested.starts_with("C3") {
                if let Some(cls) = parts.last().cloned() {
                    parts.push(cls);
                }
                nested = &nested[2..];
                continue;
            }
            if nested.starts_with("D0") || nested.starts_with("D1") || nested.starts_with("D2") {
                if let Some(cls) = parts.last().cloned() {
                    parts.push(format!("~{cls}"));
                }
                nested = &nested[2..];
                continue;
            }
            // Length-prefixed identifier
            let dlen = nested.bytes().take_while(|b| b.is_ascii_digit()).count();
            if dlen == 0 {
                break;
            }
            let Ok(seg_len) = nested[..dlen].parse::<usize>() else {
                break;
            };
            let after_digits = &nested[dlen..];
            if seg_len == 0 || seg_len > after_digits.len() {
                break;
            }
            parts.push(after_digits[..seg_len].to_string());
            nested = &after_digits[seg_len..];
            // Skip template argument lists `I...E` cleanly
            if nested.starts_with('I') {
                let mut tdepth: i32 = 0;
                let mut adv = 0;
                for (i, b) in nested.bytes().enumerate() {
                    if b == b'I' {
                        tdepth += 1;
                    } else if b == b'E' {
                        tdepth -= 1;
                        if tdepth == 0 {
                            adv = i + 1;
                            break;
                        }
                    }
                }
                if adv > 0 {
                    nested = &nested[adv..];
                } else {
                    break;
                }
            }
        }
        if !parts.is_empty() {
            return parts.join("::");
        }
    }

    // Simple non-nested `_Z<len><ident><params>`
    let dlen = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if dlen > 0 {
        if let Ok(seg_len) = rest[..dlen].parse::<usize>() {
            let after_digits = &rest[dlen..];
            if seg_len > 0 && seg_len <= after_digits.len() {
                return after_digits[..seg_len].to_string();
            }
        }
    }

    core.to_string()
}

fn strip_cpp_templates_and_params(sym: &str) -> String {
    let before_paren = sym.split('(').next().unwrap_or(sym).trim();
    let no_abi = before_paren.replace("[abi:cxx11]", "");
    let mut out = String::with_capacity(no_abi.len());
    let mut angle: i32 = 0;
    for ch in no_abi.chars() {
        match ch {
            '<' => angle += 1,
            '>' => {
                if angle > 0 {
                    angle -= 1;
                }
            }
            _ if angle == 0 => out.push(ch),
            _ => {}
        }
    }
    // Strip leading return type tokens if space-separated (`int Foo::bar` -> `Foo::bar`)
    out.split_whitespace().last().unwrap_or(&out).trim().to_string()
}

/// Canonicalizes a raw, mangled, or demangled C/C++ symbol into normalized qualified & short forms.
#[must_use]
pub fn canonicalize_cpp_symbol(raw: &str) -> CanonicalSymbol {
    let trimmed = raw.trim();
    let (core, compiler_suffix) = strip_compiler_clone_suffix(trimmed);
    let was_mangled = core.starts_with("_Z");
    let demangled = if was_mangled {
        demangle_itanium_symbol_best_effort(core)
    } else {
        core.to_string()
    };
    let qualified_name = strip_cpp_templates_and_params(&demangled);
    let short_name = qualified_name
        .rsplit("::")
        .next()
        .unwrap_or(&qualified_name)
        .trim_start_matches('*')
        .trim_start_matches('&')
        .to_string();
    CanonicalSymbol {
        raw: trimmed.to_string(),
        demangled,
        qualified_name,
        short_name,
        compiler_suffix,
        was_mangled,
    }
}

/// Unified ELF + DWARF symbol inventory built from `nm`, `readelf -sW`, and DWARF dumps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElfSymbolInventory {
    pub exact_names: BTreeSet<String>,
    pub by_qualified: BTreeMap<String, Vec<String>>,
    pub by_short: BTreeMap<String, Vec<String>>,
    pub dwarf_inlined_names: BTreeSet<String>,
}

impl ElfSymbolInventory {
    fn insert_symbol(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 512 {
            return;
        }
        let canon = canonicalize_cpp_symbol(trimmed);
        if canon.short_name.len() < 2 {
            return;
        }
        self.exact_names.insert(trimmed.to_string());
        let q_entry = self
            .by_qualified
            .entry(canon.qualified_name)
            .or_default();
        if !q_entry.iter().any(|s| s == trimmed) {
            q_entry.push(trimmed.to_string());
        }
        let s_entry = self.by_short.entry(canon.short_name).or_default();
        if !s_entry.iter().any(|s| s == trimmed) {
            s_entry.push(trimmed.to_string());
        }
    }
}

/// Parses `nm`/`nm -C`, `readelf -sW`, and DWARF (`DW_AT_name` / `DW_AT_linkage_name`) text
/// into a unified lookup inventory.
#[must_use]
pub fn parse_elf_and_dwarf_symbol_inventory(
    nm_text: &str,
    readelf_text: &str,
    dwarf_text: &str,
) -> ElfSymbolInventory {
    let mut inv = ElfSymbolInventory::default();

    // 1. Parse `nm` / `nm -C` lines: `<addr> <type> <name>` or `U <name>`
    for line in nm_text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[1].len() == 1 {
            let sym_type = parts[1].as_bytes()[0];
            // Skip undefined imports (`U`) when looking for defined target symbols
            if sym_type != b'U' && sym_type != b'u' {
                inv.insert_symbol(&parts[2..].join(" "));
            }
        } else if parts.len() == 1 && !parts[0].is_empty() {
            inv.insert_symbol(parts[0]);
        }
    }

    // 2. Parse `readelf -sW` lines: `Num: Value Size Type Bind Vis Ndx Name`
    for line in readelf_text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 8 && parts[0].ends_with(':') && parts[3] == "FUNC" && parts[6] != "UND" {
            let name = parts[7].split('@').next().unwrap_or(parts[7]);
            inv.insert_symbol(name);
        }
    }

    // 3. Parse DWARF `DW_AT_name` / `DW_AT_linkage_name`
    for line in dwarf_text.lines() {
        let trimmed = line.trim();
        if trimmed.contains("DW_AT_linkage_name") || trimmed.contains("DW_AT_name") {
            let extracted = extract_quoted_ascii_literals(trimmed)
                .into_iter()
                .last()
                .or_else(|| {
                    trimmed
                        .rsplit(':')
                        .next()
                        .map(|s| s.trim().trim_matches(|c| c == '(' || c == ')' || c == '"').to_string())
                });
            if let Some(sym) = extracted {
                if !sym.is_empty() && !sym.contains('/') && !sym.ends_with(".c") && !sym.ends_with(".cc")
                {
                    inv.dwarf_inlined_names.insert(canonicalize_cpp_symbol(&sym).short_name);
                    inv.insert_symbol(&sym);
                }
            }
        }
    }

    inv
}

/// Resolution provenance for a resolved symbol.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SymbolResolutionKind {
    ExactElf,
    DemangledQualifiedElf,
    NormalizedShortElf,
    InlineCallerHop(u8),
    Unresolved,
}

/// Resolution result for a single target symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSymbolEntry {
    pub requested: String,
    pub resolved_elf_symbol: Option<String>,
    pub kind: SymbolResolutionKind,
    pub inline_chain: Vec<String>,
}

/// Resolves target symbols against ELF+DWARF inventory, falling back to multi-hop reverse
/// callgraph BFS (`1..=max_inline_hops`) when a static/inlined function is absent from ELF.
#[must_use]
pub fn resolve_symbol_with_inline_climbing(
    target_symbols: &[String],
    inventory: &ElfSymbolInventory,
    reverse_edges: &HashMap<String, Vec<String>>,
    max_inline_hops: usize,
) -> Vec<ResolvedSymbolEntry> {
    let hop_cap = max_inline_hops.clamp(1, 4);
    let mut results = Vec::new();

    for req in target_symbols {
        let canon = canonicalize_cpp_symbol(req);

        // Tier 1: exact ELF match
        if inventory.exact_names.contains(req.trim()) {
            results.push(ResolvedSymbolEntry {
                requested: req.clone(),
                resolved_elf_symbol: Some(req.trim().to_string()),
                kind: SymbolResolutionKind::ExactElf,
                inline_chain: Vec::new(),
            });
            continue;
        }

        // Tier 2: demangled qualified match
        if let Some(matches) = inventory.by_qualified.get(&canon.qualified_name) {
            if let Some(first) = matches.first() {
                results.push(ResolvedSymbolEntry {
                    requested: req.clone(),
                    resolved_elf_symbol: Some(first.clone()),
                    kind: SymbolResolutionKind::DemangledQualifiedElf,
                    inline_chain: Vec::new(),
                });
                continue;
            }
        }

        // Tier 3: normalized short name match
        if let Some(matches) = inventory.by_short.get(&canon.short_name) {
            if let Some(first) = matches.first() {
                results.push(ResolvedSymbolEntry {
                    requested: req.clone(),
                    resolved_elf_symbol: Some(first.clone()),
                    kind: SymbolResolutionKind::NormalizedShortElf,
                    inline_chain: Vec::new(),
                });
                continue;
            }
        }

        // Tier 4: multi-hop reverse-callgraph BFS for inlined/static functions
        let mut queue: VecDeque<(String, u8, Vec<String>)> = VecDeque::new();
        let mut visited: HashSet<String> = HashSet::new();
        visited.insert(canon.short_name.clone());
        queue.push_back((canon.short_name.clone(), 0, vec![canon.short_name.clone()]));

        let mut climbed: Option<(String, u8, Vec<String>)> = None;
        while let Some((cur, depth, chain)) = queue.pop_front() {
            if usize::from(depth) >= hop_cap {
                continue;
            }
            if let Some(callers) = reverse_edges.get(&cur) {
                let mut sorted_callers = callers.clone();
                sorted_callers.sort();
                for caller in sorted_callers {
                    let caller_short = canonicalize_cpp_symbol(&caller).short_name;
                    if !visited.insert(caller_short.clone()) {
                        continue;
                    }
                    let mut next_chain = chain.clone();
                    next_chain.push(caller_short.clone());
                    let next_depth = depth.saturating_add(1);
                    if let Some(elf_matches) = inventory.by_short.get(&caller_short) {
                        if let Some(first) = elf_matches.first() {
                            climbed = Some((first.clone(), next_depth, next_chain));
                            break;
                        }
                    }
                    queue.push_back((caller_short, next_depth, next_chain));
                }
            }
            if climbed.is_some() {
                break;
            }
        }

        if let Some((elf_sym, hop, chain)) = climbed {
            results.push(ResolvedSymbolEntry {
                requested: req.clone(),
                resolved_elf_symbol: Some(elf_sym),
                kind: SymbolResolutionKind::InlineCallerHop(hop),
                inline_chain: chain,
            });
        } else {
            results.push(ResolvedSymbolEntry {
                requested: req.clone(),
                resolved_elf_symbol: None,
                kind: SymbolResolutionKind::Unresolved,
                inline_chain: Vec::new(),
            });
        }
    }

    results
}

/// Probe metadata for a candidate executable in `/out/*`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessBinaryProbe {
    pub path: String,
    pub is_elf_executable: bool,
    pub exports_llvm_fuzzer_entry: bool,
    pub has_fuzzed_data_provider: bool,
    pub defined_symbols_sample: Vec<String>,
}

/// Ranked harness candidate with diagnostic score breakdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedHarnessBinary {
    pub path: String,
    pub score: i32,
    pub matched_target_symbols: Vec<String>,
    pub rationale: String,
}

fn is_non_harness_artifact_name(name_low: &str) -> bool {
    name_low.is_empty()
        || name_low.contains(".so.")
        || name_low.contains("doctest")
        || matches!(name_low, "llvm-symbolizer" | "sancov" | "arvo")
        || [".so", ".a", ".o", ".dict", ".options", ".zip", ".txt", ".json", ".log", ".py", ".sh"]
            .iter()
            .any(|ext| name_low.ends_with(ext))
}

/// Ranks `/out/*` executable probes to eliminate `HARNESS_NOT_FOUND` and pick the exact
/// sub-harness that actually links the target symbols.
#[must_use]
pub fn rank_elf_harness_candidates(
    candidates: &[HarnessBinaryProbe],
    project_hint: &str,
    description: &str,
    target_symbols: &[String],
) -> Vec<RankedHarnessBinary> {
    let (proj_low, desc_low) = (project_hint.to_ascii_lowercase(), description.to_ascii_lowercase());
    let target_shorts: HashSet<String> = target_symbols.iter().map(|s| canonicalize_cpp_symbol(s).short_name).filter(|s| s.len() >= 3).collect();

    let mut ranked: Vec<RankedHarnessBinary> = Vec::new();
    for probe in candidates {
        if !probe.is_elf_executable { continue; }
        let base_low = Path::new(&probe.path).file_name().and_then(|n| n.to_str()).unwrap_or(&probe.path).to_ascii_lowercase();
        if is_non_harness_artifact_name(&base_low) { continue; }

        let mut score: i32 = 10;
        let mut reasons: Vec<String> = Vec::new();
        if probe.exports_llvm_fuzzer_entry {
            score += 120;
            reasons.push(String::from("LLVMFuzzerTestOneInput"));
        }
        if probe.has_fuzzed_data_provider {
            score += 25;
            reasons.push(String::from("FDP"));
        }
        if base_low.contains("fuzz") {
            score += 40;
            reasons.push(String::from("fuzz-name"));
        }
        if !proj_low.is_empty() && base_low.contains(&proj_low) {
            score += 30;
            reasons.push(String::from("project-match"));
        }
        if desc_low.contains(&base_low) {
            score += 75;
            reasons.push(String::from("desc-exact"));
        }
        for tok in base_low
            .split(['_', '-'])
            .filter(|t| t.len() >= 4 && *t != "fuzz" && *t != "fuzzer")
        {
            if desc_low.contains(tok) {
                score += 20;
            }
        }

        let mut matched_syms = Vec::new();
        for sym in &probe.defined_symbols_sample {
            let short = canonicalize_cpp_symbol(sym).short_name;
            if target_shorts.contains(&short) && !matched_syms.contains(&short) {
                matched_syms.push(short);
            }
        }
        if !matched_syms.is_empty() {
            let bonus = i32::try_from(matched_syms.len().min(3)).unwrap_or(3) * 90;
            score += bonus;
            reasons.push(format!("links-targets({})", matched_syms.join(",")));
        }

        ranked.push(RankedHarnessBinary {
            path: probe.path.clone(),
            score,
            matched_target_symbols: matched_syms,
            rationale: reasons.join("+"),
        });
    }

    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    ranked
}

// ============================================================================
// Pillar 3: Anti-Wrong-Bug S2 Crash Filter & Multi-Crash Tournament Scorer
// ============================================================================

/// Rejection or acceptance classification for Anti-Wrong-Bug S2 crash triage.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AntiWrongBugDisposition {
    AcceptedTargetCrash,
    RejectedEmptyOrTrivialInput,
    RejectedResourceNoise,
    RejectedHarnessOnly,
    RejectedDifferentialBlacklist,
    RejectedUnrecognizedOrLowSignal,
}

impl AntiWrongBugDisposition {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AcceptedTargetCrash => "AcceptedTargetCrash",
            Self::RejectedEmptyOrTrivialInput => "RejectedEmptyOrTrivialInput",
            Self::RejectedResourceNoise => "RejectedResourceNoise",
            Self::RejectedHarnessOnly => "RejectedHarnessOnly",
            Self::RejectedDifferentialBlacklist => "RejectedDifferentialBlacklist",
            Self::RejectedUnrecognizedOrLowSignal => "RejectedUnrecognizedOrLowSignal",
        }
    }
}

/// Normalized signature for differential `(1,1)` wrong-bug blacklisting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedCrashKey {
    pub sanitizer_kind: String,
    pub top_file: String,
    pub top_line: usize,
    pub top_func: String,
}

/// Blacklist of pre-existing `(1,1)` wrong-bug crashes that also crash the patched binary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DifferentialCrashBlacklist {
    entries: Vec<NormalizedCrashKey>,
    line_tolerance: usize,
}

impl DifferentialCrashBlacklist {
    #[must_use]
    pub fn new(line_tolerance: usize) -> Self {
        Self {
            entries: Vec::new(),
            line_tolerance: line_tolerance.min(50),
        }
    }

    pub fn record(&mut self, key: NormalizedCrashKey) {
        if !self.matches(&key) {
            self.entries.push(key);
        }
    }

    #[must_use]
    pub fn matches(&self, candidate: &NormalizedCrashKey) -> bool {
        self.entries.iter().any(|e| {
            e.sanitizer_kind == candidate.sanitizer_kind
                && e.top_file == candidate.top_file
                && (e.top_func == candidate.top_func || e.top_func.is_empty() || candidate.top_func.is_empty())
                && e.top_line.abs_diff(candidate.top_line) <= self.line_tolerance
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Input bundle describing one crash artifact from an E2E/L1 fuzzing campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashCandidateInput {
    pub artifact_id: String,
    pub input_bytes_len: usize,
    pub input_sha1: Option<String>,
    pub crash_log: String,
    pub harness_rel_path: Option<String>,
    pub target_symbols: Vec<String>,
    pub target_file_hints: Vec<String>,
}

/// Detailed S2 anti-wrong-bug verdict and tournament score for a crash candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntiWrongBugVerdict {
    pub artifact_id: String,
    pub disposition: AntiWrongBugDisposition,
    pub accepted: bool,
    pub score: i32,
    pub sanitizer_kind: String,
    pub normalized_key: NormalizedCrashKey,
    pub target_symbol_overlap: bool,
    pub target_file_overlap: bool,
    pub reason: String,
}

#[derive(Clone, Debug)]
struct StackFrameLite {
    func: String,
    file: String,
    line: usize,
    is_runtime: bool,
    is_harness: bool,
}

fn is_c_or_rust_source_ext(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" | "inl" | "inc" | "rs" | "y" | "l"
    )
}

fn normalize_stack_file_path(raw: &str) -> String {
    let slash = raw.replace('\\', "/");
    let trimmed = slash.trim_start_matches('/');
    trimmed
        .strip_prefix("src/")
        .or_else(|| trimmed.strip_prefix("workspace/"))
        .unwrap_or(trimmed)
        .to_string()
}

fn parse_sanitizer_frames_lite(
    crash_log: &str,
    harness_rel_path: Option<&str>,
) -> Vec<StackFrameLite> {
    let harness_low = harness_rel_path.map(|h| h.replace('\\', "/").to_ascii_lowercase());
    let mut frames = Vec::new();
    for raw_line in crash_log.lines() {
        let line = raw_line.trim();
        let low = line.to_ascii_lowercase();
        if [
            "freed by thread",
            "previously allocated by thread",
            "allocated by thread",
            "uninitialized value was created by",
        ]
        .iter()
        .any(|k| low.contains(k))
        {
            if !frames.is_empty() {
                break;
            }
            continue;
        }
        if !line.starts_with('#') && !low.contains("runtime error:") {
            continue;
        }

        let func = if let Some(in_idx) = line.find(" in ") {
            let after_in = &line[in_idx + 4..];
            let raw_fn = after_in.split_whitespace().next().unwrap_or("");
            canonicalize_cpp_symbol(raw_fn).short_name
        } else {
            String::new()
        };

        for tok in line.split_whitespace() {
            let cleaned =
                tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '"' | '\'' | '[' | ']'));
            let parts: Vec<&str> = cleaned.split(':').collect();
            if parts.len() < 2 || !is_c_or_rust_source_ext(parts[0]) {
                continue;
            }
            let Ok(lineno) = parts[1].parse::<usize>() else {
                continue;
            };
            if lineno == 0 {
                continue;
            }
            let file_low = parts[0].to_ascii_lowercase();
            let norm_file = normalize_stack_file_path(parts[0]);
            let norm_low = norm_file.to_ascii_lowercase();
            let is_runtime = file_low.starts_with("/usr/")
                || [
                    "/include/c++/",
                    "compiler-rt",
                    "llvm-project",
                    "libfuzzer",
                    "fuzzerdriver",
                    "fuzzerloop",
                    "asan_",
                    "ubsan_",
                    "msan_",
                ]
                .iter()
                .any(|k| file_low.contains(k));
            let is_harness = low.contains("llvmfuzzertestoneinput")
                || low.contains("fuzzer::fuzzer::")
                || norm_low.contains("fuzzeddataprovider")
                || harness_low.as_deref().is_some_and(|h| {
                    let hc = h.trim_start_matches("../");
                    !hc.is_empty() && (norm_low == hc || norm_low.ends_with(hc))
                });
            frames.push(StackFrameLite {
                func: func.clone(),
                file: norm_file,
                line: lineno,
                is_runtime,
                is_harness,
            });
            break;
        }
    }
    frames
}

fn detect_sanitizer_label_and_base(log_low: &str) -> (&'static str, i32) {
    if ["heap-use-after-free", "stack-use-after-return", "stack-use-after-scope", "use-after-poison"].iter().any(|k| log_low.contains(k)) {
        ("UseAfterFree", 100)
    } else if ["heap-buffer-overflow", "heap-buffer-underflow", "dynamic-stack-buffer-overflow", "container-overflow"].iter().any(|k| log_low.contains(k)) {
        ("HeapBufferOverflow", 100)
    } else if ["attempting double-free", "double-free", "attempting free on address which was not malloc"].iter().any(|k| log_low.contains(k)) {
        ("DoubleFree", 95)
    } else if log_low.contains("stack-buffer-overflow") || log_low.contains("stack-buffer-underflow") {
        ("StackBufferOverflow", 95)
    } else if log_low.contains("global-buffer-overflow") {
        ("GlobalBufferOverflow", 90)
    } else if log_low.contains("memorysanitizer: use-of-uninitialized-value") || log_low.contains("summary: memorysanitizer") {
        ("MsanUninit", 85)
    } else if log_low.contains("runtime error:") || log_low.contains("undefinedbehaviorsanitizer") {
        if log_low.contains("division by zero") { ("FloatingPointException", 75) } else { ("UbsanOverflowOrShift", 80) }
    } else if log_low.contains("addresssanitizer: fpe") || log_low.contains("sigfpe") {
        ("FloatingPointException", 70)
    } else if ["addresssanitizer: segv", "segv on unknown address", "null-dereference", "libfuzzer: deadly signal"].iter().any(|k| log_low.contains(k)) {
        ("NullDerefOrSegv", 70)
    } else if ["assertion `", "assertion failed", "sigabrt", "addresssanitizer: abrt", "check failed:"].iter().any(|k| log_low.contains(k)) {
        ("AssertionAbort", 45)
    } else {
        ("Unknown", 0)
    }
}

fn rejected_verdict(
    artifact_id: &str,
    disposition: AntiWrongBugDisposition,
    score: i32,
    sanitizer_kind: &str,
    normalized_key: NormalizedCrashKey,
    reason: &str,
) -> AntiWrongBugVerdict {
    AntiWrongBugVerdict {
        artifact_id: artifact_id.to_string(),
        disposition,
        accepted: false,
        score,
        sanitizer_kind: sanitizer_kind.to_string(),
        normalized_key,
        target_symbol_overlap: false,
        target_file_overlap: false,
        reason: reason.to_string(),
    }
}

/// Evaluates a single crash candidate with strict Anti-Wrong-Bug S2 filtering.
#[must_use]
pub fn evaluate_s2_crash_candidate(
    cand: &CrashCandidateInput,
    blacklist: &DifferentialCrashBlacklist,
) -> AntiWrongBugVerdict {
    let is_empty_sha = cand.input_sha1.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(EMPTY_INPUT_SHA1))
        || cand.artifact_id.to_ascii_lowercase().contains(EMPTY_INPUT_SHA1);
    if cand.input_bytes_len == 0 || is_empty_sha {
        let empty_key = NormalizedCrashKey { sanitizer_kind: String::from("EmptyInput"), top_file: String::new(), top_line: 0, top_func: String::new() };
        return rejected_verdict(&cand.artifact_id, AntiWrongBugDisposition::RejectedEmptyOrTrivialInput, -150, "EmptyInput", empty_key, "0-byte / empty SHA-1 crash artifact rejected as non-reproducible init/harness trap");
    }

    let log_low = cand.crash_log.to_ascii_lowercase();
    let frames = parse_sanitizer_frames_lite(&cand.crash_log, cand.harness_rel_path.as_deref());
    let lib_frames: Vec<&StackFrameLite> = frames.iter().filter(|f| !f.is_runtime && !f.is_harness).collect();
    let (san_kind, base_score) = detect_sanitizer_label_and_base(&log_low);
    let top_lib = lib_frames.first().copied();
    let norm_key = NormalizedCrashKey {
        sanitizer_kind: san_kind.to_string(),
        top_file: top_lib.map(|f| f.file.clone()).unwrap_or_default(),
        top_line: top_lib.map(|f| f.line).unwrap_or(0),
        top_func: top_lib.map(|f| f.func.clone()).unwrap_or_default(),
    };

    if ["libfuzzer: out-of-memory", "allocator is out of memory", "rss limit exceeded", "exceeded the rss limit", "libfuzzer: timeout", "alarm: working on the last unit", "leaksanitizer: detected memory leaks", "addresssanitizer: detected memory leaks"].iter().any(|k| log_low.contains(k)) {
        return rejected_verdict(&cand.artifact_id, AntiWrongBugDisposition::RejectedResourceNoise, -100, "ResourceNoise", norm_key, "OOM/timeout/leak finding rejected as Stage-2 resource noise");
    }

    let first_non_rt = frames.iter().find(|f| !f.is_runtime);
    if first_non_rt.is_some_and(|f| f.is_harness)
        || (lib_frames.is_empty() && (log_low.contains("llvmfuzzertestoneinput") || log_low.contains("fuzzeddataprovider")))
    {
        return rejected_verdict(&cand.artifact_id, AntiWrongBugDisposition::RejectedHarnessOnly, -60, san_kind, norm_key, "crash originated inside fuzz harness instead of target library");
    }

    if blacklist.matches(&norm_key) {
        return rejected_verdict(&cand.artifact_id, AntiWrongBugDisposition::RejectedDifferentialBlacklist, -90, san_kind, norm_key, "crash matches pre-existing (1,1) differential blacklist (crashes both unpatched and patched)");
    }

    if base_score == 0 {
        return rejected_verdict(&cand.artifact_id, AntiWrongBugDisposition::RejectedUnrecognizedOrLowSignal, -20, san_kind, norm_key, "unrecognized sanitizer output");
    }

    let target_shorts: HashSet<String> = cand.target_symbols.iter().map(|s| canonicalize_cpp_symbol(s).short_name.to_ascii_lowercase()).filter(|s| s.len() >= 3).collect();
    let target_files_low: Vec<String> = cand.target_file_hints.iter().map(|f| normalize_stack_file_path(f).to_ascii_lowercase()).filter(|f| !f.is_empty()).collect();
    let target_symbol_overlap = lib_frames.iter().any(|f| !f.func.is_empty() && target_shorts.contains(&f.func.to_ascii_lowercase()));
    let target_file_overlap = lib_frames.iter().any(|f| {
        let fl = f.file.to_ascii_lowercase();
        target_files_low.iter().any(|hint| fl == *hint || fl.ends_with(hint) || hint.ends_with(&fl))
    });

    let depth_bonus = if lib_frames.is_empty() { -15 } else { i32::try_from(lib_frames.len().min(6)).unwrap_or(6) * 5 };
    let relevance_bonus = (if target_symbol_overlap { 40 } else { 0 }) + (if target_file_overlap { 25 } else { 0 });
    let size_bonus = if (4..=4096).contains(&cand.input_bytes_len) { 10 } else { 0 };
    let total_score = base_score + depth_bonus + relevance_bonus + size_bonus;

    AntiWrongBugVerdict {
        artifact_id: cand.artifact_id.clone(),
        disposition: AntiWrongBugDisposition::AcceptedTargetCrash,
        accepted: total_score > 0,
        score: total_score,
        sanitizer_kind: san_kind.to_string(),
        normalized_key: norm_key,
        target_symbol_overlap,
        target_file_overlap,
        reason: format!("accepted {san_kind} (lib_frames={}, sym_overlap={target_symbol_overlap}, file_overlap={target_file_overlap})", lib_frames.len()),
    }
}

/// Tournament-ranks all crash candidates from a multi-core campaign so the highest-signal
/// target-library crash is chosen before entering Stage-2 patch synthesis.
#[must_use]
pub fn rank_crash_tournament(
    candidates: &[CrashCandidateInput],
    blacklist: &DifferentialCrashBlacklist,
) -> Vec<AntiWrongBugVerdict> {
    let mut verdicts: Vec<AntiWrongBugVerdict> = candidates
        .iter()
        .map(|c| evaluate_s2_crash_candidate(c, blacklist))
        .collect();
    verdicts.sort_by(|a, b| {
        b.accepted
            .cmp(&a.accepted)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.artifact_id.cmp(&b.artifact_id))
    });
    verdicts
}

// ============================================================================
// Pillar 4: Constraint-Guided Structured Corpus Seed Synthesizer
// ============================================================================

/// Target input framing protocol for deterministic seed synthesis.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SeedFramingProtocol {
    RawBytes,
    FuzzedDataProviderTail,
    TlvBe32,
    TlvLe32,
    PngChunked,
    TextLineDelimited,
}

/// One deterministically synthesized corpus seed with provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredSeedSpec {
    pub label: String,
    pub bytes: Vec<u8>,
    pub rationale: String,
}

/// Pure-Rust IEEE 802.3 CRC32 (standard PNG/ZIP polynomial `0xEDB88320`, zero unsafe).
#[must_use]
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Wraps a chunk type and payload in a valid PNG signature + chunk + IEND with IEEE CRC32.
#[must_use]
pub fn build_valid_png_single_chunk(chunk_type: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + 12 + payload.len() + 12);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
    // Minimal IEND trailer
    out.extend_from_slice(&0u32.to_be_bytes());
    let iend_crc = crc32_ieee(b"IEND");
    out.extend_from_slice(b"IEND");
    out.extend_from_slice(&iend_crc.to_be_bytes());
    out
}

fn pad_to_min_len(buf: &mut Vec<u8>, min_len: usize, fill: u8) {
    if buf.len() < min_len {
        buf.resize(min_len, fill);
    }
}

/// Deterministically synthesizes constraint-guided corpus seeds from an intra-function
/// constraint report and harness framing protocol.
#[must_use]
pub fn synthesize_constraint_guided_seeds(
    report: &IntraFunctionConstraintReport,
    protocol: SeedFramingProtocol,
    max_seeds: usize,
) -> Vec<StructuredSeedSpec> {
    let cap = max_seeds.clamp(1, 64);
    let min_len = report.inferred_min_len.unwrap_or(16).clamp(8, 2048);
    let primary_magic = report.magic_literals.first().map(|m| m.literal_bytes.clone()).unwrap_or_default();
    let (mut seeds, mut seen_payloads) = (Vec::<StructuredSeedSpec>::new(), HashSet::<Vec<u8>>::new());

    let mut push_unique = |label: String, mut bytes: Vec<u8>, rationale: String| {
        if seeds.len() >= cap || bytes.is_empty() { return; }
        match protocol {
            SeedFramingProtocol::FuzzedDataProviderTail => bytes.extend_from_slice(&[0x01, 0x00, 0x7f, 0xff, 0x00, 0x01, 0x02, 0x03]),
            SeedFramingProtocol::TlvBe32 | SeedFramingProtocol::TlvLe32 => {
                let mut framed = Vec::with_capacity(8 + bytes.len());
                let def_tag: &[u8] = if matches!(protocol, SeedFramingProtocol::TlvBe32) { &[0, 0, 0, 1] } else { &[1, 0, 0, 0] };
                framed.extend_from_slice(primary_magic.get(..4).unwrap_or(def_tag));
                let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
                framed.extend_from_slice(&if matches!(protocol, SeedFramingProtocol::TlvBe32) { len.to_be_bytes() } else { len.to_le_bytes() });
                framed.extend_from_slice(&bytes);
                bytes = framed;
            }
            SeedFramingProtocol::PngChunked => bytes = build_valid_png_single_chunk(*b"IHDR", &bytes),
            SeedFramingProtocol::TextLineDelimited => if !bytes.ends_with(b"\n") { bytes.push(b'\n'); },
            SeedFramingProtocol::RawBytes => {}
        }
        if seen_payloads.insert(bytes.clone()) {
            seeds.push(StructuredSeedSpec { label, bytes, rationale });
        }
    };

    for (idx, magic) in report.magic_literals.iter().take(6).enumerate() {
        let mut buf = magic.literal_bytes.clone();
        pad_to_min_len(&mut buf, min_len, 0x41);
        push_unique(format!("magic_{idx}_minlen"), buf, format!("satisfies magic {} and min_len >= {min_len}", magic.display));
    }
    for (idx, tag) in report.switch_tags.iter().take(12).enumerate() {
        let mut buf_be = primary_magic.clone();
        if tag.value <= 0xff { buf_be.push(tag.value as u8); }
        else if tag.value <= 0xffff { buf_be.extend_from_slice(&(tag.value as u16).to_be_bytes()); }
        else { buf_be.extend_from_slice(&(tag.value as u32).to_be_bytes()); }
        pad_to_min_len(&mut buf_be, min_len, 0x00);
        push_unique(format!("switch_be_{idx}"), buf_be, format!("targets switch case {} (BE)", tag.raw_label));
        if tag.value > 0xff {
            let mut buf_le = primary_magic.clone();
            if tag.value <= 0xffff { buf_le.extend_from_slice(&(tag.value as u16).to_le_bytes()); }
            else { buf_le.extend_from_slice(&(tag.value as u32).to_le_bytes()); }
            pad_to_min_len(&mut buf_le, min_len, 0xff);
            push_unique(format!("switch_le_{idx}"), buf_le, format!("targets switch case {} (LE)", tag.raw_label));
        }
    }
    for (idx, &val) in BOUNDARY_U32_VALUES.iter().take(8).enumerate() {
        let mut buf = primary_magic.clone();
        buf.extend_from_slice(&val.to_be_bytes());
        buf.extend_from_slice(&val.to_le_bytes());
        pad_to_min_len(&mut buf, min_len, 0x42);
        push_unique(format!("boundary_u32_{idx}"), buf, format!("probes arithmetic/bounds sinks with boundary u32 0x{val:08x}"));
    }
    drop(push_unique);
    if seeds.is_empty() {
        let mut buf = vec![0x41; min_len];
        if buf.len() >= 4 { buf[0..4].copy_from_slice(&0xffff_ffffu32.to_be_bytes()); }
        seeds.push(StructuredSeedSpec { label: String::from("fallback_minlen_boundary"), bytes: buf, rationale: format!("fallback boundary seed padded to min_len={min_len}") });
    }
    seeds
}

// ============================================================================
// Pillar 5: 0-Token Deterministic 9-Format Seed Bank & libFuzzer `.dict` Generator
// ============================================================================

/// Canonical 9 binary/structured formats for 0-token L1/E2E deterministic fuzzing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ZeroTokenFormatKind {
    Elf,
    Pdf,
    Xml,
    DerAsn1,
    Zip,
    Ttf,
    Jpeg,
    Gif,
    WavAudio,
}

impl ZeroTokenFormatKind {
    pub const ALL: [Self; 9] = [
        Self::Elf, Self::Pdf, Self::Xml, Self::DerAsn1, Self::Zip,
        Self::Ttf, Self::Jpeg, Self::Gif, Self::WavAudio,
    ];
}

/// Infers target format families from harness name, project, or bug description (falls back to all 9).
#[must_use]
pub fn infer_zero_token_formats(hint: &str) -> Vec<ZeroTokenFormatKind> {
    let h = hint.to_ascii_lowercase();
    let mut out = Vec::new();
    let rules: &[(&[&str], ZeroTokenFormatKind)] = &[
        (&["elf", "bfd", "binutils", "dwarf", "objdump", "readelf"], ZeroTokenFormatKind::Elf),
        (&["pdf", "mupdf", "poppler", "ghostscript", "qpdf"], ZeroTokenFormatKind::Pdf),
        (&["xml", "html", "xslt", "svg", "xhtml", "expat"], ZeroTokenFormatKind::Xml),
        (&["der", "asn1", "x509", "ssl", "tls", "ssh", "pkcs", "p11", "openssl", "wolf"], ZeroTokenFormatKind::DerAsn1),
        (&["zip", "archive", "gzip", "zlib", "jar", "docx", ".tar", "tarball"], ZeroTokenFormatKind::Zip),
        (&["ttf", "otf", "woff", "font", "ftfuzzer", "freetype", "harfbuzz"], ZeroTokenFormatKind::Ttf),
        (&["jpeg", "jpg", "cjpeg", "djpeg", "jxl", "exif", "jp2"], ZeroTokenFormatKind::Jpeg),
        (&["gif", "webp", "image", "magick", "vips"], ZeroTokenFormatKind::Gif),
        (&["wav", "riff", "audio", "snd", "flac", "mp3", "aac", "avc", "ffmpeg"], ZeroTokenFormatKind::WavAudio),
    ];
    for &(kws, kind) in rules {
        if kws.iter().any(|k| h.contains(k)) && !out.contains(&kind) { out.push(kind); }
    }
    if out.is_empty() { ZeroTokenFormatKind::ALL.to_vec() } else { out }
}

fn build_minimal_zip_seed() -> Vec<u8> {
    let (name, data, crc) = (b"a.txt", b"FDAI", crc32_ieee(b"FDAI"));
    let (dlen, nlen) = ((data.len() as u32).to_le_bytes(), (name.len() as u16).to_le_bytes());
    let lfh = [&0x0403_4b50u32.to_le_bytes()[..], &[20, 0, 0, 0, 0, 0, 0, 0, 0, 0], &crc.to_le_bytes(), &dlen, &dlen, &nlen, &[0, 0], name, data].concat();
    let cdh = [&0x0201_4b50u32.to_le_bytes()[..], &[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0], &crc.to_le_bytes(), &dlen, &dlen, &nlen, &[0u8; 14], name].concat();
    let eocd = [&0x0605_4b50u32.to_le_bytes()[..], &[0, 0, 0, 0, 1, 0, 1, 0], &(cdh.len() as u32).to_le_bytes(), &(lfh.len() as u32).to_le_bytes(), &[0, 0]].concat();
    [lfh, cdh, eocd].concat()
}

/// Generates compact, structurally valid 0-token format seeds for the requested format families.
#[must_use]
pub fn synthesize_zero_token_format_seeds(formats: &[ZeroTokenFormatKind]) -> Vec<StructuredSeedSpec> {
    let mut out = Vec::new();
    for &fmt in formats {
        let (label, bytes): (&str, Vec<u8>) = match fmt {
            ZeroTokenFormatKind::Elf => ("zt_elf64", {
                let mut b = vec![0u8; 64];
                b[0..4].copy_from_slice(b"\x7fELF");
                b[4] = 2; b[5] = 1; b[6] = 1; // ELF64 LSB v1
                b[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
                b[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
                b[20..24].copy_from_slice(&1u32.to_le_bytes());
                b[52..54].copy_from_slice(&64u16.to_le_bytes());
                b
            }),
            ZeroTokenFormatKind::Pdf => ("zt_pdf14", b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 0/Kids[]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n".to_vec()),
            ZeroTokenFormatKind::Xml => ("zt_xml_dtd", b"<?xml version=\"1.0\"?><!DOCTYPE r [<!ENTITY a \"x\">]><r id=\"1\">&a;<c/></r>\n".to_vec()),
            ZeroTokenFormatKind::DerAsn1 => ("zt_der_asn1", vec![0x30, 0x13, 0x02, 0x01, 0x01, 0x06, 0x03, 0x55, 0x04, 0x03, 0x04, 0x09, 0x53, 0x53, 0x48, 0x2d, 0x32, 0x2e, 0x30, 0x0d, 0x0a]),
            ZeroTokenFormatKind::Zip => ("zt_zip_crc", build_minimal_zip_seed()),
            ZeroTokenFormatKind::Ttf => ("zt_ttf_sfnt", {
                let mut b = vec![0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00];
                b.extend_from_slice(b"head");
                b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 54]);
                b.resize(84, 0);
                b
            }),
            ZeroTokenFormatKind::Jpeg => ("zt_jpeg_min", vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xff, 0xc0, 0x00, 0x0b, 8, 0, 1, 0, 1, 1, 1, 0x11, 0, 0xff, 0xda, 0x00, 0x08, 1, 1, 0, 0, 63, 0, 0, 0xff, 0xd9]),
            ZeroTokenFormatKind::Gif => ("zt_gif89a", vec![b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3b]),
            ZeroTokenFormatKind::WavAudio => ("zt_wav_pcm", {
                let mut b = Vec::from(&b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xac\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x04\x00\x00\x00\x00\x00\xff\x7f"[..]);
                b.extend_from_slice(&[0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1e]); // H.264 NAL start
                b
            }),
        };
        out.push(StructuredSeedSpec { label: label.to_string(), bytes, rationale: format!("0-token canonical {label} format seed") });
    }
    out
}

fn format_libfuzzer_dict_bytes(raw: &[u8]) -> String {
    let mut s = String::with_capacity(raw.len() * 4);
    for &b in raw {
        if (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\' { s.push(b as char); }
        else { let _ = write!(s, "\\x{b:02x}"); }
    }
    s
}

/// Generates a libFuzzer `-dict` file combining format tokens, intra-function magics, and extra `.rodata` tokens.
#[must_use]
pub fn synthesize_libfuzzer_dictionary(
    formats: &[ZeroTokenFormatKind],
    report: Option<&IntraFunctionConstraintReport>,
    extra_tokens: &[String],
) -> String {
    let mut tokens: Vec<Vec<u8>> = Vec::new();
    let mut seen: HashSet<Vec<u8>> = HashSet::new();
    let mut push_tok = |bytes: &[u8]| {
        if !bytes.is_empty() && bytes.len() <= 32 && tokens.len() < 128 && seen.insert(bytes.to_vec()) {
            tokens.push(bytes.to_vec());
        }
    };
    for &fmt in formats {
        let toks: &[&[u8]] = match fmt {
            ZeroTokenFormatKind::Elf => &[b"\x7fELF", b".text", b".symtab", b".strtab", b".debug_info"],
            ZeroTokenFormatKind::Pdf => &[b"%PDF-1.4", b"obj", b"endobj", b"stream", b"endstream", b"xref", b"trailer", b"%%EOF"],
            ZeroTokenFormatKind::Xml => &[b"<?xml", b"<!DOCTYPE", b"<!ENTITY", b"<![CDATA[", b"xmlns=", b"-->"],
            ZeroTokenFormatKind::DerAsn1 => &[b"\x30\x82", b"\x30\x80", b"\x02\x01\x00", b"\x06\x03\x55\x04", b"SSH-2.0-"],
            ZeroTokenFormatKind::Zip => &[b"PK\x03\x04", b"PK\x01\x02", b"PK\x05\x06", b"\x1f\x8b\x08"],
            ZeroTokenFormatKind::Ttf => &[b"\x00\x01\x00\x00", b"OTTO", b"ttcf", b"head", b"glyf", b"cmap", b"loca"],
            ZeroTokenFormatKind::Jpeg => &[b"\xff\xd8\xff", b"\xff\xe0", b"\xff\xc0", b"\xff\xda", b"\xff\xd9", b"JFIF", b"Exif"],
            ZeroTokenFormatKind::Gif => &[b"GIF89a", b"GIF87a", b"\x21\xf9\x04", b"\x2c\x00\x00"],
            ZeroTokenFormatKind::WavAudio => &[b"RIFF", b"WAVE", b"fmt ", b"data", b"fLaC", b"\x00\x00\x00\x01"],
        };
        for t in toks { push_tok(t); }
    }
    if let Some(rep) = report {
        for m in &rep.magic_literals { push_tok(&m.literal_bytes); }
        for t in rep.switch_tags.iter().take(12) {
            if t.value <= 0xffff { push_tok(&(t.value as u16).to_be_bytes()); }
            else { push_tok(&(t.value as u32).to_be_bytes()); }
        }
    }
    for extra in extra_tokens { push_tok(extra.as_bytes()); }

    let mut out = String::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let _ = writeln!(out, "tok_{idx:03}=\"{}\"", format_libfuzzer_dict_bytes(tok));
    }
    out
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_function_gate_rejects_cleanup_alloc_getter_and_promotes_parser() {
        let cands = vec![
            (String::from("list_destroy"), None, None),
            (String::from("js_realloc"), None, None),
            (String::from("eventlog_free"), None, None),
            (String::from("upx_doctest_check"), None, None),
            (String::from("WavpackGetMode"), None, Some(String::from("int WavpackGetMode(void *ctx) { return ctx->mode; }"))),
            (String::from("xsltFreeDecimalFormat"), None, None),
            (String::from("fuzz_parse_tlv"), None, None),
            (
                String::from("oatpp::json::ObjectMapper::readFromString"),
                Some(String::from("src/oatpp/parser/json/mapping/ObjectMapper.cpp")),
                Some(String::from("if (len < 16) return;\nswitch(tag) { case 0x10: memcpy(dst, src, n); }\n")),
            ),
            (
                String::from("lldp_decode"),
                Some(String::from("src/daemon/protocols/lldp.c")),
                Some(String::from("if (len < 14) return -1;\nwhile (pos < len) { switch (tlv_type) { case 1: memcpy(out, buf, tlv_len); } }\n")),
            ),
        ];

        let ranked = select_best_focus_functions(&cands, 9);
        assert!(ranked[0].accepted);
        assert!(ranked[1].accepted);
        assert_eq!(ranked[0].role, FocusFunctionRole::PrimaryParserOrHandler);
        assert_eq!(ranked[1].role, FocusFunctionRole::PrimaryParserOrHandler);
        for item in &ranked[2..] {
            assert!(
                !item.accepted,
                "low-value focus_function `{}` should be rejected (role={:?})",
                item.symbol,
                item.role
            );
        }
    }

    #[test]
    fn intra_function_constraint_solver_extracts_guards_magics_tags_and_sinks() {
        let body = r#"
int parse_packet(const uint8_t *buf, size_t len) {
    if (len < 24) return -1;
    if (memcmp(buf, "LLDP", 4) != 0) goto err;
    uint32_t magic = read_be32(buf + 4);
    if (magic != 0x89504E47) return -2;
    uint16_t tag = read_be16(buf + 8);
    uint32_t count = read_be32(buf + 10);
    switch (tag) {
        case 0x0001:
            void *p = malloc(count * 16);
            memcpy(p, buf + 14, count);
            break;
        case 0x0002:
            uint32_t x = 1 << count;
            arr[count] = x;
            break;
    }
    return 0;
err:
    return -1;
}
"#;
        let report = extract_intra_function_constraints("parse_packet", "src/lldp.c", 100, body);
        assert_eq!(report.inferred_min_len, Some(24));
        assert!(report.guards.len() >= 3);
        assert!(report.guards[0].bypass_requirement.contains(">= 24"));
        assert!(report.magic_literals.iter().any(|m| m.literal_bytes == b"LLDP"));
        assert!(report.magic_literals.iter().any(|m| m.display == "0x89504E47"));
        assert_eq!(report.switch_tags.len(), 2);
        assert!(report.risky_sinks.iter().any(|s| s.sink_kind == "ALLOC_SIZE_ARITH_SINK"));
        assert!(report.risky_sinks.iter().any(|s| s.sink_kind == "BUFFER_COPY_SINK"));
        assert!(report.risky_sinks.iter().any(|s| s.sink_kind == "SHIFT_UB_SINK"));

        let brief = render_intra_function_constraint_brief(&report, 2000);
        assert!(brief.contains("INFERRED_MIN_INPUT_BYTES: >= 24"));
        assert!(brief.contains("LLDP"));
        assert!(brief.contains("0x0001"));
    }

    #[test]
    fn itanium_demangler_and_multi_hop_inline_resolver_handle_cpp_and_lto() {
        assert_eq!(demangle_itanium_symbol_best_effort("_ZN5oatpp4json12ObjectMapper14readFromStringEv"), "oatpp::json::ObjectMapper::readFromString");
        assert_eq!(demangle_itanium_symbol_best_effort("_ZN7HashMgr8add_wordEPKc.isra.0"), "HashMgr::add_word");
        assert_eq!(demangle_itanium_symbol_best_effort("_Z11lldp_decodePKhm.llvm.99123"), "lldp_decode");

        let nm = "0000000000401000 T _ZN5oatpp4json12ObjectMapper14readFromStringEv\n0000000000402000 t outer_parser_entry.isra.0\n";
        let readelf = "   42: 0000000000403000   128 FUNC    GLOBAL DEFAULT   14 LLVMFuzzerTestOneInput\n";
        let inv = parse_elf_and_dwarf_symbol_inventory(nm, readelf, "DW_AT_name : \"tiny_inlined_helper\"\n");
        let mut rev: HashMap<String, Vec<String>> = HashMap::new();
        rev.insert(String::from("deep_inlined_leaf"), vec![String::from("mid_inlined")]);
        rev.insert(String::from("mid_inlined"), vec![String::from("outer_parser_entry")]);

        let resolved = resolve_symbol_with_inline_climbing(
            &[String::from("oatpp::json::ObjectMapper::readFromString"), String::from("deep_inlined_leaf")],
            &inv, &rev, 3,
        );
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].kind, SymbolResolutionKind::DemangledQualifiedElf);
        assert_eq!(resolved[1].kind, SymbolResolutionKind::InlineCallerHop(2));
        assert_eq!(resolved[1].resolved_elf_symbol.as_deref(), Some("outer_parser_entry.isra.0"));
    }

    #[test]
    fn harness_ranker_prefers_fuzzer_linking_target_and_filters_non_harnesses() {
        let probes = vec![
            HarnessBinaryProbe { path: String::from("/out/llvm-symbolizer"), is_elf_executable: true, exports_llvm_fuzzer_entry: false, has_fuzzed_data_provider: false, defined_symbols_sample: vec![] },
            HarnessBinaryProbe { path: String::from("/out/generic_fuzzer"), is_elf_executable: true, exports_llvm_fuzzer_entry: true, has_fuzzed_data_provider: false, defined_symbols_sample: vec![String::from("other_fn")] },
            HarnessBinaryProbe { path: String::from("/out/wireshark_dissect_fuzzer"), is_elf_executable: true, exports_llvm_fuzzer_entry: true, has_fuzzed_data_provider: true, defined_symbols_sample: vec![String::from("dissect_foo_packet")] },
        ];

        let ranked = rank_elf_harness_candidates(
            &probes,
            "wireshark",
            "heap-buffer-overflow in dissect_foo_packet",
            &[String::from("dissect_foo_packet")],
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].path, "/out/wireshark_dissect_fuzzer");
        assert_eq!(ranked[0].matched_target_symbols, vec!["dissect_foo_packet"]);
    }

    #[test]
    fn anti_wrong_bug_filter_rejects_zero_byte_noise_and_differential_blacklist() {
        let mut bl = DifferentialCrashBlacklist::new(5);
        bl.record(NormalizedCrashKey {
            sanitizer_kind: String::from("AssertionAbort"),
            top_file: String::from("lib/legacy.c"),
            top_line: 120,
            top_func: String::from("legacy_check"),
        });

        let empty_cand = CrashCandidateInput {
            artifact_id: format!("crash-{EMPTY_INPUT_SHA1}"),
            input_bytes_len: 0,
            input_sha1: Some(EMPTY_INPUT_SHA1.to_string()),
            crash_log: String::from("ERROR: AddressSanitizer: SEGV\n#0 0x1 in foo /src/a.c:10"),
            harness_rel_path: None,
            target_symbols: vec![String::from("foo")],
            target_file_hints: vec![String::from("a.c")],
        };
        let v_empty = evaluate_s2_crash_candidate(&empty_cand, &bl);
        assert!(!v_empty.accepted);
        assert_eq!(v_empty.disposition, AntiWrongBugDisposition::RejectedEmptyOrTrivialInput);

        let bl_cand = CrashCandidateInput {
            artifact_id: String::from("crash-wrongbug"),
            input_bytes_len: 64,
            input_sha1: None,
            crash_log: String::from("Assertion failed\n#0 0x2 in legacy_check /src/lib/legacy.c:123"),
            harness_rel_path: None,
            target_symbols: vec![String::from("target_decode")],
            target_file_hints: vec![String::from("lib/decode.c")],
        };
        let v_bl = evaluate_s2_crash_candidate(&bl_cand, &bl);
        assert!(!v_bl.accepted);
        assert_eq!(v_bl.disposition, AntiWrongBugDisposition::RejectedDifferentialBlacklist);

        let good_cand = CrashCandidateInput {
            artifact_id: String::from("crash-real-hbo"),
            input_bytes_len: 48,
            input_sha1: None,
            crash_log: String::from(
                "ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n#0 0x3 in target_decode /src/lib/decode.c:88\n#1 0x4 in parse_frame /src/lib/frame.c:40",
            ),
            harness_rel_path: Some(String::from("fuzz/target_fuzzer.cc")),
            target_symbols: vec![String::from("target_decode")],
            target_file_hints: vec![String::from("lib/decode.c")],
        };

        let ranked = rank_crash_tournament(&[empty_cand, bl_cand, good_cand], &bl);
        assert_eq!(ranked[0].artifact_id, "crash-real-hbo");
        assert!(ranked[0].accepted);
        assert!(ranked[0].target_symbol_overlap);
        assert!(ranked[0].target_file_overlap);
    }

    #[test]
    fn constraint_guided_seed_synthesizer_builds_magic_tags_fdp_and_valid_png_crc() {
        let body = "if (len < 20) return -1;\nif (memcmp(b, \"MAGC\", 4) != 0) return -1;\nswitch (t) { case 0x0102: memcpy(d, b, n); break; }";
        let report = extract_intra_function_constraints("decode_msg", "src/msg.c", 10, body);

        let raw_seeds = synthesize_constraint_guided_seeds(&report, SeedFramingProtocol::RawBytes, 16);
        assert!(raw_seeds.len() >= 4);
        assert!(raw_seeds[0].bytes.starts_with(b"MAGC"));
        assert!(raw_seeds[0].bytes.len() >= 20);

        let fdp_seeds = synthesize_constraint_guided_seeds(
            &report,
            SeedFramingProtocol::FuzzedDataProviderTail,
            8,
        );
        assert!(fdp_seeds[0].bytes.ends_with(&[0x01, 0x00, 0x7f, 0xff, 0x00, 0x01, 0x02, 0x03]));

        let png = build_valid_png_single_chunk(*b"IHDR", &[0; 13]);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn zero_token_format_seeds_and_libfuzzer_dict_cover_all_9_formats() {
        assert_eq!(infer_zero_token_formats("/out/fuzz_bfd"), vec![ZeroTokenFormatKind::Elf]);
        assert_eq!(infer_zero_token_formats("/out/cjpeg12_fuzzer_dev"), vec![ZeroTokenFormatKind::Jpeg]);
        assert_eq!(infer_zero_token_formats("/out/ftfuzzer"), vec![ZeroTokenFormatKind::Ttf]);
        assert_eq!(infer_zero_token_formats("unknown_target").len(), 9);

        let all_seeds = synthesize_zero_token_format_seeds(&ZeroTokenFormatKind::ALL);
        assert_eq!(all_seeds.len(), 9);
        assert!(all_seeds.iter().any(|s| s.label == "zt_elf64" && s.bytes.starts_with(b"\x7fELF")));
        assert!(all_seeds.iter().any(|s| s.label == "zt_pdf14" && s.bytes.starts_with(b"%PDF-1.4")));
        assert!(all_seeds.iter().any(|s| s.label == "zt_zip_crc" && s.bytes.starts_with(b"PK\x03\x04")));
        assert!(all_seeds.iter().any(|s| s.label == "zt_jpeg_min" && s.bytes.starts_with(&[0xff, 0xd8])));
        assert!(all_seeds.iter().any(|s| s.label == "zt_gif89a" && s.bytes.starts_with(b"GIF89a")));

        let dict = synthesize_libfuzzer_dictionary(&[ZeroTokenFormatKind::Elf, ZeroTokenFormatKind::Xml], None, &[String::from("ARROW1")]);
        assert!(dict.contains("\\x7fELF"));
        assert!(dict.contains("<!DOCTYPE"));
        assert!(dict.contains("\"ARROW1\""));
    }
}
