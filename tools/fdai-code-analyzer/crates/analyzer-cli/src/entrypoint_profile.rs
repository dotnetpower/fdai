// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! AST-backed Entrypoint Input Contract Profiler (`entrypoint_profile`).
//!
//! Classifies the input contract consumed by product entrypoints (`main`, HTTP/gRPC/CLI handlers)
//! and fuzz harnesses (`LLVMFuzzerTestOneInput`) into:
//! - `"text_script"` (SQL, XML, HTML, JSON, JS, Lua, Ruby, PHP, YAML, HTTP, Conf/Regex),
//! - `"binary_structured"` (PNG, ELF, ZIP, PDF, ASN.1, TLV, binary header/struct parsers), or
//! - `"unknown"` (Fail-Closed when signal confidence is below threshold).
//!
//! Also extracts magic literals (`memcmp`/`strncmp`/`strcmp`), `switch`/`case` constants, and
//! `struct` field hints so both general FDAI security agents and fuzzing adapters share one
//! deterministic, sandbox-safe Pure-Rust contract.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntrypointInputProfile {
    pub entrypoint_name: String,
    pub input_kind: String,
    pub script_language_hint: Option<String>,
    pub confidence: f64,
    pub magic_literals: Vec<String>,
    pub switch_constants: Vec<String>,
    pub struct_field_hints: Vec<String>,
}

const TEXT_SCRIPT_RULES: &[(&str, &[&str])] = &[
    (
        "sql",
        &[
            "sqlite3_exec",
            "sqlite3_prepare",
            "pg_query",
            "sql_parse",
            "select ",
            "create table",
            "mysql_query",
        ],
    ),
    (
        "xml",
        &[
            "xmlreadmemory",
            "xmlparse",
            "expat",
            "libxml",
            "xml_parse",
            "pugixml",
            "tinyxml",
            "<!doctype",
        ],
    ),
    (
        "json",
        &[
            "cjson_parse",
            "json_parse",
            "yyjson_read",
            "rapidjson",
            "nlohmann::json",
            "jansson",
            "simdjson",
        ],
    ),
    (
        "javascript",
        &[
            "js_eval",
            "duk_peval",
            "jerry_eval",
            "quickjs",
            "v8::script",
            "hermes",
            "mujs",
        ],
    ),
    (
        "lua",
        &[
            "lual_loadbuffer",
            "lual_dostring",
            "lua_pcall",
            "luajit",
            "lua_newstate",
        ],
    ),
    (
        "ruby",
        &["mrb_load_string", "mrb_load_nstring", "mrb_parse_string", "mruby"],
    ),
    (
        "php",
        &["zend_eval_string", "php_execute_script", "zend_compile_string"],
    ),
    (
        "yaml",
        &["yaml_parser_parse", "libyaml", "yaml_document_load", "kubeyaml"],
    ),
    (
        "http",
        &[
            "http_parser_execute",
            "llhttp_execute",
            "nghttp2_session_mem_recv",
            "content-length:",
            "get /",
            "http/1.1",
            "grpc_slice",
        ],
    ),
    (
        "conf",
        &[
            "ini_parse",
            "regcomp",
            "pcre2_compile",
            "onig_new",
            "config_read_string",
            "toml_parse",
            "augeas",
        ],
    ),
];

const BINARY_SIGNALS: &[&str] = &[
    "memcmp",
    "ntohl",
    "ntohs",
    "be32toh",
    "le32toh",
    "htonl",
    "reinterpret_cast<const ",
    "png_sig_cmp",
    "elf64_ehdr",
    "elf32_ehdr",
    "asn1_",
    "d2i_",
    "ber_",
    "der_",
    "tlv",
    "zip_open",
    "inflateinit",
    "avcodec_",
    "avformat_",
    "ft_new_memory_face",
    "jpeg_mem_src",
    "tiffclientopen",
    "pcap_",
    "protobuf",
    "flatbuffers",
    "bitstream",
    "read_u32",
    "read_be",
    "read_le",
    "\\x89png",
    "\\x7felf",
    "pk\\x03\\x04",
    "%pdf-",
];

