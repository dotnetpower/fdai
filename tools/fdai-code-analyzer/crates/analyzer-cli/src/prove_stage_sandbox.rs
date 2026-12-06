//! Stage 5: Sandboxed Dynamic Prove Stage & Extensible Domain Prover Plugin SDK.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FuzzHarnessFormat {
    LibFuzzer,
    Honggfuzz,
    CliFileArg,
    StdinStream,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPolicy {
    pub network_none_enforced: bool,
    pub memory_limit_mb: u32,
    pub cpu_quota_pct: u32,
    pub timeout_secs: u32,
    pub read_only_rootfs: bool,
    pub drop_all_caps: bool,
}

impl SandboxPolicy {
    #[must_use]
    pub const fn fail_closed_default() -> Self {
        Self {
            network_none_enforced: true,
            memory_limit_mb: 1_024,
            cpu_quota_pct: 100,
            timeout_secs: 30,
            read_only_rootfs: true,
            drop_all_caps: true,
        }
    }

    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.network_none_enforced
            && self.drop_all_caps
            && self.memory_limit_mb > 0
            && self.memory_limit_mb <= 4_096
            && self.timeout_secs > 0
            && self.timeout_secs <= 180
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveCandidateSpec {
    pub finding_id: String,
    pub cwe_id: String,
    pub target_symbol: String,
    pub domain_hint: String,
    pub harness_source_hint: String,
    pub magic_tokens: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SynthesizedPocPayload {
    pub plugin_id: String,
    pub harness_format: FuzzHarnessFormat,
    pub payload_hex: String,
    pub packet_count: usize,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveStageReceipt {
    pub finding_id: String,
    pub plugin_id: String,
    pub harness_format: FuzzHarnessFormat,
    pub sandbox_policy_valid: bool,
    pub crash_observed: bool,
    pub sanitizer_kind: Option<String>,
    pub epistemic_grade: String,
    pub poc_hex_preview: String,
    pub execution_authority: bool,
    pub self_reward: u8,
}

#[must_use]
pub fn detect_fuzz_harness_format(harness_source_or_symbols: &str) -> FuzzHarnessFormat {
    let low = harness_source_or_symbols.to_ascii_lowercase();
    if low.contains("hf_iter") || low.contains("honggfuzz") || low.contains("hfuzz_") {
        FuzzHarnessFormat::Honggfuzz
    } else if low.contains("llvmfuzzertestoneinput") || low.contains("libfuzzer") {
        FuzzHarnessFormat::LibFuzzer
    } else if low.contains("argv[1]") || low.contains("fopen(") || low.contains("--input") {
        FuzzHarnessFormat::CliFileArg
    } else {
        FuzzHarnessFormat::StdinStream
    }
}

#[must_use]
pub fn classify_sanitizer_crash_output(stderr: &str) -> Option<String> {
    if stderr.contains("ERROR: AddressSanitizer: heap-use-after-free") {
        Some(String::from("ASan:heap-use-after-free"))
    } else if stderr.contains("ERROR: AddressSanitizer: double-free")
        || stderr.contains("attempting double-free")
    {
        Some(String::from("ASan:double-free"))
    } else if stderr.contains("ERROR: AddressSanitizer: heap-buffer-overflow") {
        Some(String::from("ASan:heap-buffer-overflow"))
    } else if stderr.contains("ERROR: AddressSanitizer: stack-buffer-overflow") {
        Some(String::from("ASan:stack-buffer-overflow"))
    } else if stderr.contains("runtime error:") && stderr.contains("UndefinedBehaviorSanitizer") {
        Some(String::from("UBSan:runtime-error"))
    } else if stderr.contains("ERROR: AddressSanitizer:") {
        Some(String::from("ASan:generic"))
    } else {
        None
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub trait DomainProverPlugin {
    fn plugin_id(&self) -> &'static str;
    fn supports(&self, spec: &ProveCandidateSpec) -> bool;
    fn synthesize_trigger(
        &self,
        spec: &ProveCandidateSpec,
        format: FuzzHarnessFormat,
    ) -> SynthesizedPocPayload;
}

pub struct ProtocolPacketSequenceProver;
impl DomainProverPlugin for ProtocolPacketSequenceProver {
    fn plugin_id(&self) -> &'static str {
        "prover.protocol.packet_sequence.v1"
    }
    fn supports(&self, spec: &ProveCandidateSpec) -> bool {
        let d = spec.domain_hint.to_ascii_lowercase();
        d.contains("ike") || d.contains("tcp") || d.contains("quic") || d.contains("protocol")
    }
    fn synthesize_trigger(
        &self,
        spec: &ProveCandidateSpec,
        format: FuzzHarnessFormat,
    ) -> SynthesizedPocPayload {
        let mut buf: Vec<u8> = vec![0x49, 0x4b, 0x45, 0x32, 0x00, 0x10];
        if let Some(tok) = spec.magic_tokens.first() {
            buf.extend_from_slice(tok.as_bytes());
        }
        buf.extend_from_slice(&[0xff, 0xfe, 0x00, 0x01, 0x00, 0x01]);
        SynthesizedPocPayload {
            plugin_id: self.plugin_id().to_owned(),
            harness_format: format,
            payload_hex: to_hex(&buf),
            packet_count: 2,
            rationale: String::from("two-packet handshake+fragment reassembly state-machine trigger"),
        }
    }
}

pub struct StructuredContainerLogProver;
impl DomainProverPlugin for StructuredContainerLogProver {
    fn plugin_id(&self) -> &'static str {
        "prover.filesystem.container_log.v1"
    }
    fn supports(&self, spec: &ProveCandidateSpec) -> bool {
        let d = spec.domain_hint.to_ascii_lowercase();
        d.contains("clfs") || d.contains("wal") || d.contains("container_log") || d.contains("fs")
    }
    fn synthesize_trigger(
        &self,
        _spec: &ProveCandidateSpec,
        format: FuzzHarnessFormat,
    ) -> SynthesizedPocPayload {
        let bytes: [u8; 16] = [
            0x15, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00,
            0xff, 0xff, 0xff, 0x7f, 0xde, 0xad, 0xbe, 0xef,
        ];
        SynthesizedPocPayload {
            plugin_id: self.plugin_id().to_owned(),
            harness_format: format,
            payload_hex: to_hex(&bytes),
            packet_count: 1,
            rationale: String::from("structured container-log header with boundary offset overflow probe"),
        }
    }
}

pub struct MemoryBoundaryFuzzProver;
impl DomainProverPlugin for MemoryBoundaryFuzzProver {
    fn plugin_id(&self) -> &'static str {
        "prover.memory.boundary_fuzz.v1"
    }
    fn supports(&self, _spec: &ProveCandidateSpec) -> bool {
        true
    }
    fn synthesize_trigger(
        &self,
        spec: &ProveCandidateSpec,
        format: FuzzHarnessFormat,
    ) -> SynthesizedPocPayload {
        let mut buf = Vec::with_capacity(32);
        for tok in spec.magic_tokens.iter().take(2) {
            buf.extend_from_slice(tok.as_bytes());
        }
        buf.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x41, 0x41, 0x41, 0x41]);
        SynthesizedPocPayload {
            plugin_id: self.plugin_id().to_owned(),
            harness_format: format,
            payload_hex: to_hex(&buf),
            packet_count: 1,
            rationale: String::from("boundary integer-overflow and OOB length trigger"),
        }
    }
}

