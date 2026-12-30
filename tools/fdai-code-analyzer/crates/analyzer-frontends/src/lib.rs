// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! 8-Language Dual-Tier EDB Extractors:
//! - Tier A: Real AST Extractors (`syn` for Rust + 6 official `tree-sitter` grammars for Python,
//!   TypeScript/JS, Java, C#, Go, C/C++ + IaC/GitHub Actions workflow extractor)
//! - Tier B: Zero-Loss Compiler/SCIP JSON, JVM `.class` Bytecode (+ Code instruction decoder),
//!   ECMA-335 `.dll` IL, and LLVM-IR Overlays.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod adversarial_scanner;
pub mod python_chain_graph;
pub mod python_chain_scanner;
pub mod symbol_resolver;
pub mod structured_polyglot_ast;
pub mod rust_syn_ast;
pub mod tier_a_polyglot;
pub mod tier_b_overlay;
pub mod treesitter_ast;

pub use tier_a_polyglot::{extract_units_to_edb, extract_units_with_props, SourceUnit};
pub use tier_b_overlay::{
    apply_jvm_class_overlay, apply_llvm_ir_overlay, apply_scip_overlay,
    auto_discover_tier_b_overlays, decode_jvm_bytecode_ops, parse_dotnet_pe_metadata,
    parse_jvm_class_bytes, DotNetMetadataSummary, JvmBytecodeOp, JvmClassSummary, ScipResolvedCall,
    ScipSemanticOverlay, ScipTypeEntry,
};

#[cfg(test)]
mod tests {
    use analyzer_edb::{EdgeKind, Language, NodeKind, SemanticTier};

    use super::*;

    /// A reported line has to be the line a reader opens, also after comments and split calls.
    #[test]
    fn rust_nodes_carry_the_lines_of_the_source() {
        let content = "// fn load runs `Command::new`\nuse std::process::Command;\n\nstruct A;\n\nimpl A {\n    fn load(&self, name: &str) -> Output {\n        let first = 1;\n\n        // a comment about first\n        let out = Command::new(name)\n            .arg(\"x\")\n            .output();\n        if first > 0 {\n            log(name);\n        }\n        out\n    }\n}\n\nfn load(b: u8) -> u8 {\n    b\n}\n";
        let unit = SourceUnit { path: "src/a.rs".to_owned(), content: content.to_owned(), language: Language::Rust };
        let edb = extract_units_to_edb(&[unit]);
        let line_of = |name: &str| -> Vec<u32> {
            let mut lines: Vec<u32> = edb
                .nodes
                .iter()
                .filter(|n| {
                    matches!(n.kind, NodeKind::CallSite | NodeKind::Function)
                        && edb.sym(n.name).rsplit("::").next() == Some(name)
                })
                .map(|n| n.span.start_line)
                .collect();
            lines.sort_unstable();
            lines
        };
        assert_eq!(line_of("load"), vec![7, 21]);
        assert_eq!(line_of("new"), vec![11]);
        assert_eq!(line_of("arg"), vec![12]);
        assert_eq!(line_of("output"), vec![13]);
        assert_eq!(line_of("log"), vec![15]);
    }

    #[test]
    fn polyglot_extractor_builds_cross_file_python_and_workflow_edges() {
        let u1 = SourceUnit {
            path: String::from("routes.py"),
            language: Language::Python,
            content: String::from(
                "@app.get('/users')\ndef get_user(req):\n    uid = req.args\n    return fetch_user(uid)\n",
            ),
        };
        let u2 = SourceUnit {
            path: String::from("repo.py"),
            language: Language::Python,
            content: String::from(
                "def fetch_user(user_id):\n    q = 'SELECT * FROM users WHERE id=' + user_id\n    return cursor.execute(q)\n",
            ),
        };
        let u3 = SourceUnit {
            path: String::from(".github/workflows/ci.yml"),
            language: Language::IaCWorkflow,
            content: String::from(
                "env:\n  TITLE: ${{ github.event.issue.title }}\nsteps:\n  - run: echo $TITLE\n",
            ),
        };

        let edb = extract_units_to_edb(&[u1, u2, u3]);
        assert!(edb.edges.iter().any(|e| e.kind == EdgeKind::ArgToParam));
        assert!(edb.edges.iter().any(|e| e.kind == EdgeKind::CrossBoundaryFlow));
        assert!(edb.functions.len() >= 2);
    }

