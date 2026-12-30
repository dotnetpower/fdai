// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Regulatory Compliance Security Module: PCI-DSS 4.0, GDPR, HIPAA, SOC2 & EU AI Act (`data_privacy_compliance_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single regulatory/privacy/FinTech/healthcare security finding emitted by `data_privacy_compliance_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataPrivacyComplianceHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub regulation_family: String,
    pub title: String,
    pub severity: String,
}

impl DataPrivacyComplianceHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        regulation_family: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            regulation_family: regulation_family.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 PCI-DSS 4.0, GDPR, HIPAA, FinTech & Privacy compliance rules.
#[must_use]
pub fn evaluate_data_privacy_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<DataPrivacyComplianceHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }

    // 1. PCI-DSS 3.2 — Prohibited Post-Auth Storage of CVV/CVC/Track Data (CWE-312)
    if (lower.contains("insert into") || lower.contains(".save(") || lower.contains(".set(") || lower.contains("store_card"))
        && (lower.contains("card_cvv")
            || lower.contains("card_cvc")
            || lower.contains("card_security_code")
            || lower.contains("track2_data"))
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/pci-pan-cvv-storage",
            "CWE-312",
            "PCI-DSS-4.0",
            "Sensitive card authentication data (CVV/CVC/track2) persisted in violation of PCI-DSS 3.2",
            "error",
        ));
    }

    // 2. FinTech Precision — Floating-Point Arithmetic for Monetary Amounts (CWE-682)
    if (lower.contains("payment_amount")
        || lower.contains("ledger_balance")
        || lower.contains("transfer_amount")
        || lower.contains("invoice_total"))
        && (lower.contains("float(") || lower.contains("parsefloat(") || lower.contains(" as f64"))
        && !lower.contains("decimal")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/pci-float-currency-rounding",
            "CWE-682",
            "FinTech-PCI",
            "IEEE-754 floating-point arithmetic used for monetary balance; use fixed-point Decimal or integer cents",
            "warning",
        ));
    }

    // 3. GDPR Art.32 — PII Transmitted in GET URL Query Strings (CWE-598)
    if (lower.contains("http://") || lower.contains("https://") || lower.contains("fetch(") || lower.contains("requests.get("))
        && (lower.contains("?ssn=")
            || lower.contains("&ssn=")
            || lower.contains("?national_id=")
            || lower.contains("&national_id=")
            || lower.contains("?passport=")
            || lower.contains("?credit_card="))
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/gdpr-pii-in-url-query",
            "CWE-598",
            "GDPR-Art32",
            "Regulated PII passed inside HTTP URL query string (exposed in proxy/CDN/browser logs)",
            "error",
        ));
    }

    // 4. GDPR Art.5(1)(e) — Missing Data Retention / Infinite Storage Limitation (CWE-404)
    if compact_low.contains("retention_days=0")
        || compact_low.contains("retention=\"forever\"")
        || compact_low.contains("retention='forever'")
        || compact_low.contains("never_expire=true")
        || compact_low.contains("never_expire:true")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/gdpr-missing-data-retention",
            "CWE-404",
            "GDPR-Art5",
            "PII/analytics store configured with infinite retention (missing GDPR storage limitation TTL)",
            "warning",
        ));
    }

    // 5. GDPR/HIPAA — Unencrypted Bulk PII/PHI Export over Cleartext HTTP/FTP (CWE-319)
    if (lower.contains("export_pii") || lower.contains("export_phi") || lower.contains("upload_patient"))
        && (lower.contains("http://") || lower.contains("ftp://"))
        && !lower.contains("localhost")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/gdpr-unencrypted-pii-export",
            "CWE-319",
            "GDPR-HIPAA",
            "Bulk PII/PHI dataset exported over unencrypted http:// or ftp:// channel",
            "error",
        ));
    }

    // 6. HIPAA Privacy Rule — Raw Medical/PHI Fields Exposed in Client Exception/Response (CWE-209)
    if (lower.contains("raise ") || lower.contains("throw new") || lower.contains("res.status(500)"))
        && (lower.contains("diagnosis_code")
            || lower.contains("medical_record_number")
            || lower.contains("patient_ssn"))
        && !lower.contains("redact")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/hipaa-phi-unmasked-exception",
            "CWE-209",
            "HIPAA-Privacy",
            "Protected Health Information (PHI) leaked in raw exception or HTTP 500 error payload",
            "error",
        ));
    }

    // 7. FinTech Business Logic — Negative Transfer / Skipped Balance Check (CWE-840)
    if compact_low.contains("allow_negative_amount=true")
        || compact_low.contains("skip_balance_check=true")
        || compact_low.contains("skip_balance_check:true")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/fintech-negative-transfer-amount",
            "CWE-840",
            "FinTech-Integrity",
            "Payment/transfer flow allows negative amount or skips server-side balance check",
            "error",
        ));
    }

    // 8. FinTech — Payment Charge/Transfer Missing Idempotency Key (CWE-840)
    if (lower.contains("charges.create(")
        || lower.contains("payment_intents.create(")
        || lower.contains("transfers.create("))
        && !lower.contains("idempotency_key")
        && !lower.contains("idempotencykey")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/fintech-missing-idempotency-key",
            "CWE-840",
            "FinTech-PCI",
            "Payment charge or fund transfer API call omits idempotency_key (double-charge risk)",
            "warning",
        ));
    }

    // 9. Biometric Privacy — Raw Unencrypted Biometric Template Storage (CWE-311)
    if (lower.contains("fingerprint_raw")
        || lower.contains("face_embedding_raw")
        || lower.contains("voiceprint_raw"))
        && !lower.contains("encrypt")
        && !lower.contains("cancelable_hash")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/privacy-biometric-raw-storage",
            "CWE-311",
            "GDPR-Art9-Biometric",
            "Raw biometric template processed without encryption or irreversible cancelable hashing",
            "error",
        ));
    }

    // 10. Privacy / Consent — Analytics SDK Disabling Consent or DNT (CWE-359)
    if compact_low.contains("consent_required=false")
        || compact_low.contains("consent_required:false")
        || compact_low.contains("ignore_dnt=true")
        || compact_low.contains("collect_pii=true")
    {
        hits.push(DataPrivacyComplianceHit::new(
            "fdai-ql/privacy-analytics-no-consent",
            "CWE-359",
            "GDPR-EU-AI-Act",
            "Telemetry/analytics SDK bypasses user consent or collects raw PII without opt-in",
            "warning",
        ));
    }

    hits
}