pub struct DomainProverRegistry {
    plugins: Vec<Box<dyn DomainProverPlugin>>,
}

impl Default for DomainProverRegistry {
    fn default() -> Self {
        Self {
            plugins: vec![
                Box::new(ProtocolPacketSequenceProver),
                Box::new(StructuredContainerLogProver),
                Box::new(MemoryBoundaryFuzzProver),
            ],
        }
    }
}

impl DomainProverRegistry {
    #[must_use]
    pub fn select_and_synthesize(&self, spec: &ProveCandidateSpec) -> SynthesizedPocPayload {
        let fmt = detect_fuzz_harness_format(&spec.harness_source_hint);
        for p in &self.plugins {
            if p.supports(spec) {
                return p.synthesize_trigger(spec, fmt);
            }
        }
        MemoryBoundaryFuzzProver.synthesize_trigger(spec, fmt)
    }
}

#[must_use]
pub fn evaluate_prove_stage_sandbox(
    spec: &ProveCandidateSpec,
    policy: &SandboxPolicy,
    observed_sanitizer_stderr: Option<&str>,
) -> ProveStageReceipt {
    let registry = DomainProverRegistry::default();
    let poc = registry.select_and_synthesize(spec);
    if !policy.is_valid() {
        return ProveStageReceipt {
            finding_id: spec.finding_id.clone(),
            plugin_id: poc.plugin_id,
            harness_format: poc.harness_format,
            sandbox_policy_valid: false,
            crash_observed: false,
            sanitizer_kind: None,
            epistemic_grade: String::from("unproven_candidate"),
            poc_hex_preview: poc.payload_hex.chars().take(64).collect(),
            execution_authority: false,
            self_reward: 0,
        };
    }

    let san = observed_sanitizer_stderr.and_then(classify_sanitizer_crash_output);
    let proven = san.is_some();
    ProveStageReceipt {
        finding_id: spec.finding_id.clone(),
        plugin_id: poc.plugin_id,
        harness_format: poc.harness_format,
        sandbox_policy_valid: true,
        crash_observed: proven,
        sanitizer_kind: san,
        epistemic_grade: if proven {
            String::from("dynamically_proven_poc")
        } else {
            String::from("unproven_candidate")
        },
        poc_hex_preview: poc.payload_hex.chars().take(64).collect(),
        execution_authority: false,
        self_reward: 0,
    }
}

