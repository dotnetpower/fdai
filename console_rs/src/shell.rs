// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared HTML rendering utilities for FDAI Console v1 Pure-Rust pages.

use axum::{
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Response extension marker indicating `window.__FDAI_V1_STENCIL__` was already
/// injected during 1-pass HTML assembly so the stencil middleware skips `to_bytes`.
#[derive(Clone, Copy, Debug)]
pub struct StencilScriptInjected;

/// Maps a canonical FDAI Console v1 panel ID to its unique domain-scoped HTTP path (zero `#tab=`).
pub fn canonical_panel_path(panel_id: &str) -> String {
    match panel_id {
        "command-deck-chat" => "/chat".to_string(),
        "agents" => "/agents".to_string(),
        "labs" => "/labs".to_string(),
        "dashboard" | "resources" | "operating-outcomes" | "control-assurance" | "verticals"
        | "cost-governance" | "llm-cost" => format!("/overview/{panel_id}"),
        "live"
        | "gpu"
        | "change-history"
        | "incidents"
        | "code-security"
        | "vulnerability-risk"
        | "configuration-baselines"
        | "hil-queue"
        | "alert-quality"
        | "detection-readiness"
        | "workflow-apps"
        | "processes"
        | "scheduler-runs"
        | "background-tasks"
        | "change-requests"
        | "change-calendar" => format!("/operations/{panel_id}"),
        "github" | "gitlab" | "azure-devops" => format!("/governance/repositories?repo_service={panel_id}"),
        "scheduled-continuations" => "/operations/workflow-apps".to_string(),
        "provision" => "/settings/provision".to_string(),
        "onboarding" => "/settings/scope?tab=setup".to_string(),
        "conversation-delivery" => "/settings/integrations?tab=delivery".to_string(),
        "pantheon" | "handover" | "agent-activity" | "skills" | "capabilities" => {
            format!("/agents/{panel_id}")
        }
        "rules"
        | "trust-routing"
        | "ontology"
        | "scope"
        | "architecture"
        | "blast-radius"
        | "promotion-gates"
        | "change-policies"
        | "workflow-builder"
        | "automation-blueprints"
        | "knowledge"
        | "repositories"
        | "documents" => format!("/governance/{panel_id}"),
        "audit" | "trace" | "rca" | "browser-evidence" | "conversation-search" | "reports" => {
            format!("/evidence/{panel_id}")
        }
        "aks-commerce"
        | "assurance-twin"
        | "forecast-learning"
        | "conversation-assurance"
        | "context-selection-comparisons"
        | "agent-gateway"
        | "threat-map"
        | "components-overview"
        | "components-drawer"
        | "components-actions"
        | "components-data"
        | "components-chat"
        | "components-visuals" => format!("/labs/{panel_id}"),
        id if id.starts_with("settings-") => {
            format!("/settings/{}", id.trim_start_matches("settings-"))
        }
        id => format!("/{id}"),
    }
}

/// Rewrites `/domain#tab=<panel>` occurrences to unique clean paths `/<panel>`.
fn rewrite_hash_tab_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let prefixes = [
        "/overview#tab=",
        "/operations#tab=",
        "/agents#tab=",
        "/governance#tab=",
        "/evidence#tab=",
        "/settings#tab=",
        "/labs#tab=",
    ];
    let mut rest = input;
    while !rest.is_empty() {
        let mut best: Option<(usize, usize)> = None;
        for p in prefixes {
            if let Some(idx) = rest.find(p) {
                match best {
                    None => best = Some((idx, p.len())),
                    Some((bi, _)) if idx < bi => best = Some((idx, p.len())),
                    _ => {}
                }
            }
        }
        let Some((pos, plen)) = best else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..pos]);
        let after = &rest[pos + plen..];
        let id_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
            .count();
        if id_len > 0 {
            let pid = &after[..id_len];
            out.push_str(&canonical_panel_path(pid));
            rest = &after[id_len..];
        } else {
            out.push_str(&rest[pos..pos + plen]);
            rest = after;
        }
    }
    out
}

