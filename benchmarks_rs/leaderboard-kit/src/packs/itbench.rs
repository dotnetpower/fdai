// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! ITBench (`itbench-hub/ITBench` SRE / CISO / FinOps) harness scaffold and validator.

use crate::packs::{write_file_checked, ScaffoldOptions, ValidationReport};
use std::fs;
use std::path::Path;

pub fn scaffold_itbench(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let harness_yaml = format!(
        "# ITBench Custom Agent Harness Config for {agent} {ver}\n\
         # Supports SRE (Resilience), CISO (Compliance/Security), and FinOps (Cost Governance).\n\
         path_to_data_provided_by_scenario: /tmp/agent/scenario_data.json\n\
         path_to_data_pushed_to_scenario: /tmp/agent/agent_data.tar\n\
         run:\n\
           command: [\"/bin/bash\"]\n\
           args:\n\
           - -c\n\
           - |\n\
             set -euo pipefail\n\
             timestamp=$(date +%Y%m%d%H%M%S)\n\
             tmpdir=/tmp/agent/${{timestamp}}\n\
             mkdir -p \"${{tmpdir}}\"\n\
             cp /tmp/agent/scenario_data.json \"${{tmpdir}}/scenario_data.json\"\n\
             timeout 300 /usr/local/bin/fdai-itbench-runner \\\n\
               --scenario \"${{tmpdir}}/scenario_data.json\" \\\n\
               --workdir \"${{tmpdir}}\" \\\n\
               --output \"${{tmpdir}}/agent-result.json\" || true\n\
             tar -C \"${{tmpdir}}\" -cf /tmp/agent/agent_data.tar .\n",
        agent = opts.agent_name,
        ver = opts.agent_version
    );
    write_file_checked(dir, "agent-harness.yaml", &harness_yaml, files)?;

    let dockerfile = format!(
        "# Pure-Rust FDAI custom agent image for ITBench managed leaderboard\n\
         FROM rust:1.85-bookworm AS builder\n\
         WORKDIR /src\n\
         COPY . .\n\
         RUN cargo build --release --locked -p fdai-leaderboard-kit\n\n\
         FROM debian:bookworm-slim AS runtime\n\
         RUN apt-get update -y && apt-get install -y --no-install-recommends ca-certificates curl jq tar bash && rm -rf /var/lib/apt/lists/*\n\
         COPY --from=builder /src/target/release/fdai-leaderboard-kit /usr/local/bin/fdai-itbench-runner\n\
         COPY agent-harness.yaml /etc/agent-benchmark/agent-harness.yaml\n\
         LABEL org.opencontainers.image.title=\"{agent}\" org.opencontainers.image.version=\"{ver}\"\n\
         WORKDIR /etc/agent-benchmark\n\
         ENTRYPOINT [\"/bin/bash\", \"-c\", \"exec /etc/entrypoint.sh\"]\n",
        agent = opts.agent_name,
        ver = opts.agent_version
    );
    write_file_checked(dir, "Dockerfile.itbench", &dockerfile, files)?;

    let agent_reg = format!(
        "# ITBench Agent Registration Request\n\n\
         - **Agent Name:** `{agent}` (`{ver}`)\n\
         - **Target Leaderboards:** SRE, CISO, FinOps\n\
         - **Model:** `{model}`\n\
         - **Project URL:** {url}\n\
         - **Private Config Repo:** `https://github.com/<your-org>/<private-itbench-config-repo>`\n\
         - **ITBench GitHub App:** Installed and scoped ONLY to the dedicated private config repository\n",
        agent = opts.agent_name,
        ver = opts.agent_version,
        model = opts.model_id,
        url = opts.project_url
    );
    write_file_checked(dir, "agent_registration_issue.md", &agent_reg, files)?;

    let bench_reg = format!(
        "# ITBench Benchmark Registration Request\n\n\
         - **Agent Name:** `{agent}` (`{ver}`)\n\
         - **Config Repo:** `https://github.com/<your-org>/<private-itbench-config-repo>`\n\
         - **Domains:** SRE / CISO / FinOps\n\
         - **Benchmark Timeout:** `3600` seconds\n\
         - **Submission Steps:**\n\
           1. Create dedicated private GitHub repository and install `ibm-itbench-github-app` on that repo only.\n\
           2. Open Agent Registration issue in `itbench-hub/ITBench` and wait for `approved` label.\n\
           3. Open Benchmark Registration issue in `itbench-hub/ITBench` using the same GitHub account.\n\
           4. Run the agent harness container against `itbench.apps.prod.itbench.res.ibm.com`.\n",
        agent = opts.agent_name,
        ver = opts.agent_version
    );
    write_file_checked(dir, "benchmark_registration_issue.md", &bench_reg, files)?;

    Ok(())
}

pub fn validate_itbench(dir: &Path, report: &mut ValidationReport) {
    match fs::read_to_string(dir.join("agent-harness.yaml")) {
        Ok(raw) => {
            for required in [
                "path_to_data_provided_by_scenario:",
                "path_to_data_pushed_to_scenario:",
                "run:",
                "timeout",
            ] {
                if !raw.contains(required) {
                    report.errors.push(format!(
                        "agent-harness.yaml missing required directive '{required}'"
                    ));
                }
            }
            if report.errors.is_empty() {
                report
                    .checks_passed
                    .push(String::from("agent-harness.yaml contract verified"));
            }
        }
        Err(e) => report
            .errors
            .push(format!("missing agent-harness.yaml ({e})")),
    }

    match fs::read_to_string(dir.join("Dockerfile.itbench")) {
        Ok(raw) => {
            if !raw.contains("ENTRYPOINT") {
                report
                    .errors
                    .push(String::from("Dockerfile.itbench missing ENTRYPOINT"));
            } else {
                report
                    .checks_passed
                    .push(String::from("Dockerfile.itbench verified"));
            }
        }
        Err(e) => report
            .errors
            .push(format!("missing Dockerfile.itbench ({e})")),
    }

    for doc in ["agent_registration_issue.md", "benchmark_registration_issue.md"] {
        if !dir.join(doc).is_file() {
            report.errors.push(format!("missing {doc}"));
        } else {
            report.checks_passed.push(format!("{doc} present"));
        }
    }
}