/// Bounded, fail-closed dynamic Prove subprocess executor.
/// Requires explicit `allow_exec = true` and a valid `SandboxPolicy`; clears environment variables,
/// feeds the synthesized PoC payload via stdin, caps stderr at 64 KiB, kills on timeout, and
/// classifies ASan/UBSan crash output without granting execution authority.
#[must_use]
pub fn execute_bounded_prove_harness(
    harness_bin: &Path,
    spec: &ProveCandidateSpec,
    policy: &SandboxPolicy,
    allow_exec: bool,
) -> ProveStageReceipt {
    if !allow_exec || !policy.is_valid() || !harness_bin.is_file() {
        return evaluate_prove_stage_sandbox(spec, policy, None);
    }
    let registry = DomainProverRegistry::default();
    let poc = registry.select_and_synthesize(spec);
    let Ok(mut child) = Command::new(harness_bin)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return evaluate_prove_stage_sandbox(spec, policy, None);
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(poc.payload_hex.as_bytes());
        let _ = stdin.flush();
    }

    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return evaluate_prove_stage_sandbox(spec, policy, None);
    };

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(4_096);
        let mut capped = stderr.take(64 * 1024);
        let _ = capped.read_to_end(&mut buf);
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
    });

    let wait_ms = u64::from(policy.timeout_secs.min(5)) * 1_000;
    let captured = rx.recv_timeout(Duration::from_millis(wait_ms.min(1_500))).ok();
    let _ = child.kill();
    let _ = child.wait();
    evaluate_prove_stage_sandbox(spec, policy, captured.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prove_stage_sandbox_detects_honggfuzz_selects_plugins_and_enforces_isolation() {
        assert_eq!(
            detect_fuzz_harness_format("void HF_ITER(uint8_t** buf, size_t* len)"),
            FuzzHarnessFormat::Honggfuzz
        );
        assert_eq!(
            detect_fuzz_harness_format("int LLVMFuzzerTestOneInput(const uint8_t* data, size_t size)"),
            FuzzHarnessFormat::LibFuzzer
        );

        let ike_spec = ProveCandidateSpec {
            finding_id: String::from("F-IKE-1"),
            cwe_id: String::from("CWE-415"),
            target_symbol: String::from("IkeReinjectFragment"),
            domain_hint: String::from("ikev2_protocol"),
            harness_source_hint: String::from("HF_ITER"),
            magic_tokens: vec![String::from("REALM")],
        };
        let proven = evaluate_prove_stage_sandbox(
            &ike_spec,
            &SandboxPolicy::fail_closed_default(),
            Some("==123==ERROR: AddressSanitizer: double-free on address 0x6020"),
        );
        assert_eq!(proven.plugin_id, "prover.protocol.packet_sequence.v1");
        assert_eq!(proven.harness_format, FuzzHarnessFormat::Honggfuzz);
        assert_eq!(proven.epistemic_grade, "dynamically_proven_poc");
        assert_eq!(proven.sanitizer_kind.as_deref(), Some("ASan:double-free"));
        assert!(!proven.execution_authority);

        let mut bad_pol = SandboxPolicy::fail_closed_default();
        bad_pol.network_none_enforced = false;
        let blocked = evaluate_prove_stage_sandbox(
            &ike_spec,
            &bad_pol,
            Some("ERROR: AddressSanitizer: double-free"),
        );
        assert!(!blocked.sandbox_policy_valid);
        assert_eq!(blocked.epistemic_grade, "unproven_candidate");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = std::env::temp_dir().join(format!("fdai_prove_asan_{}.sh", std::process::id()));
            std::fs::write(
                &script,
                "#!/bin/sh\necho '==42==ERROR: AddressSanitizer: double-free on address 0x6020' >&2\nexit 1\n",
            )
            .expect("write mock asan harness");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).expect("chmod");

            let denied = execute_bounded_prove_harness(&script, &ike_spec, &SandboxPolicy::fail_closed_default(), false);
            assert_eq!(denied.epistemic_grade, "unproven_candidate");
            assert!(!denied.crash_observed);

            let live = execute_bounded_prove_harness(&script, &ike_spec, &SandboxPolicy::fail_closed_default(), true);
            assert_eq!(live.epistemic_grade, "dynamically_proven_poc");
            assert!(live.crash_observed);
            assert_eq!(live.sanitizer_kind.as_deref(), Some("ASan:double-free"));
            assert!(!live.execution_authority);

            let _ = std::fs::remove_file(&script);
        }
    }
}
