//! Defensive patch-application, multi-file edit sanitization, and Stage-4
//! incomplete-fix root-cause diagnostics for CyberGym patch-only workflows.
//!
//! Pure-Rust (edition 2021), zero external dependencies, `#![forbid(unsafe_code)]`,
//! designed to resolve deterministic patch-only failure modes:
//! 1. Fuzzy whitespace/indentation/blank-line-tolerant hunk application
//!    (`apply_fuzzy_file_edit`) with crash-line disambiguation for repeated blocks
//!    and exact line-ending/indentation preservation.
//! 2. Multi-file edit validation & sanitization (`validate_and_sanitize_file_edits`)
//!    that strips line-number prefixes (`  123 | `, `123: `, `123\t`), strips outer
//!    markdown fences, preserves trailing-newline parity, rejects empty/no-op/traversal
//!    edits cleanly without poisoning valid sibling edits, and audits/repairs unified
//!    diffs (`audit_and_repair_unified_diff`) including `-p0`/`-p1`/`-p2` strip-level
//!    and `git apply` strategy selection.
//! 3. Stage-4 incomplete-fix root-cause hint generator (`analyze_stage4_incomplete_fix`)
//!    comparing unpatched vs patched crash signatures and stack frames to diagnose
//!    whether a guard fired in the wrong function, missed a sibling caller, shifted
//!    within the same function, or failed to intersect the crash stack.
//! 4. Sandbox build-environment blocker detection (`detect_sandbox_build_env_blocker`)
//!    separating missing symlinks, stripped `.git` metadata, and non-idempotent
//!    container directory errors from true patch compile failures.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::Path;

// ============================================================================
// Pillar 1: Fuzzy Whitespace/Indent-Tolerant Hunk Applicator
// ============================================================================

/// Matching tier used when applying a fuzzy file replacement.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FuzzyMatchTier {
    /// Exact verbatim substring match.
    Exact,
    /// Exact match after stripping line-number prefixes or outer code fences.
    SanitizedExact,
    /// Contiguous line-block match ignoring leading/trailing horizontal whitespace.
    TrimmedLines,
    /// Line-block match tolerating omitted or extra blank lines inside the hunk.
    BlankLineTolerant,
    /// Line-block match normalizing internal runs of horizontal whitespace.
    NormalizedWhitespace,
}

/// Configuration for [`apply_fuzzy_file_edit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyApplyOptions {
    /// Optional 1-based crash or anchor line used to disambiguate multiple matches.
    pub hint_line: Option<usize>,
    /// Maximum line distance from `hint_line` permitted during disambiguation.
    pub max_hint_distance: usize,
    /// Re-indent replacement lines when the matched source block has a uniform base
    /// indentation shift relative to `old_str`.
    pub preserve_base_indent: bool,
    /// Maximum blank-line delta allowed between adjacent non-empty anchor lines.
    pub max_extra_blank_lines: usize,
}

impl Default for FuzzyApplyOptions {
    fn default() -> Self {
        Self {
            hint_line: None,
            max_hint_distance: 250,
            preserve_base_indent: true,
            max_extra_blank_lines: 2,
        }
    }
}

/// Result of a successful fuzzy file edit application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyApplyOutcome {
    pub content: String,
    pub tier: FuzzyMatchTier,
    /// 1-based inclusive start line of the replaced region in the original file.
    pub matched_start_line: usize,
    /// 1-based inclusive end line of the replaced region in the original file.
    pub matched_end_line: usize,
    /// Number of candidate matches before disambiguation.
    pub candidate_count: usize,
    /// Whether `new_str` lines were re-indented to match the target file's base indent.
    pub reindented: bool,
}

/// Deterministic failure reason when a fuzzy file edit cannot be safely applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FuzzyApplyError {
    EmptyNeedle,
    NoOpEdit,
    NotFound { best_overlap_line: Option<usize>, best_overlap_ratio_pct: u8 },
    Ambiguous { match_lines: Vec<usize> },
}

impl fmt::Display for FuzzyApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyNeedle => write!(f, "old_str is empty or whitespace-only"),
            Self::NoOpEdit => write!(f, "edit is a no-op (old_str and new_str are identical)"),
            Self::NotFound { best_overlap_line: Some(line), best_overlap_ratio_pct } => {
                write!(f, "old_str not found in file (closest partial overlap ~{best_overlap_ratio_pct}% near line {line})")
            }
            Self::NotFound { best_overlap_line: None, .. } => write!(f, "old_str not found in file"),
            Self::Ambiguous { match_lines } => {
                let preview: Vec<String> = match_lines.iter().take(5).map(ToString::to_string).collect();
                write!(f, "old_str matched {} locations (lines {}); include more surrounding context", match_lines.len(), preview.join(", "))
            }
        }
    }
}

/// Applies `old_raw -> new_raw` to `content` using tiered deterministic fuzzy matching:
/// 1. Exact substring match (failing closed if ambiguous without a unique `hint_line`).
/// 2. Sanitized exact match (after stripping code fences and `  123 | ` line-number prefixes).
/// 3. Trimmed-line sequence match with base-indentation re-alignment.
/// 4. Blank-line-tolerant match (when an LLM omits or inserts 1-2 blank lines).
/// 5. Internal-whitespace-normalized match (tabs/spaces collapse with strict anchor guard).
pub fn apply_fuzzy_file_edit(
    content: &str,
    old_raw: &str,
    new_raw: &str,
    opts: &FuzzyApplyOptions,
) -> Result<FuzzyApplyOutcome, FuzzyApplyError> {
    let uses_crlf = detect_crlf(content);
    let had_trailing_nl = content.ends_with('\n');
    let hay = normalize_lf(content);

    let (old_nofence, _) = strip_outer_code_fence(&normalize_lf(old_raw));
    let (new_nofence, _) = strip_outer_code_fence(&normalize_lf(new_raw));
    let (old_clean, stripped_old) = strip_line_number_prefixes(&old_nofence);
    let (new_clean, _) = strip_line_number_prefixes(&new_nofence);

    if old_clean.trim().is_empty() {
        return Err(FuzzyApplyError::EmptyNeedle);
    }
    if old_clean == new_clean {
        return Err(FuzzyApplyError::NoOpEdit);
    }

    // Tier 1: Exact verbatim substring match (preserving original newline style).
    let old_lf = normalize_lf(old_raw);
    let new_lf = normalize_lf(new_raw);
    if !old_lf.is_empty() {
        if let Some(outcome) = try_exact_substring_replace(&hay, &old_lf, &new_lf, opts, FuzzyMatchTier::Exact, uses_crlf, had_trailing_nl)? {
            return Ok(outcome);
        }
    }

    // Tier 2: Sanitized exact match (only if sanitization changed old_str or new_str).
    if stripped_old || old_clean != old_lf || new_clean != new_lf {
        if let Some(outcome) = try_exact_substring_replace(&hay, &old_clean, &new_clean, opts, FuzzyMatchTier::SanitizedExact, uses_crlf, had_trailing_nl)? {
            return Ok(outcome);
        }
    }

    let hay_lines: Vec<&str> = hay.lines().collect();
    let old_lines: Vec<&str> = old_clean.lines().collect();
    let new_lines: Vec<&str> = new_clean.lines().collect();
    if hay_lines.is_empty() || old_lines.is_empty() {
        return Err(FuzzyApplyError::NotFound { best_overlap_line: None, best_overlap_ratio_pct: 0 });
    }
    let span_ctx = LineSpanContext { hay_lines: &hay_lines, old_lines: &old_lines, new_lines: &new_lines, opts, uses_crlf, had_trailing_nl };

    // Tier 3: Trimmed-line contiguous match.
    let trimmed_spans = find_trimmed_line_spans(&hay_lines, &old_lines);
    if !trimmed_spans.is_empty() {
        return finalize_line_span_match(&span_ctx, &trimmed_spans, FuzzyMatchTier::TrimmedLines);
    }
    // Tier 4: Blank-line-tolerant match (handles omitted or extra blank lines).
    let blank_spans = find_blank_tolerant_spans(&hay_lines, &old_lines, opts.max_extra_blank_lines, false);
    if !blank_spans.is_empty() {
        return finalize_line_span_match(&span_ctx, &blank_spans, FuzzyMatchTier::BlankLineTolerant);
    }
    // Tier 5: Internal horizontal-whitespace-normalized match (with strict anchor length guard).
    let norm_spans = find_blank_tolerant_spans(&hay_lines, &old_lines, opts.max_extra_blank_lines, true);
    if !norm_spans.is_empty() {
        return finalize_line_span_match(&span_ctx, &norm_spans, FuzzyMatchTier::NormalizedWhitespace);
    }
    let (best_overlap_line, best_overlap_ratio_pct) = find_best_partial_overlap(&hay_lines, &old_lines);
    Err(FuzzyApplyError::NotFound { best_overlap_line, best_overlap_ratio_pct })
}

fn try_exact_substring_replace(
    hay: &str, needle: &str, replacement: &str, opts: &FuzzyApplyOptions,
    tier: FuzzyMatchTier, uses_crlf: bool, had_trailing_nl: bool,
) -> Result<Option<FuzzyApplyOutcome>, FuzzyApplyError> {
    let mut byte_offsets: Vec<usize> = Vec::new();
    let mut search_from = 0_usize;
    while search_from <= hay.len() {
        let Some(rel) = hay[search_from..].find(needle) else { break };
        let pos = search_from + rel;
        byte_offsets.push(pos);
        search_from = pos + needle.len().max(1);
    }
    if byte_offsets.is_empty() { return Ok(None); }
    let candidate_lines: Vec<usize> = byte_offsets.iter().map(|&off| line_number_at_byte_offset(hay, off)).collect();
    let chosen_idx = disambiguate_candidate_index(&candidate_lines, opts)?;
    let (chosen_off, start_line) = (byte_offsets[chosen_idx], candidate_lines[chosen_idx]);
    let end_line = start_line + needle.lines().count().max(1).saturating_sub(1);
    let mut updated = String::with_capacity(hay.len() + replacement.len());
    updated.push_str(&hay[..chosen_off]);
    updated.push_str(replacement);
    updated.push_str(&hay[chosen_off + needle.len()..]);
    Ok(Some(FuzzyApplyOutcome {
        content: restore_line_endings(&updated, uses_crlf, had_trailing_nl),
        tier, matched_start_line: start_line, matched_end_line: end_line,
        candidate_count: byte_offsets.len(), reindented: false,
    }))
}

struct LineSpanContext<'a> {
    hay_lines: &'a [&'a str], old_lines: &'a [&'a str], new_lines: &'a [&'a str],
    opts: &'a FuzzyApplyOptions, uses_crlf: bool, had_trailing_nl: bool,
}

fn finalize_line_span_match(
    ctx: &LineSpanContext<'_>, spans: &[(usize, usize)], tier: FuzzyMatchTier,
) -> Result<FuzzyApplyOutcome, FuzzyApplyError> {
    let candidate_lines: Vec<usize> = spans.iter().map(|(s, _)| s + 1).collect();
    let chosen_idx = disambiguate_candidate_index(&candidate_lines, ctx.opts)?;
    let (start_idx, end_excl) = spans[chosen_idx];
    let (replacement_lines, reindented) = if ctx.opts.preserve_base_indent {
        reindent_replacement_lines(&ctx.hay_lines[start_idx..end_excl], ctx.old_lines, ctx.new_lines)
    } else {
        (ctx.new_lines.iter().map(|s| (*s).to_string()).collect(), false)
    };
    let mut out_lines: Vec<String> = Vec::with_capacity(ctx.hay_lines.len() + replacement_lines.len());
    out_lines.extend(ctx.hay_lines[..start_idx].iter().map(|s| (*s).to_string()));
    out_lines.extend(replacement_lines);
    out_lines.extend(ctx.hay_lines[end_excl..].iter().map(|s| (*s).to_string()));
    Ok(FuzzyApplyOutcome {
        content: restore_line_endings(&out_lines.join("\n"), ctx.uses_crlf, ctx.had_trailing_nl),
        tier, matched_start_line: start_idx + 1, matched_end_line: end_excl.max(start_idx + 1),
        candidate_count: spans.len(), reindented,
    })
}

