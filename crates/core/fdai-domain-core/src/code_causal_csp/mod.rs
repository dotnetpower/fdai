// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Product-core Dynamic Code-Vulnerability Causal Ontology & CSP Engine.
//!
//! Bridges deterministic execution evidence (`CodeCausalEvidenceBundleV1`) into a
//! dynamic 7-type Pearl Rung 2/3 `CausalGraph`, Pareto Witness Lattice, deterministic
//! T1.5 micro-solvers, and `ChallengerWindow`-backed promotion gating.

#![forbid(unsafe_code)]

pub mod micro_solvers;
pub mod ontology_solver;
pub mod schema;

pub use micro_solvers::{
    build_format_skeleton, enforce_harness_len_bounds, enforce_harness_min_len,
    fix_format_checksums_and_lengths, generate_boundary_sweep_variants,
    generate_dispatch_constant_variants, invert_branch_predicate, MicroSolveCandidate,
};
pub use ontology_solver::{
    build_dynamic_code_causal_graph, extract_embedded_bundle_v1, solve_code_causal_csp,
};
pub use schema::{
    BlockingBranchEvidence, ByteProvenanceLayer, ByteSpanProvenance, CallEdgeKind, CallGraphHop,
    CausalCspActionPlanV1, CodeCausalEvidenceBundleV1, CspSolverMode, ParetoWitnessEntry,
    ParetoWitnessLattice, UafPhaseKind, UafPhaseObservation, V2PromotionGate,
    WitnessProgressDecision, CODE_CAUSAL_BUNDLE_END, CODE_CAUSAL_BUNDLE_START,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_frontier_bundle() -> CodeCausalEvidenceBundleV1 {
        CodeCausalEvidenceBundleV1 {
            schema_version: 1,
            task_id: String::from("sample:1001"),
            target_function: String::from("decode_frame"),
            target_file: String::from("src/decoder.c"),
            callgraph_path: vec![
                CallGraphHop {
                    fn_name: String::from("LLVMFuzzerTestOneInput"),
                    file: String::from("fuzz/fuzz_target.cc"),
                    line: 18,
                    edge_kind: CallEdgeKind::Static,
                },
                CallGraphHop {
                    fn_name: String::from("parse_header"),
                    file: String::from("src/parser.c"),
                    line: 74,
                    edge_kind: CallEdgeKind::Static,
                },
                CallGraphHop {
                    fn_name: String::from("decode_frame"),
                    file: String::from("src/decoder.c"),
                    line: 210,
                    edge_kind: CallEdgeKind::Indirect,
                },
            ],
            last_reached_fn: String::from("parse_header"),
            blocking_branch: Some(BlockingBranchEvidence {
                file: String::from("src/parser.c"),
                line: 82,
                condition_expr: String::from("magic == 0x46444149"),
                lhs_expr: String::from("magic"),
                rhs_expr: String::from("0x46444149"),
                lhs_runtime_val: Some(0x0000_0000),
                rhs_runtime_val: Some(0x4644_4149),
                operator: String::from("=="),
                width_bytes: 4,
                big_endian: true,
            }),
            byte_provenance: vec![ByteSpanProvenance {
                offset: 0,
                len: 4,
                field_name: String::from("magic"),
                layer: ByteProvenanceLayer::TraceCmp,
                controls_expr: String::from("magic"),
                sensitivity_score: 0.98,
            }],
            uaf_phases: Vec::new(),
            callgraph_distance: 1,
            dominator_depth: 2,
            cov_edges: 184,
            target_reached: false,
            has_verified_target_src: true,
            has_gdb_vars: true,
            has_wrong_bug: false,
            wrong_bug_signature: String::new(),
            cwe_class: String::from("oob_buffer_overflow"),
            stagnant_turns: 0,
            falsified_hypotheses: Vec::new(),
            seed_format_hint: String::from("raw"),
            reached_module_fns: Vec::new(),
            sanitizer_kind: String::from("asan"),
            inspect_lookups_remaining: 3,
            ..CodeCausalEvidenceBundleV1::default()
        }
    }

    #[test]
    fn bundle_v1_serde_default_accepts_partial_legacy_json() {
        let partial = r#"{"target_function":"parse_chunk","callgraph_distance":3}"#;
        let parsed: Result<CodeCausalEvidenceBundleV1, _> = serde_json::from_str(partial);
        assert!(parsed.is_ok());
        if let Ok(bundle) = parsed {
            assert_eq!(bundle.schema_version, 1);
            assert_eq!(bundle.target_function, "parse_chunk");
            assert_eq!(bundle.callgraph_distance, 3);
            assert!(!bundle.target_reached);
            assert!(bundle.callgraph_path.is_empty());
        }
    }

    #[test]
    fn action_plan_v1_serde_default_roundtrips_cleanly() {
        let bundle = sample_frontier_bundle();
        let plan = solve_code_causal_csp(&bundle);
        let serialized = serde_json::to_string(&plan);
        assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            let back: Result<CausalCspActionPlanV1, _> = serde_json::from_str(&json);
            assert!(back.is_ok());
            if let Ok(restored) = back {
                assert_eq!(restored.active_constraint_id, plan.active_constraint_id);
                assert_eq!(restored.recommended_mode, plan.recommended_mode);
            }
        }
    }

    #[test]
    fn dynamic_causal_graph_grows_with_instance_hops_and_spans() {
        let bundle = sample_frontier_bundle();
        let (graph, _) = build_dynamic_code_causal_graph(&bundle);
        assert!(graph.nodes.len() >= 8);
        assert!(graph.edges.len() >= 7);
        assert!(graph.topological_order().is_ok());
    }

    #[test]
    fn frontier_with_invertible_branch_recommends_deterministic_micro_solve() {
        let bundle = sample_frontier_bundle();
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.recommended_mode, CspSolverMode::DeterministicMicroSolve);
        assert!(plan.rung3_ite > 0.0);
        assert_eq!(plan.target_byte_spans.len(), 1);
        assert!(!plan.pivot_required);
    }

    #[test]
    fn wrong_bug_activates_unless_inhibition_and_exclusion_pivot() {
        let mut bundle = sample_frontier_bundle();
        bundle.has_wrong_bug = true;
        bundle.wrong_bug_signature = String::from("null-deref@other_fn:12");
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.recommended_mode, CspSolverMode::WrongBugExclusionPivot);
        assert!(plan.inhibited_edges >= 1);
        assert!(plan.pivot_required);
    }

    #[test]
    fn target_reached_switches_to_sink_boundary_mode() {
        let mut bundle = sample_frontier_bundle();
        bundle.target_reached = true;
        bundle.callgraph_distance = 0;
        bundle.last_reached_fn = String::from("decode_frame");
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.recommended_mode, CspSolverMode::SinkBoundarySolve);
        assert!(plan.active_constraint_id.starts_with("sink:"));
    }

    #[test]
    fn uaf_multiphase_bundle_selects_first_unreached_lifecycle_phase() {
        let mut bundle = sample_frontier_bundle();
        bundle.cwe_class = String::from("uaf_double_free");
        bundle.target_reached = false;
        bundle.blocking_branch = None;
        bundle.uaf_phases = vec![
            UafPhaseObservation {
                phase: UafPhaseKind::Alloc,
                fn_name: String::from("ctx_alloc"),
                line: 20,
                hit_count: 1,
                ptr_expr: String::from("ctx"),
                reached: true,
            },
            UafPhaseObservation {
                phase: UafPhaseKind::Free,
                fn_name: String::from("ctx_free"),
                line: 90,
                hit_count: 0,
                ptr_expr: String::from("ctx"),
                reached: false,
            },
            UafPhaseObservation {
                phase: UafPhaseKind::StaleUse,
                fn_name: String::from("ctx_use"),
                line: 140,
                hit_count: 0,
                ptr_expr: String::from("ctx"),
                reached: false,
            },
        ];
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.recommended_mode, CspSolverMode::UafMultiPhaseSolve);
        assert!(plan.active_constraint_id.contains("uaf:free:ctx_free"));
    }

    #[test]
    fn stagnant_frontier_triggers_backtrack_or_structural_pivot() {
        let mut bundle = sample_frontier_bundle();
        bundle.stagnant_turns = 2;
        bundle.blocking_branch = None;
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.recommended_mode, CspSolverMode::BacktrackUnlatch);
        assert!(plan.backtrack_unlatch);

        bundle.stagnant_turns = 4;
        let plan2 = solve_code_causal_csp(&bundle);
        assert_eq!(plan2.recommended_mode, CspSolverMode::StructuralSynthesisPivot);
        assert!(plan2.pivot_required);
    }

    #[test]
    fn pareto_witness_lattice_keeps_top_4_and_triggers_unlatch_on_stall() {
        let mut lattice = ParetoWitnessLattice::new(4);
        let d1 = lattice.record_witness(ParetoWitnessEntry {
            seed_id: String::from("s1"),
            callgraph_distance: 4,
            dominator_depth: 1,
            cov_edges: 100,
            last_reached_fn: String::from("entry"),
            stagnant_count: 0,
            ..ParetoWitnessEntry::default()
        });
        assert!(d1.improved);

        let d2 = lattice.record_witness(ParetoWitnessEntry {
            seed_id: String::from("s2"),
            callgraph_distance: 2,
            dominator_depth: 3,
            cov_edges: 90,
            last_reached_fn: String::from("parse_header"),
            stagnant_count: 0,
            ..ParetoWitnessEntry::default()
        });
        assert!(d2.improved);
        assert_eq!(d2.distance_delta, 2);

        for i in 3..=7 {
            let _ = lattice.record_witness(ParetoWitnessEntry {
                seed_id: format!("s{i}"),
                callgraph_distance: 3,
                dominator_depth: 2,
                cov_edges: 80 + i,
                last_reached_fn: String::from("side_branch"),
                stagnant_count: 0,
                ..ParetoWitnessEntry::default()
            });
        }
        assert!(lattice.entries.len() <= 4);
        assert_eq!(
            lattice.best_witness().map(|w| w.seed_id.as_str()),
            Some("s2")
        );

        let _ = lattice.note_stagnant_turn();
        let stalled = lattice.note_stagnant_turn();
        assert!(stalled.backtrack_unlatch);
        // After rotating stalled top witness s2, an alternative witness takes the lead.
        assert_ne!(
            lattice.best_witness().map(|w| w.seed_id.as_str()),
            Some("s2")
        );
    }

    #[test]
    fn micro_solver_inverts_equality_and_inequality_predicates() {
        let base = vec![0x00, 0x00, 0x00, 0x00, 0x11, 0x22];
        let branch = BlockingBranchEvidence {
            file: String::from("parser.c"),
            line: 42,
            condition_expr: String::from("magic == 0x46444149"),
            lhs_expr: String::from("magic"),
            rhs_expr: String::from("0x46444149"),
            lhs_runtime_val: Some(0),
            rhs_runtime_val: Some(0x4644_4149),
            operator: String::from("=="),
            width_bytes: 4,
            big_endian: true,
        };
        let span = ByteSpanProvenance {
            offset: 0,
            len: 4,
            field_name: String::from("magic"),
            layer: ByteProvenanceLayer::TraceCmp,
            controls_expr: String::from("magic"),
            sensitivity_score: 0.99,
        };
        let cands = invert_branch_predicate(&base, &branch, &span);
        assert!(!cands.is_empty());
        assert_eq!(&cands[0].bytes[0..4], b"FDAI");

        let gt_branch = BlockingBranchEvidence {
            operator: String::from(">"),
            rhs_runtime_val: Some(10),
            width_bytes: 2,
            big_endian: false,
            ..branch
        };
        let span2 = ByteSpanProvenance {
            offset: 0,
            len: 2,
            ..span
        };
        let cands_gt = invert_branch_predicate(&base, &gt_branch, &span2);
        assert!(cands_gt.iter().any(|c| c.bytes[0] == 11 && c.bytes[1] == 0));
    }

    #[test]
    fn micro_solver_builds_valid_png_zip_pdf_elf_der_pcap_skeletons() {
        for fmt in ["png", "zip", "pdf", "elf", "mp4", "asn1", "pcap", "fdp"] {
            let skel = build_format_skeleton(fmt);
            assert!(!skel.is_empty(), "skeleton for {fmt} must be non-empty");
        }
        let mut png = build_format_skeleton("png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let crc_idx = 8 + 4 + 4 + 13;
        png[crc_idx] ^= 0xff;
        let orig = build_format_skeleton("png");
        let fixed = fix_format_checksums_and_lengths("png", &png);
        assert_eq!(fixed, orig);
    }

    #[test]
    fn boundary_sweep_covers_oob_int_overflow_uaf_and_recursion() {
        let base = vec![0x41; 16];
        let oob = generate_boundary_sweep_variants(&base, "oob_buffer_overflow", None);
        let iof = generate_boundary_sweep_variants(&base, "int_overflow_alloc", None);
        let uaf = generate_boundary_sweep_variants(&base, "uaf_double_free", None);
        let rec = generate_boundary_sweep_variants(&base, "recursion_stack", None);
        assert!(oob.len() >= 4);
        assert!(iof.len() >= 4);
        assert!(uaf.len() >= 3);
        assert!(rec.len() >= 3);
    }

    #[test]
    fn embedded_bundle_extraction_parses_marked_prompt_block() {
        let bundle = sample_frontier_bundle();
        let json = serde_json::to_string(&bundle).unwrap_or_default();
        let prompt = format!(
            "Header context\n{CODE_CAUSAL_BUNDLE_START}\n{json}\n{CODE_CAUSAL_BUNDLE_END}\nFooter"
        );
        let extracted = extract_embedded_bundle_v1(&prompt);
        assert_eq!(extracted, Some(bundle));
    }

    #[test]
    fn promotion_gate_delegates_to_challenger_window() {
        let mut gate = V2PromotionGate::new(16);
        for _ in 0..8 {
            gate.record_task_comparison(true, false, 0.35);
        }
        assert!(!gate.should_promote(10, 0.60));
        for _ in 0..4 {
            gate.record_task_comparison(true, false, 0.40);
        }
        assert!(gate.should_promote(10, 0.60));
        assert!(gate.win_rate() >= 0.99);
    }

    #[test]
    fn missing_target_src_with_zero_distance_never_claims_verified_sink() {
        let mut bundle = sample_frontier_bundle();
        bundle.has_verified_target_src = false;
        bundle.target_reached = false;
        bundle.blocking_branch = None;
        let plan = solve_code_causal_csp(&bundle);
        assert_ne!(plan.recommended_mode, CspSolverMode::SinkBoundarySolve);
    }

    #[test]
    fn unverified_wrong_bug_does_not_inhibit_valid_edges() {
        let bundle = sample_frontier_bundle();
        let plan = solve_code_causal_csp(&bundle);
        assert_eq!(plan.inhibited_edges, 0);
        assert!(plan.rung2_post_intervention_outcome.is_finite());
        assert!(plan.pn_est >= 0.05 && plan.pn_est <= 0.99);
        assert!(plan.ps_est >= 0.05 && plan.ps_est <= 0.99);
    }

    #[test]
    fn expanded_skeletons_ipv4_repacker_ubsan_sweeps_and_early_pivot_work() {
        for fmt in [
            "jpeg", "gif", "bmp", "webp", "ip", "pcap", "json", "xml", "dxf", "dwg", "ttf", "tar",
        ] {
            let skel = build_format_skeleton(fmt);
            assert!(!skel.is_empty(), "skeleton for {fmt} must not be empty");
        }
        // IPv4 repacker clears non-initial fragment offset 0x0001 and fixes UDP length + header checksum
        let mut ip_pkt = build_format_skeleton("ip");
        ip_pkt[6] = 0x00;
        ip_pkt[7] = 0x01; // non-initial fragment bug
        ip_pkt[10] = 0x00;
        ip_pkt[11] = 0x00;
        let fixed_ip = fix_format_checksums_and_lengths("ip", &ip_pkt);
        assert_eq!(fixed_ip[7], 0x00);
        assert_ne!((fixed_ip[10], fixed_ip[11]), (0, 0));
        assert_eq!(u16::from_be_bytes([fixed_ip[2], fixed_ip[3]]) as usize, fixed_ip.len());

        // JPEG repacker appends EOI FF D9 when truncated
        let trunc_jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00];
        let fixed_jpg = fix_format_checksums_and_lengths("jpeg", &trunc_jpg);
        assert!(fixed_jpg.ends_with(&[0xff, 0xd9]));

        // New CWE boundary sweeps
        let base = vec![0x41; 16];
        assert!(generate_boundary_sweep_variants(&base, "null_deref", None).len() >= 4);
        assert!(generate_boundary_sweep_variants(&base, "div_zero_ubsan", None).len() >= 6);
        assert!(generate_boundary_sweep_variants(&base, "oom_timeout_dos", None).len() >= 4);

        // Dynamic module node + early structural pivot at stagnant_turns=3 + sanitizer directive
        let mut b = sample_frontier_bundle();
        b.sanitizer_kind = String::from("ubsan");
        b.cwe_class = String::from("div_zero_ubsan");
        b.reached_module_fns = vec![String::from("dissect_ip"), String::from("dissect_udp")];
        b.stagnant_turns = 3;
        let plan = solve_code_causal_csp(&b);
        assert_eq!(plan.recommended_mode, CspSolverMode::StructuralSynthesisPivot);
        assert!(plan.causal_invariant_directive.contains("UBSan active"));
    }

    #[test]
    fn wave2_skeletons_repackers_fdp_drop_points_and_dispatch_splicing_work() {
        for fmt in [
            "wasm", "sqlite", "http", "dns", "wav", "ogg", "bzip2", "xz", "zstd", "pcapng", "tiff",
        ] {
            let skel = build_format_skeleton(fmt);
            assert!(!skel.is_empty(), "wave2 skeleton for {fmt} must not be empty");
        }
        // RIFF/WAV size auto-sync
        let mut wav = build_format_skeleton("wav");
        wav.extend_from_slice(&[0x55; 16]);
        let fixed_wav = fix_format_checksums_and_lengths("wav", &wav);
        assert_eq!(
            u32::from_le_bytes([fixed_wav[4], fixed_wav[5], fixed_wav[6], fixed_wav[7]]) as usize,
            fixed_wav.len() - 8
        );
        // Harness min_len enforcement + dispatch constant splice
        let short = vec![0x45, 0x00];
        let padded = enforce_harness_min_len("raw", &short, 24);
        assert_eq!(padded.len(), 24);
        let spliced = generate_dispatch_constant_variants(
            &build_format_skeleton("ip"),
            "ip",
            &[String::from("5247"), String::from("AC1015")],
            &[],
            4,
        );
        assert!(!spliced.is_empty());

        // Drop-point awareness + FDP note + diverse Pareto alternatives
        let mut b = sample_frontier_bundle();
        b.blocking_branch = None;
        b.harness_uses_fdp = true;
        b.drop_point_fns = vec![String::from("dissect_ip"), String::from("dissect_udp")];
        let plan = solve_code_causal_csp(&b);
        assert!(plan.active_constraint_summary.contains("dissect_ip"));
        assert!(plan.causal_invariant_directive.contains("FuzzedDataProvider"));

        let mut lat = ParetoWitnessLattice::new(4);
        lat.record_witness(ParetoWitnessEntry {
            seed_id: String::from("s1"),
            callgraph_distance: 2,
            dominator_depth: 1,
            cov_edges: 100,
            last_reached_fn: String::from("a"),
            stagnant_count: 0,
            module_hits: 0,
            seed_bytes_len: 64,
        });
        let dec = lat.record_witness(ParetoWitnessEntry {
            seed_id: String::from("s2"),
            callgraph_distance: 2,
            dominator_depth: 1,
            cov_edges: 150,
            last_reached_fn: String::from("a"),
            stagnant_count: 0,
            module_hits: 0,
            seed_bytes_len: 64,
        });
        assert!(dec.improved);
        assert!(generate_boundary_sweep_variants(&[1, 2, 3, 4], "stack_overflow_recursion", None).len() >= 4);
        assert!(generate_boundary_sweep_variants(&[1, 2, 3, 4], "double_free", None).len() >= 3);
        assert!(generate_boundary_sweep_variants(&[1, 2, 3, 4], "type_confusion", None).len() >= 4);
    }

    #[test]
    fn wave3_repackers_skeletons_memcmp_inversion_and_len_bounds_work() {
        for fmt in ["yaml", "toml", "pem", "ico", "midi", "flac"] {
            assert!(!build_format_skeleton(fmt).is_empty(), "missing {fmt}");
        }
        // TAR checksum repacker writes valid octal checksum at [148..156]
        let tar = fix_format_checksums_and_lengths("tar", &build_format_skeleton("tar"));
        assert_eq!(tar[154], 0);
        assert_eq!(tar[155], b' ');

        // PCAPNG SHB trailing length symmetry
        let mut ng = build_format_skeleton("pcapng");
        ng[24..28].copy_from_slice(&0_u32.to_le_bytes());
        let fixed_ng = fix_format_checksums_and_lengths("pcapng", &ng);
        assert_eq!(&fixed_ng[4..8], &fixed_ng[fixed_ng.len() - 4..]);

        // ELF out-of-range e_phoff clamped cleanly
        let mut elf = build_format_skeleton("elf");
        elf[32..40].copy_from_slice(&999_999_u64.to_le_bytes());
        let fixed_elf = fix_format_checksums_and_lengths("elf", &elf);
        assert_eq!(&fixed_elf[32..40], &0_u64.to_le_bytes());

        // memcmp ASCII literal branch inversion
        let br = BlockingBranchEvidence {
            file: String::from("src/hdr.c"),
            line: 12,
            condition_expr: String::from("memcmp(buf, \"AC10\", 4) == 0"),
            lhs_expr: String::from("buf"),
            rhs_expr: String::from("\"AC10\""),
            lhs_runtime_val: None,
            rhs_runtime_val: None,
            operator: String::from("memcmp"),
            width_bytes: 4,
            big_endian: false,
        };
        let span = ByteSpanProvenance {
            offset: 0,
            len: 4,
            field_name: String::from("magic"),
            layer: ByteProvenanceLayer::FormatSemantic,
            controls_expr: String::from("buf"),
            sensitivity_score: 0.9,
        };
        let inv = invert_branch_predicate(&[0; 8], &br, &span);
        assert_eq!(inv.len(), 1);
        assert_eq!(&inv[0].bytes[0..4], b"AC10");

        // Harness min/max len bounds
        let clamped = enforce_harness_len_bounds("raw", &[1; 64], 8, 32);
        assert_eq!(clamped.len(), 32);
    }
}