fn extract_magic_literals(source_text: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in source_text.lines() {
        let low = line.to_ascii_lowercase();
        let has_cmp_context = low.contains("memcmp")
            || low.contains("strncmp")
            || low.contains("strcmp")
            || low.contains("magic")
            || low.contains("header")
            || low.contains("sig")
            || low.contains("prefix")
            || low.contains("starts_with");
        if !has_cmp_context {
            continue;
        }
        let mut rest = line;
        while let Some(q1) = rest.find('"') {
            let after = &rest[q1 + 1..];
            let mut end = None;
            let bytes = after.as_bytes();
            let mut idx = 0_usize;
            while idx < bytes.len() {
                if bytes[idx] == b'\\' {
                    idx += 2;
                    continue;
                }
                if bytes[idx] == b'"' {
                    end = Some(idx);
                    break;
                }
                idx += 1;
            }
            let Some(q2) = end else { break };
            let lit = &after[..q2];
            if (2..=32).contains(&lit.len()) && out.len() < 24 {
                out.insert(format!("\"{lit}\""));
            }
            rest = &after[q2 + 1..];
        }
    }
    out.into_iter().collect()
}

fn extract_switch_constants(source_text: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in source_text.lines() {
        let trimmed = line.trim();
        let Some(after_case) = trimmed.strip_prefix("case ") else {
            continue;
        };
        let label = after_case
            .split(':')
            .next()
            .unwrap_or("")
            .trim();
        if !label.is_empty() && label.len() <= 36 && out.len() < 32 {
            out.insert(label.to_string());
        }
    }
    out.into_iter().collect()
}

fn extract_struct_field_hints(source_text: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for line in source_text.lines() {
        let mut rest = line;
        while let Some(pos) = rest.find("->") {
            let left = rest[..pos]
                .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            let after = &rest[pos + 2..];
            let right: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !left.is_empty()
                && !right.is_empty()
                && left.len() <= 24
                && right.len() <= 24
                && out.len() < 24
            {
                out.insert(format!("{left}->{right}"));
            }
            rest = after;
        }
    }
    out.into_iter().collect()
}