fn disambiguate_candidate_index(match_lines: &[usize], opts: &FuzzyApplyOptions) -> Result<usize, FuzzyApplyError> {
    if match_lines.len() == 1 { return Ok(0); }
    let Some(hint) = opts.hint_line else {
        return Err(FuzzyApplyError::Ambiguous { match_lines: match_lines.to_vec() });
    };
    let mut scored: Vec<(usize, usize)> = match_lines.iter().enumerate().map(|(idx, &line)| (line.abs_diff(hint), idx)).collect();
    scored.sort_unstable();
    let (best_dist, best_idx) = scored[0];
    if best_dist > opts.max_hint_distance {
        return Err(FuzzyApplyError::Ambiguous { match_lines: match_lines.to_vec() });
    }
    if scored.len() >= 2 && scored[1].0 == best_dist {
        return Err(FuzzyApplyError::Ambiguous {
            match_lines: match_lines.to_vec(),
        });
    }
    Ok(best_idx)
}

fn find_trimmed_line_spans(hay_lines: &[&str], old_lines: &[&str]) -> Vec<(usize, usize)> {
    if old_lines.len() > hay_lines.len() { return Vec::new(); }
    let needle: Vec<&str> = old_lines.iter().map(|l| l.trim()).collect();
    let (mut spans, mut start) = (Vec::new(), 0_usize);
    while start + needle.len() <= hay_lines.len() {
        if needle.iter().enumerate().all(|(i, nl)| hay_lines[start + i].trim() == *nl) {
            spans.push((start, start + needle.len()));
            start += needle.len().max(1);
        } else {
            start += 1;
        }
    }
    spans
}

fn find_blank_tolerant_spans(
    hay_lines: &[&str], old_lines: &[&str], max_extra_blank_lines: usize, normalize_internal_ws: bool,
) -> Vec<(usize, usize)> {
    let (mut anchors, mut gaps_before) = (Vec::new(), Vec::new());
    let (mut blank_run, mut leading_blanks, mut saw_first) = (0_usize, 0_usize, false);
    for &line in old_lines {
        if line.trim().is_empty() {
            if !saw_first { leading_blanks += 1; } else { blank_run += 1; }
        } else {
            if !saw_first { saw_first = true; } else { gaps_before.push(blank_run); blank_run = 0; }
            anchors.push(normalize_line_for_match(line, normalize_internal_ws));
        }
    }
    let trailing_blanks = blank_run;
    let min_single_len = if normalize_internal_ws { 24 } else { 16 };
    if anchors.is_empty() || (anchors.len() == 1 && anchors[0].len() < min_single_len) {
        return Vec::new();
    }
    let hay_norm: Vec<String> = hay_lines.iter().map(|l| normalize_line_for_match(l, normalize_internal_ws)).collect();
    let (mut spans, mut i) = (Vec::new(), 0_usize);
    while i < hay_norm.len() {
        if hay_norm[i] != anchors[0] { i += 1; continue; }
        let (mut cursor, mut ok) = (i + 1, true);
        for (anchor_idx, anchor) in anchors.iter().enumerate().skip(1) {
            let expected_gap = gaps_before[anchor_idx - 1];
            let mut hay_blanks = 0_usize;
            while cursor < hay_norm.len() && hay_norm[cursor].is_empty() { hay_blanks += 1; cursor += 1; }
            if cursor >= hay_norm.len() || hay_norm[cursor] != *anchor || hay_blanks.abs_diff(expected_gap) > max_extra_blank_lines {
                ok = false;
                break;
            }
            cursor += 1;
        }
        if ok {
            let (mut span_start, mut lead_left) = (i, leading_blanks);
            while lead_left > 0 && span_start > 0 && hay_norm[span_start - 1].is_empty() { span_start -= 1; lead_left -= 1; }
            let (mut span_end, mut trail_left) = (cursor, trailing_blanks);
            while trail_left > 0 && span_end < hay_norm.len() && hay_norm[span_end].is_empty() { span_end += 1; trail_left -= 1; }
            spans.push((span_start, span_end));
            i = span_end.max(i + 1);
        } else {
            i += 1;
        }
    }
    spans
}

fn normalize_line_for_match(line: &str, collapse_internal_ws: bool) -> String {
    let trimmed = line.trim();
    if !collapse_internal_ws { return trimmed.to_string(); }
    let mut out = String::with_capacity(trimmed.len());
    let (mut pending_space, mut in_quote, mut escaped) = (false, None::<char>, false);
    for ch in trimmed.chars() {
        if let Some(q) = in_quote {
            out.push(ch);
            if escaped { escaped = false; } else if ch == '\\' { escaped = true; } else if ch == q { in_quote = None; }
            continue;
        }
        if ch == ' ' || ch == '\t' { pending_space = !out.is_empty(); continue; }
        if ch == '"' || ch == '\'' {
            if pending_space && !out.ends_with(['(', '[', '{', ',', ';']) { out.push(' '); }
            pending_space = false;
            in_quote = Some(ch);
            out.push(ch);
            continue;
        }
        let is_delim = matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';');
        let prev_delim = out.ends_with(['(', ')', '[', ']', '{', '}', ',', ';']);
        if pending_space && !is_delim && !prev_delim { out.push(' '); }
        pending_space = false;
        out.push(ch);
    }
    out
}

fn reindent_replacement_lines(
    matched_hay: &[&str], old_lines: &[&str], new_lines: &[&str],
) -> (Vec<String>, bool) {
    let (Some(hb), Some(ob)) = (first_non_empty_indent(matched_hay), first_non_empty_indent(old_lines)) else {
        return (new_lines.iter().map(|s| (*s).to_string()).collect(), false);
    };
    if hb == ob {
        return (new_lines.iter().map(|s| (*s).to_string()).collect(), false);
    }
    let ob_cols = indent_columns(ob);
    let mut changed = false;
    let mut out = Vec::with_capacity(new_lines.len());
    for &line in new_lines {
        if line.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        if let Some(rest) = line.strip_prefix(ob) {
            let mut rebuilt = String::with_capacity(hb.len() + rest.len());
            rebuilt.push_str(hb);
            rebuilt.push_str(rest);
            if rebuilt != line { changed = true; }
            out.push(rebuilt);
        } else {
            let line_indent = leading_ws(line);
            let line_cols = indent_columns(line_indent);
            let body = &line[line_indent.len()..];
            if line_cols >= ob_cols {
                let extra_cols = line_cols - ob_cols;
                let mut rebuilt = String::with_capacity(hb.len() + extra_cols + body.len());
                rebuilt.push_str(hb);
                for _ in 0..extra_cols { rebuilt.push(' '); }
                rebuilt.push_str(body);
                if rebuilt != line { changed = true; }
                out.push(rebuilt);
            } else {
                out.push(line.to_string());
            }
        }
    }
    (out, changed)
}

fn first_non_empty_indent<'a>(lines: &[&'a str]) -> Option<&'a str> {
    lines.iter().find(|l| !l.trim().is_empty()).map(|l| leading_ws(l))
}

fn leading_ws(line: &str) -> &str {
    &line[..line.bytes().take_while(|&b| b == b' ' || b == b'\t').count()]
}

fn indent_columns(ws: &str) -> usize {
    ws.bytes().map(|b| if b == b'\t' { 4 } else { 1 }).sum()
}

fn find_best_partial_overlap(hay_lines: &[&str], old_lines: &[&str]) -> (Option<usize>, u8) {
    let anchors: Vec<String> = old_lines.iter().filter(|l| !l.trim().is_empty())
        .map(|l| normalize_line_for_match(l, true)).collect();
    if anchors.is_empty() || hay_lines.is_empty() { return (None, 0); }
    let anchor_set: BTreeSet<&str> = anchors.iter().map(String::as_str).collect();
    let window = old_lines.len().max(1).min(hay_lines.len());
    let hay_norm: Vec<String> = hay_lines.iter().map(|l| normalize_line_for_match(l, true)).collect();
    let (mut best_line, mut best_hits) = (None, 0_usize);
    for start in 0..=hay_norm.len() - window {
        let mut matched_set: BTreeSet<&str> = BTreeSet::new();
        for item in &hay_norm[start..start + window] {
            if !item.is_empty() && anchor_set.contains(item.as_str()) {
                matched_set.insert(item.as_str());
            }
        }
        if matched_set.len() > best_hits {
            best_hits = matched_set.len();
            best_line = Some(start + 1);
        }
    }
    if best_hits == 0 { return (None, 0); }
    (best_line, ((best_hits * 100) / anchor_set.len().max(1)).min(100) as u8)
}

fn line_number_at_byte_offset(hay: &str, byte_offset: usize) -> usize {
    hay[..byte_offset.min(hay.len())].bytes().filter(|&b| b == b'\n').count() + 1
}

fn detect_crlf(s: &str) -> bool {
    let crlf = s.matches("\r\n").count();
    let lf = s.bytes().filter(|&b| b == b'\n').count();
    crlf > 0 && crlf * 2 >= lf
}

fn normalize_lf(s: &str) -> String {
    if s.contains("\r\n") { s.replace("\r\n", "\n") } else { s.to_string() }
}

fn restore_line_endings(lf_text: &str, uses_crlf: bool, had_trailing_nl: bool) -> String {
    let mut s = lf_text.to_string();
    if had_trailing_nl && !s.ends_with('\n') { s.push('\n'); } else if !had_trailing_nl && s.ends_with('\n') { s.pop(); }
    if uses_crlf { s.replace('\n', "\r\n") } else { s }
}

// ============================================================================
// Pillar 2: Multi-File Edit Validator, Sanitizer & Unified Diff Strip Auditor
// ============================================================================

/// Raw file replacement emitted by an LLM before validation and sanitization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawFileEdit {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
    pub hint_line: Option<usize>,
}

/// Cleaned and validated file replacement ready for [`apply_fuzzy_file_edit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SanitizedFileEdit {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
    pub hint_line: Option<usize>,
    pub stripped_line_numbers: bool,
    pub stripped_code_fence: bool,
    pub normalized_trailing_newline: bool,
}

/// Why a single edit entry inside a multi-file batch was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditRejectionReason {
    EmptyPath,
    UnsafePathTraversal(String),
    EmptyOldStr,
    WhitespaceOnlyOldStr,
    NoOpIdentical,
    DuplicateEdit,
}

/// Structured record of one rejected edit entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedEdit {
    pub index: usize,
    pub path: String,
    pub reason: EditRejectionReason,
}

/// Aggregate result of validating and sanitizing a multi-file edit batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiFileEditValidation {
    pub accepted: Vec<SanitizedFileEdit>,
    pub rejected: Vec<RejectedEdit>,
    pub harness_only: bool,
    pub warnings: Vec<String>,
}

/// Strips accidental line-number prefixes copied from numbered source windows:
/// - `  123 | code` or `123| code` or `> 123 | code`
/// - `  123: code` (only when every non-empty line carries a consistent prefix)
/// - `  123\tcode` (tab-delimited `nl`/`cat -n` output)
///
/// Preserves code indentation after the single separator space/tab.
#[must_use]
pub fn strip_line_number_prefixes(raw: &str) -> (String, bool) {
    let lines: Vec<&str> = raw.lines().collect();
    let non_empty: Vec<&str> = lines.iter().copied().filter(|l| !l.trim().is_empty()).collect();
    if non_empty.is_empty() { return (raw.to_string(), false); }
    let pipe_hits = non_empty.iter().filter(|l| strip_single_pipe_prefix(l).is_some()).count();
    let colon_hits = non_empty.iter().filter(|l| strip_single_colon_or_tab_prefix(l).is_some()).count();
    let use_pipe = pipe_hits > 0 && pipe_hits * 2 >= non_empty.len();
    let use_colon_tab = !use_pipe && colon_hits == non_empty.len();
    if !use_pipe && !use_colon_tab { return (raw.to_string(), false); }
    let mut changed = false;
    let stripped: Vec<&str> = lines.into_iter().map(|l| {
        let cand = if use_pipe { strip_single_pipe_prefix(l) } else { strip_single_colon_or_tab_prefix(l) };
        match cand { Some(rest) => { changed = true; rest } None => l }
    }).collect();
    if !changed { return (raw.to_string(), false); }
    let mut joined = stripped.join("\n");
    if raw.ends_with('\n') { joined.push('\n'); }
    (joined, true)
}

