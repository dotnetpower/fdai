---
name: development-diagnostics
description: "Diagnose a slow or misbehaving local FDAI process when the user says dev discuss, runtime profile, runtime profiling, heap profile, memory profile, CPU profile, 런타임 프로파일, 힙 프로파일, 메모리 프로파일, or asks Copilot to diagnose a running Core or Operator bottleneck."
---

# FDAI Development Diagnostics

> The diagnostic channel (`dev discuss`), its capture command, its question traces, and its Copilot
> packets were removed in the Rust cutover on 2026-12-08. No Rust service has a profiling channel.
> When the user asks for a capture, a trace, or a packet, say that it is not available. Do not write
> a replacement without a separate request.

This skill covers local diagnosis of a Core or Operator process with what the services give today.
It does not join the Pantheon, a deployment workflow, an approval path, or an executor.

## What you can read

- Health: `GET http://127.0.0.1:8014/healthz` for Core and `http://127.0.0.1:8010/healthz` for the
  Operator service. A healthy answer says nothing about speed.
- Logs: `.fdai/logs/core-control-plane.log` and `.fdai/logs/operator-service.log`, when
  `deploy_rs/start-fullstack-rust.sh` started the process. A process that another tool started writes
  elsewhere.
- Process totals: CPU time and resident memory from `ps` for the exact process id.

Confirm first that the process runs the source you are reading. Compare the start time of the process
with the build time of its binary.

## Interpretation

- Resident memory is a total, not a causal attribution.
- Timing in a development build is diagnostic evidence. It never replaces release latency or SLO
  evidence.
- State what you could not measure. Do not infer a healthy state from missing evidence.
- A finding never edits code, creates a branch, opens a pull request, restarts a service, or deploys.
  Handle any accepted code change as a separate normal repository task.

## Safety

- Do not request or retain heap objects, environment values, credentials, provider payloads,
  question-answer bodies from product traffic, or hidden reasoning.
- Do not attach a profiler or a debugger to a deployed process.
- Never repeat a failed live observation without a new hypothesis. Stop after a timeout, malformed
  evidence, or provider unavailability.