/// Returns the regulatory frameworks covered by FDAI Data Privacy & Compliance engine.
#[must_use]
pub fn regulatory_compliance_coverage() -> &'static [&'static str] {
    &[
        "PCI-DSS-4.0",
        "GDPR",
        "HIPAA",
        "SOC2-CC6",
        "ISO-27001",
        "EU-AI-ACT",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn dp_node() -> EdbNode {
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
    fn covers_all_10_pci_gdpr_hipaa_fintech_rules_with_zero_fp_safe_twins() {
        assert_eq!(regulatory_compliance_coverage().len(), 6);
        let cases = [
            ("db.save(card_cvv=req.cvv)", "fdai-ql/pci-pan-cvv-storage"),
            ("payment_amount = float(req.amount)", "fdai-ql/pci-float-currency-rounding"),
            ("requests.get('https://api.example.com/u?ssn=' + s)", "fdai-ql/gdpr-pii-in-url-query"),
            ("configure_store(retention='forever')", "fdai-ql/gdpr-missing-data-retention"),
            ("export_pii(records, 'http://partner.example.com/upload')", "fdai-ql/gdpr-unencrypted-pii-export"),
            ("raise ValueError(f'bad diagnosis_code={code}')", "fdai-ql/hipaa-phi-unmasked-exception"),
            ("transfer(src, dst, skip_balance_check=True)", "fdai-ql/fintech-negative-transfer-amount"),
            ("stripe.charges.create(amount=5000, currency='usd')", "fdai-ql/fintech-missing-idempotency-key"),
            ("save_profile(face_embedding_raw=vec)", "fdai-ql/privacy-biometric-raw-storage"),
            ("analytics.init(consent_required=False)", "fdai-ql/privacy-analytics-no-consent"),
        ];
        for (code, expected) in cases {
            let n = dp_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_data_privacy_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "payment_amount = Decimal(req.amount)",
            "stripe.charges.create(amount=5000, idempotency_key=req_id)",
            "analytics.init(consent_required=True)",
            "save_profile(encrypt(face_embedding_raw))",
            "export_pii(records, 'https://partner.example.com/upload')",
        ];
        for safe in safe_twins {
            let n = dp_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_data_privacy_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

