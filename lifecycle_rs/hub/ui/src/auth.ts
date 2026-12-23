import {
  BrowserAuthError, InteractionRequiredAuthError, PublicClientApplication,
  type AccountInfo,
} from "@azure/msal-browser";
import "./auth.css";
import { mountAuthNebula } from "./login-nebula";

export type EntraDetectedAccount = {
  principal: string;
  tenant_id: string;
  tenant_label: string;
  is_default: boolean;
};

export type EntraActiveSession = {
  principal: string;
  display_name: string;
  tenant_id: string;
  auth_method: "entra-workstation" | "entra-msal-pkce" | "entra-remote-jwt";
  signed_in_at: string;
};

export type EntraSessionStatus = {
  authenticated: boolean;
  actor: string;
  session: EntraActiveSession | null;
  detected_accounts: EntraDetectedAccount[];
};

let authorization: (() => Promise<string>) | undefined;
let activeMsalClient: PublicClientApplication | null = null;
let activeMsalOrigin: string | null = null;
let currentEntraSession: EntraSessionStatus | null = null;
let disposeAuthNebula: (() => void) | null = null;
const entraListeners = new Set<() => void>();

function ensureAuthNebula(): void {
  if (disposeAuthNebula || typeof document === "undefined") return;
  disposeAuthNebula = mountAuthNebula(document);
}

function clearAuthNebula(): void {
  if (!disposeAuthNebula) return;
  disposeAuthNebula();
  disposeAuthNebula = null;
}

export function isRemoteMsalSession(): boolean {
  return activeMsalClient !== null;
}

export async function signOutEntraMsal(): Promise<void> {
  if (!activeMsalClient) return;
  const account = activeMsalClient.getActiveAccount() ?? activeMsalClient.getAllAccounts()[0];
  setEntraSession(null);
  authorization = undefined;
  await activeMsalClient.logoutRedirect({
    account: account ?? null,
    postLogoutRedirectUri: activeMsalOrigin ?? window.location.origin,
  });
}

export function getEntraSession(): EntraSessionStatus | null {
  return currentEntraSession;
}

export function setEntraSession(next: EntraSessionStatus | null): void {
  currentEntraSession = next;
  for (const listener of entraListeners) {
    listener();
  }
}

export function subscribeEntraSession(listener: () => void): () => void {
  entraListeners.add(listener);
  return () => {
    entraListeners.delete(listener);
  };
}

export async function refreshEntraSession(): Promise<EntraSessionStatus | null> {
  if (currentEntraSession?.session?.auth_method === "entra-msal-pkce") {
    return currentEntraSession;
  }
  try {
    const response = await authenticatedFetch("/v1/auth/session", {
      cache: "no-store",
      signal: AbortSignal.timeout(5_000),
    });
    if (!response.ok) return currentEntraSession;
    const raw: unknown = await response.json();
    if (
      typeof raw === "object" &&
      raw !== null &&
      typeof (raw as EntraSessionStatus).authenticated === "boolean" &&
      Array.isArray((raw as EntraSessionStatus).detected_accounts)
    ) {
      setEntraSession(raw as EntraSessionStatus);
    }
    return currentEntraSession;
  } catch {
    return currentEntraSession;
  }
}

export async function requestEntraLogin(payload: {
  mode: "workstation" | "msal_account";
  principal?: string;
  display_name?: string;
  tenant_id?: string;
  client_id?: string;
}): Promise<EntraSessionStatus> {
  const response = await authenticatedFetch("/auth/entra/login", {
    method: "POST",
    cache: "no-store",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(10_000),
  });
  const body = (await response.json().catch(() => ({}))) as Record<string, unknown>;
  if (!response.ok) {
    const message =
      typeof body.error === "string" && body.error.trim()
        ? body.error
        : `Entra ID sign-in failed (${response.status}).`;
    throw new Error(message);
  }
  const next = body as EntraSessionStatus;
  setEntraSession(next);
  return next;
}