struct PreNormalizedTemplate {
    before_head_close: String,
    between_head_and_body: String,
    after_body_close: String,
    has_head_close: bool,
    has_body_close: bool,
}

fn normalize_and_split_template(raw_html: &str) -> PreNormalizedTemplate {
    let css_v = crate::assets::asset_version_token("fdai-console-shared.css");
    let shell_v = crate::assets::asset_version_token("fdai-console-shell.js");
    let css_href = format!("href=\"/assets/fdai-console-shared.css?v={css_v}\"");
    let shell_src = format!("src=\"/assets/fdai-console-shell.js?v={shell_v}\"");

    let base_rewritten = raw_html
        .replace("href=\"fdai-console-shared.css\"", &css_href)
        .replace("href=\"/assets/fdai-console-shared.css\"", &css_href)
        .replace("src=\"fdai-console-shell.js\"", &shell_src)
        .replace("src=\"/assets/fdai-console-shell.js\"", &shell_src)
        .replace("mockup-overview.html", "/overview")
        .replace("mockup-operations.html", "/operations")
        .replace("mockup-agents.html", "/agents")
        .replace("mockup-governance.html", "/governance")
        .replace("mockup-evidence.html", "/evidence")
        .replace("mockup-settings-labs.html#tab=labs", "/labs")
        .replace(
            "mockup-settings-labs.html#tab=aks-commerce",
            "/labs/aks-commerce",
        )
        .replace(
            "mockup-settings-labs.html#tab=assurance-twin",
            "/labs/assurance-twin",
        )
        .replace(
            "mockup-settings-labs.html#tab=forecast-learning",
            "/labs/forecast-learning",
        )
        .replace(
            "mockup-settings-labs.html#tab=conversation-assurance",
            "/labs/conversation-assurance",
        )
        .replace(
            "mockup-settings-labs.html#tab=context-selection-comparisons",
            "/labs/context-selection-comparisons",
        )
        .replace("mockup-settings-labs.html", "/settings")
        .replace("mockup-chat.html", "/chat")
        .replace("overview-components.html", "/components")
        .replace("overview-amethyst-teal.html", "/overview/dashboard");
    let rewritten = rewrite_hash_tab_links(&base_rewritten);

    let (before_head_close, after_head, has_head_close) = match rewritten.find("</head>") {
        Some(pos) => (rewritten[..pos].to_string(), &rewritten[pos..], true),
        None => (String::new(), rewritten.as_str(), false),
    };
    let (between_head_and_body, after_body_close, has_body_close) =
        match after_head.rfind("</body>") {
            Some(pos) => (
                after_head[..pos].to_string(),
                after_head[pos + "</body>".len()..].to_string(),
                true,
            ),
            None => (after_head.to_string(), String::new(), false),
        };

    PreNormalizedTemplate {
        before_head_close,
        between_head_and_body,
        after_body_close,
        has_head_close,
        has_body_close,
    }
}

fn cached_normalized_template(domain: &str) -> Option<&'static PreNormalizedTemplate> {
    if crate::template_loader::dev_reload_enabled() {
        return None;
    }
    static CACHE: OnceLock<HashMap<&'static str, PreNormalizedTemplate>> = OnceLock::new();
    let map = CACHE.get_or_init(|| {
        let mut m = HashMap::with_capacity(10);
        for key in [
            "overview",
            "operations",
            "agents",
            "governance",
            "evidence",
            "settings",
            "labs",
            "chat",
            "components",
            "components_v2",
        ] {
            let embedded = crate::template_loader::embedded_domain_html(key);
            let extracted = crate::domain_inline_assets::extract_domain_inline_assets(embedded);
            m.insert(key, normalize_and_split_template(&extracted.html));
        }
        m
    });
    map.get(domain)
}