    #[test]
    fn unicode_multibyte_korean_comments_and_strings_never_panic() {
        let u = SourceUnit {
            path: String::from("korean_route.rs"),
            language: Language::Rust,
            content: String::from(
                "// 한글 주석이 들어있는 라우트 핸들러\n\
                 #[get(\"/검색\")]\n\
                 pub fn search(req: String) {\n\
                     let msg = \"사용자 입력: 한글 문자열 // 주석 아님\"; // 실제 주석\n\
                     let q = format!(\"SELECT * FROM t WHERE k={}\", req);\n\
                     db.execute(q);\n\
                 }\n",
            ),
        };
        let edb = extract_units_to_edb(&[u]);
        assert!(!edb.nodes.is_empty());
        assert_eq!(edb.functions.len(), 1);
    }

    #[test]
    fn jvm_class_and_dotnet_and_llvm_tier_b_overlays_parse_cleanly() {
        // Minimal valid JVMS classfile: class com/example/Repo extends java/lang/Object
        let mut class_bytes = Vec::new();
        class_bytes.extend_from_slice(&0xCAFE_BABE_u32.to_be_bytes());
        class_bytes.extend_from_slice(&0_u16.to_be_bytes()); // minor
        class_bytes.extend_from_slice(&61_u16.to_be_bytes()); // major (Java 17)
        class_bytes.extend_from_slice(&5_u16.to_be_bytes()); // cp_count = 5 (entries 1..4)
        // #1 Utf8 "com/example/Repo"
        class_bytes.push(1);
        class_bytes.extend_from_slice(&16_u16.to_be_bytes());
        class_bytes.extend_from_slice(b"com/example/Repo");
        // #2 Class -> #1
        class_bytes.push(7);
        class_bytes.extend_from_slice(&1_u16.to_be_bytes());
        // #3 Utf8 "java/lang/Object"
        class_bytes.push(1);
        class_bytes.extend_from_slice(&16_u16.to_be_bytes());
        class_bytes.extend_from_slice(b"java/lang/Object");
        // #4 Class -> #3
        class_bytes.push(7);
        class_bytes.extend_from_slice(&3_u16.to_be_bytes());
        // access_flags, this=#2, super=#4, iface_count=0
        class_bytes.extend_from_slice(&0x0021_u16.to_be_bytes());
        class_bytes.extend_from_slice(&2_u16.to_be_bytes());
        class_bytes.extend_from_slice(&4_u16.to_be_bytes());
        class_bytes.extend_from_slice(&0_u16.to_be_bytes());

        let jvm = parse_jvm_class_bytes(&class_bytes);
        assert!(jvm.is_some());
        if let Some(j) = jvm {
            assert_eq!(j.this_class, "com.example.Repo");
            assert_eq!(j.super_class, "java.lang.Object");
            let mut edb = analyzer_edb::CodeEdb::new();
            assert_eq!(apply_jvm_class_overlay(&mut edb, &j), 1);
            assert!(edb
                .type_facts
                .iter()
                .any(|t| t.tier == SemanticTier::TierBJvmBytecode));
        }

        // Minimal ECMA-335 BSJB probe
        let mut dll = b"MZ\x90\x00BSJB\x01\x00\x01\x00\x00\x00\x00\x00".to_vec();
        dll.extend_from_slice(&8_u32.to_le_bytes());
        dll.extend_from_slice(b"v4.0.303");
        let dn = parse_dotnet_pe_metadata(&dll);
        assert!(dn.is_some_and(|d| d.has_mz_header && d.runtime_version == "v4.0.303"));

        // Minimal LLVM-IR overlay
        let mut edb2 = analyzer_edb::CodeEdb::new();
        let added = apply_llvm_ir_overlay(
            &mut edb2,
            "mem.ll",
            "define void @cleanup(ptr %p) {\n  call void @free(ptr %p)\n  ret void\n}\n",
        );
        assert_eq!(added, 2);
        assert!(edb2
            .edges
            .iter()
            .any(|e| e.kind == EdgeKind::Free && e.tier == SemanticTier::TierBLlvmIr));
    }

