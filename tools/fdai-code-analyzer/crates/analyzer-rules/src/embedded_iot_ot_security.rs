// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Embedded, IoT, OT/ICS, MISRA-C/CERT-C & Safety-Critical Systems Security Module (`embedded_iot_ot_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, Language, NodeKind};

/// A single Embedded / IoT / OT / ICS / Safety-Critical finding emitted by `embedded_iot_ot_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmbeddedIotOtHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub safety_standard: String,
    pub title: String,
    pub severity: String,
}

impl EmbeddedIotOtHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        safety_standard: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            safety_standard: safety_standard.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 IEC-62443 / MISRA-C / CERT-C / OWASP IoT security rules.
#[must_use]
pub fn evaluate_embedded_iot_ot_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<EmbeddedIotOtHit> {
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
    ) {
        return hits;
    }

    // 1. MQTT Cleartext Broker or Disabled TLS Verification (CWE-319)
    if (lower.contains("mqtt://")
        && !lower.contains("mqtts://")
        && !lower.contains("localhost")
        && !lower.contains("127.0.0.1"))
        || compact_low.contains("tls_insecure_set(true)")
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/iot-mqtt-cleartext-no-tls",
            "CWE-319",
            "OWASP-IoT-IEC62443",
            "MQTT telemetry/control channel uses cleartext mqtt:// or tls_insecure_set(True); use mqtts://",
            "error",
        ));
    }

    // 2. OT/ICS OPC-UA SecurityPolicy.None or Unauthenticated Modbus Write (CWE-306)
    if lower.contains("securitypolicy.none")
        || lower.contains("messagesecuritymode.none")
        || compact_low.contains("security_policy=\"none\"")
        || (lower.contains("modbus") && (lower.contains("write_coil(") || lower.contains("write_register(")) && !lower.contains("auth"))
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/ot-modbus-opcua-no-security",
            "CWE-306",
            "IEC-62443-4-2",
            "Industrial OPC-UA/Modbus control interface uses SecurityPolicy.None or unauthenticated write",
            "error",
        ));
    }

    // 3. Unsigned or Cleartext HTTP OTA Firmware Update (CWE-494)
    if (lower.contains("ota_update(") || lower.contains("flash_firmware(") || lower.contains("apply_firmware("))
        && (compact_low.contains("verify_signature=false")
            || compact_low.contains("verify_signature:false")
            || (lower.contains("http://") && !lower.contains("localhost")))
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/iot-firmware-ota-unsigned",
            "CWE-494",
            "OWASP-IoT-I4",
            "OTA firmware update disables cryptographic signature check or downloads over cleartext http://",
            "error",
        ));
    }

    // 4. MISRA-C / CERT-C Banned Unbounded C String APIs (gets/strcpy/strcat/sprintf/vsprintf, CWE-120)
    if node.language == Language::CCpp
        && (lower.contains("gets(")
            || lower.contains("strcpy(")
            || lower.contains("strcat(")
            || lower.contains("sprintf(")
            || lower.contains("vsprintf("))
        && !lower.contains("fgets(")
        && !lower.contains("snprintf(")
        && !lower.contains("vsnprintf(")
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-banned-c-string-api",
            "CWE-120",
            "MISRA-C-CERT-C",
            "Banned unbounded C string buffer function (gets/strcpy/strcat/sprintf); use snprintf/strlcpy",
            "error",
        ));
    }

    // 5. Unbounded Stack `alloca()` Allocation (Stack Clash / Crash, CWE-770)
    if node.language == Language::CCpp && lower.contains("alloca(") {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-stack-alloca-unbounded",
            "CWE-770",
            "CERT-C-MEM",
            "Dynamic stack allocation via alloca() risks unrecoverable stack overflow/clash",
            "warning",
        ));
    }

    // 6. Production Firmware JTAG / UART Root Shell / Telnetd Debug Backdoor (CWE-489)
    if compact_low.contains("enable_jtag_debug=1")
        || compact_low.contains("uart_root_shell=1")
        || compact_low.contains("enable_telnetd=true")
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-debug-jtag-uart-backdoor",
            "CWE-489",
            "OWASP-IoT-I2",
            "Embedded firmware leaves JTAG debug, UART root shell, or telnetd enabled in build",
            "error",
        ));
    }

    // 7. Rust FFI Unchecked Raw Pointer (`CStr::from_ptr` / `from_raw_parts` without null check, CWE-125)
    if node.language == Language::Rust
        && (lower.contains("cstr::from_ptr(") || lower.contains("slice::from_raw_parts("))
        && !lower.contains("is_null")
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-rust-ffi-unverified-ptr",
            "CWE-125",
            "Rust-FFI-Safety",
            "Rust FFI raw pointer dereference (CStr::from_ptr / from_raw_parts) omits explicit null check",
            "warning",
        ));
    }

    // 8. Bluetooth LE Just-Works Pairing Without MITM Protection (CWE-287)
    if compact_low.contains("ble_gap_io_caps_none")
        || compact_low.contains("mitm_protection=false")
        || compact_low.contains("allow_unencrypted_gatt=true")
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/iot-ble-just-works-no-mitm",
            "CWE-287",
            "OWASP-IoT-BLE",
            "Bluetooth LE disables MITM pairing protection or allows unencrypted GATT writes",
            "warning",
        ));
    }

    // 9. Non-Cryptographic CRC32/Adler32 Used for Authenticity/Signature Check (CWE-345)
    if (lower.contains("verify_firmware") || lower.contains("verify_cmd") || lower.contains("auth_check"))
        && (lower.contains("crc32(") || lower.contains("adler32("))
    {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-weak-crc-as-auth",
            "CWE-345",
            "IEC-62443-Crypto",
            "Non-cryptographic CRC32/Adler32 checksum used as authenticity check; use Ed25519 or HMAC-SHA256",
            "error",
        ));
    }

    // 10. Safety-Critical Hardware Watchdog Disabled (CWE-755)
    if lower.contains("disable_watchdog(") || compact_low.contains("wdt_disable=1") {
        hits.push(EmbeddedIotOtHit::new(
            "fdai-ql/embedded-watchdog-disabled",
            "CWE-755",
            "IEC-61508-Safety",
            "Safety-critical controller explicitly disables hardware watchdog timer (WDT)",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Embedded / IoT / OT / ICS safety & security domains covered by FDAI.
#[must_use]
pub fn embedded_ot_coverage() -> &'static [&'static str] {
    &[
        "IEC-62443-OT-ICS",
        "MISRA-C-CERT-C",
        "OWASP-IOT-TOP10",
        "OTA-FIRMWARE-SIGNING",
        "RUST-FFI-MEMORY",
        "BLE-MQTT-PROTOCOLS",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{SourceSpan, SymId};

    fn emb_node(lang: Language) -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: lang,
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
    fn covers_all_10_embedded_iot_ot_rules_with_zero_fp_safe_twins() {
        assert_eq!(embedded_ot_coverage().len(), 6);
        let cases = [
            (Language::Python, "mqtt.connect('mqtt://broker.plant.local:1883')", "fdai-ql/iot-mqtt-cleartext-no-tls"),
            (Language::Python, "opcua.set_security(SecurityPolicy.None)", "fdai-ql/ot-modbus-opcua-no-security"),
            (Language::Python, "ota_update(url, verify_signature=False)", "fdai-ql/iot-firmware-ota-unsigned"),
            (Language::CCpp, "strcpy(dst, user_buf);", "fdai-ql/embedded-banned-c-string-api"),
            (Language::CCpp, "void *p = alloca(len);", "fdai-ql/embedded-stack-alloca-unbounded"),
            (Language::CCpp, "ENABLE_JTAG_DEBUG = 1;", "fdai-ql/embedded-debug-jtag-uart-backdoor"),
            (Language::Rust, "let s = CStr::from_ptr(raw_p);", "fdai-ql/embedded-rust-ffi-unverified-ptr"),
            (Language::CCpp, "cfg.mitm_protection = false;", "fdai-ql/iot-ble-just-works-no-mitm"),
            (Language::Python, "verify_firmware(crc32(img))", "fdai-ql/embedded-weak-crc-as-auth"),
            (Language::CCpp, "disable_watchdog();", "fdai-ql/embedded-watchdog-disabled"),
        ];
        for (lang, code, expected) in cases {
            let n = emb_node(lang);
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_embedded_iot_ot_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            (Language::Python, "mqtt.connect('mqtts://broker.plant.local:8883')"),
            (Language::Python, "ota_update('https://fw.example/v2.bin', verify_signature=True)"),
            (Language::CCpp, "snprintf(dst, sizeof(dst), \"%s\", user_buf);"),
            (Language::Rust, "if !raw_p.is_null() { let _ = CStr::from_ptr(raw_p); }"),
        ];
        for (lang, safe) in safe_twins {
            let n = emb_node(lang);
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_embedded_iot_ot_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

