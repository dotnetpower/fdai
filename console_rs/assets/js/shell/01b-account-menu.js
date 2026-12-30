// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Header account menu. Presentation only: identity, roles and sign-out links all come from
  // GET /api/v1/auth/self, and nothing here grants access. See console-account-menu.md.
  const ACCOUNT_SELF_URL = "/api/v1/auth/self";
  const ACCOUNT_PHOTO_URL = "/api/v1/auth/self/photo";
  let accountSelf = null;
  let accountState = "loading";
  // Object URL of the caller's own photo, tied to the account it was loaded for.
  let accountPhoto = { owner: "", src: "" };

  function accountInitials(name, username) {
    const words = String(name || "").trim().split(/\s+/).filter(Boolean);
    const parts = words.length ? words : String(username || "").split("@", 1)[0].split(/[._\-\s]+/).filter(Boolean);
    const picked = parts.length > 1 ? [parts[0], parts[parts.length - 1]] : parts.slice(0, 1);
    return picked.map((part) => Array.from(part)[0] || "").join("").toUpperCase();
  }

  // Only same-origin platform sign-in paths may become links.
  function accountAuthHref(url) {
    return typeof url === "string" && /^\/\.auth\/(?:login|logout)(?:[/?]|$)/.test(url) ? url : "";
  }

  function accountView() {
    const self = accountSelf || {};
    const principal = self.principal || null;
    const session = self.session || {};
    if (accountState !== "ready" || !principal) {
      const name = accountState === "loading"
        ? tUi("계정 확인 중", "Checking account")
        : (accountState === "error" ? tUi("계정을 확인할 수 없음", "Account unavailable") : tUi("로그인 안 됨", "Not signed in"));
      return { known: false, name, username: "", initials: "", roles: [], session };
    }
    const localDev = session.source === "local-dev";
    const username = localDev ? "" : String(principal.username || principal.subject_id || "");
    const displayName = localDev ? tUi("로컬 개발 사용자", "Local development user") : String(principal.display_name || "");
    return {
      known: true,
      name: displayName || username,
      username: displayName ? username : "",
      initials: accountInitials(localDev ? "Dev" : displayName, username),
      photo: accountPhoto.owner === String(principal.subject_id || "") ? accountPhoto.src : "",
      tenantName: String(principal.tenant_name || ""),
      tenantId: String(principal.tenant_id || ""),
      roles: Array.isArray(principal.roles) ? principal.roles.map(String) : [],
      roleChecksOff: self.enforcement_active === false,
      session
    };
  }

  function accountAvatarHtml(view, extraClass) {
    const content = view.photo ? `<img src="${escapeShellHtml(view.photo)}" alt="">` : view.initials
      ? escapeShellHtml(view.initials)
      : `<svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="10" cy="7" r="3.2"/><path d="M4 16.5c.8-3 3-4.5 6-4.5s5.2 1.5 6 4.5"/></svg>`;
    return `<span class="fdai-account-avatar ${escapeShellHtml(extraClass)}" aria-hidden="true" data-i18n-skip>${content}</span>`;
  }

  function accountSessionLabel(source) {
    if (source === "azure-cli") return tUi("로컬 Azure CLI 계정 (az login)", "Local Azure CLI account (az login)");
    if (source === "local-dev") return tUi("로컬 개발 모드 (로그인 없음)", "Local development mode (no sign-in)");
    return "Microsoft Entra ID";
  }

  function accountPanelHtml(view) {
    const heading = `<h2 id="fdaiAccountTitle" class="fdai-account-name" tabindex="-1" autofocus data-i18n-skip>${escapeShellHtml(view.name)}</h2>`;
    if (!view.known) {
      const signIn = accountState === "ready" ? accountAuthHref(accountSelf && accountSelf.login_url) : "";
      const action = accountState === "error"
        ? `<button type="button" class="cs-btn cs-btn-sm" data-account-retry>${tUi("다시 확인", "Try again")}</button>`
        : (signIn && view.session.interactive ? `<a class="cs-btn cs-btn-sm" href="${escapeShellHtml(signIn)}">${tUi("로그인", "Sign in")}</a>` : "");
      return `<div class="fdai-account-head">${accountAvatarHtml(view, "is-large")}<div class="fdai-account-id">${heading}</div></div>${action}`;
    }
    const roles = view.roles.length
      ? view.roles.map((role) => `<span class="fdai-account-role" data-i18n-skip>${escapeShellHtml(role)}</span>`).join("")
      : `<span>${tUi("배정된 역할 없음", "No role assigned")}</span>`;
    const organization = view.tenantName
      ? `<dt>${tUi("조직", "Organization")}</dt><dd data-i18n-skip>${escapeShellHtml(view.tenantName)}</dd>`
      : "";
    const tenant = view.tenantId
      ? `<dt>${tUi("테넌트 ID", "Tenant ID")}</dt><dd class="fdai-account-mono" data-i18n-skip>${escapeShellHtml(view.tenantId)}</dd>`
      : "";
    const links = [];
    if (isStencilPanelEnabled("settings-iam")) {
      links.push(`<a href="/settings/iam">${tUi("내 권한 보기", "View my access")}</a>`);
    }
    if (view.session.source !== "local-dev") {
      links.push(`<a href="https://myaccount.microsoft.com/" target="_blank" rel="noopener noreferrer">${tUi("Microsoft 계정 보기 (새 탭)", "View Microsoft account (new tab)")}</a>`);
    }
    const switchHref = accountAuthHref(view.session.switch_account_url);
    const signOutHref = accountAuthHref(view.session.end_session_url);
    if (switchHref) links.push(`<a href="${escapeShellHtml(switchHref)}">${tUi("다른 계정으로 로그인", "Sign in with another account")}</a>`);
    if (signOutHref) links.push(`<a href="${escapeShellHtml(signOutHref)}">${tUi("로그아웃", "Sign out")}</a>`);
    return `
      <div class="fdai-account-head">
        ${accountAvatarHtml(view, "is-large")}
        <div class="fdai-account-id">
          ${heading}
          ${view.username ? `<span data-i18n-skip>${escapeShellHtml(view.username)}</span>` : ""}
        </div>
      </div>
      <dl class="fdai-account-facts">
        <dt>${tUi("FDAI 역할", "FDAI role")}</dt><dd>${roles}</dd>
        <dt>${tUi("로그인 방식", "Signed in with")}</dt><dd data-i18n-skip>${escapeShellHtml(accountSessionLabel(view.session.source))}</dd>
        ${organization}
        ${tenant}
      </dl>
      ${view.roleChecksOff ? `<p class="fdai-account-note">${tUi("로컬 개발 모드라 역할 검사가 꺼져 있습니다.", "Role checks are off in local development mode.")}</p>` : ""}
      <nav class="fdai-account-links" aria-label="${tUi("계정 작업", "Account actions")}">${links.join("")}</nav>
    `;
  }

  function renderAccountMenu() {
    const trigger = document.getElementById("fdaiAccountTrigger");
    const panel = document.getElementById("fdaiAccountPanel");
    if (!trigger || !panel) return;
    const view = accountView();
    const label = `${tUi("계정 메뉴", "Account menu")}: ${view.name}`;
    trigger.setAttribute("aria-label", label);
    trigger.title = view.username || view.name;
    trigger.innerHTML = `
      <span class="fdai-account-copy" data-i18n-skip>
        <strong>${escapeShellHtml(view.name)}</strong>
        ${view.username ? `<small>${escapeShellHtml(view.username)}</small>` : ""}
      </span>
      ${accountAvatarHtml(view, "")}`;
    const hadFocus = panel.contains(document.activeElement);
    panel.innerHTML = accountPanelHtml(view);
    if (hadFocus) document.getElementById("fdaiAccountTitle")?.focus();
  }

  async function loadAccountSelf() {
    const before = `${accountState}:${JSON.stringify(accountSelf)}`;
    try {
      const resp = await fetch(ACCOUNT_SELF_URL, { cache: "no-store", headers: { accept: "application/json" } });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      accountSelf = await resp.json();
      accountState = "ready";
    } catch (_e) {
      // Never keep showing an earlier account once the server stops confirming it.
      accountSelf = null;
      accountState = "error";
    }
    if (`${accountState}:${JSON.stringify(accountSelf)}` !== before) renderAccountMenu();
    loadAccountPhoto();
  }

  // The server returns 204 when there is no photo; the avatar then keeps the initials.
  async function loadAccountPhoto() {
    const principal = (accountSelf && accountSelf.principal) || {};
    const owner = principal.photo_url === ACCOUNT_PHOTO_URL ? String(principal.subject_id || "") : "";
    if (accountPhoto.owner !== owner) {
      if (accountPhoto.src) URL.revokeObjectURL(accountPhoto.src);
      accountPhoto = { owner, src: "" };
    }
    if (!owner || accountPhoto.src) return;
    try {
      const resp = await fetch(ACCOUNT_PHOTO_URL, { cache: "no-store" });
      const blob = resp.status === 200 ? await resp.blob() : null;
      if (!blob || !/^image\/(?:jpeg|png)$/.test(blob.type) || accountPhoto.owner !== owner || accountPhoto.src) return;
      const src = URL.createObjectURL(blob);
      const probe = new Image();
      probe.src = src;
      const readable = await probe.decode().then(() => true, () => false);
      if (!readable || accountPhoto.owner !== owner || accountPhoto.src) {
        URL.revokeObjectURL(src);
        return;
      }
      accountPhoto.src = src;
      renderAccountMenu();
    } catch (_e) { /* keep the initials */ }
  }

  function initAccountMenu() {
    const panel = document.getElementById("fdaiAccountPanel");
    if (!panel) return;
    renderAccountMenu();
    panel.addEventListener("toggle", (ev) => { if (ev.newState === "open") loadAccountSelf(); });
    panel.addEventListener("click", (ev) => {
      if (ev.target instanceof Element && ev.target.closest("[data-account-retry]")) loadAccountSelf();
    });
    window.addEventListener("fdai:locale-change", renderAccountMenu);
    loadAccountSelf();
  }

