// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Browser, WebAssembly (WASM), Extension & OWASP Client-Side Security Module (`browser_wasm_client_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Browser / WASM / Extension / Client-Side security finding emitted by `browser_wasm_client_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserWasmClientHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub client_domain: String,
    pub title: String,
    pub severity: String,
}

impl BrowserWasmClientHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        client_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            client_domain: client_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 OWASP Client-Side / Browser / WASM / Extension security rules.
#[must_use]
pub fn evaluate_browser_wasm_client_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<BrowserWasmClientHit> {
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

    // 1. Weak Content-Security-Policy (`unsafe-inline` / `unsafe-eval` / `script-src *`, CWE-693)
    if (lower.contains("content-security-policy") || lower.contains("script-src"))
        && (lower.contains("'unsafe-inline'")
            || lower.contains("'unsafe-eval'")
            || lower.contains("script-src *"))
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-csp-unsafe-directive",
            "CWE-693",
            "Browser-CSP",
            "Content-Security-Policy enables 'unsafe-inline', 'unsafe-eval', or wildcard script-src *",
            "warning",
        ));
    }

    // 2. Iframe Sandbox Escape (`allow-scripts` + `allow-same-origin`, CWE-1021)
    if lower.contains("allow-scripts") && lower.contains("allow-same-origin") {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-iframe-sandbox-escape",
            "CWE-1021",
            "Browser-Sandbox",
            "Iframe sandbox combines allow-scripts with allow-same-origin enabling full sandbox escape",
            "error",
        ));
    }

    // 3. Reverse Tabnabbing (`window.open(..., '_blank')` without `noopener`, CWE-1022)
    if lower.contains("window.open(")
        && lower.contains("_blank")
        && !lower.contains("noopener")
        && !lower.contains("noreferrer")
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-tabnabbing-window-open",
            "CWE-1022",
            "Browser-Navigation",
            "window.open(..., '_blank') omits noopener/noreferrer enabling reverse tabnabbing",
            "warning",
        ));
    }

    // 4. Browser Extension Overprivileged `<all_urls>` + Wildcard `externally_connectable` (CWE-250)
    if (lower.contains("<all_urls>") || lower.contains("*://*/*"))
        && (lower.contains("externally_connectable") || lower.contains("host_permissions"))
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-extension-all-urls-manifest",
            "CWE-250",
            "Browser-Extension",
            "Browser extension requests unrestricted <all_urls> / *://*/* host permissions",
            "warning",
        ));
    }

    // 5. Service Worker / Web Worker Script Injection (CWE-94)
    if (lower.contains("serviceworker.register(") || lower.contains("importscripts("))
        && (lower.contains("location.search") || lower.contains("req.") || lower.contains("params"))
        && !lower.contains("allowlist")
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-service-worker-injection",
            "CWE-94",
            "Browser-Worker",
            "ServiceWorker registration or importScripts() uses untrusted URL/query parameter",
            "error",
        ));
    }

    // 6. WebAssembly / WASI Unrestricted Host Sandbox (`wasi_inherit_all` / `preopen_root`, CWE-787)
    if compact_low.contains("wasi_inherit_all=true")
        || compact_low.contains("wasi_inherit_all:true")
        || compact_low.contains("preopen_root=true")
        || compact_low.contains("preopen_dir(\"/\"")
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-wasm-wasi-sandbox-escape",
            "CWE-787",
            "WASM-WASI",
            "WebAssembly WASI runtime preopens host root '/' or inherits all host env/stdio capabilities",
            "error",
        ));
    }

    // 7. JavaScript Prototype Pollution via Deep Merge or Direct `__proto__` Mutation (CWE-1321)
    let is_deep_merge_pollution = (lower.contains("_.merge(")
        || lower.contains("deepmerge(")
        || lower.contains("extend(true,"))
        && (lower.contains("req.body") || lower.contains("json.parse(") || lower.contains("userinput"))
        && !lower.contains("__proto__");
    let is_direct_proto_mutation = (compact_low.contains("[\"__proto__\"]")
        || compact_low.contains("['__proto__']")
        || compact_low.contains(".__proto__."))
        && compact_low.contains('=')
        && !compact_low.contains("===")
        && !compact_low.contains("!==")
        && !compact_low.contains("==")
        && !compact_low.contains("!=");
    if is_deep_merge_pollution || is_direct_proto_mutation {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-prototype-pollution-merge",
            "CWE-1321",
            "JS-Prototype",
            "Recursive deep merge on untrusted JSON/req.body or direct __proto__ mutation without guard",
            "error",
        ));
    }

    // 8. JWT / Refresh Token Stored in XSS-Accessible `localStorage` (CWE-922)
    if lower.contains("localstorage.setitem(")
        && (lower.contains("access_token")
            || lower.contains("refresh_token")
            || lower.contains("jwt")
            || lower.contains("id_token"))
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-localstorage-jwt-token",
            "CWE-922",
            "Browser-Storage",
            "Authentication JWT/refresh token persisted in XSS-readable localStorage; use HttpOnly cookie",
            "warning",
        ));
    }

    // 9. External CDN Script Loaded Without Subresource Integrity (SRI, CWE-829)
    if (lower.contains("<script") && lower.contains("https://cdn."))
        && !lower.contains("integrity=")
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-sri-missing-cdn-script",
            "CWE-829",
            "Browser-SupplyChain",
            "External CDN <script> omits integrity='sha384-...' Subresource Integrity (SRI) hash",
            "warning",
        ));
    }

    // 10. `postMessage` Event Listener Missing `event.origin` Verification (CWE-346)
    if (lower.contains("addeventlistener('message'")
        || lower.contains("addeventlistener(\"message\""))
        && !lower.contains(".origin")
        && !lower.contains("verifyorigin")
    {
        hits.push(BrowserWasmClientHit::new(
            "fdai-ql/client-postmessage-no-origin-check",
            "CWE-346",
            "Browser-Origin",
            "window message listener processes postMessage payload without validating event.origin",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Browser / WASM / Client-Side security domains covered by FDAI.
#[must_use]
pub fn browser_client_coverage() -> &'static [&'static str] {
    &[
        "CSP-SANDBOX",
        "TABNABBING-NAVIGATION",
        "SERVICE-WORKER-ISOLATION",
        "WASM-WASI-CAPABILITIES",
        "PROTOTYPE-POLLUTION",
        "SRI-ORIGIN-STORAGE",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn cli_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::TypeScript,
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
    fn covers_all_10_browser_wasm_client_rules_with_zero_fp_safe_twins() {
        assert_eq!(browser_client_coverage().len(), 6);
        let cases = [
            ("res.setHeader('Content-Security-Policy', \"script-src 'unsafe-eval'\")", "fdai-ql/client-csp-unsafe-directive"),
            ("iframe.setAttribute('sandbox', 'allow-scripts allow-same-origin')", "fdai-ql/client-iframe-sandbox-escape"),
            ("window.open(extUrl, '_blank')", "fdai-ql/client-tabnabbing-window-open"),
            ("host_permissions = ['<all_urls>']", "fdai-ql/client-extension-all-urls-manifest"),
            ("navigator.serviceWorker.register(location.search)", "fdai-ql/client-service-worker-injection"),
            ("wasiBuilder.preopen_dir(\"/\", \"/\")", "fdai-ql/client-wasm-wasi-sandbox-escape"),
            ("_.merge(cfg, req.body)", "fdai-ql/client-prototype-pollution-merge"),
            ("localStorage.setItem('access_token', tok)", "fdai-ql/client-localstorage-jwt-token"),
            ("html = '<script src=\"https://cdn.example.net/app.js\"></script>'", "fdai-ql/client-sri-missing-cdn-script"),
            ("window.addEventListener('message', (e) => run(e.data))", "fdai-ql/client-postmessage-no-origin-check"),
        ];
        for (code, expected) in cases {
            let n = cli_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_browser_wasm_client_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "res.setHeader('Content-Security-Policy', \"script-src 'nonce-abc123'\")",
            "window.open(extUrl, '_blank', 'noopener,noreferrer')",
            "html = '<script src=\"https://cdn.example.net/app.js\" integrity=\"sha384-xyz\"></script>'",
            "window.addEventListener('message', (e) => { if (e.origin === ALLOWED) run(e.data); })",
            "localStorage.setItem('theme_mode', 'dark')",
        ];
        for safe in safe_twins {
            let n = cli_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_browser_wasm_client_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

