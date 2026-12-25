//! Built-in loopback demonstration login sites for end-to-end visual capture
//! and security/availability verification in FDAI Console & Security Reports.
//!
//! Each demo route serves a self-contained HTML page with realistic HTTP status
//! codes and security response headers (no external CDN dependencies, zero
//! credentials or live secrets).

use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

#[derive(Debug, Clone)]
pub struct DemoSiteDescriptor {
    pub site_id: &'static str,
    pub display_name_ko: &'static str,
    pub display_name_en: &'static str,
    pub host_label: &'static str,
    pub resource_type: &'static str,
    pub scenario_kind: &'static str,
    pub path: &'static str,
}

pub const DEMO_LOGIN_SITES: [DemoSiteDescriptor; 3] = [
    DemoSiteDescriptor {
        site_id: "portal-healthy",
        display_name_ko: "기업 통합 포털 로그인 (예제 · 정상)",
        display_name_en: "Enterprise SSO Portal Login (Demo: Healthy)",
        host_label: "portal.contoso-demo.local",
        resource_type: "microsoft.web/sites",
        scenario_kind: "healthy_sso_portal",
        path: "/demo-sites/login/portal-healthy",
    },
    DemoSiteDescriptor {
        site_id: "admin-exposed-login",
        display_name_ko: "레거시 운영 관리자 콘솔 (예제 · 보안 위험)",
        display_name_en: "Legacy Admin Console Login (Demo: Security Issue)",
        host_label: "legacy-admin.contoso-demo.local",
        resource_type: "microsoft.app/containerapps",
        scenario_kind: "weak_exposed_admin_login",
        path: "/demo-sites/login/admin-exposed-login",
    },
    DemoSiteDescriptor {
        site_id: "partner-sso-broken",
        display_name_ko: "파트너 SSO 인증 게이트웨이 (예제 · 503 장애)",
        display_name_en: "Partner SSO Auth Gateway (Demo: 503 Outage)",
        host_label: "partner-sso.contoso-demo.local",
        resource_type: "microsoft.network/frontdoors",
        scenario_kind: "broken_sso_503",
        path: "/demo-sites/login/partner-sso-broken",
    },
];

pub fn render_demo_login_site_response(site_id: &str) -> Response {
    match site_id {
        "portal-healthy" => build_healthy_portal_response(),
        "admin-exposed-login" => build_exposed_admin_response(),
        "partner-sso-broken" => build_broken_sso_response(),
        _ => (
            StatusCode::NOT_FOUND,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            )],
            "Unknown demo login site. Available: portal-healthy, admin-exposed-login, partner-sso-broken",
        )
            .into_response(),
    }
}