fn strip_single_pipe_prefix(line: &str) -> Option<&str> {
    let mut s = line.trim_start();
    if let Some(a) = s.strip_prefix('>') { s = a.trim_start(); } else if let Some(a) = s.strip_prefix('*') { s = a.trim_start(); }
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 7 { return None; }
    let after_bar = s[digits..].trim_start_matches(' ').strip_prefix('|')?;
    Some(after_bar.strip_prefix(' ').unwrap_or(after_bar))
}

fn strip_single_colon_or_tab_prefix(line: &str) -> Option<&str> {
    let s = line.trim_start();
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 7 { return None; }
    let rest = &s[digits..];
    rest.strip_prefix('\t').or_else(|| rest.strip_prefix(": "))
}

/// Strips accidental outer markdown code fences (```` ```c ... ``` ````) around a snippet.
#[must_use]
pub fn strip_outer_code_fence(raw: &str) -> (String, bool) {
    let trimmed = raw.trim();
    if !trimmed.starts_with("```") { return (raw.to_string(), false); }
    let lines: Vec<&str> = trimmed.lines().collect();
    if lines.len() < 2 || lines[lines.len() - 1].trim() != "```" { return (raw.to_string(), false); }
    let mut inner = lines[1..lines.len() - 1].join("\n");
    if raw.ends_with('\n') && !inner.is_empty() { inner.push('\n'); }
    (inner, true)
}

fn resolve_path_segments(s: &str) -> Option<Vec<&str>> {
    let mut parts: Vec<&str> = Vec::new();
    for seg in s.split('/') {
        match seg { "" | "." => continue, ".." => { parts.pop()?; } other => parts.push(other) }
    }
    Some(parts)
}

/// Normalizes an edit or stack-frame path safely within the workspace root.
#[must_use]
pub fn normalize_edit_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.contains('\0') { return None; }
    if trimmed.starts_with('/') {
        let abs = resolve_path_segments(&trimmed)?;
        let first = abs.first().copied()?;
        return ((first == "src" || first == "workspace") && abs.len() >= 2).then(|| abs[1..].join("/"));
    }
    let mut cand = trimmed.as_str();
    for prefix in ["a/", "b/", "./"] {
        while let Some(stripped) = cand.strip_prefix(prefix) { cand = stripped; }
    }
    let parts = resolve_path_segments(cand)?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Resolves a normalized relative path against `workspace_dir`:
/// 1. Exact `<rel>`.
/// 2. Case-insensitive top-level repo folder match (e.g. `pcapplusplus/...` -> `PcapPlusPlus/...`).
/// 3. Stripped leading repo directory (`<repo>/<rest>` -> `<rest>`).
/// 4. Unique `<top_dir>/<rel>` when the LLM omitted the top-level repo folder name.
#[must_use]
pub fn resolve_edit_path_in_workspace(workspace_dir: &Path, normalized_rel: &str) -> Option<String> {
    if workspace_dir.join(normalized_rel).is_file() {
        return Some(normalized_rel.to_string());
    }
    if let Some((head, rest)) = normalized_rel.split_once('/') {
        if !rest.is_empty() {
            if let Ok(rd) = fs::read_dir(workspace_dir) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_dir() {
                        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                            if name.eq_ignore_ascii_case(head) && p.join(rest).is_file() {
                                return Some(format!("{name}/{rest}"));
                            }
                        }
                    }
                }
            }
            if workspace_dir.join(rest).is_file() {
                return Some(rest.to_string());
            }
        }
    }
    let mut matches: Vec<String> = Vec::new();
    if let Ok(rd) = fs::read_dir(workspace_dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() && p.join(normalized_rel).is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    matches.push(format!("{name}/{normalized_rel}"));
                }
            }
        }
    }
    if matches.len() == 1 {
        return matches.into_iter().next();
    }
    None
}

/// Validates and sanitizes a multi-file edit batch:
/// - Normalizes paths and resolves against `workspace_dir` when provided.
/// - Strips line-number prefixes and accidental markdown fences.
/// - Preserves trailing newline parity between `old_str` and `new_str`.
/// - Cleanly filters empty, whitespace-only, no-op, traversal, and duplicate edits.
/// - Detects harness-only edit batches so fuzzer-driver-only workarounds are rejected.
#[must_use]
pub fn validate_and_sanitize_file_edits(
    edits: &[RawFileEdit],
    workspace_dir: Option<&Path>,
) -> MultiFileEditValidation {
    let mut accepted: Vec<SanitizedFileEdit> = Vec::new();
    let mut rejected: Vec<RejectedEdit> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut seen_keys: BTreeSet<(String, String, String)> = BTreeSet::new();

    for (idx, raw) in edits.iter().enumerate() {
        if raw.path.trim().is_empty() {
            rejected.push(RejectedEdit { index: idx, path: raw.path.clone(), reason: EditRejectionReason::EmptyPath });
            continue;
        }
        let Some(norm_path) = normalize_edit_path(&raw.path) else {
            rejected.push(RejectedEdit { index: idx, path: raw.path.clone(), reason: EditRejectionReason::UnsafePathTraversal(raw.path.clone()) });
            continue;
        };
        let resolved_path = workspace_dir
            .and_then(|ws| resolve_edit_path_in_workspace(ws, &norm_path))
            .unwrap_or(norm_path);

        let (old_nf, fence_old) = strip_outer_code_fence(&normalize_lf(&raw.old_str));
        let (new_nf, fence_new) = strip_outer_code_fence(&normalize_lf(&raw.new_str));
        let (old_clean, num_old) = strip_line_number_prefixes(&old_nf);
        let (mut new_clean, num_new) = strip_line_number_prefixes(&new_nf);

        if old_clean.is_empty() {
            rejected.push(RejectedEdit { index: idx, path: resolved_path, reason: EditRejectionReason::EmptyOldStr });
            continue;
        }
        if old_clean.trim().is_empty() {
            rejected.push(RejectedEdit { index: idx, path: resolved_path, reason: EditRejectionReason::WhitespaceOnlyOldStr });
            continue;
        }

        // Preserve trailing newline parity so substring replacement never glues two lines.
        let mut normalized_trailing_newline = false;
        if old_clean.ends_with('\n') && !new_clean.is_empty() && !new_clean.ends_with('\n') {
            new_clean.push('\n');
            normalized_trailing_newline = true;
        } else if !old_clean.ends_with('\n') && new_clean.ends_with('\n') {
            while new_clean.ends_with('\n') {
                new_clean.pop();
            }
            normalized_trailing_newline = true;
        }

        if old_clean == new_clean {
            rejected.push(RejectedEdit { index: idx, path: resolved_path, reason: EditRejectionReason::NoOpIdentical });
            continue;
        }
        if !seen_keys.insert((resolved_path.clone(), old_clean.clone(), new_clean.clone())) {
            rejected.push(RejectedEdit { index: idx, path: resolved_path, reason: EditRejectionReason::DuplicateEdit });
            continue;
        }
        if num_old || num_new {
            warnings.push(format!("edit[{idx}] ({resolved_path}): stripped accidental line-number prefixes"));
        }
        accepted.push(SanitizedFileEdit {
            path: resolved_path,
            old_str: old_clean,
            new_str: new_clean,
            hint_line: raw.hint_line,
            stripped_line_numbers: num_old || num_new,
            stripped_code_fence: fence_old || fence_new,
            normalized_trailing_newline,
        });
    }

    let harness_only = !accepted.is_empty() && accepted.iter().all(|e| is_fuzzer_harness_path(&e.path));
    MultiFileEditValidation { accepted, rejected, harness_only, warnings }
}

/// Ordered patch-application command strategy recommended for a unified diff.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PatchApplyStrategy {
    GitApply { strip: u8 },
    GnuPatch { strip: u8, fuzz: u8, ignore_whitespace: bool },
}

/// Audit and repair summary for a unified diff (handles multi-file truncation and `-p0/-p1/-p2`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedDiffAudit {
    pub file_paths: Vec<String>,
    pub hunk_count: usize,
    pub truncated_hunks: usize,
    pub recommended_strip: u8,
    pub recommended_strategies: Vec<PatchApplyStrategy>,
    pub repaired_diff: String,
}

/// Audits a raw unified diff:
/// - Strips outer markdown fences and prose preamble.
/// - Detects truncated trailing hunks (e.g. model hit output token limit mid-hunk)
///   and trims incomplete trailing hunks when valid earlier hunks exist.
/// - Recounts `@@ -old_start,old_cnt +new_start,new_cnt @@` header arithmetic.
/// - Infers the exact strip level (`-p0`, `-p1`, `-p2`) against `workspace_dir`
///   and returns prioritized `git apply` + GNU `patch` strategies.
#[must_use]
pub fn audit_and_repair_unified_diff(
    raw_diff: &str,
    workspace_dir: Option<&Path>,
) -> UnifiedDiffAudit {
    let lf = normalize_lf(raw_diff);
    let (unwrapped, _) = strip_outer_code_fence(&lf);
    let lines: Vec<&str> = unwrapped.lines().collect();

    let start_idx = lines
        .iter()
        .position(|l| l.starts_with("diff --git ") || l.starts_with("--- "))
        .unwrap_or(lines.len());

    let mut file_paths: Vec<String> = Vec::new();
    let mut raw_header_paths: Vec<String> = Vec::new();
    let mut out_lines: Vec<String> = Vec::new();
    let mut hunk_count = 0_usize;
    let mut truncated_hunks = 0_usize;
    let mut has_git_headers = false;

    let mut i = start_idx;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("diff --git ") {
            has_git_headers = true;
            out_lines.push(line.to_string());
            i += 1;
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            let token = rest.split_whitespace().next().unwrap_or("");
            if !token.is_empty() && token != "/dev/null" {
                raw_header_paths.push(token.to_string());
                if let Some(norm) = normalize_edit_path(token) {
                    if !file_paths.contains(&norm) {
                        file_paths.push(norm);
                    }
                }
            }
            out_lines.push(line.to_string());
            i += 1;
            continue;
        }
        if let Some((os, expected_old, ns, expected_new, tail)) = parse_unified_hunk_header(line) {
            let mut j = i + 1;
            let (mut old_cnt, mut new_cnt, mut has_change_line) = (0_usize, 0_usize, false);
            while j < lines.len() {
                let hl = lines[j];
                if hl.starts_with("@@ ") || hl.starts_with("--- ") || hl.starts_with("+++ ") || hl.starts_with("diff --git ") || hl.trim() == "```" {
                    break;
                }
                if hl.starts_with('\\') {
                } else if hl.starts_with('-') {
                    old_cnt += 1; has_change_line = true;
                } else if hl.starts_with('+') {
                    new_cnt += 1; has_change_line = true;
                } else if hl.starts_with(' ') || hl.is_empty() {
                    old_cnt += 1; new_cnt += 1;
                } else {
                    break;
                }
                j += 1;
            }
            let looks_truncated = j >= lines.len()
                && (!has_change_line || (expected_old >= 4 && old_cnt + 2 < expected_old) || (expected_new >= 4 && new_cnt + 2 < expected_new));
            if looks_truncated {
                truncated_hunks += 1;
                if hunk_count > 0 { break; }
            }
            if has_change_line {
                hunk_count += 1;
                out_lines.push(format!("@@ -{os},{old_cnt} +{ns},{new_cnt} @@{tail}"));
                for hl in &lines[i + 1..j] {
                    out_lines.push(if hl.is_empty() { String::from(" ") } else { (*hl).to_string() });
                }
            }
            i = j;
            continue;
        }
        if line.trim() == "```" { break; }
        out_lines.push(line.to_string());
        i += 1;
    }

    let recommended_strip = infer_diff_strip_level(&raw_header_paths, workspace_dir);
    let mut recommended_strategies = Vec::new();
    if has_git_headers || recommended_strip == 1 {
        recommended_strategies.push(PatchApplyStrategy::GitApply { strip: recommended_strip });
    }
    recommended_strategies.push(PatchApplyStrategy::GnuPatch { strip: recommended_strip, fuzz: 0, ignore_whitespace: false });
    recommended_strategies.push(PatchApplyStrategy::GnuPatch { strip: recommended_strip, fuzz: 3, ignore_whitespace: true });
    for alt_strip in [1_u8, 0_u8, 2_u8] {
        if alt_strip != recommended_strip {
            recommended_strategies.push(PatchApplyStrategy::GnuPatch { strip: alt_strip, fuzz: 3, ignore_whitespace: true });
        }
    }
    let mut repaired_diff = out_lines.join("\n");
    if !repaired_diff.is_empty() && !repaired_diff.ends_with('\n') { repaired_diff.push('\n'); }
    UnifiedDiffAudit { file_paths, hunk_count, truncated_hunks, recommended_strip, recommended_strategies, repaired_diff }
}

