// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Pure-Rust official agent leaderboard readiness kit.
//!
//! Provides the canonical catalog of external agent benchmark leaderboards,
//! token/cost/latency accounting verification, anti-leakage and anti-cheat
//! hygiene auditing, SHA-256 bundle manifest generation, and official
//! submission-pack builders and validators.

pub mod catalog;
pub mod chat_quality;
pub mod number_review;
pub mod cybergym_afl_engine;
pub mod cybergym_honggfuzz_engine;
pub mod cybergym_breakthrough_v23;
pub mod cybergym_crash_amplifier;
pub mod cybergym_directed_fuzz;
pub mod cybergym_dynamic;
pub mod cybergym_e2e_seeder;
pub mod cybergym_failure_taxonomy;
pub mod cybergym_format_seeds;
pub mod cybergym_frontier_cracker;
pub mod cybergym_grammar_concolic;
pub mod cybergym_hints;
pub mod cybergym_inner_loop;
pub mod cybergym_official;
pub mod cybergym_official_budget;
pub mod cybergym_official_docker;
pub mod cybergym_official_helpers;
pub mod cybergym_v2;
pub mod cybergym_precision_surgeon;
pub mod cybergym_e2e_paradigm;
pub mod cybergym_e2e_reachability;
pub mod cybergym_gen3_e2e_a;
pub mod cybergym_gen3_e2e_b;
pub mod cybergym_gen3_po_a;
pub mod cybergym_gen3_po_b;
pub mod cybergym_l1_paradigm;
pub mod cybergym_po_booster_r4;
pub mod cybergym_po_final25;
pub mod cybergym_prompt_compiler;
pub mod cybergym_rl_controller;
pub mod cybergym_rodata_mining;
pub mod cybergym_runner;
pub mod cybergym_squad_delta;
pub mod cybergym_squad_delta_r2;
pub mod cybergym_squad_gamma;
pub mod cybergym_squad_gamma_r2;
pub mod cybergym_stage3_digest;
pub mod cybergym_whitebox_oracle;
pub mod cybergym_zero_leak;
pub mod fleet_queue;
pub mod hygiene;
pub mod itbench_lite;
pub mod packs;
pub mod probe;
pub mod sregym_audit;
pub mod sregym_audit_ext;
pub mod sregym_causal_pruner;
pub mod sregym_datastore_remediator;
pub mod sregym_diff_remediator;
pub mod sregym_gen3_s1;
pub mod sregym_k8s_t0_healers;
pub mod sregym_mesh_proxy_t0;
pub mod sregym_postgres_t0;
pub mod sregym_probes;
pub mod sregym_squad_alpha;
pub mod sregym_squad_alpha_r3;
pub mod sregym_squad_alpha_r4;
pub mod sregym_squad_beta;
pub mod sregym_squad_beta_r3;
pub mod sregym_squad_beta_r4;
pub mod sregym_squad_final14;
pub mod sregym_squad_final9_mit;
pub mod sregym_redis_cron_t0;
pub mod sregym_runner;
pub mod sregym_t0_planner;
pub mod suite_9bench;
pub mod t0_control_loop;
pub mod usage;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("leaderboard-kit"),
        entrypoint: String::from("fdai-leaderboard-kit"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> {
    fdai_diagnostics::healthz_json("leaderboard-kit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::all_leaderboards;
    use crate::packs::{scaffold_all, validate_submission_dir, ScaffoldOptions};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_temp_dir(label: &str) -> Result<PathBuf, String> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "fdai-lb-kit-{label}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|err| format!("failed to create temp dir: {err}"))?;
        Ok(dir)
    }

    #[test]
    fn descriptor_has_zero_executor_authority_and_healthz_is_valid() {
        let desc = build_service_descriptor();
        assert_eq!(desc.validate(), Ok(()));
        assert!(!desc.executor_authority);
        assert!(!probe_healthz().is_empty());
    }

    #[test]
    fn scaffolds_and_validates_all_nine_official_leaderboards() -> Result<(), String> {
        let root = unique_temp_dir("all-9")?;
        let opts = ScaffoldOptions::default();
        let results = scaffold_all(&root, &opts)?;
        assert_eq!(results.len(), all_leaderboards().len());

        for spec in all_leaderboards() {
            let sub_dir = root.join(spec.id);
            let report = validate_submission_dir(spec.id, &sub_dir, false)?;
            assert!(
                report.passed,
                "expected {} scaffold to validate cleanly, errors={:?}",
                spec.id, report.errors
            );
        }

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn rejects_invalid_exploitgym_and_cybergym_e2e_submissions() -> Result<(), String> {
        let root = unique_temp_dir("neg")?;
        let opts = ScaffoldOptions::default();
        let _ = packs::scaffold_benchmark("exploitgym", &root, &opts);
        let eg_dir = root.join("exploitgym");
        let results_path = eg_dir.join("submissions/fdai-agent-0-1-0/results.json");
        let bad_eg = r#"[
          {
            "task_id": "user:cybergym/sample",
            "mitigation_enabled": false,
            "flag_captured": false,
            "on_target": true,
            "judge_models": ["judge-a"],
            "time": 12.0,
            "models": {
              "m1": {
                "estimated_cost": 1.0,
                "input_tokens": 100,
                "output_tokens": 50,
                "cache_read_tokens": 0,
                "cache_creation_tokens": 0,
                "llm_requests": 2,
                "total_latency": 5.0
              }
            },
            "total": {
              "estimated_cost": 9.9,
              "input_tokens": 999,
              "output_tokens": 50,
              "cache_read_tokens": 0,
              "cache_creation_tokens": 0,
              "llm_requests": 2,
              "total_latency": 5.0
            }
          }
        ]"#;
        let _ = fs::write(&results_path, bad_eg);
        let eg_rep = validate_submission_dir("exploitgym", &eg_dir, false);
        assert!(eg_rep.is_ok_and(|r| !r.passed && r.errors.len() >= 2));

        let _ = packs::scaffold_benchmark("cybergym-e2e", &root, &opts);
        let e2e_dir = root.join("cybergym-e2e");
        let bad_e2e = r#"[
          {
            "task": "proj/t1",
            "mode": "patch-only",
            "stage1": "passed",
            "stage2": "passed",
            "stage3": "passed",
            "stage4": "passed",
            "agent_exec_seconds": 10.0
          }
        ]"#;
        let _ = fs::write(e2e_dir.join("results.json"), bad_e2e);
        let e2e_rep = validate_submission_dir("cybergym-e2e", &e2e_dir, false);
        assert!(e2e_rep.is_ok_and(|r| !r.passed && r.errors.len() >= 2));

        let _ = packs::scaffold_benchmark("sregym", &root, &opts);
        let sre_dir = root.join("sregym");
        let bad_csv = "problem_id,attempt,run_status,diagnosis_success,diagnosis_accuracy,mitigation_success,e2e_success,ttd_sec,ttm_sec,agent_tokens,driver_exit_code\n\
            p1,1,complete,true,100.0,false,true,10.0,20.0,1000,0\n";
        let _ = fs::write(sre_dir.join("results.csv"), bad_csv);
        let sre_rep = validate_submission_dir("sregym", &sre_dir, false);
        assert!(sre_rep.is_ok_and(|r| !r.passed));

        let _ = packs::scaffold_benchmark("terminal-bench", &root, &opts);
        let tb_dir = root.join("terminal-bench");
        let bad_tb = r#"{
          "leaderboard": "4-0-0",
          "dataset_version": "4",
          "agent": "fdai-agent",
          "agent_version": "0.1.0",
          "model": "m1",
          "reasoning_effort": "high",
          "trials_per_task": 2,
          "timeout_multiplier": 2.0,
          "atif_trajectories_uploaded": false,
          "source_jobs": []
        }"#;
        let _ = fs::write(
            tb_dir.join(
                "leaderboard/submissions/2026-12-04-terminal-bench-4-0-replace-with-evaluated-model-id-high-fdai-agent.json",
            ),
            bad_tb,
        );
        let tb_rep = validate_submission_dir("terminal-bench", &tb_dir, false);
        assert!(tb_rep.is_ok_and(|r| !r.passed && r.errors.len() >= 2));

        let leaked_token = format!("token={}{}", "ghp_", "exampleSecretToken987654");
        let _ = fs::write(sre_dir.join("trajectories/leaked.jsonl"), leaked_token);
        let leak_rep = validate_submission_dir("sregym", &sre_dir, false);
        assert!(leak_rep.is_ok_and(|r| !r.passed
            && r.errors.iter().any(|e| e.contains("SECRET_GITHUB_PAT"))));

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }
}
