// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Frontend SPA (React/Angular/Electron) & Mobile WebView (Android/iOS/RN) Security Module (`enterprise_frontend_spa_mobile_webview_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Frontend SPA / Mobile WebView Security finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontendSpaMobileHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
}

impl FrontendSpaMobileHit {
    fn new(rule_id: &str, cwe_id: &str, category: &str, title: &str, severity: &str) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise Frontend SPA & Mobile WebView rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_frontend_spa_mobile_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<FrontendSpaMobileHit> {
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
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. React `dangerouslySetInnerHTML` Without DOMPurify Sanitization (CWE-79)
    // AST-precision guard: require actual JSX attribute (`dangerouslySetInnerHTML=`) or object property
    // (`dangerouslySetInnerHTML:`), NEVER matching JSX-runtime prop-name comparisons like `key === 'dangerouslySetInnerHTML'`.
    if (compact_low.contains("dangerouslysetinnerhtml=")
        || compact_low.contains("dangerouslysetinnerhtml:"))
        && lower.contains("__html")
        && !lower.contains("dompurify")
        && !lower.contains("sanitizehtml")
        && !lower.contains("escapehtml")
        && !lower.contains("sanitize(")
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-react-dangerously-set-innerhtml-unsanitized",
            "CWE-79",
            "SPA-REACT-XSS",
            "React dangerouslySetInnerHTML renders raw HTML without DOMPurify sanitization",
            "error",
        ));
    }

    // 2. Angular `bypassSecurityTrust*` XSS Sink (CWE-79)
    if (lower.contains("bypasssecuritytrusthtml(")
        || lower.contains("bypasssecuritytrustscript(")
        || lower.contains("bypasssecuritytrustresourceurl("))
        && !lower.contains("dompurify")
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-angular-bypass-security-trust",
            "CWE-79",
            "SPA-ANGULAR-XSS",
            "Angular DomSanitizer.bypassSecurityTrust* disables built-in XSS protection on dynamic data",
            "error",
        ));
    }

    // 3. `window.postMessage` Wildcard Target Origin (`"*"`, CWE-346)
    if lower.contains("postmessage(")
        && (compact_low.contains(",\"*\")") || compact_low.contains(",'*')"))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-postmessage-wildcard-origin",
            "CWE-346",
            "SPA-POSTMESSAGE",
            "window.postMessage() uses wildcard '*' targetOrigin leaking message payload to arbitrary frames",
            "error",
        ));
    }

    // 4. Reverse Tabnabbing (`window.open(url, "_blank")` without `noopener`, CWE-1022)
    if lower.contains("window.open(")
        && (lower.contains("\"_blank\"") || lower.contains("'_blank'"))
        && !lower.contains("noopener")
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-open-window-tabnabbing",
            "CWE-1022",
            "SPA-TABNABBING",
            "window.open(..., '_blank') omits 'noopener,noreferrer' exposing reverse tabnabbing",
            "warning",
        ));
    }

    // 5. Production Source Maps Exposed (`prod_sourcemap: true`, CWE-540)
    if compact_low.contains("prod_sourcemap:true")
        || compact_low.contains("prod_sourcemap=true")
        || (lower.contains("production") && compact_low.contains("devtool:\"source-map\""))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-source-map-prod-exposed",
            "CWE-540",
            "SPA-SOURCEMAP",
            "Production frontend build exposes full JavaScript source maps publicly",
            "warning",
        ));
    }

    // 6. Android WebView Universal / File URL Access Enabled (CWE-749)
    if compact_low.contains("setallowuniversalaccessfromfileurls(true)")
        || compact_low.contains("setallowfileaccessfromfileurls(true)")
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/mobile-android-webview-js-file-access",
            "CWE-749",
            "MOBILE-ANDROID-WEBVIEW",
            "Android WebView enables universal/file URL cross-origin access allowing local file exfiltration",
            "error",
        ));
    }

    // 7. iOS App Transport Security Cleartext Allowed (`NSAllowsArbitraryLoads`, CWE-319)
    if compact_low.contains("nsallowsarbitraryloads=true")
        || compact_low.contains("nsallowsarbitraryloads:true")
        || (lower.contains("nsallowsarbitraryloads") && lower.contains("<true/>"))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/mobile-ios-ats-arbitrary-loads",
            "CWE-319",
            "MOBILE-IOS-ATS",
            "iOS App Transport Security disabled (NSAllowsArbitraryLoads=true) permitting cleartext HTTP traffic",
            "error",
        ));
    }

    // 8. React Native / Mobile Unencrypted `AsyncStorage` Auth Token Persistence (CWE-312)
    if lower.contains("asyncstorage.setitem(")
        && (lower.contains("token") || lower.contains("secret") || lower.contains("password") || lower.contains("jwt"))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/mobile-react-native-asyncstorage-secret",
            "CWE-312",
            "MOBILE-SECRET-STORAGE",
            "Sensitive auth token/secret persisted in unencrypted AsyncStorage; use Keychain/SecureStore",
            "error",
        ));
    }

    // 9. Electron Preload Exposing Raw `ipcRenderer` / `child_process` / `fs` (CWE-250)
    if lower.contains("exposeinmainworld(")
        && (lower.contains("child_process") || lower.contains("ipcrenderer,") || lower.contains("require('fs')") || lower.contains("require(\"fs\")"))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-electron-preload-shell-expose",
            "CWE-250",
            "SPA-ELECTRON-PRELOAD",
            "Electron contextBridge exposes raw Node fs/child_process/ipcRenderer into renderer process",
            "error",
        ));
    }

    // 10. Auth Token Transmitted in URL Query String (`?access_token=` / `?api_key=`, CWE-598)
    if (lower.contains("?access_token=") || lower.contains("&access_token=") || lower.contains("?id_token="))
        && (lower.contains("fetch(") || lower.contains("axios.") || lower.contains("location.href"))
    {
        hits.push(FrontendSpaMobileHit::new(
            "fdai-ql/spa-csrf-cookie-samesite-none-insecure",
            "CWE-598",
            "SPA-TOKEN-IN-URL",
            "Authentication token transmitted in URL query string exposing credentials in logs/Referer headers",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Enterprise Frontend SPA & Mobile WebView coverage categories.
#[must_use]
pub fn frontend_spa_mobile_coverage() -> &'static [&'static str] {
    &[
        "SPA-REACT-ANGULAR-XSS",
        "SPA-POSTMESSAGE-TABNABBING",
        "SPA-ELECTRON-PRELOAD",
        "MOBILE-ANDROID-WEBVIEW",
        "MOBILE-IOS-ATS-STORAGE",
        "SPA-TOKEN-URL-HYGIENE",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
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
    fn covers_all_10_frontend_spa_mobile_rules_with_zero_fp_safe_twins() {
        assert_eq!(frontend_spa_mobile_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("<div dangerouslySetInnerHTML={{ __html: userHtml }} />", "fdai-ql/spa-react-dangerously-set-innerhtml-unsanitized"),
            ("this.sanitizer.bypassSecurityTrustHtml(userInput)", "fdai-ql/spa-angular-bypass-security-trust"),
            ("window.parent.postMessage(authState, \"*\")", "fdai-ql/spa-postmessage-wildcard-origin"),
            ("window.open(extUrl, \"_blank\")", "fdai-ql/spa-open-window-tabnabbing"),
            ("buildCfg({ prod_sourcemap: true })", "fdai-ql/spa-source-map-prod-exposed"),
            ("webView.getSettings().setAllowUniversalAccessFromFileURLs(true)", "fdai-ql/mobile-android-webview-js-file-access"),
            ("iosPlist({ NSAllowsArbitraryLoads: true })", "fdai-ql/mobile-ios-ats-arbitrary-loads"),
            ("AsyncStorage.setItem('refresh_token', jwtToken)", "fdai-ql/mobile-react-native-asyncstorage-secret"),
            ("contextBridge.exposeInMainWorld('api', { fs: require('fs') })", "fdai-ql/spa-electron-preload-shell-expose"),
            ("fetch(`https://api.example.com/me?access_token=${tok}`)", "fdai-ql/spa-csrf-cookie-samesite-none-insecure"),
        ];
        for (src, expected_rule) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_frontend_spa_mobile_node(&n, &low, &low.replace(' ', ""));
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected `{expected_rule}` for `{src}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "<div dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(userHtml) }} />",
            "el.textContent = userInput",
            "window.parent.postMessage(authState, 'https://console.example.com')",
            "window.open(extUrl, '_blank', 'noopener,noreferrer')",
            "buildCfg({ prod_sourcemap: false })",
            "webView.getSettings().setAllowUniversalAccessFromFileURLs(false)",
            "iosPlist({ NSAllowsArbitraryLoads: false })",
            "SecureStore.setItemAsync('refresh_token', jwtToken)",
            "contextBridge.exposeInMainWorld('api', { ping: () => ipcRenderer.invoke('ping') })",
            "fetch('https://api.example.com/me', { headers: { Authorization: `Bearer ${tok}` } })",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_frontend_spa_mobile_node(&n, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