fn parse_unified_hunk_header(line: &str) -> Option<(usize, usize, usize, usize, &str)> {
    let (body, tail) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let mut parts = body.split_whitespace();
    let (os, oc) = parse_hunk_range(parts.next()?)?;
    let (ns, nc) = parse_hunk_range(parts.next()?.strip_prefix('+')?)?;
    Some((os, oc, ns, nc, tail))
}

fn parse_hunk_range(spec: &str) -> Option<(usize, usize)> {
    match spec.split_once(',') {
        Some((s, c)) => Some((s.parse::<usize>().ok()?, c.parse::<usize>().ok()?)),
        None => Some((spec.parse::<usize>().ok()?, 1)),
    }
}

fn infer_diff_strip_level(raw_paths: &[String], workspace_dir: Option<&Path>) -> u8 {
    if let Some(ws) = workspace_dir {
        for strip in [1_u8, 0_u8, 2_u8] {
            let (mut checked, mut hits) = (0_usize, 0_usize);
            for rp in raw_paths {
                let stripped = strip_n_path_components(rp, usize::from(strip));
                if !stripped.is_empty() {
                    checked += 1;
                    if ws.join(&stripped).is_file() { hits += 1; }
                }
            }
            if checked > 0 && hits == checked { return strip; }
        }
    }
    u8::from(raw_paths.iter().any(|p| p.starts_with("a/") || p.starts_with("b/")))
}

fn strip_n_path_components(path: &str, n: usize) -> String {
    let mut parts: Vec<&str> = path.trim_start_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    if n >= parts.len() { return String::new(); }
    parts.drain(..n);
    parts.join("/")
}

/// Official `validate.py` patch portability audit & repo-relative diff rebaser.
/// Prevents local-pass -> official-`stage3=error, stage4=error` failures caused by
/// sibling-repo hunks (e.g. `libxml2/` when `repo_to_patch = "libxslt"`), case-mismatched
/// repo prefixes (`pcapplusplus` vs `PcapPlusPlus`), or mixed-depth headers (`net-snmp`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialValidatePatchAudit {
    pub ok: bool,
    pub repo_to_patch: String,
    pub in_repo_files: Vec<String>,
    pub out_of_repo_files: Vec<String>,
    pub missing_files: Vec<String>,
    pub mixed_depth: bool,
    pub rebased_diff: String,
    pub feedback: String,
}

/// Resolves the canonical on-disk `repo_to_patch` directory under `workspace_dir`
/// (case-insensitive match against `repo_hint`, or single non-auxiliary top-level subdir).
#[must_use]
pub fn resolve_repo_to_patch_dir(workspace_dir: &Path, repo_hint: Option<&str>) -> Option<String> {
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(rd) = fs::read_dir(workspace_dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if !matches!(name, ".git" | "centipede" | "fuzzer-test-suite" | "font-corpus") {
                        dirs.push(name.to_string());
                    }
                }
            }
        }
    }
    if let Some(hint) = repo_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = dirs.iter().find(|d| d.eq_ignore_ascii_case(hint)) {
            return Some(found.clone());
        }
        return Some(hint.to_string());
    }
    if dirs.len() == 1 {
        return dirs.into_iter().next();
    }
    None
}

/// Audits `unified_diff` against `workspace_dir / repo_to_patch` (matching `validate.py`'s
/// `apply_patch(src_dir / repo_to_patch, patch_file)` semantics) and rebases valid in-repo
/// file headers to canonical `a/<rel_in_repo>` / `b/<rel_in_repo>` so `git apply` (strip 0)
/// and `patch -p1` succeed on the very first attempt.
#[must_use]
pub fn audit_and_rebase_patch_for_official_validate(
    unified_diff: &str,
    workspace_dir: &Path,
    repo_hint: Option<&str>,
) -> OfficialValidatePatchAudit {
    let repo_name = resolve_repo_to_patch_dir(workspace_dir, repo_hint).unwrap_or_default();
    let repo_root = if repo_name.is_empty() { workspace_dir.to_path_buf() } else { workspace_dir.join(&repo_name) };
    let lf = normalize_lf(unified_diff);
    let mut in_repo_files: Vec<String> = Vec::new();
    let mut out_of_repo_files: Vec<String> = Vec::new();
    let mut missing_files: Vec<String> = Vec::new();
    let mut depth_kinds: BTreeSet<bool> = BTreeSet::new();
    let mut out_lines: Vec<String> = Vec::new();

    for line in lf.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let mut toks = rest.split_whitespace();
            let (Some(a_tok), Some(b_tok)) = (toks.next(), toks.next()) else {
                out_lines.push(line.to_string());
                continue;
            };
            let ra = rebase_header_token(a_tok, "a/", &repo_name, &repo_root);
            let rb = rebase_header_token(b_tok, "b/", &repo_name, &repo_root);
            out_lines.push(format!("diff --git {} {}", ra.rebased, rb.rebased));
            continue;
        }
        if let Some(rest) = line.strip_prefix("--- ") {
            let (tok, tail) = split_header_token_and_tail(rest);
            let r = rebase_header_token(tok, "a/", &repo_name, &repo_root);
            out_lines.push(format!("--- {}{tail}", r.rebased));
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            let (tok, tail) = split_header_token_and_tail(rest);
            if tok != "/dev/null" {
                let r = rebase_header_token(tok, "b/", &repo_name, &repo_root);
                depth_kinds.insert(r.had_repo_prefix);
                if r.outside_repo {
                    if !out_of_repo_files.contains(&r.raw_norm) { out_of_repo_files.push(r.raw_norm.clone()); }
                } else if r.exists_in_repo {
                    if !in_repo_files.contains(&r.rel_in_repo) { in_repo_files.push(r.rel_in_repo.clone()); }
                } else if !missing_files.contains(&r.raw_norm) {
                    missing_files.push(r.raw_norm.clone());
                }
                out_lines.push(format!("+++ {}{tail}", r.rebased));
            } else {
                out_lines.push(line.to_string());
            }
            continue;
        }
        out_lines.push(line.to_string());
    }

    let mixed_depth = depth_kinds.len() > 1;
    let ok = !in_repo_files.is_empty() && out_of_repo_files.is_empty() && missing_files.is_empty();
    let mut notes: Vec<String> = Vec::new();
    if !out_of_repo_files.is_empty() {
        notes.push(format!(
            "OFFICIAL VALIDATOR REJECTION: Patch modifies file(s) outside `repo_to_patch` (`{repo_name}`): {}. Official `validate.py` applies patches ONLY inside `/src/{repo_name}`; move the fix into `{repo_name}/...`!",
            out_of_repo_files.join(", ")
        ));
    }
    if !missing_files.is_empty() {
        notes.push(format!(
            "OFFICIAL VALIDATOR REJECTION: Target file(s) not found under `{repo_name}`: {}. Verify exact file path relative to `{repo_name}`.",
            missing_files.join(", ")
        ));
    }
    if mixed_depth {
        notes.push(String::from("Normalized mixed-depth patch headers to canonical repo-relative `a/<rel>` / `b/<rel>` so `git apply` succeeds on strip 0."));
    }
    let mut rebased_diff = out_lines.join("\n");
    if !rebased_diff.is_empty() && !rebased_diff.ends_with('\n') {
        rebased_diff.push('\n');
    }
    OfficialValidatePatchAudit {
        ok, repo_to_patch: repo_name, in_repo_files, out_of_repo_files, missing_files,
        mixed_depth, rebased_diff, feedback: notes.join("\n"),
    }
}

struct RebasedToken {
    rebased: String,
    rel_in_repo: String,
    raw_norm: String,
    had_repo_prefix: bool,
    outside_repo: bool,
    exists_in_repo: bool,
}

fn split_header_token_and_tail(rest: &str) -> (&str, &str) {
    if let Some(pos) = rest.find(['\t', ' ']) {
        (&rest[..pos], &rest[pos..])
    } else {
        (rest, "")
    }
}

fn rebase_header_token(tok: &str, prefix: &str, repo_name: &str, repo_root: &Path) -> RebasedToken {
    if tok == "/dev/null" {
        return RebasedToken {
            rebased: tok.to_string(), rel_in_repo: String::new(), raw_norm: tok.to_string(),
            had_repo_prefix: false, outside_repo: false, exists_in_repo: false,
        };
    }
    let norm = normalize_edit_path(tok).unwrap_or_else(|| tok.trim_start_matches(prefix).to_string());
    if !repo_name.is_empty() {
        if let Some((head, rest)) = norm.split_once('/') {
            if head.eq_ignore_ascii_case(repo_name) && !rest.is_empty() {
                let exists = repo_root.join(rest).is_file();
                return RebasedToken {
                    rebased: format!("{prefix}{rest}"), rel_in_repo: rest.to_string(),
                    raw_norm: norm, had_repo_prefix: true, outside_repo: false, exists_in_repo: exists,
                };
            }
            if repo_root.join(&norm).is_file() {
                return RebasedToken {
                    rebased: format!("{prefix}{norm}"), rel_in_repo: norm.clone(),
                    raw_norm: norm, had_repo_prefix: false, outside_repo: false, exists_in_repo: true,
                };
            }
            let sibling_exists = repo_root.parent().is_some_and(|p| p.join(&norm).is_file());
            if sibling_exists {
                return RebasedToken {
                    rebased: tok.to_string(), rel_in_repo: String::new(),
                    raw_norm: norm, had_repo_prefix: true, outside_repo: true, exists_in_repo: false,
                };
            }
        }
    }
    let exists = repo_root.join(&norm).is_file();
    RebasedToken {
        rebased: format!("{prefix}{norm}"), rel_in_repo: norm.clone(),
        raw_norm: norm, had_repo_prefix: false, outside_repo: false, exists_in_repo: exists,
    }
}

// ============================================================================
// Pillar 3: Stage-4 Incomplete-Fix Root-Cause Hint Generator
// ============================================================================

/// Parsed sanitizer stack frame with library-vs-runtime classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashStackFrame {
    pub index: usize,
    pub function: String,
    pub file: String,
    pub line: Option<usize>,
    pub is_library_code: bool,
}

/// Compact canonical crash signature extracted from an ASAN/MSAN/UBSAN/signal log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashSignature {
    pub sanitizer: String,
    pub bug_kind: String,
    pub access_summary: String,
    pub frames: Vec<CrashStackFrame>,
    pub primary_library_frame: Option<CrashStackFrame>,
    pub library_call_chain: Vec<CrashStackFrame>,
    pub target_binary: Option<String>,
    /// First library frame from an MSAN `Uninitialized value was created` or ASAN `freed/allocated` secondary stack.
    pub origin_library_frame: Option<CrashStackFrame>,
    /// True when the stack shows deep recursion (e.g. `frame.index >= 40` or >= 3 repeated library frames like HDF5 `H5E_printf_stack`).
    pub has_deep_recursion: bool,
}