fn build_deferred_scripts_for_domain(domain: &str) -> String {
    let live_v = crate::assets::asset_version_token("fdai-console-live.js");
    let i18n_v = crate::assets::asset_version_token("fdai-console-i18n.js");
    let domain_v = crate::assets::domain_asset_version_token(domain, "js");
    let mut out = format!(
        "<script defer src=\"/assets/fdai-domain/{domain}.js?v={domain_v}\"></script>\n\
         <script defer src=\"/assets/fdai-console-live.js?v={live_v}\"></script>\n\
         <script defer src=\"/assets/fdai-console-i18n.js?v={i18n_v}\"></script>\n"
    );
    if domain == "chat" {
        let chat_v = crate::assets::asset_version_token("fdai-chat-engine.js");
        out.push_str(&format!(
            "<script defer src=\"/assets/fdai-chat-engine.js?v={chat_v}\"></script>\n"
        ));
    }
    if matches!(
        domain,
        "overview" | "governance" | "operations" | "settings"
    ) {
        let adv_v = crate::assets::asset_version_token("fdai-advisor-inline.js");
        out.push_str(&format!(
            "<script defer src=\"/assets/fdai-advisor-inline.js?v={adv_v}\"></script>\n"
        ));
    }
    if matches!(domain, "operations" | "governance") {
        let sh_v = crate::assets::asset_version_token("fdai-subscription-shield-inline.js");
        out.push_str(&format!(
            "<script defer src=\"/assets/fdai-subscription-shield-inline.js?v={sh_v}\"></script>\n"
        ));
    }
    if matches!(domain, "labs" | "components" | "components_v2") {
        let tm_v = crate::assets::asset_version_token("fdai-threat-map-webgl.js");
        out.push_str(&format!(
            "<script defer src=\"/assets/fdai-threat-map-webgl.js?v={tm_v}\"></script>\n"
        ));
    }
    out
}