    #[test]
    fn wave20_split_js_fragments_bundle_with_iife_body_and_bounded_snippets() {
        let mut long_body = String::from("(function () {\n  \"use strict\";\n");
        for i in 0..24 {
            long_body.push_str(&format!("  const v{i} = \"padding_line_for_snippet_bound_{i}\";\n"));
        }
        let units = vec![
            SourceUnit {
                path: String::from("templates/demo/scripts/01-open.js"),
                language: Language::TypeScript,
                content: long_body,
            },
            SourceUnit {
                path: String::from("templates/demo/scripts/02-close.js"),
                language: Language::TypeScript,
                content: String::from("  function emitToken() {\n    return Math.random();\n  }\n})();\n"),
            },
        ];
        let edb = extract_units_to_edb(&units);
        assert!(
            !edb.coverage_limits
                .iter()
                .any(|c| c.code == "frontend.treesitter_syntax_error"),
            "split JS IIFE fragments should bundle without syntax errors: {:?}",
            edb.coverage_limits
        );
        let rand_call = edb.nodes.iter().find(|n| edb.sym(n.name) == "Math.random");
        assert!(rand_call.is_some(), "IIFE inner Math.random() call must be extracted");
        if let Some(n) = rand_call {
            assert_eq!(edb.sym(n.span.file_id), "templates/demo/scripts/02-close.js");
            assert_eq!(n.span.start_line, 2);
        }
        for n in &edb.nodes {
            assert!(
                edb.sym(n.code_snippet).len() <= 1024,
                "oversized node snippet was not bounded: len={}",
                edb.sym(n.code_snippet).len()
            );
        }
    }

    #[test]
    fn wave21_callgraph_stdlib_exempt_impl_qual_and_tier_b_auto_discovery() {
        let units = vec![
            SourceUnit {
                path: String::from("src/a.rs"),
                language: Language::Rust,
                content: String::from(
                    "pub struct Alpha;\nimpl Alpha { pub fn new() -> Self { Alpha } }\n\
                     pub fn make() { let _v: Vec<u8> = Vec::new(); let _a = Alpha::new(); }\n",
                ),
            },
            SourceUnit {
                path: String::from("src/b.rs"),
                language: Language::Rust,
                content: String::from(
                    "pub struct Beta;\nimpl Beta { pub fn new() -> Self { Beta } }\n",
                ),
            },
        ];
        let mut edb = extract_units_to_edb(&units);
        assert!(
            !edb.coverage_limits
                .iter()
                .any(|c| c.code == "frontend.ambiguous_dispatch"),
            "Vec::new and Alpha::new should resolve without ambiguous_dispatch: {:?}",
            edb.coverage_limits
        );
        // Verify Tier-B SCIP auto-discovery from isolated temp dir
        let tmp = std::env::temp_dir().join(format!("fdai_tierb_auto_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(std::fs::create_dir_all(tmp.join(".fdai")).is_ok());
        let overlay = ScipSemanticOverlay {
            producer: String::from("rust-analyzer-scip"),
            types: vec![ScipTypeEntry {
                symbol_qual_name: String::from("src/a.rs::make"),
                type_name: String::from("AlphaService"),
                super_types: vec![String::from("ServiceTrait")],
            }],
            resolved_calls: Vec::new(),
        };
        if let Ok(raw) = serde_json::to_string(&overlay) {
            let _ = std::fs::write(tmp.join(".fdai/scip-overlay.json"), raw);
        }
        let applied = auto_discover_tier_b_overlays(&tmp, &mut edb);
        assert!(applied >= 1, "expected Tier-B SCIP overlay auto-discovery to apply >= 1 fact");
        assert!(edb.type_facts.iter().any(|t| t.tier == SemanticTier::TierBScip));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