export async function requestEntraLogout(): Promise<EntraSessionStatus> {
  const response = await authenticatedFetch("/auth/entra/logout", {
    method: "POST",
    cache: "no-store",
    signal: AbortSignal.timeout(5_000),
  });
  const body = (await response.json().catch(() => ({}))) as Record<string, unknown>;
  if (!response.ok) {
    const message =
      typeof body.error === "string" && body.error.trim()
        ? body.error
        : `Entra ID sign-out failed (${response.status}).`;
    throw new Error(message);
  }
  const next = body as unknown as EntraSessionStatus;
  setEntraSession(next);
  return next;
}

async function runtimeProbe(path: "/healthz" | "/readyz"): Promise<unknown> {
  try {
    const response = await fetch(path, {
      cache: "no-store", signal: AbortSignal.timeout(5000),
    });
    if (!response.ok) return null;
    return await response.json();
  } catch (error) {
    if (error instanceof TypeError || error instanceof SyntaxError ||
        (error instanceof DOMException &&
          ["AbortError", "TimeoutError"].includes(error.name))) {
      console.warn("Hub runtime probe unavailable.", path);
      return null;
    }
    throw error;
  }
}

const REDIRECT_GUARD_KEY = "fdai.hub.auth.redirect-at";
const REDIRECT_GUARD_MS = 60_000;
// The Hub forbids framing (frame-ancestors 'none'), so MSAL's hidden-iframe renewal can only
// time out. Renew by top-level redirect instead.
const REDIRECT_ERROR_CODES = new Set(["monitor_window_timeout", "hash_empty_error", "no_account_error"]);

function needsInteractiveRenewal(error: unknown): boolean {
  return error instanceof InteractionRequiredAuthError ||
    (error instanceof BrowserAuthError && REDIRECT_ERROR_CODES.has(error.errorCode));
}

async function acquireAccessToken(
  client: PublicClientApplication, account: AccountInfo, scopes: string[],
): Promise<string> {
  try {
    const token = await client.acquireTokenSilent({ account, scopes });
    return `Bearer ${token.accessToken}`;
  } catch (error) {
    if (!needsInteractiveRenewal(error)) throw error;
    const last = Number(sessionStorage.getItem(REDIRECT_GUARD_KEY) ?? "0");
    if (Date.now() - last < REDIRECT_GUARD_MS) throw error;
    sessionStorage.setItem(REDIRECT_GUARD_KEY, String(Date.now()));
    await client.acquireTokenRedirect({ account, scopes });
    return new Promise<string>(() => undefined);
  }
}

function readAuthLocale(): "en" | "ko" {
  try {
    const saved =
      localStorage.getItem("fdai-lifecycle-hub-locale") ??
      localStorage.getItem("fdai-release-hub-locale");
    if (saved === "ko" || saved === "en") return saved;
  } catch {
    // Ignore storage access errors
  }
  return "en";
}

function writeAuthLocale(next: "en" | "ko"): void {
  try {
    localStorage.setItem("fdai-lifecycle-hub-locale", next);
  } catch {
    // Ignore storage access errors
  }
}

function readAuthTheme(): "light" | "dark" {
  try {
    const saved = localStorage.getItem("fdai-hub-theme");
    if (saved === "dark" || saved === "light") return saved;
  } catch {
    // Ignore storage access errors
  }
  if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return "light";
}

function applyAuthTheme(next: "light" | "dark"): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.theme = next;
  }
  try {
    localStorage.setItem("fdai-hub-theme", next);
  } catch {
    // Ignore storage access errors
  }
}

function createMicrosoftLogoSvg(): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("width", "18");
  svg.setAttribute("height", "18");
  svg.setAttribute("viewBox", "0 0 21 21");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "auth-ms-icon");
  const rects: [string, string, string][] = [
    ["1", "1", "#f25022"],
    ["11", "1", "#7fba00"],
    ["1", "11", "#00a4ef"],
    ["11", "11", "#ffb900"],
  ];
  for (const [x, y, fill] of rects) {
    const r = document.createElementNS(ns, "rect");
    r.setAttribute("x", x);
    r.setAttribute("y", y);
    r.setAttribute("width", "9");
    r.setAttribute("height", "9");
    r.setAttribute("rx", "1");
    r.setAttribute("fill", fill);
    svg.appendChild(r);
  }
  return svg;
}

