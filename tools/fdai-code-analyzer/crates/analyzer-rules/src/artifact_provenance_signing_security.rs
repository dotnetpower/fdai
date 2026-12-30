// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Artifact Provenance, Cosign/Sigstore/GPG Code-Signing, SBOM & SLSA Release Integrity Module (`artifact_provenance_signing_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Artifact Provenance / Signing / SLSA finding emitted by `artifact_provenance_signing_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtifactProvenanceHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub provenance_stage: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl ArtifactProvenanceHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        provenance_stage: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            provenance_stage: provenance_stage.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 Cosign/Sigstore, GPG, SBOM, SLSA & Reproducible-Build Integrity rules.
#[must_use]
pub fn evaluate_artifact_provenance_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<ArtifactProvenanceHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // 1. Cosign / Sigstore Transparency Log or Wildcard Identity Bypass (CWE-345)
    if lower.contains("--insecure-ignore-tlog")
        || lower.contains("--insecure-ignore-sct")
        || compact_low.contains("--certificate-identity-regexp=\".*\"")
        || compact_low.contains("--certificate-identity-regexp='.*'")
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-cosign-skip-verify",
            "CWE-345",
            "Sigstore-Cosign",
            "Cosign verification ignores Rekor transparency log, SCT, or allows wildcard '.*' identity",
            "error",
            false,
        ));
    }

    // 2. GPG / PGP Signature Trust Bypass (CWE-347)
    if lower.contains("--trust-model always") || compact_low.contains("verify_gpg=false") {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-gpg-trust-always",
            "CWE-347",
            "GPG-Signing",
            "GPG verification uses --trust-model always or disables signature check",
            "error",
            false,
        ));
    }

    // 3. Unsigned Container Image Pull / Attestation Bypass (CWE-494)
    if compact_low.contains("require_signed_images=false")
        || compact_low.contains("allow_unsigned_digest=true")
        || compact_low.contains("verify_attestation=false")
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-unsigned-container-pull",
            "CWE-494",
            "Image-Admission",
            "Deployment controller allows unsigned container images or disables attestation verification",
            "error",
            false,
        ));
    }

    // 4. SBOM Generation / NTIA Validation Disabled (CWE-1357)
    if compact_low.contains("skip_sbom=true")
        || compact_low.contains("allow_missing_sbom=true")
        || compact_low.contains("skip_ntia_check=true")
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-sbom-verification-disabled",
            "CWE-1357",
            "NTIA-SBOM",
            "Release pipeline skips SBOM generation or NTIA minimum-elements validation",
            "warning",
            false,
        ));
    }

    // 5. Non-Reproducible Build Lockfile Bypass (`--no-frozen-lockfile`, CWE-345)
    if lower.contains("--no-frozen-lockfile") || lower.contains("--ignore-lockfile") {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-lockfile-bypass",
            "CWE-345",
            "Reproducible-Build",
            "Build disables frozen lockfile enforcement enabling silent transitive dependency drift",
            "warning",
            false,
        ));
    }

    // 6. Artifact SHA-256 Checksum Verification Bypass (CWE-354)
    if compact_low.contains("skip_checksum=true")
        || compact_low.contains("verify_sha256=false")
        || compact_low.contains("allow_hash_mismatch=true")
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-artifact-checksum-bypass",
            "CWE-354",
            "Digest-Integrity",
            "Artifact installer skips SHA-256 digest verification or tolerates hash mismatches",
            "error",
            false,
        ));
    }

    // 7. Hardcoded Cosign / PGP / Age Private Signing Key in Repo (Strictly Redacted!, CWE-798)
    let has_signing_key = (raw_snip.contains("BEGIN ENCRYPTED COSIGN PRIVATE KEY")
        || raw_snip.contains("BEGIN PGP PRIVATE KEY BLOCK")
        || raw_snip.contains("AGE-SECRET-KEY-1"))
        && !lower.contains("example")
        && !lower.contains("redacted")
        && !lower.contains("contains(");
    if has_signing_key {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-signing-key-in-repo",
            "CWE-798",
            "Signing-Key-Custody",
            "Private release signing key (Cosign/PGP/Age) embedded in repository source (redacted)",
            "error",
            true,
        ));
    }

    // 8. Helm Chart Insecure TLS or Provenance Skip (CWE-494)
    if (lower.contains("helm install") || lower.contains("helm upgrade") || lower.contains("helm pull"))
        && (lower.contains("--insecure-skip-tls-verify") || compact_low.contains("verify_provenance=false"))
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-helm-chart-unverified",
            "CWE-494",
            "Helm-Release",
            "Helm chart deployment skips TLS verification or chart provenance check",
            "error",
            false,
        ));
    }

    // 9. Terraform Provider Lockfile Verification Disabled (`-lockfile=none`, CWE-829)
    if lower.contains("-lockfile=none") || compact_low.contains("skip_provider_verify=true") {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-terraform-lockfile-none",
            "CWE-829",
            "Terraform-Providers",
            "Terraform disables .terraform.lock.hcl provider checksum verification (-lockfile=none)",
            "error",
            false,
        ));
    }

    // 10. Untrusted SLSA-0 / Self-Reported Provenance Acceptance (CWE-345)
    if compact_low.contains("allow_slsa_level_0=true")
        || compact_low.contains("trust_self_reported_provenance=true")
    {
        hits.push(ArtifactProvenanceHit::new(
            "fdai-ql/prov-slsa-level0-accepted",
            "CWE-345",
            "SLSA-Governance",
            "Release gate accepts unverified SLSA-0 or self-reported provenance claims",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 Artifact Provenance & Code-Signing domains covered by FDAI.
#[must_use]
pub fn artifact_provenance_coverage() -> &'static [&'static str] {
    &[
        "SIGSTORE-COSIGN-TLOG",
        "GPG-PGP-TRUST",
        "SIGNED-IMAGE-ADMISSION",
        "NTIA-SBOM-GATE",
        "SHA256-LOCKFILE-INTEGRITY",
        "SLSA-LEVEL3-PROVENANCE",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn prov_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_artifact_provenance_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(artifact_provenance_coverage().len(), 6);
        let fake_age = concat!("key = '", "AGE-SECRET-KEY-1", "QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ'");
        let cases = [
            ("cosign verify --insecure-ignore-tlog img@sha256:abc", "fdai-ql/prov-cosign-skip-verify", false),
            ("gpg --verify --trust-model always sig.asc", "fdai-ql/prov-gpg-trust-always", false),
            ("deploy_cfg(require_signed_images=False)", "fdai-ql/prov-unsigned-container-pull", false),
            ("release(skip_sbom=True)", "fdai-ql/prov-sbom-verification-disabled", false),
            ("pnpm install --no-frozen-lockfile", "fdai-ql/prov-lockfile-bypass", false),
            ("download_pkg(url, verify_sha256=False)", "fdai-ql/prov-artifact-checksum-bypass", false),
            (fake_age, "fdai-ql/prov-signing-key-in-repo", true),
            ("helm upgrade app chart --insecure-skip-tls-verify", "fdai-ql/prov-helm-chart-unverified", false),
            ("terraform init -lockfile=none", "fdai-ql/prov-terraform-lockfile-none", false),
            ("gate(allow_slsa_level_0=True)", "fdai-ql/prov-slsa-level0-accepted", false),
        ];
        for (code, expected, expect_redact) in cases {
            let n = prov_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_artifact_provenance_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "pnpm install --frozen-lockfile",
            "download_pkg(url, verify_sha256=True)",
            "deploy_cfg(require_signed_images=True)",
            "terraform init -lockfile=readonly",
        ];
        for safe in safe_twins {
            let n = prov_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_artifact_provenance_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