fn build_healthy_portal_response() -> Response {
    let html = r#"<!DOCTYPE html>
<html lang="ko">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Contoso Enterprise Portal - Microsoft Entra ID SSO</title>
  <style>
    * { box-sizing: border-box; margin: 0; padding: 0; }
    body {
      font-family: "Pretendard", "Noto Sans KR", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      background: #f1f5f9;
      color: #0f172a;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 32px;
    }
    .shell {
      width: 100%;
      max-width: 920px;
      background: #ffffff;
      border: 1px solid #cbd5e1;
      border-radius: 12px;
      overflow: hidden;
      display: grid;
      grid-template-columns: 1.1fr 1fr;
    }
    .brand {
      background: #0f172a;
      color: #f8fafc;
      padding: 44px 40px;
      display: flex;
      flex-direction: column;
      justify-content: space-between;
    }
    .pill {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      background: rgba(16, 185, 129, 0.16);
      border: 1px solid rgba(16, 185, 129, 0.45);
      color: #6ee7b7;
      font-size: 12px;
      font-weight: 600;
      padding: 5px 12px;
      border-radius: 999px;
      width: fit-content;
    }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: #10b981; }
    .brand h1 { font-size: 26px; line-height: 1.3; margin-top: 22px; font-weight: 700; }
    .brand p { margin-top: 12px; color: #94a3b8; font-size: 14px; line-height: 1.6; }
    .checks { margin-top: 28px; display: flex; flex-direction: column; gap: 10px; font-size: 13px; color: #cbd5e1; }
    .checks div { display: flex; align-items: center; gap: 8px; }
    .chk { color: #34d399; font-weight: 700; }
    .form-pane { padding: 44px 40px; display: flex; flex-direction: column; justify-content: center; }
    .form-pane h2 { font-size: 20px; font-weight: 700; color: #0f172a; }
    .sub { margin-top: 6px; font-size: 13px; color: #475569; }
    .sso-btn {
      margin-top: 24px;
      width: 100%;
      padding: 13px 16px;
      background: #0f766e;
      color: #ffffff;
      border: none;
      border-radius: 8px;
      font-size: 14px;
      font-weight: 600;
      cursor: pointer;
    }
    .passkey-btn {
      margin-top: 10px;
      width: 100%;
      padding: 12px 16px;
      background: #f8fafc;
      color: #0f172a;
      border: 1px solid #cbd5e1;
      border-radius: 8px;
      font-size: 13.5px;
      font-weight: 600;
    }
    .meta {
      margin-top: 24px;
      padding-top: 16px;
      border-top: 1px solid #e2e8f0;
      font-size: 12px;
      color: #64748b;
      line-height: 1.6;
    }
    .badge-row { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 14px; }
    .chip { font-size: 11.5px; background: #f0fdf4; border: 1px solid #bbf7d0; color: #166534; padding: 3px 8px; border-radius: 6px; font-weight: 600; }
  </style>
</head>
<body>
  <main class="shell" data-login-mode="entra-sso-mfa">
    <section class="brand">
      <div>
        <div class="pill"><span class="dot"></span>보안 로그인 정상 운영 중</div>
        <h1>Contoso 기업 통합 포털</h1>
        <p>Microsoft Entra ID 통합 인증(SSO)과 피싱 방지 MFA 정책으로 보호되는 사내 운영 포털입니다.</p>
        <div class="checks">
          <div><span class="chk">[PASS]</span> TLS 1.3 · HSTS 강제 적용</div>
          <div><span class="chk">[PASS]</span> CSP · X-Frame-Options: DENY 클릭재킹 차단</div>
          <div><span class="chk">[PASS]</span> 조건부 액세스 · FIDO2 패스키 및 번호 일치 MFA</div>
        </div>
      </div>
      <div style="font-size:12px;color:#64748b">portal.contoso-demo.local · HTTP 200 OK</div>
    </section>
    <section class="form-pane">
      <h2>단일 계정 로그인 (SSO)</h2>
      <p class="sub">조직 계정으로 Microsoft Entra ID 인증을 진행하세요.</p>
      <form action="/auth/entra/sso" method="post">
        <button type="submit" class="sso-btn">Microsoft Entra ID로 로그인</button>
        <button type="button" class="passkey-btn">FIDO2 패스키 / 보안 키 인증</button>
      </form>
      <div class="badge-row">
        <span class="chip">Entra ID SSO</span>
        <span class="chip">MFA 필수</span>
        <span class="chip">CSP 적용</span>
        <span class="chip">XFO DENY</span>
      </div>
      <div class="meta">
        로컬 비밀번호 직접 입력은 비활성화되어 있으며 모든 인증 세션은 Zero-Trust 조건부 액세스 검증을 거칩니다.
      </div>
    </section>
  </main>
</body>
</html>"#;

    let mut resp = (StatusCode::OK, html).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        // fdai-ignore: fdai-ql/client-csp-unsafe-directive reason=local demo site for the login probe
        HeaderValue::from_static("default-src 'self' 'unsafe-inline'; frame-ancestors 'none'"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    resp
}

fn build_exposed_admin_response() -> Response {
    let html = r#"<!DOCTYPE html>
<html lang="ko">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Legacy Ops Admin Console v2.14 - Login</title>
  <style>
    * { box-sizing: border-box; margin: 0; padding: 0; }
    body {
      font-family: "Pretendard", "Noto Sans KR", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      background: #fef2f2;
      color: #1e293b;
      min-height: 100vh;
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      padding: 28px;
    }
    .warn-bar {
      width: 100%;
      max-width: 560px;
      background: #991b1b;
      color: #fef2f2;
      font-size: 12.5px;
      font-weight: 600;
      padding: 10px 14px;
      border-radius: 8px 8px 0 0;
    }
    .card {
      width: 100%;
      max-width: 560px;
      background: #ffffff;
      border: 1px solid #fca5a5;
      border-top: none;
      border-radius: 0 0 8px 8px;
      padding: 30px 32px;
    }
    h1 { font-size: 21px; font-weight: 700; color: #0f172a; }
    .sub { margin-top: 6px; font-size: 13px; color: #64748b; }
    label { display: block; margin-top: 16px; font-size: 13px; font-weight: 600; color: #334155; }
    input {
      margin-top: 6px;
      width: 100%;
      padding: 10px 12px;
      border: 1px solid #cbd5e1;
      border-radius: 6px;
      font-size: 14px;
    }
    button {
      margin-top: 18px;
      width: 100%;
      padding: 11px 14px;
      background: #b91c1c;
      color: #ffffff;
      border: none;
      border-radius: 6px;
      font-size: 14px;
      font-weight: 600;
    }
    .debug-box {
      margin-top: 20px;
      background: #fffbeb;
      border: 1px solid #fcd34d;
      border-radius: 6px;
      padding: 12px 14px;
      font-size: 12px;
      color: #92400e;
      line-height: 1.6;
      font-family: "JetBrains Mono", monospace;
    }
  </style>
</head>
<body>
  <div class="warn-bar">SECURITY WARNING: Unencrypted Legacy Local Admin Login (No SSO / No MFA)</div>
  <main class="card" data-login-mode="legacy-local-password">
    <h1>레거시 운영 관리자 콘솔 로그인</h1>
    <p class="sub">legacy-admin.contoso-demo.local · 외부 인터넷 접근 허용 상태</p>
    <form action="http://legacy-admin.contoso-demo.local/login" method="post">
      <label for="u">관리자 아이디</label>
      <input id="u" name="username" type="text" value="admin">
      <label for="p">비밀번호</label>
      <input id="p" name="password" type="password" placeholder="로컬 관리자 비밀번호 입력">
      <button type="submit">로컬 계정으로 로그인</button>
    </form>
    <div class="debug-box">
      DEBUG MODE: enabled (build v2.14.0-legacy)<br>
      Default admin hint: initial setup account active · MFA disabled<br>
      Missing headers: X-Frame-Options, Content-Security-Policy, HSTS
    </div>
  </main>
</body>
</html>"#;

    // Intentionally omit CSP, X-Frame-Options, HSTS, and X-Content-Type-Options
    // so the deterministic login probe catches real missing security headers.
    let mut resp = (StatusCode::OK, html).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    resp
}

fn build_broken_sso_response() -> Response {
    let html = r#"<!DOCTYPE html>
<html lang="ko">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>503 Service Unavailable - Partner SSO Auth Error</title>
  <style>
    * { box-sizing: border-box; margin: 0; padding: 0; }
    body {
      font-family: "Pretendard", "Noto Sans KR", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      background: #0f172a;
      color: #f8fafc;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 32px;
    }
    .panel {
      width: 100%;
      max-width: 760px;
      background: #1e293b;
      border: 1px solid #ef4444;
      border-radius: 10px;
      padding: 36px 40px;
    }
    .code {
      display: inline-block;
      background: rgba(239, 68, 68, 0.2);
      color: #fca5a5;
      border: 1px solid rgba(239, 68, 68, 0.5);
      padding: 4px 10px;
      border-radius: 6px;
      font-size: 12.5px;
      font-weight: 700;
    }
    h1 { margin-top: 16px; font-size: 24px; font-weight: 700; color: #ffffff; }
    p { margin-top: 10px; font-size: 14px; color: #cbd5e1; line-height: 1.65; }
    .trace {
      margin-top: 20px;
      background: #0b1120;
      border: 1px solid #334155;
      border-radius: 8px;
      padding: 16px;
      font-family: "JetBrains Mono", monospace;
      font-size: 12px;
      color: #f87171;
      line-height: 1.7;
    }
  </style>
</head>
<body>
  <main class="panel">
    <span class="code">HTTP 503 SERVICE UNAVAILABLE</span>
    <h1>파트너 포털 SSO 로그인 게이트웨이 장애</h1>
    <p>Identity Provider 핸드셰이크에 실패하여 로그인 화면을 표시할 수 없습니다. 외부 파트너 및 운영자 로그인이 전면 차단된 상태입니다.</p>
    <div class="trace">
      Error: AADSTS50011 - The redirect URI specified in the request does not match<br>
      Upstream: partner-sso.contoso-demo.local/oauth2/authorize -> 503 Bad Gateway<br>
      Exception: IdentityProviderHandshakeTimeoutException at AuthGateway.cs:412
    </div>
  </main>
</body>
</html>"#;

    let mut resp = (StatusCode::SERVICE_UNAVAILABLE, html).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    resp
}