/// Rewrites any remaining mockup HTML relative links to canonical Pure-Rust Axum routes
/// and injects the v1 runtime bootstrap script (plus optional 1-pass stencil script) before `</body>`.
pub fn finalize_v1_html_with_stencil(
    raw_html: &str,
    domain: &str,
    default_panel: &str,
    operator_url: &str,
    extra_bootstrap: Value,
    stencil_script: Option<&str>,
) -> String {
    let owned_fallback;
    let embedded = crate::template_loader::embedded_domain_html(domain);
    let parts = if raw_html.len() == embedded.len()
        && std::ptr::eq(raw_html.as_ptr(), embedded.as_ptr())
    {
        if let Some(cached) = cached_normalized_template(domain) {
            cached
        } else {
            let extracted = crate::domain_inline_assets::extract_domain_inline_assets(raw_html);
            owned_fallback = normalize_and_split_template(extracted.html.as_str());
            &owned_fallback
        }
    } else {
        let extracted = crate::domain_inline_assets::extract_domain_inline_assets(raw_html);
        owned_fallback = normalize_and_split_template(extracted.html.as_str());
        &owned_fallback
    };

    let bootstrap_obj = json!({
        "engine": "pure-rust-axum",
        "version": "v1",
        "domain": domain,
        "defaultPanel": default_panel,
        "canonicalPath": canonical_panel_path(default_panel),
        "operatorUrl": operator_url,
        "productVersion": crate::domains::settings::product_version(),
        // Without a version the header says whether this is a development run or an installation that does not state one.
        "developmentRun": crate::upstream::is_loopback_base_url(operator_url),
        "assetVersions": {
            "i18nCatalog": crate::assets::asset_version_token("fdai-console-i18n-catalog.js"),
            "chatEngine": crate::assets::asset_version_token("fdai-chat-engine.js")
        },
        "extra": extra_bootstrap
    });
    let safe_json = bootstrap_obj
        .to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--");
    let deferred_scripts = build_deferred_scripts_for_domain(domain);
    let body_closing = if parts.has_body_close { "</body>" } else { "" };
    let licensing_watermark = include_str!("../templates/components/licensing-watermark.html");
    let inject_body = format!(
        "{licensing_watermark}<script>window.__FDAI_V1_BOOTSTRAP__={safe_json};(function(){{try{{var p=JSON.parse(localStorage.getItem(\"fdai-console-browser-prefs\")||\"{{}}\"),q=new URLSearchParams(location.search||\"\").get(\"lang\");var l=q===\"en\"||q===\"ko\"?q:p&&(p.lang===\"en\"||p.lang===\"ko\")?p.lang:(/^(en|ko)\\b/i.exec((navigator.languages&&navigator.languages[0])||navigator.language||\"\")||[\"\"])[0].toLowerCase();if(l){{document.documentElement.lang=l;document.documentElement.setAttribute(\"data-locale\",l);}}}}catch(_e){{}}try{{var b=window.__FDAI_V1_BOOTSTRAP__;var pid=b&&b.defaultPanel;if(pid){{var pv=document.querySelector('.panel-view[data-panel-id=\"'+pid+'\"]');if(pv){{var all=document.querySelectorAll('.panel-view[data-panel-id]');for(var i=0;i<all.length;i++){{var on=all[i]===pv;all[i].hidden=!on;all[i].classList.toggle('is-active',on);}}var d=pv.dataset,t=document.getElementById('activePanelTitle'),s=document.getElementById('activePanelSubtitle'),h=document.querySelectorAll('.hub-tab[data-hub-trigger]');if(t&&d.panelTitle)t.textContent=d.panelTitle;if(s&&d.panelSummary)s.textContent=d.panelSummary;if(document.querySelector('.hub-tab[data-hub-trigger=\"'+d.hubRoot+'\"]'))for(var j=0;j<h.length;j++){{var a=h[j].dataset.hubTrigger===d.hubRoot;h[j].classList.toggle('is-active',a);h[j].setAttribute('aria-selected',String(a));}}}}}}}}catch(_e){{}}}})();</script>\n{deferred_scripts}{body_closing}"
    );

    // First in the page, so that every later request goes through it.
    const SESSION_GUARD: &str = concat!(
        "<script>\n",
        include_str!("../assets/js/shell/00-session-guard.js"),
        "</script>\n"
    );
    const HEAD_BOOT_DEDUP: &str = "<script>(function(){try{var l=new URLSearchParams(location.search||'').get('lang');if(l==='en'||l==='ko'){document.documentElement.lang=l;document.documentElement.setAttribute('data-locale',l);}}catch(_e){}if(typeof window!=='undefined'&&typeof window.fetch==='function'&&!window.__fdaiGetDedupInstalled){window.__fdaiGetDedupInstalled=true;var of=window.fetch.bind(window),inf=new Map(),rec=new Map(),TTL=6000;window.fetch=function(inp,init){var u=typeof inp==='string'?inp:(inp&&typeof inp.url==='string'?inp.url:String(inp||''));var m=String((init&&init.method)||(inp&&inp.method)||'GET').toUpperCase();var i=u.indexOf('/api/v1/'),k=i>=0?u.slice(i):'';if(k&&m!=='GET'&&m!=='HEAD'){var fg=function(){rec.clear();inf.clear();window.__fdaiLastApiWriteAt=Date.now();};fg();return of(inp,init).finally(fg);}if(m!=='GET'||!k||/\\/(stream|events|health|ping)/.test(k)||(init&&init.cache==='reload'))return of(inp,init);var c=rec.get(k);if(c&&Date.now()-c.ts<TTL)return Promise.resolve(c.r.clone());if(inf.has(k))return inf.get(k).then(function(r){return r.clone();});var sh=init?Object.assign({},init):{};delete sh.signal;var p=of(inp,sh).then(function(r){if(r&&r.ok&&inf.get(k)===p){rec.set(k,{ts:Date.now(),r:r.clone()});if(rec.size>64){var k0=rec.keys().next().value;if(k0)rec.delete(k0);}}return r;}).finally(function(){if(inf.get(k)===p)inf.delete(k);});inf.set(k,p);return p.then(function(r){return r.clone();});};}})();</script>\n";
    let domain_css_v = crate::assets::domain_asset_version_token(domain, "css");
    let domain_css = format!(
        "<link rel=\"stylesheet\" href=\"/assets/fdai-domain/{domain}.css?v={domain_css_v}\">\n"
    );
    let head_inject = format!("{domain_css}{}", stencil_script.unwrap_or(""));
    let total_len = parts.before_head_close.len()
        + SESSION_GUARD.len()
        + HEAD_BOOT_DEDUP.len()
        + head_inject.len()
        + parts.between_head_and_body.len()
        + inject_body.len()
        + parts.after_body_close.len();
    let mut out = String::with_capacity(total_len);
    if parts.has_head_close {
        out.push_str(&parts.before_head_close);
        out.push_str(SESSION_GUARD);
        out.push_str(HEAD_BOOT_DEDUP);
        out.push_str(&head_inject);
        out.push_str(&parts.between_head_and_body);
    } else {
        out.push_str(SESSION_GUARD);
        out.push_str(HEAD_BOOT_DEDUP);
        out.push_str(&head_inject);
        out.push_str(&parts.between_head_and_body);
    }
    out.push_str(&inject_body);
    out.push_str(&parts.after_body_close);
    out
}