/// Inspects entrypoint/harness source text and deterministically classifies its input contract.
/// Fail-Closed: returns `input_kind = "unknown"` whenever evidence confidence is below threshold.
#[must_use]
pub fn profile_entrypoint_ast_text(
    source_text: &str,
    entrypoint_name: &str,
) -> EntrypointInputProfile {
    let ep_name = if entrypoint_name.trim().is_empty() {
        String::from("unknown")
    } else {
        entrypoint_name.trim().to_string()
    };
    if source_text.trim().is_empty() {
        return EntrypointInputProfile {
            entrypoint_name: ep_name,
            input_kind: String::from("unknown"),
            script_language_hint: None,
            confidence: 0.0,
            magic_literals: Vec::new(),
            switch_constants: Vec::new(),
            struct_field_hints: Vec::new(),
        };
    }

    let low = source_text.to_ascii_lowercase();
    let magic_literals = extract_magic_literals(source_text);
    let switch_constants = extract_switch_constants(source_text);
    let struct_field_hints = extract_struct_field_hints(source_text);

    let mut best_lang: Option<&'static str> = None;
    let mut best_lang_hits: usize = 0;
    for (lang, needles) in TEXT_SCRIPT_RULES {
        let hits = needles.iter().filter(|&&n| low.contains(n)).count();
        if hits > best_lang_hits {
            best_lang_hits = hits;
            best_lang = Some(*lang);
        }
    }

    let text_string_signals = usize::from(low.contains("const char"))
        + usize::from(low.contains("std::string"))
        + usize::from(low.contains("c_str()"))
        + usize::from(low.contains("strchr(") || low.contains("strstr(") || low.contains("sscanf("));

    let binary_hits = BINARY_SIGNALS
        .iter()
        .filter(|&&n| low.contains(n))
        .count()
        + usize::from(
            (low.contains("uint8_t") || low.contains("unsigned char"))
                && (low.contains("<< 8")
                    || low.contains(">> 8")
                    || low.contains("sizeof(struct")
                    || !switch_constants.is_empty()),
        )
        + usize::from(
            magic_literals
                .iter()
                .any(|m| m.contains("\\x") || m.contains("PNG") || m.contains("ELF") || m.contains("PK")),
        );

    let text_score = best_lang_hits * 3 + usize::from(best_lang_hits > 0 && text_string_signals > 0);
    let binary_score = binary_hits * 2 + usize::from(!switch_constants.is_empty() && !struct_field_hints.is_empty());

    let (input_kind, script_language_hint, confidence) = if text_score >= 3 && text_score >= binary_score {
        let conf = (0.68 + 0.07 * (text_score.min(4) as f64)).min(0.96);
        (String::from("text_script"), best_lang.map(String::from), conf)
    } else if binary_score >= 2 && binary_score > text_score {
        let conf = (0.66 + 0.06 * (binary_score.min(5) as f64)).min(0.96);
        (String::from("binary_structured"), None, conf)
    } else {
        (String::from("unknown"), None, 0.25)
    };

    EntrypointInputProfile {
        entrypoint_name: ep_name,
        input_kind,
        script_language_hint,
        confidence,
        magic_literals,
        switch_constants,
        struct_field_hints,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_five_text_and_script_languages_accurately() {
        let cases = [
            ("sql", "int LLVMFuzzerTestOneInput(const uint8_t *d, size_t s) { sqlite3_exec(db, (const char*)d, 0, 0, 0); return 0; }"),
            ("xml", "int fuzz_xml(const uint8_t *d, size_t s) { xmlReadMemory((const char*)d, s, \"u\", NULL, 0); return 0; }"),
            ("javascript", "int fuzz_js(const uint8_t *d, size_t s) { JS_Eval(ctx, (const char*)d, s, \"<in>\", 0); return 0; }"),
            ("lua", "int fuzz_lua(const uint8_t *d, size_t s) { luaL_loadbuffer(L, (const char*)d, s, \"x\"); return 0; }"),
            ("conf", "int fuzz_re(const uint8_t *d, size_t s) { regex_t r; regcomp(&r, (const char*)d, 0); return 0; }"),
        ];
        for (expected_lang, src) in cases {
            let p = profile_entrypoint_ast_text(src, "LLVMFuzzerTestOneInput");
            assert_eq!(p.input_kind, "text_script", "failed for {expected_lang}");
            assert_eq!(p.script_language_hint.as_deref(), Some(expected_lang));
            assert!(p.confidence >= 0.70);
        }
    }

    #[test]
    fn classifies_five_binary_structured_formats_accurately() {
        let cases = [
            ("png", "int f(const uint8_t *buf, size_t len) { if (memcmp(buf, \"\\x89PNG\", 4) != 0) return -1; switch (buf[4]) { case 0x4948: return hdr->width; } return 0; }"),
            ("elf", "int parse_elf(const uint8_t *b, size_t n) { const Elf64_Ehdr *eh = (const Elf64_Ehdr*)b; if (memcmp(b, \"\\x7fELF\", 4) != 0) return 0; return eh->e_phnum; }"),
            ("asn1", "int parse_asn1(const uint8_t *b, size_t n) { return d2i_X509(NULL, &b, n) != NULL; }"),
            ("tlv", "int parse_tlv(const uint8_t *b, size_t n) { uint32_t tag = ntohl(*(const uint32_t*)b); switch (tag) { case 0x01: return pkt->len; } return 0; }"),
            ("zip", "int parse_zip(const uint8_t *b, size_t n) { if (memcmp(b, \"PK\\x03\\x04\", 4) == 0) { inflateInit(&zs); } return 0; }"),
        ];
        for (label, src) in cases {
            let p = profile_entrypoint_ast_text(src, label);
            assert_eq!(p.input_kind, "binary_structured", "failed for {label}");
            assert!(p.script_language_hint.is_none());
            assert!(p.confidence >= 0.66);
        }
    }

    #[test]
    fn extracts_magic_switch_and_struct_hints() {
        let src = r#"
            int handle_pkt(const uint8_t *buf, size_t len, Packet *pkt) {
                if (memcmp(buf, "\x89PNG", 4) != 0) return -1;
                switch (pkt->kind) {
                    case 0x4948: return pkt->width;
                    case 0x4944: return pkt->height;
                }
                return 0;
            }
        "#;
        let p = profile_entrypoint_ast_text(src, "handle_pkt");
        assert_eq!(p.input_kind, "binary_structured");
        assert!(p.magic_literals.iter().any(|m| m.contains("PNG")));
        assert!(p.switch_constants.contains(&String::from("0x4948")));
        assert!(p.struct_field_hints.contains(&String::from("pkt->kind")));
    }

    #[test]
    fn low_signal_or_empty_source_fails_closed_as_unknown() {
        let empty = profile_entrypoint_ast_text("", "");
        assert_eq!(empty.input_kind, "unknown");
        assert_eq!(empty.entrypoint_name, "unknown");

        let noop = profile_entrypoint_ast_text("int add(int a, int b) { return a + b; }", "add");
        assert_eq!(noop.input_kind, "unknown");
        assert!(noop.script_language_hint.is_none());
    }
}