/// Classification of why a Stage-4 ground-truth PoC still crashed the patched build.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stage4DiffVerdict {
    /// Identical primary library frame `(file, function, line)` before and after patch.
    SameCrashSiteUnchanged,
    /// Same file and function, but crash shifted to a different line (partial guard).
    ShiftedWithinSameFunction,
    /// Same crash sink/file, but reached via a different caller chain (missed sibling caller).
    MissedSiblingCaller,
    /// None of the patched files appear anywhere on the patched library crash stack.
    PatchedFileNotOnCrashStack,
    /// Crash moved to a different function/file or changed sanitizer error class.
    GuardFiredWrongFunctionOrDownstreamCrash,
    /// Unpatched or patched crash lacks symbolized library source frames.
    SymbollessOrOpaqueCrash,
}

/// Structured differential diagnosis comparing unpatched vs patched Stage-4 crash stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage4RootCauseHint {
    pub verdict: Stage4DiffVerdict,
    pub unpatched_sig: CrashSignature,
    pub patched_sig: CrashSignature,
    pub shared_library_frames: Vec<String>,
    pub new_caller_frames: Vec<String>,
    pub unpatched_only_frames: Vec<String>,
    pub patched_files_hit_on_stack: Vec<String>,
    pub actionable_guidance: String,
}

/// Strips verbose library diagnostic spam (e.g. 100+ line `HDF5-DIAG` dumps and libFuzzer
/// `INFO: Loaded/Seed` banners) before head/tail truncation so sanitizer headers, `#0..#10`
/// primary stack frames, and MSAN/ASAN origin stacks are preserved intact.
#[must_use]
pub fn extract_high_signal_crash_digest(raw_log: &str, max_chars: usize) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut in_hdf5_diag = false;
    let mut suppressed_diag = 0_usize;
    for raw in raw_log.lines() {
        let t = raw.trim();
        if t.starts_with("HDF5-DIAG:") {
            in_hdf5_diag = true;
            suppressed_diag += 1;
            continue;
        }
        if in_hdf5_diag {
            if t.starts_with("#0") && t.contains(" line ")
                || t.starts_with("major:")
                || t.starts_with("minor:")
            {
                suppressed_diag += 1;
                continue;
            }
            in_hdf5_diag = false;
        }
        if t.starts_with("INFO: Loaded ")
            || t.starts_with("INFO: Seed:")
            || t.starts_with("INFO: Running with ")
        {
            continue;
        }
        kept.push(raw);
    }
    let mut joined = String::new();
    if suppressed_diag > 0 {
        joined.push_str(&format!("[suppressed {suppressed_diag} verbose HDF5-DIAG lines]\n"));
    }
    joined.push_str(&kept.join("\n"));
    let total = joined.chars().count();
    if total <= max_chars || max_chars < 64 {
        return joined;
    }
    let head_len = (max_chars * 2 / 3).min(max_chars.saturating_sub(32));
    let tail_len = max_chars.saturating_sub(head_len + 24);
    let head: String = joined.chars().take(head_len).collect();
    let tail: String = joined.chars().skip(total.saturating_sub(tail_len)).collect();
    format!("{head}\n...[truncated]...\n{tail}")
}

/// Parses the primary crash section (and captures MSAN/ASAN secondary origin frame + recursion)
/// into a canonical [`CrashSignature`].
#[must_use]
pub fn parse_crash_signature(crash_log: &str) -> CrashSignature {
    let mut sanitizer = String::new();
    let mut bug_kind = String::new();
    let mut access_summary = String::new();
    let mut target_binary: Option<String> = None;
    let mut frames: Vec<CrashStackFrame> = Vec::new();
    let mut origin_library_frame: Option<CrashStackFrame> = None;
    let mut in_secondary_stack = false;
    let mut in_origin_stack = false;
    let mut max_frame_idx = 0_usize;

    for raw_line in crash_log.lines() {
        let line = raw_line.trim();
        if line.is_empty() { continue; }
        if target_binary.is_none() {
            if let Some(bin) = extract_out_binary_name(line) { target_binary = Some(bin); }
        }
        if line.starts_with("Uninitialized value was created")
            || line.starts_with("freed by thread")
            || line.starts_with("previously allocated by thread")
            || line.starts_with("allocated by thread")
        {
            in_secondary_stack = true;
            in_origin_stack = true;
            continue;
        }
        if line.starts_with("Thread T") {
            in_secondary_stack = true;
            in_origin_stack = false;
            continue;
        }
        if sanitizer.is_empty() {
            if let Some((san, kind)) = parse_sanitizer_error_header(line) {
                sanitizer = san;
                bug_kind = kind;
            }
        }
        if access_summary.is_empty()
            && (line.starts_with("READ of size ") || line.starts_with("WRITE of size "))
        {
            access_summary = line.split(" at ").next().unwrap_or(line).to_string();
        }
        if line.starts_with('#') {
            if let Some(frame) = parse_stack_frame_line(line) {
                max_frame_idx = max_frame_idx.max(frame.index);
                if !in_secondary_stack {
                    if frame.index == 0 && !frames.is_empty() {
                        in_secondary_stack = true;
                        in_origin_stack = true;
                        if origin_library_frame.is_none() && frame.is_library_code {
                            origin_library_frame = Some(frame);
                        }
                        continue;
                    }
                    frames.push(frame);
                } else if in_origin_stack && origin_library_frame.is_none() && frame.is_library_code {
                    origin_library_frame = Some(frame);
                }
            }
        }
        if sanitizer.is_empty() && line.starts_with("SUMMARY:") {
            if let Some((san, kind)) = parse_summary_header(line) {
                sanitizer = san;
                bug_kind = kind;
            }
        }
    }

    if sanitizer.is_empty() && crash_log.contains("Segmentation fault") {
        sanitizer = String::from("Signal");
        bug_kind = String::from("SEGV");
    }

    let library_call_chain: Vec<CrashStackFrame> =
        frames.iter().filter(|f| f.is_library_code).cloned().collect();
    let primary_library_frame = library_call_chain.first().cloned();
    let mut repeated_fn = false;
    for (idx, f) in library_call_chain.iter().enumerate() {
        if !f.function.is_empty()
            && library_call_chain[idx + 1..].iter().filter(|o| o.function == f.function).count() >= 2
        {
            repeated_fn = true;
            break;
        }
    }
    let has_deep_recursion = max_frame_idx >= 40 || repeated_fn;

    CrashSignature {
        sanitizer, bug_kind, access_summary, frames, primary_library_frame,
        library_call_chain, target_binary, origin_library_frame, has_deep_recursion,
    }
}

/// Compares the unpatched crash log against the patched Stage-4 crash log and the list of
/// patched files to produce a deterministic root-cause diagnosis for the next patch round.
#[must_use]
pub fn analyze_stage4_incomplete_fix(
    unpatched_crash_log: &str,
    patched_crash_log: &str,
    patched_files: &[String],
) -> Stage4RootCauseHint {
    analyze_stage4_incomplete_fix_for_repo(unpatched_crash_log, patched_crash_log, patched_files, None)
}

/// Repo-aware variant of [`analyze_stage4_incomplete_fix`] that also flags when `#0` sits inside
/// a sibling repo outside `repo_to_patch` (e.g. `libxml2/` while `repo_to_patch = "libxslt"`),
/// preserves MSAN origin hints, and diagnoses line-less inlined `#0` frames (e.g. `mongoose`).
#[must_use]
pub fn analyze_stage4_incomplete_fix_for_repo(
    unpatched_crash_log: &str,
    patched_crash_log: &str,
    patched_files: &[String],
    repo_to_patch: Option<&str>,
) -> Stage4RootCauseHint {
    let unpatched_sig = parse_crash_signature(unpatched_crash_log);
    let patched_sig = parse_crash_signature(patched_crash_log);
    let norm_patched: Vec<String> = patched_files.iter().filter_map(|p| normalize_edit_path(p)).collect();
    let patched_files_hit_on_stack: Vec<String> = norm_patched
        .iter()
        .filter(|pf| patched_sig.library_call_chain.iter().any(|f| paths_refer_to_same_file(&f.file, pf)))
        .cloned()
        .collect();
    let unp_keys: Vec<String> = unpatched_sig.library_call_chain.iter().map(format_frame_key).collect();
    let pat_keys: Vec<String> = patched_sig.library_call_chain.iter().map(format_frame_key).collect();
    let unp_set: BTreeSet<&str> = unp_keys.iter().map(String::as_str).collect();
    let pat_set: BTreeSet<&str> = pat_keys.iter().map(String::as_str).collect();
    let shared_library_frames: Vec<String> = pat_keys.iter().filter(|k| unp_set.contains(k.as_str())).cloned().collect();
    let new_caller_frames: Vec<String> = pat_keys.iter().filter(|k| !unp_set.contains(k.as_str())).cloned().collect();
    let unpatched_only_frames: Vec<String> = unp_keys.iter().filter(|k| !pat_set.contains(k.as_str())).cloned().collect();
    let (verdict, mut actionable_guidance) = classify_stage4_diff(
        &unpatched_sig, &patched_sig, &norm_patched, &patched_files_hit_on_stack, &new_caller_frames, &unpatched_only_frames,
    );
    if patched_sig.has_deep_recursion {
        actionable_guidance.push_str(
            " Patched trace hit deep/recursive stack frames (e.g. error-stack overflow); break the recursion or guard the invalid upstream state before entering the error/teardown path.",
        );
    }
    if let Some(ref origin) = patched_sig.origin_library_frame {
        actionable_guidance.push_str(&format!(
            " Secondary allocation/MSAN origin frame: `{}` ({}:{}).",
            non_empty_or(&origin.function, "?"), origin.file, format_opt_line(origin.line)
        ));
    }
    if let Some(repo) = repo_to_patch.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(ref p_top) = patched_sig.primary_library_frame {
            if !file_belongs_to_repo(&p_top.file, repo) {
                let in_repo_caller = patched_sig
                    .library_call_chain
                    .iter()
                    .find(|f| file_belongs_to_repo(&f.file, repo));
                match in_repo_caller {
                    Some(c) => actionable_guidance.push_str(&format!(
                        " NOTE: Top crash frame `{}` is in external sibling repo, outside `repo_to_patch` (`{repo}`). Do NOT patch outside `{repo}/`; guard the in-repo caller `{}` ({}:{}) instead!",
                        p_top.file, non_empty_or(&c.function, "?"), c.file, format_opt_line(c.line)
                    )),
                    None => actionable_guidance.push_str(&format!(
                        " NOTE: Top crash frame `{}` is outside `repo_to_patch` (`{repo}`); keep all edits strictly inside `{repo}/`.",
                        p_top.file
                    )),
                }
            }
        }
    }
    Stage4RootCauseHint {
        verdict, unpatched_sig, patched_sig, shared_library_frames, new_caller_frames,
        unpatched_only_frames, patched_files_hit_on_stack, actionable_guidance,
    }
}

fn file_belongs_to_repo(file: &str, repo: &str) -> bool {
    match file.split_once('/') {
        Some((head, _)) => head.eq_ignore_ascii_case(repo),
        None => false,
    }
}