/// Rewrites any remaining mockup HTML relative links to canonical Pure-Rust Axum routes
/// and injects the v1 runtime bootstrap script before `</body>`.
pub fn finalize_v1_html(
    raw_html: &str,
    domain: &str,
    default_panel: &str,
    operator_url: &str,
    extra_bootstrap: Value,
) -> String {
    finalize_v1_html_with_stencil(
        raw_html,
        domain,
        default_panel,
        operator_url,
        extra_bootstrap,
        None,
    )
}

/// Normalizes operator-facing Korean UI strings across all Console v1 domains,
/// replacing internal jargon and em-dashes with plain Korean while preserving
/// safety/read-only semantics and machine identifiers.
pub use fdai_domain_core::korean_text::{attach_particle, ParticlePair};

#[must_use]
pub fn plain_korean_ui_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = input.to_string();
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("추가 전용 감사 원장", "변경 불가 운영 이력"),
        ("추가 전용 원장", "변경 불가 운영 이력"),
        ("감사 원장", "운영 이력"),
        ("감사원장", "운영 이력"),
        ("승인 대기함(HIL)", "승인 대기함"),
        ("사람 승인 대기 (HIL)", "담당자 승인 대기"),
        ("사람 승인 대기열", "담당자 승인 대기열"),
        ("사람 승인 대기", "담당자 승인 대기"),
        ("사람 승인 요청", "담당자 승인 요청"),
        ("사람 승인", "담당자 승인"),
        ("승인 요청 큐 (Var HIL · CAB)", "승인 대기함 (변경 승인)"),
        ("(Var HIL)", "(담당자 승인)"),
        ("Var HIL 승인 대기", "담당자 승인 대기"),
        ("Var HIL", "담당자 승인"),
        ("HIL 승인 필수", "담당자 승인 필수"),
        ("HIL 승인", "담당자 승인"),
        ("기한부 HIL 예외", "기한부 담당자 승인 예외"),
        ("카오스 HIL", "카오스 담당자 승인"),
        ("HIL 필수", "담당자 승인 필수"),
        ("Intent+HIL", "요청·담당자 승인"),
        (" (HIL)", ""),
        ("(HIL)", ""),
        ("조회 전용 실측 투영", "실제 운영 데이터 기준 (읽기 전용)"),
        (
            "실시간 운영 데이터베이스 읽기 전용 투영",
            "실제 운영 데이터 (읽기 전용)",
        ),
        (
            "실시간 운영 DB 읽기 전용 투영",
            "실제 운영 데이터 (읽기 전용)",
        ),
        ("읽기 전용 투영", "읽기 전용 조회"),
        ("조회 전용 투영", "읽기 전용 조회"),
        ("실측 투영", "실제 운영 데이터"),
        ("관측 사각지대", "아직 수집되지 않은 항목"),
        ("근거 성격", "데이터 출처 구분"),
        ("근거 기준 시각", "확인 시각"),
        ("근거 원천 교차 검증", "관련 화면 바로가기"),
        ("근거 원천", "관련 데이터 출처"),
        ("근거 및 영향", "사유 및 영향"),
        ("근거 부족 보류", "판단 보류 (정보 부족)"),
        ("부분 근거", "일부 항목 미수집"),
        ("전체 근거 준비됨", "전체 항목 수집 완료"),
        ("근거 확정", "원인 확인 완료"),
        ("웹 수집 아티팩트", "웹 수집 자료"),
        ("보관 아티팩트", "보관 자료"),
        ("상태 전이", "상태 변경 이력"),
        ("결정론적", "규칙 기반"),
        (" — ", ": "),
    ];
    for &(from, to) in REPLACEMENTS {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    if out.trim() == "—" {
        return String::from("-");
    }
    if out.contains('—') {
        out = out.replace('—', ": ");
    }
    out
}