function createThemeIconSvg(): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("width", "15");
  svg.setAttribute("height", "15");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.7");
  svg.setAttribute("aria-hidden", "true");
  const c = document.createElementNS(ns, "circle");
  c.setAttribute("cx", "10");
  c.setAttribute("cy", "10");
  c.setAttribute("r", "5.5");
  const p = document.createElementNS(ns, "path");
  p.setAttribute("d", "M10 4.5v11a5.5 5.5 0 000-11z");
  p.setAttribute("fill", "currentColor");
  svg.append(c, p);
  return svg;
}

function renderEntraSignInScreen(
  root: HTMLElement,
  onSignIn: (onFailure: () => void) => void,
): void {
  const isLifecycle = typeof document !== "undefined" && /lifecycle/i.test(document.title);
  const productName = isLifecycle ? "FDAI Lifecycle Hub" : "FDAI Release Hub";
  let locale: "en" | "ko" = readAuthLocale();
  let theme: "light" | "dark" = readAuthTheme();
  let signingIn = false;
  let errorMsg = "";

  applyAuthTheme(theme);
  ensureAuthNebula();

  const renderScreen = () => {
    const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
    root.replaceChildren();
    root.classList.add("auth-shell", "auth-shell-entra");
    root.classList.remove("auth-shell-page");
    root.setAttribute("lang", locale);

    const card = document.createElement("main");
    card.className = "auth-card-inner";
    card.setAttribute("aria-labelledby", "auth-card-title");

    // Top bar: brand lockup + language/theme controls
    const topBar = document.createElement("div");
    topBar.className = "auth-card-top";

    const brand = document.createElement("div");
    brand.className = "auth-brand";
    const logoWrap = document.createElement("span");
    logoWrap.className = "auth-logo-frame";
    const logo = document.createElement("img");
    logo.src = "/brand/fdai-logo.png";
    logo.alt = "FDAI";
    logo.width = 24;
    logo.height = 24;
    logoWrap.appendChild(logo);

    const brandText = document.createElement("div");
    brandText.className = "auth-brand-text";
    const brandTitle = document.createElement("strong");
    brandTitle.textContent = productName;
    const brandSub = document.createElement("span");
    brandSub.textContent = isLifecycle
      ? t("Lifecycle Control Plane", "라이프사이클 컨트롤 플레인")
      : t("Release Control Plane", "릴리스 컨트롤 플레인");
    brandText.append(brandTitle, brandSub);
    brand.append(logoWrap, brandText);

    const controls = document.createElement("div");
    controls.className = "auth-top-controls";

    const langGroup = document.createElement("div");
    langGroup.className = "auth-lang-group";
    langGroup.setAttribute("role", "group");
    langGroup.setAttribute("aria-label", t("Language", "언어 선택"));
    for (const [code, label] of [["en", "EN"], ["ko", "한국어"]] as const) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = locale === code ? "auth-lang-btn is-active" : "auth-lang-btn";
      btn.setAttribute("aria-pressed", String(locale === code));
      btn.textContent = label;
      btn.onclick = () => {
        locale = code;
        writeAuthLocale(code);
        renderScreen();
      };
      langGroup.appendChild(btn);
    }

    const themeBtn = document.createElement("button");
    themeBtn.type = "button";
    themeBtn.className = "auth-icon-btn";
    themeBtn.setAttribute(
      "aria-label",
      theme === "dark" ? t("Switch to light theme", "라이트 테마로 전환") : t("Switch to dark theme", "다크 테마로 전환"),
    );
    themeBtn.appendChild(createThemeIconSvg());
    themeBtn.onclick = () => {
      theme = theme === "dark" ? "light" : "dark";
      applyAuthTheme(theme);
      renderScreen();
    };

    controls.append(langGroup, themeBtn);
    topBar.append(brand, controls);

    // Status pill
    const badgeRow = document.createElement("div");
    badgeRow.className = "auth-badge-row";
    const pill = document.createElement("span");
    pill.className = "auth-status-pill";
    const dot = document.createElement("span");
    dot.className = "auth-status-dot";
    dot.setAttribute("aria-hidden", "true");
    const pillText = document.createElement("span");
    pillText.textContent = t("Microsoft Entra ID · Protected", "Microsoft Entra ID · 인증 보호");
    pill.append(dot, pillText);
    badgeRow.appendChild(pill);

    // Heading & subtitle
    const title = document.createElement("h1");
    title.id = "auth-card-title";
    title.className = "auth-title";
    title.textContent = t(`Sign in to ${productName}`, `${productName} 로그인`);

    const note = document.createElement("p");
    note.className = "auth-subtitle";
    note.textContent = isLifecycle
      ? t(
          "Authenticate with an approved Microsoft Entra ID operator account to manage installations, signed updates, and lifecycle governance.",
          "승인된 Microsoft Entra ID 운영자 계정으로 로그인해 설치 환경, 서명 업데이트, 라이프사이클 거버넌스를 안전하게 관리하세요.",
        )
      : t(
          "Authenticate with an approved Microsoft Entra ID operator account to manage signed releases, Stencil profiles, and trust keys.",
          "승인된 Microsoft Entra ID 운영자 계정으로 로그인해 서명 릴리스, Stencil 프로필, 신뢰 키를 안전하게 관리하세요.",
        );

    // Primary Entra ID CTA
    const button = document.createElement("button");
    button.type = "button";
    button.className = "auth-primary-btn";
    button.disabled = signingIn;
    button.appendChild(createMicrosoftLogoSvg());
    const btnLabel = document.createElement("span");
    btnLabel.textContent = signingIn
      ? t("Redirecting to Microsoft Entra ID...", "Microsoft Entra ID로 이동 중...")
      : t("Sign in with Microsoft Entra ID", "Microsoft Entra ID로 로그인");
    button.appendChild(btnLabel);
    button.onclick = () => {
      if (signingIn) return;
      signingIn = true;
      errorMsg = "";
      renderScreen();
      onSignIn(() => {
        signingIn = false;
        errorMsg = t(
          "Sign-in could not be initiated. Verify the Entra ID app registration and try again.",
          "로그인을 시작할 수 없습니다. Entra ID 앱 등록 설정을 확인한 뒤 다시 시도해 주세요.",
        );
        renderScreen();
      });
    };

    // Error alert if any
    const errEl = document.createElement("p");
    errEl.className = "auth-error";
    errEl.setAttribute("role", "alert");
    errEl.textContent = errorMsg;

    // The sign-in gate only exists in the remote-development profile; say so before sign-in.
    const trustNote = document.createElement("p");
    trustNote.className = "auth-footnote";
    trustNote.textContent = t(
      "Remote development profile. This is not a production trust root.",
      "원격 개발 프로필입니다. 프로덕션 신뢰 루트가 아닙니다.",
    );

    card.append(topBar, badgeRow, title, note, button, trustNote);
    if (errorMsg) card.appendChild(errEl);
    root.appendChild(card);
  };

  renderScreen();
}