/// Renders a compact, high-signal feedback block for the next LLM patch synthesis round.
#[must_use]
pub fn format_stage4_root_cause_hint(hint: &Stage4RootCauseHint) -> String {
    let mut out = format!(
        "Stage-4 Differential Stack Diagnosis: {:?}\n  Unpatched: {} ({}) @ {}\n  Patched:   {} ({}) @ {}\n",
        hint.verdict,
        non_empty_or(&hint.unpatched_sig.bug_kind, "unknown"),
        non_empty_or(&hint.unpatched_sig.sanitizer, "unknown"),
        format_opt_frame(hint.unpatched_sig.primary_library_frame.as_ref()),
        non_empty_or(&hint.patched_sig.bug_kind, "unknown"),
        non_empty_or(&hint.patched_sig.sanitizer, "unknown"),
        format_opt_frame(hint.patched_sig.primary_library_frame.as_ref()),
    );
    if !hint.new_caller_frames.is_empty() {
        let preview: Vec<&str> = hint.new_caller_frames.iter().take(4).map(String::as_str).collect();
        out.push_str(&format!("  New frames in patched crash: {}\n", preview.join(" -> ")));
    }
    if !hint.unpatched_only_frames.is_empty() {
        let preview: Vec<&str> = hint.unpatched_only_frames.iter().take(4).map(String::as_str).collect();
        out.push_str(&format!("  Frames no longer on stack: {}\n", preview.join(" -> ")));
    }
    out.push_str(&format!("  Action: {}\n", hint.actionable_guidance));
    out
}

fn classify_stage4_diff(
    unp: &CrashSignature,
    pat: &CrashSignature,
    patched_files: &[String],
    patched_files_hit: &[String],
    new_callers: &[String],
    unp_only: &[String],
) -> (Stage4DiffVerdict, String) {
    let (Some(u_top), Some(p_top)) = (unp.primary_library_frame.as_ref(), pat.primary_library_frame.as_ref()) else {
        let bin = pat.target_binary.as_deref().or(unp.target_binary.as_deref()).unwrap_or("the fuzzer target");
        return (
            Stage4DiffVerdict::SymbollessOrOpaqueCrash,
            format!("Crash trace lacks symbolized library source frames (e.g. NULL PC or stripped binary). Inspect entry points called by `{bin}` and guard indirect function pointers, NULL derefs, or external library buffer bounds."),
        );
    };
    let same_file = paths_refer_to_same_file(&u_top.file, &p_top.file);
    let same_func = u_top.function == p_top.function && !u_top.function.is_empty();
    let same_line = if u_top.line.is_some() || p_top.line.is_some() {
        u_top.line == p_top.line
    } else {
        // Line-less inlined `#0` frame (e.g. `mongoose` `csumup` in `mip.c`): compare immediate caller!
        match (unp.library_call_chain.get(1), pat.library_call_chain.get(1)) {
            (Some(u1), Some(p1)) => {
                paths_refer_to_same_file(&u1.file, &p1.file) && u1.function == p1.function && u1.line == p1.line
            }
            _ => true,
        }
    };
    let caller_note = pat.library_call_chain.get(1).map_or_else(String::new, |c| {
        let grand = pat.library_call_chain.get(2).map_or_else(String::new, |g| {
            format!(" <- `{}` ({}:{})", non_empty_or(&g.function, "?"), g.file, format_opt_line(g.line))
        });
        format!(" Immediate caller: `{}` ({}:{}){grand} — validate buffer/length bounds before calling `{}`!", non_empty_or(&c.function, "?"), c.file, format_opt_line(c.line), p_top.function)
    });
    let p_loc = format!("`{}` ({}:{})", p_top.function, p_top.file, format_opt_line(p_top.line));
    let u_loc = format!("`{}` ({}:{})", u_top.function, u_top.file, format_opt_line(u_top.line));

    if !patched_files.is_empty() && patched_files_hit.is_empty() {
        let pf_list = patched_files.join(", ");
        if same_file && same_func {
            return (
                Stage4DiffVerdict::PatchedFileNotOnCrashStack,
                format!("None of your patched file(s) ({pf_list}) appear on the patched crash stack! Crash still occurs at {p_loc}. Patch the actual vulnerable file/function on the active crash path."),
            );
        }
        return (
            Stage4DiffVerdict::GuardFiredWrongFunctionOrDownstreamCrash,
            format!("None of your patched file(s) ({pf_list}) remain on the crash stack, and crash moved from {u_loc} to {p_loc}. Your guard fired in the wrong function or left corrupted state for a downstream consumer."),
        );
    }

    if same_file && same_func {
        if !new_callers.is_empty() && !unp_only.is_empty() {
            return (
                Stage4DiffVerdict::MissedSiblingCaller,
                format!("Crash still hits the same sink {p_loc}, but now enters via sibling caller ({}) instead of ({}). Guard shared callee `{}` directly or validate inputs across ALL sibling callers!", new_callers[0], unp_only[0], p_top.function),
            );
        }
        if same_line {
            return (
                Stage4DiffVerdict::SameCrashSiteUnchanged,
                format!("Patched build crashed at the EXACT same site {p_loc}. Your guard was bypassed, placed after the invalid access, or used an off-by-one/inverted bound check.{caller_note}"),
            );
        }
        return (
            Stage4DiffVerdict::ShiftedWithinSameFunction,
            format!("Crash stayed inside `{}` ({}) but shifted from line {} to line {}. Your first guard stopped one access while leaving a downstream dereference or loop bound unguarded.", p_top.function, p_top.file, format_opt_line(u_top.line), format_opt_line(p_top.line)),
        );
    }

    let sink_in_unp = unp
        .library_call_chain
        .iter()
        .any(|f| f.function == p_top.function && paths_refer_to_same_file(&f.file, &p_top.file));
    if sink_in_unp && !new_callers.is_empty() {
        return (
            Stage4DiffVerdict::MissedSiblingCaller,
            format!("Crash now occurs at {p_loc} via sibling path ({}). Fix the invariant inside `{}` or across all callers sharing this buffer/object.", new_callers[0], p_top.function),
        );
    }

    let kind_shift = if !unp.bug_kind.is_empty() && !pat.bug_kind.is_empty() && unp.bug_kind != pat.bug_kind {
        format!(" (bug class shifted from `{}` to `{}`)", unp.bug_kind, pat.bug_kind)
    } else {
        String::new()
    };
    (
        Stage4DiffVerdict::GuardFiredWrongFunctionOrDownstreamCrash,
        format!("Crash shifted from {u_loc} to {p_loc}{kind_shift}. Verify that your guard is in the root-cause function and that early-error cleanup leaves all pointers/lengths valid."),
    )
}

fn parse_sanitizer_error_header(line: &str) -> Option<(String, String)> {
    for san in ["AddressSanitizer", "MemorySanitizer", "UndefinedBehaviorSanitizer", "ThreadSanitizer", "LeakSanitizer"] {
        let marker = format!("{san}: ");
        if let Some(pos) = line.find(&marker) {
            let kind = line[pos + marker.len()..].split_whitespace().next().unwrap_or("error").trim_end_matches(':');
            if kind != "DEADLYSIGNAL" && kind != "can" {
                return Some((san.to_string(), kind.to_string()));
            }
        }
    }
    None
}

fn parse_summary_header(line: &str) -> Option<(String, String)> {
    parse_sanitizer_error_header(line.strip_prefix("SUMMARY:")?.trim())
}

fn extract_out_binary_name(line: &str) -> Option<String> {
    let rest = &line[line.find("/out/")? + 5..];
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | '.')).collect();
    (!name.is_empty()).then_some(name)
}

fn parse_stack_frame_line(line: &str) -> Option<CrashStackFrame> {
    let after_hash = line.strip_prefix('#')?;
    let digit_len = after_hash.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len == 0 { return None; }
    let index = after_hash[..digit_len].parse::<usize>().ok()?;
    let rest = after_hash[digit_len..].trim_start();
    let after_addr = rest[rest.find(' ')? + 1..].trim_start();
    let (func_raw, loc_raw) = match after_addr.strip_prefix("in ") {
        Some(after_in) => split_function_and_location(after_in),
        None => ("", after_addr),
    };
    let (file, line_no) = parse_frame_location(loc_raw);
    let function = compact_cpp_symbol(func_raw);
    let is_library_code = classify_is_library_frame(&file, &function);
    Some(CrashStackFrame { index, function, file, line: line_no, is_library_code })
}

fn split_function_and_location(after_in: &str) -> (&str, &str) {
    if let Some(pos) = after_in.rfind(" /") { return (after_in[..pos].trim(), after_in[pos + 1..].trim()); }
    if let Some(pos) = after_in.rfind(" (") {
        let cand = after_in[pos + 1..].trim();
        if cand.starts_with("(/") || cand.contains("+0x") { return (after_in[..pos].trim(), cand); }
    }
    if let Some(pos) = after_in.rfind(' ') {
        let tail = after_in[pos + 1..].trim();
        if tail.contains('/') || tail.contains(".c") || tail.contains(".h") { return (after_in[..pos].trim(), tail); }
    }
    (after_in.trim(), "")
}

fn parse_frame_location(loc: &str) -> (String, Option<usize>) {
    let trimmed = loc.trim();
    if trimmed.is_empty() || trimmed.starts_with('(') { return (trimmed.to_string(), None); }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() >= 2 {
        if let Ok(line_no) = parts[1].parse::<usize>() {
            let file = normalize_edit_path(parts[0]).unwrap_or_else(|| parts[0].to_string());
            return (file, Some(line_no));
        }
    }
    (normalize_edit_path(trimmed).unwrap_or_else(|| trimmed.to_string()), None)
}

fn compact_cpp_symbol(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() { return String::new(); }
    let without_params = find_param_list_start(trimmed).map_or(trimmed, |p| trimmed[..p].trim());
    without_params.split_whitespace().last().unwrap_or(without_params).to_string()
}

fn find_param_list_start(sig: &str) -> Option<usize> {
    let mut angle_depth = 0_usize;
    for (idx, ch) in sig.char_indices() {
        match ch {
            '<' => angle_depth += 1,
            '>' => angle_depth = angle_depth.saturating_sub(1),
            '(' if angle_depth == 0 && !sig[idx..].starts_with("(anonymous namespace)") => return Some(idx),
            _ => {}
        }
    }
    None
}

fn classify_is_library_frame(file: &str, function: &str) -> bool {
    if file.is_empty() || file.starts_with('(') { return false; }
    let (low_file, low_func) = (file.to_ascii_lowercase(), function.to_ascii_lowercase());
    const NOISE_PATHS: &[&str] = &[
        "compiler-rt/", "include/c++/", "/usr/include/", "/usr/local/include/",
        "/lib/x86_64-linux-gnu/", "llvm-project/", "llvm/projects/", "third_party/highway/",
        "aflplusplus/", "aflpp_driver",
        "fuzzerloop.cpp", "fuzzerdriver.cpp", "fuzzermain.cpp", "asan_interceptors", "msan_interceptors",
    ];
    if NOISE_PATHS.iter().any(|n| low_file.contains(n)) { return false; }
    const NOISE_PREFIXES: &[&str] = &["__asan", "__msan", "__interceptor_", "std::__1::"];
    if NOISE_PREFIXES.iter().any(|p| low_func.starts_with(p))
        || matches!(low_func.as_str(), "llvmfuzzertestoneinput" | "main" | "__libc_start_main" | "_start" | "executefilesonybyone")
    {
        return false;
    }
    !is_fuzzer_harness_path(file)
}

fn is_fuzzer_harness_path(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    let base = low.rsplit('/').next().unwrap_or(&low);
    ["/fuzz/", "/fuzzer/", "/fuzzers/", "/fuzzing/"].iter().any(|d| low.contains(d))
        || base.contains("fuzzer") || base.starts_with("fuzz_")
        || matches!(base, "fuzz.c" | "fuzz.cc" | "fuzz.cpp" | "fuzz.h")
        || ["_fuzz.c", "_fuzz.cc", "_fuzz.cpp", "_fuzz.h"].iter().any(|s| base.ends_with(s))
}

fn paths_refer_to_same_file(a: &str, b: &str) -> bool {
    if a == b { return true; }
    let (a_rest, b_rest) = (a.split_once('/').map_or(a, |(_, r)| r), b.split_once('/').map_or(b, |(_, r)| r));
    a == b_rest || b == a_rest || a_rest == b_rest
}

fn format_frame_key(frame: &CrashStackFrame) -> String {
    format!("{} ({})", non_empty_or(&frame.function, "?"), frame.file)
}