pub fn html_response(body: String) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL.as_str(), "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS.as_str(), "nosniff"),
            (header::X_FRAME_OPTIONS.as_str(), "SAMEORIGIN"),
            (
                header::REFERRER_POLICY.as_str(),
                "strict-origin-when-cross-origin",
            ),
            (
                "permissions-policy",
                "camera=(), microphone=(), geolocation=()",
            ),
        ],
        Html(body),
    )
        .into_response()
}

pub fn html_response_with_stencil_injected(body: String) -> Response {
    let mut resp = html_response(body);
    resp.extensions_mut().insert(StencilScriptInjected);
    resp
}

#[cfg(test)]
pub fn domain_contract_document(domain: &str, rendered_html: &str) -> String {
    let template = crate::template_loader::domain_html(domain);
    let assets = crate::domain_inline_assets::extract_domain_inline_assets(&template);
    let style = format!("<style>{}</style>\n", assets.css);
    let script = format!("<script>{}</script>\n", assets.js);
    rendered_html
        .find("<script")
        .map(|pos| {
            format!(
                "{}{}{}{}",
                &rendered_html[..pos],
                style,
                &rendered_html[pos..],
                script
            )
        })
        .unwrap_or_else(|| format!("{rendered_html}\n{style}{script}"))
}

#[cfg(test)]
mod tests {
    use super::{attach_particle, html_response, plain_korean_ui_text, ParticlePair};

    #[test]
    fn html_response_sets_baseline_security_headers() {
        let resp = html_response("<!doctype html><html></html>".to_string());
        let h = resp.headers();
        assert_eq!(
            h.get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            h.get("x-frame-options").and_then(|v| v.to_str().ok()),
            Some("SAMEORIGIN")
        );
        assert_eq!(
            h.get("referrer-policy").and_then(|v| v.to_str().ok()),
            Some("strict-origin-when-cross-origin")
        );
        assert_eq!(
            h.get("permissions-policy").and_then(|v| v.to_str().ok()),
            Some("camera=(), microphone=(), geolocation=()")
        );
    }

    #[test]
    fn plain_korean_ui_text_normalizes_jargon_and_em_dash_consistently() {
        assert_eq!(
            plain_korean_ui_text("추가 전용 감사 원장 — 승인 대기함(HIL)"),
            "변경 불가 운영 이력: 승인 대기함"
        );
        assert_eq!(
            plain_korean_ui_text("조회 전용 실측 투영 · 관측 사각지대 · 근거 성격"),
            "실제 운영 데이터 기준 (읽기 전용) · 아직 수집되지 않은 항목 · 데이터 출처 구분"
        );
        assert_eq!(plain_korean_ui_text("—"), "-");
        assert_eq!(
            plain_korean_ui_text("사람 승인 대기 · 웹 수집 아티팩트 · 상태 전이 · 규칙 기반"),
            "담당자 승인 대기 · 웹 수집 자료 · 상태 변경 이력 · 규칙 기반"
        );
        assert_eq!(attach_particle("AKS", ParticlePair::IGa), "AKS가");
        assert_eq!(attach_particle("VM", ParticlePair::EunNeun), "VM은");
        assert_eq!(attach_particle("IQL", ParticlePair::EuroRo), "IQL로");
    }
}