/** Access tokens stay in MSAL's session cache, never URLs, local configuration, or UI output. */
export async function initializeAuth(root: HTMLElement): Promise<boolean> {
  const response = await fetch("/auth/config", { cache: "no-store", signal: AbortSignal.timeout(10_000) });
  if (!response.ok) throw new Error("Authentication configuration unavailable.");
  const config: unknown = await response.json();
  if (typeof config !== "object" || config === null || !("profile" in config)) {
    throw new Error("Invalid authentication configuration.");
  }
  if (config.profile === "local-development") {
    clearAuthNebula();
    root?.classList?.remove("auth-shell", "auth-shell-entra", "auth-shell-page");
    if ("entra" in config && typeof config.entra === "object" && config.entra !== null) {
      setEntraSession(config.entra as EntraSessionStatus);
    }
    return true;
  }
  if (config.profile === "remote-unconfigured") {
    if (!("origin" in config) || config.origin !== window.location.origin ||
        !("product" in config) || !["release", "lifecycle"].includes(String(config.product))) {
      throw new Error("Invalid standalone Hub configuration.");
    }
    authorization = undefined;
    root.replaceChildren();
    root.classList.add("auth-shell");
    const title = document.createElement("h1");
    title.textContent = config.product === "release" ? "FDAI Release Hub" : "FDAI Lifecycle Hub";
    const note = document.createElement("p");
    note.textContent = "Operator sign-in is not configured. Management APIs are unavailable. " +
      "This page reports runtime status only; management functionality is not ready.";
    const status = document.createElement("p");
    status.setAttribute("role", "status");
    status.textContent = "Checking this Hub's runtime...";
    root.append(title, note, status);
    const [healthBody, readyBody] = await Promise.all([
      runtimeProbe("/healthz"),
      runtimeProbe("/readyz"),
    ]);
    const alive = typeof healthBody === "object" && healthBody !== null &&
      "status" in healthBody && ["ok", "healthy"].includes(String(healthBody.status));
    const available = typeof readyBody === "object" && readyBody !== null &&
      "status" in readyBody && readyBody.status === "ready";
    status.textContent = `${alive ? "API process responding" : "API health unavailable"}. ` +
      `${available ? "Database schema ready" : "Database readiness unavailable"}. ` +
      "Anonymous management API access is not enabled.";
    return false;
  }
  if (config.profile !== "remote-development" ||
      !("clientId" in config) || typeof config.clientId !== "string" ||
      !("authority" in config) || typeof config.authority !== "string" ||
      !("scope" in config) || typeof config.scope !== "string" ||
      !("origin" in config) || config.origin !== window.location.origin) {
    throw new Error("Invalid remote authentication configuration.");
  }
  const client = new PublicClientApplication({
    auth: { clientId: config.clientId, authority: config.authority, redirectUri: config.origin },
    cache: { cacheLocation: "sessionStorage" },
  });
  await client.initialize();
  const result = await client.handleRedirectPromise();
  const accounts = client.getAllAccounts();
  const account = result?.account ?? (accounts.length === 1 ? accounts[0] : undefined);
  const scopes = [config.scope];
  if (!account) {
    renderEntraSignInScreen(root, (onFailure) => {
      void client.loginRedirect({ scopes, prompt: "select_account" }).catch(() => {
        onFailure();
      });
    });
    return false;
  }
  clearAuthNebula();
  root?.classList?.remove("auth-shell", "auth-shell-entra", "auth-shell-page");
  activeMsalClient = client;
  activeMsalOrigin = config.origin;
  client.setActiveAccount(account);
  const principal = (account as { username?: string; localAccountId?: string; homeAccountId?: string }).username
    || (account as { localAccountId?: string }).localAccountId
    || account.homeAccountId;
  if (principal) {
    const displayName = (account as { name?: string }).name || principal;
    const tenantId = (account as { tenantId?: string }).tenantId || "";
    setEntraSession({
      authenticated: true,
      actor: principal,
      session: {
        principal,
        display_name: displayName,
        tenant_id: tenantId,
        auth_method: "entra-msal-pkce",
        signed_in_at: new Date().toISOString(),
      },
      detected_accounts: [],
    });
  }
  authorization = () => acquireAccessToken(client, account, scopes);
  return true;
}

export async function authenticatedFetch(path: string, init?: RequestInit): Promise<Response> {
  const headers = new Headers(init?.headers);
  if (authorization) headers.set("Authorization", await authorization());
  return fetch(path, { ...init, headers });
}

export function showAuthFailure(root: HTMLElement): void {
  root.textContent = "Authentication is unavailable. Review the Hub configuration and sign in again.";
  root.setAttribute("role", "alert");
}