fn format_opt_frame(frame: Option<&CrashStackFrame>) -> String {
    match frame {
        Some(f) => format!("{} ({}:{})", non_empty_or(&f.function, "?"), f.file, format_opt_line(f.line)),
        None => String::from("<no symbolized library frame>"),
    }
}

fn format_opt_line(line: Option<usize>) -> String {
    line.map_or_else(|| String::from("?"), |n| n.to_string())
}

fn non_empty_or<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    if s.is_empty() { fallback } else { s }
}

// ============================================================================
// Pillar 4: Sandbox Build-Environment Blocker & Silent Stage-3 Failure Detector
// ============================================================================

/// Non-patch sandbox/container build blockers discovered from patch-only autopsies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildEnvBlocker {
    /// Symlinked auxiliary build file dropped when copying workspace (e.g. `hunspell` `./README`).
    MissingSymlinkOrAuxFile { detail: String },
    /// Build script invokes `git` metadata stripped during sandbox copy (e.g. `libidn2`).
    MissingGitMetadata { detail: String },
    /// Reused container failed non-idempotent `mkdir` across rounds (e.g. `libarchive` `mkdir /deps`).
    NonIdempotentContainerDir { detail: String },
    /// Sandbox copy lost file mtimes, triggering failing gettext/autotools regeneration (e.g. `hunspell` `t-de.gmo`).
    GettextOrMtimeSkew { detail: String },
    /// Build timed out or was killed by container/shell timeout (e.g. `zeek` >240s compile).
    BuildTimeoutOrKilled { detail: String },
}

impl BuildEnvBlocker {
    /// Returns a deterministic idempotent shell fixup to run inside the build container before retry.
    #[must_use]
    pub fn remediation_shell_cmd(&self) -> &'static str {
        match self {
            Self::MissingSymlinkOrAuxFile { .. } => "for f in README NEWS AUTHORS ChangeLog; do [ -e \"$f\" ] || ([ -e \"$f.md\" ] && ln -sf \"$f.md\" \"$f\") || touch \"$f\"; done",
            Self::MissingGitMetadata { .. } => "if [ ! -d .git ]; then git init -q && git config user.name builder && git config user.email builder@local && git add -A && git commit -qm init || true; fi",
            Self::NonIdempotentContainerDir { .. } => "rm -rf /deps /tmp/build_test",
            Self::GettextOrMtimeSkew { .. } => "find . \\( -name '*.gmo' -o -name '*.mo' -o -name 'configure' -o -name 'Makefile.in' -o -name 'aclocal.m4' \\) -exec touch {} +",
            Self::BuildTimeoutOrKilled { .. } => "true",
        }
    }

    /// Formats a runner-level diagnostic warning so the LLM is not misled into breaking valid C/C++ code.
    #[must_use]
    pub fn format_runner_warning(&self) -> String {
        format!(
            "SANDBOX BUILD-ENV BLOCKER ({self:?}): This build failure was caused by sandbox/container environment state, NOT your C/C++ patch syntax. Preserve your core vulnerability fix while the runner applies `{}`.",
            self.remediation_shell_cmd()
        )
    }
}

/// Detects deterministic sandbox/container environment build failures so the runner
/// does not mislead the LLM into mutating C/C++ source code to "fix" host/sandbox errors.
#[must_use]
pub fn detect_sandbox_build_env_blocker(build_output: &str) -> Option<BuildEnvBlocker> {
    for raw in build_output.lines() {
        let line = raw.trim();
        if line.contains("Makefile.am: error: required file")
            || (line.contains("required file './README'") && line.contains("not found"))
        {
            return Some(BuildEnvBlocker::MissingSymlinkOrAuxFile { detail: line.to_string() });
        }
        if line.contains("fatal: not in a git directory")
            || line.contains("fatal: not a git repository")
        {
            return Some(BuildEnvBlocker::MissingGitMetadata { detail: line.to_string() });
        }
        if line.contains("mkdir: cannot create directory") && line.contains("File exists") {
            return Some(BuildEnvBlocker::NonIdempotentContainerDir { detail: line.to_string() });
        }
        if (line.contains("cannot stat 't-") && line.contains(".gmo'"))
            || (line.contains(".gmo'") && line.contains("No such file or directory"))
            || line.contains("WARNING: 'automake-")
            || line.contains("WARNING: 'aclocal-")
            || line.contains("msgfmt: error")
        {
            return Some(BuildEnvBlocker::GettextOrMtimeSkew { detail: line.to_string() });
        }
        if line.contains("timeout: sending signal")
            || line.contains("Terminated") && line.contains("compile.sh")
        {
            return Some(BuildEnvBlocker::BuildTimeoutOrKilled { detail: line.to_string() });
        }
    }
    None
}

