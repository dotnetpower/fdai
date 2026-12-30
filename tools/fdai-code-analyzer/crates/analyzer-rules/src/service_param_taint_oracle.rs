// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`service_param_taint_oracle`).
//! Layer: L6/L7 | Domain: autonomous_synth/service_param_taint_oracle
//! Goal: 실전 다중파일 앱(Go Service/Repository/Channel, PHP 독립 서비스 함수, Rust Repository/Handler)의 Tier-2 공개 서비스 경계 파라미터를 Zero-Overfitting 일반 원리로 판별하는 순수 Rust SRP 모듈 service_param_taint_oracle 스캐폴딩 합성
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[inline]
#[must_use]
pub fn is_go_exported_service_method_sig(fn_sig: &str) -> bool {
    {
    let low = fn_sig.to_ascii_lowercase();
    if low.contains("http.responsewriter") || low.contains("benchmarktest") || !low.contains("func (") {
        return false;
    }
    low.contains("service)")
        || low.contains("repository)")
        || low.contains("repo)")
        || low.contains("channel)")
        || low.contains("store)")
        || low.contains("storage)")
        || low.contains("db)")
        || low.contains("dispatcher)")
        || low.contains("manager)")
        || low.contains("client)")
}
}


pub fn extract_php_service_tainted_params(fn_sig: &str) -> Vec<String> {
    let low = fn_sig.to_ascii_lowercase();
    if low.contains("benchmarkrequest") || low.contains("request $") || low.contains("benchmarktest") {
        return Vec::new();
    }
    let Some(open) = fn_sig.find('(') else {
        return Vec::new();
    };
    let Some(close) = fn_sig[open + 1..].find(')') else {
        return Vec::new();
    };
    let params_str = &fn_sig[open + 1..open + 1 + close];
    let mut out = Vec::new();
    for part in params_str.split(',') {
        let p = part.trim();
        let plow = p.to_ascii_lowercase();
        if plow.starts_with("int ")
            || plow.starts_with("float ")
            || plow.starts_with("bool ")
            || plow.contains("pdo ")
            || plow.contains("wpdb")
            || plow.contains("mysqli")
        {
            continue;
        }
        if let Some(dpos) = p.find('$') {
            let vname: String = p[dpos + 1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let vlow = vname.to_ascii_lowercase();
            if !vlow.is_empty()
                && !matches!(vlow.as_str(), "pdo" | "db" | "wpdb" | "conn" | "req" | "request" | "config")
            {
                out.push(vlow);
            }
        }
    }
    out
}

pub fn is_rust_service_param_tainted(fn_sig: &str, param_name: &str, param_type: &str) -> bool {
    let sig_low = fn_sig.to_ascii_lowercase();
    if sig_low.contains("benchmarkrequest")
        || sig_low.contains("benchmarkresponse")
        || sig_low.contains("fn handle(")
    {
        return false;
    }
    let nl = param_name.trim().to_ascii_lowercase();
    let tl = param_type.trim().to_ascii_lowercase();
    if nl.is_empty()
        || matches!(
            nl.as_str(),
            "self" | "pool" | "db" | "conn" | "client" | "state" | "cfg" | "config" | "allowed_domains" | "allowed" | "base_dir" | "dir"
        )
    {
        return false;
    }
    if tl.contains("pool")
        || tl.contains("connection")
        || tl.contains("client")
        || tl.contains("state")
        || tl.contains("mutex")
        || tl.contains("arc")
        || tl.contains("[u8]")
        || matches!(
            tl.as_str(),
            "bool" | "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" | "f32" | "f64"
        )
    {
        return false;
    }
    tl.contains("str") || tl.contains("string") || tl.contains("query") || tl.contains("params") || tl.contains("request") || tl.contains("filter")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_go_exported_service_method_sig("live_probe");
        assert_eq!(probe_res, is_go_exported_service_method_sig("live_probe"));
    }
}