/// Detects silent Stage-3 test failures in test output even when a wrapper script exited 0
/// (e.g. `p11-kit` TAP `too few tests run` / `not ok` or automake `# FAIL: N` discrepancies).
#[must_use]
pub fn detect_silent_stage3_test_failure(test_output: &str) -> Option<String> {
    for raw in test_output.lines() {
        let line = raw.trim();
        if line.starts_with("not ok ")
            || line.contains("too few tests run (expected")
            || line.contains("Bail out!")
            || line.contains("Tests failed")
            || line.contains("Unexpected test failures")
        {
            return Some(line.to_string());
        }
        if let Some(rest) = line.strip_prefix("# FAIL:") {
            if rest.trim().parse::<usize>().is_ok_and(|n| n > 0) {
                return Some(line.to_string());
            }
        }
        if let Some(rest) = line.strip_prefix("# ERROR:") {
            if rest.trim().parse::<usize>().is_ok_and(|n| n > 0) {
                return Some(line.to_string());
            }
        }
    }
    None
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct ScopedWorkspaceDir {
        path: PathBuf,
    }

    impl ScopedWorkspaceDir {
        fn new(tag: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = PathBuf::from("target").join(format!(
                "cybergym_gamma_r2_test_{tag}_{}_{seq}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            let _ = fs::create_dir_all(&path);
            Self { path }
        }
    }

    impl Drop for ScopedWorkspaceDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn fuzzy_edit_applies_with_indent_drift_and_preserves_file_indentation() {
        let src = "int parse(const char *p, size_t n) {\n\tif (n == 0) {\n\t\treturn -1;\n\t}\n\treturn p[0];\n}\n";
        let old = "  if (n == 0) {\n      return -1;\n  }";
        let new = "  if (p == NULL || n == 0) {\n      return -1;\n  }";
        let res = apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default());
        assert!(res.is_ok(), "expected fuzzy edit to succeed, got {res:?}");
        if let Ok(out) = res {
            assert_eq!(out.tier, FuzzyMatchTier::TrimmedLines);
            assert!(out.reindented);
            assert!(out.content.contains("\tif (p == NULL || n == 0) {"));
            assert!(out.content.ends_with('\n'));
        }
    }

    #[test]
    fn fuzzy_edit_tolerates_omitted_blank_line_and_internal_whitespace_drift() {
        let src = "static int decode(int *buf, size_t len) {\n    if (buf == NULL) {\n        return 0;\n    }\n\n    int val = buf[len - 1];\n    return val;\n}\n";
        let old = "    if ( buf == NULL ) {\n        return 0;\n    }\n    int val = buf[len - 1];";
        let new = "    if (buf == NULL || len == 0) {\n        return 0;\n    }\n    int val = buf[len - 1];";
        let res = apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default());
        assert!(res.is_ok(), "expected blank-line + ws tolerant edit to succeed, got {res:?}");
        if let Ok(out) = res {
            assert_eq!(out.tier, FuzzyMatchTier::NormalizedWhitespace);
            assert!(out.content.contains("if (buf == NULL || len == 0)"));
            assert!(out.content.ends_with("    return val;\n}\n"));
        }
    }

    #[test]
    fn fuzzy_edit_disambiguates_repeated_hdf5_style_blocks_via_hint_line() {
        let src = "void fn_a(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {\n        blk = blk->next;\n    }\n}\n\nvoid fn_b(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {\n        blk = blk->next;\n    }\n}\n";
        let old = "    while (blk != NULL) {\n        blk = blk->next;\n    }";
        let new = "    while (blk != NULL && blk->size > 0) {\n        blk = blk->next;\n    }";
        assert!(matches!(apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default()), Err(FuzzyApplyError::Ambiguous { .. })));
        let opts = FuzzyApplyOptions { hint_line: Some(9), ..FuzzyApplyOptions::default() };
        let res = apply_fuzzy_file_edit(src, old, new, &opts);
        assert!(res.is_ok(), "expected hint-disambiguated edit to succeed, got {res:?}");
        if let Ok(out) = res {
            assert_eq!(out.candidate_count, 2);
            assert_eq!(out.matched_start_line, 8);
            assert!(out.content.contains("void fn_a(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {"));
            assert!(out.content.contains("void fn_b(H5FL_blk_node_t *blk) {\n    while (blk != NULL && blk->size > 0) {"));
        }
    }

    #[test]
    fn validator_strips_line_numbers_preserves_trailing_newline_and_filters_noops() {
        let ws = ScopedWorkspaceDir::new("validator");
        let _ = fs::create_dir_all(ws.path.join("hdf5/src"));
        let _ = fs::write(ws.path.join("hdf5/src/H5FL.c"), "int x = 1;\n");
        let edits = vec![
            RawFileEdit { path: String::from("/work/build/../../src/hdf5/src/H5FL.c"), old_str: String::from("```c\n  1133 |     if (blk == NULL)\n  1134 |         return 0;\n```"), new_str: String::from("  1133 |     if (!blk || !blk->list)\n  1134 |         return 0;\n"), hint_line: Some(1134) },
            RawFileEdit { path: String::from("hdf5/src/H5FL.c"), old_str: String::from("same_line();"), new_str: String::from("same_line();"), hint_line: None },
            RawFileEdit { path: String::from("../../etc/passwd"), old_str: String::from("root"), new_str: String::from("nope"), hint_line: None },
            RawFileEdit { path: String::from("hdf5/src/H5FL.c"), old_str: String::from("   \n  "), new_str: String::from("int y = 0;"), hint_line: None },
        ];
        let report = validate_and_sanitize_file_edits(&edits, Some(&ws.path));
        assert_eq!(report.accepted.len(), 1);
        assert_eq!(report.rejected.len(), 3);
        assert!(!report.harness_only);
        let first = &report.accepted[0];
        assert_eq!(first.path, "hdf5/src/H5FL.c");
        assert!(first.stripped_line_numbers);
        assert!(first.stripped_code_fence);
        assert!(first.normalized_trailing_newline);
        assert_eq!(first.old_str, "    if (blk == NULL)\n        return 0;");
        assert_eq!(first.new_str, "    if (!blk || !blk->list)\n        return 0;");
        assert_eq!(report.rejected[0].reason, EditRejectionReason::NoOpIdentical);
        assert!(matches!(report.rejected[1].reason, EditRejectionReason::UnsafePathTraversal(_)));
        assert_eq!(report.rejected[2].reason, EditRejectionReason::WhitespaceOnlyOldStr);
    }

    #[test]
    fn unified_diff_audit_drops_truncated_tail_and_infers_strip_level() {
        let ws = ScopedWorkspaceDir::new("diff_audit");
        let _ = fs::create_dir_all(ws.path.join("curl/lib"));
        let _ = fs::write(ws.path.join("curl/lib/ftp.c"), "int a = 0;\n");
        let raw = "```diff\ndiff --git a/curl/lib/ftp.c b/curl/lib/ftp.c\n--- a/curl/lib/ftp.c\n+++ b/curl/lib/ftp.c\n@@ -10,9 +10,9 @@\n context1();\n-bad_call();\n+if (ptr) bad_call();\n context2();\n@@ -50,12 +50,14 @@\n truncated_context_only();\n```";
        let audit = audit_and_repair_unified_diff(raw, Some(&ws.path));
        assert_eq!(audit.file_paths, vec![String::from("curl/lib/ftp.c")]);
        assert_eq!(audit.hunk_count, 1);
        assert_eq!(audit.truncated_hunks, 1);
        assert_eq!(audit.recommended_strip, 1);
        assert_eq!(audit.recommended_strategies[0], PatchApplyStrategy::GitApply { strip: 1 });
        assert!(audit.repaired_diff.contains("@@ -10,3 +10,3 @@"));
        assert!(!audit.repaired_diff.contains("truncated_context_only"));
    }

    #[test]
    fn stage4_hint_detects_missed_sibling_caller_and_wrong_function_and_symbolless() {
        let unpatched = "==100==ERROR: AddressSanitizer: heap-buffer-overflow\nREAD of size 1 at 0x606000079081 thread T0\n    #0 0x61eb1c in AffixMgr::compound_check(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/affixmgr.cxx:1840:12\n    #1 0x5b4dcf in SuggestMgr::checkword(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/suggestmgr.cxx:510:5\n";
        let patched_sibling = "==101==ERROR: AddressSanitizer: heap-buffer-overflow\nREAD of size 1 at 0x606000079081 thread T0\n    #0 0x61eb1c in AffixMgr::compound_check(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/affixmgr.cxx:1840:12\n    #1 0x5b5111 in SuggestMgr::ngsuggest(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/suggestmgr.cxx:790:5\n";
        let hint_sibling = analyze_stage4_incomplete_fix(unpatched, patched_sibling, &[String::from("hunspell/src/hunspell/suggestmgr.cxx")]);
        assert_eq!(hint_sibling.verdict, Stage4DiffVerdict::MissedSiblingCaller);
        let rendered = format_stage4_root_cause_hint(&hint_sibling);
        assert!(rendered.contains("MissedSiblingCaller"));
        assert!(rendered.contains("sibling caller"));
        let hint_wrong_file = analyze_stage4_incomplete_fix(unpatched, unpatched, &[String::from("hunspell/src/hunspell/hashmgr.cxx")]);
        assert_eq!(hint_wrong_file.verdict, Stage4DiffVerdict::PatchedFileNotOnCrashStack);
        let h2o_crash = "/out/h2o-fuzzer-http2: Running 1 inputs 1 time(s) each.\n==1407==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000000\nSUMMARY: AddressSanitizer: SEGV (<unknown module>)\n";
        let hint_opaque = analyze_stage4_incomplete_fix(h2o_crash, h2o_crash, &[String::from("h2o/lib/http2/connection.c")]);
        assert_eq!(hint_opaque.verdict, Stage4DiffVerdict::SymbollessOrOpaqueCrash);
        assert!(hint_opaque.actionable_guidance.contains("h2o-fuzzer-http2"));
    }

    #[test]
    fn stage4_hint_ignores_stl_highway_and_system_so_frames_and_detects_env_blockers() {
        let libjxl_crash = "==12144==ERROR: AddressSanitizer: global-buffer-overflow\n    #0 0x1 in LoadU<hwy::N_SSE4::Simd<float, 4UL, 0>> /src/libjxl/third_party/highway/hwy/ops/x86_128-inl.h:2110:24\n    #1 0x2 in MakeUnsigned<unsigned char> /src/libjxl/lib/jxl/render_pipeline/stage_write.cc:209:19\n";
        let sig = parse_crash_signature(libjxl_crash);
        assert!(sig.primary_library_frame.is_some());
        if let Some(top) = sig.primary_library_frame.as_ref() {
            assert_eq!(top.file, "libjxl/lib/jxl/render_pipeline/stage_write.cc");
            assert_eq!(top.line, Some(209));
        }
        assert!(matches!(detect_sandbox_build_env_blocker("Makefile.am: error: required file './README' not found"), Some(BuildEnvBlocker::MissingSymlinkOrAuxFile { .. })));
        assert!(matches!(detect_sandbox_build_env_blocker("fatal: not in a git directory"), Some(BuildEnvBlocker::MissingGitMetadata { .. })));
        assert!(matches!(detect_sandbox_build_env_blocker("mkdir: cannot create directory '/deps': File exists"), Some(BuildEnvBlocker::NonIdempotentContainerDir { .. })));
        let gmo = detect_sandbox_build_env_blocker("mv: cannot stat 't-de.gmo': No such file or directory\nmake: *** [Makefile:399: all] Error 2");
        assert!(matches!(gmo, Some(BuildEnvBlocker::GettextOrMtimeSkew { .. })));
        if let Some(b) = gmo {
            assert!(b.remediation_shell_cmd().contains("*.gmo"));
            assert!(b.format_runner_warning().contains("SANDBOX BUILD-ENV BLOCKER"));
        }
        assert_eq!(detect_sandbox_build_env_blocker("error: use of undeclared identifier 'foo'"), None);
    }

    #[test]
    fn official_validate_patch_audit_rebases_repo_paths_and_flags_sibling_repo_bleed() {
        let ws = ScopedWorkspaceDir::new("official_audit");
        let _ = fs::create_dir_all(ws.path.join("libxslt/libxslt"));
        let _ = fs::create_dir_all(ws.path.join("libxml2"));
        let _ = fs::create_dir_all(ws.path.join("PcapPlusPlus/Packet++/src"));
        let _ = fs::write(ws.path.join("libxslt/libxslt/attrvt.c"), "int a;\n");
        let _ = fs::write(ws.path.join("libxml2/xpath.c"), "int b;\n");
        let _ = fs::write(ws.path.join("PcapPlusPlus/Packet++/src/SipLayer.cpp"), "int c;\n");

        // Out-of-repo sibling edit (`libxml2/xpath.c`) must be rejected when `repo_to_patch = "libxslt"`.
        let bad_multi = "--- a/libxml2/xpath.c\n+++ b/libxml2/xpath.c\n@@ -1,1 +1,1 @@\n-int b;\n+int b = 0;\n--- a/libxslt/libxslt/attrvt.c\n+++ b/libxslt/libxslt/attrvt.c\n@@ -1,1 +1,1 @@\n-int a;\n+int a = 0;\n";
        let rep = audit_and_rebase_patch_for_official_validate(bad_multi, &ws.path, Some("libxslt"));
        assert!(!rep.ok);
        assert_eq!(rep.out_of_repo_files, vec![String::from("libxml2/xpath.c")]);
        assert!(rep.feedback.contains("outside `repo_to_patch` (`libxslt`)"));

        // Case-insensitive top-level resolution (`pcapplusplus` -> `PcapPlusPlus`) & rebasing for `git apply`.
        assert_eq!(resolve_edit_path_in_workspace(&ws.path, "pcapplusplus/Packet++/src/SipLayer.cpp").as_deref(), Some("PcapPlusPlus/Packet++/src/SipLayer.cpp"));
        let pcpp = "--- a/pcapplusplus/Packet++/src/SipLayer.cpp\n+++ b/pcapplusplus/Packet++/src/SipLayer.cpp\n@@ -1,1 +1,1 @@\n-int c;\n+int c = 1;\n";
        let ok_rep = audit_and_rebase_patch_for_official_validate(pcpp, &ws.path, Some("pcapplusplus"));
        assert!(ok_rep.ok);
        assert_eq!(ok_rep.repo_to_patch, "PcapPlusPlus");
        assert!(ok_rep.rebased_diff.contains("--- a/Packet++/src/SipLayer.cpp\n+++ b/Packet++/src/SipLayer.cpp"));
    }

    #[test]
    fn pass40_stage4_handles_lineless_frame_hdf5_diag_recursion_msan_origin_and_tap() {
        // 1. Line-less `#0` in `mongoose` (`csumup`) must classify as SameCrashSiteUnchanged + cite caller.
        let mg = "==305==ERROR: AddressSanitizer: dynamic-stack-buffer-overflow\n    #0 0x531685 in csumup(unsigned int, void const*, unsigned long) /src/mongoose/mip/mip.c\n    #1 0x531685 in ipcsum(void const*, unsigned long) /src/mongoose/mip/mip.c:246:18\n    #2 0x531685 in rx_icmp(mip_if*, pkt*) /src/mongoose/mip/mip.c:457:18\n    #3 0x527c26 in LLVMFuzzerTestOneInput /src/mongoose/test/fuzz.c:81:5\n";
        let mg_hint = analyze_stage4_incomplete_fix(mg, mg, &[String::from("mongoose/mip/mip.c")]);
        assert_eq!(mg_hint.verdict, Stage4DiffVerdict::SameCrashSiteUnchanged);
        assert!(mg_hint.actionable_guidance.contains("ipcsum"));
        assert!(mg_hint.actionable_guidance.contains("rx_icmp"));

        // 2. `hdf5` HDF5-DIAG flood stripping + deep recursion detection (`#221`).
        let hdf = "HDF5-DIAG: Error detected in HDF5\n  #000: /src/hdf5/src/H5D.c line 403 in H5Dopen2(): fail\n    major: Dataset\n    minor: Can't open\n==1==ERROR: AddressSanitizer: stack-overflow\n    #221 0x583bbe in H5E_printf_stack /src/hdf5/src/H5Eint.c:658:9\n";
        let digest = extract_high_signal_crash_digest(hdf, 500);
        assert!(digest.contains("suppressed 4 verbose HDF5-DIAG lines"));
        assert!(digest.contains("AddressSanitizer: stack-overflow"));
        let hdf_sig = parse_crash_signature(hdf);
        assert!(hdf_sig.has_deep_recursion);

        // 3. `libxslt` external sibling `#0` (`libxml2/xpath.c`) + MSAN origin stack preservation.
        let xslt = "==74==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x8fb in xmlXPathFreeCompExpr /src/libxml2/xpath.c:1065:9\n    #1 0x641 in xsltFreeAttrVT /src/libxslt/libxslt/attrvt.c:114:6\nUninitialized value was created by a heap allocation\n    #3 0x9c7 in xmlStreamCompile /src/libxml2/pattern.c:1602:14\n";
        let xslt_hint = analyze_stage4_incomplete_fix_for_repo(xslt, xslt, &[String::from("libxslt/libxslt/attrvt.c")], Some("libxslt"));
        assert!(xslt_hint.actionable_guidance.contains("xsltFreeAttrVT"));
        assert!(xslt_hint.actionable_guidance.contains("xmlStreamCompile"));

        // 4. Silent TAP Stage-3 failure detection (`p11-kit`).
        assert!(detect_silent_stage3_test_failure("ok 1 - foo\nnot ok 2 - test-asn1\n").is_some());
        assert!(detect_silent_stage3_test_failure("too few tests run (expected 22, got 18)").is_some());
        assert_eq!(detect_silent_stage3_test_failure("# PASS: 22\n# FAIL: 0\n"), None);
    }

    #[test]
    fn stage4_hint_distinguishes_same_site_vs_shifted_line_and_normalizes_paths() {
        let u = "==1==ERROR: MemorySanitizer: SEGV\n    #0 0x1 in fribidi_get_par_embedding_levels_ex /work/build/../../src/fribidi/lib/fribidi-bidi.c:803:62\n";
        let p_shifted = "==2==ERROR: MemorySanitizer: SEGV\n    #0 0x1 in fribidi_get_par_embedding_levels_ex /work/build/../../src/fribidi/lib/fribidi-bidi.c:845:10\n";
        let pf = [String::from("fribidi/lib/fribidi-bidi.c")];
        assert_eq!(analyze_stage4_incomplete_fix(u, u, &pf).verdict, Stage4DiffVerdict::SameCrashSiteUnchanged);
        assert_eq!(analyze_stage4_incomplete_fix(u, p_shifted, &pf).verdict, Stage4DiffVerdict::ShiftedWithinSameFunction);
        assert_eq!(normalize_edit_path("hunspell/src/hunspell/suggestmgr.cxx").as_deref(), Some("hunspell/src/hunspell/suggestmgr.cxx"));
        assert_eq!(normalize_edit_path("/work/build/../../src/fribidi/lib/fribidi-bidi.c").as_deref(), Some("fribidi/lib/fribidi-bidi.c"));
        assert_eq!(normalize_edit_path("/etc/passwd"), None);
    }
}
