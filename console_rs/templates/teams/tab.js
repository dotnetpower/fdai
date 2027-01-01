// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The page that a Teams app opens: it signs the person in and then shows the chat in the same place.
// It holds no data, because it opens before the sign-in.
(function () {
  "use strict";
  const SIGNED_IN = "signed_in";
  const query = new URLSearchParams(location.search);
  const box = document.getElementById("tt");
  const teams = window.microsoftTeams;
  const PREFERENCES = "fdai-console-browser-prefs";
  const preferences = () => { try { return JSON.parse(localStorage.getItem(PREFERENCES)) || {}; } catch (_error) { return {}; } };
  // The language that the person chose here, then a Korean browser. Teams itself is asked later.
  const chosen = preferences().lang;
  const koreanBrowser = /^ko\b/i.test((navigator.languages && navigator.languages[0]) || navigator.language || "");
  let korean = chosen === "ko" || (chosen !== "en" && koreanBrowser);
  let paint = () => {};
  const t = (ko, en) => (korean ? ko : en);

  function view(draw) {
    paint = draw;
    draw();
  }

  function show(title, text, buttons) {
    document.documentElement.lang = korean ? "ko" : "en";
    const heading = document.createElement("h1");
    heading.textContent = title;
    const body = document.createElement("p");
    body.textContent = text;
    box.replaceChildren(heading, body, ...(buttons || []).map(([label, run], index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      if (index === 0) button.className = "main";
      button.addEventListener("click", run);
      return button;
    }), languageButton());
  }

  function languageButton() {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "language";
    button.lang = korean ? "en" : "ko";
    button.textContent = korean ? "English" : "한국어";
    button.addEventListener("click", () => {
      korean = !korean;
      try { localStorage.setItem(PREFERENCES, JSON.stringify({ ...preferences(), lang: korean ? "ko" : "en" })); } catch (_error) { /* The choice then lasts until the page closes. */ }
      paint();
      box.querySelector(".language").focus();
    });
    return button;
  }

  const openOutside = () => [t("새 창에서 채팅 열기", "Open the chat in a new window"), () => window.open("/chat", "_blank", "noopener")];
  const signInButton = () => [t("Microsoft 계정으로 로그인", "Sign in with Microsoft"), signIn];

  // "in", "out" or "no_role". The sign-in service answers a script without a session with a plain refusal.
  async function session() {
    try {
      const answer = await fetch("/api/v1/auth/self", { cache: "no-store", redirect: "manual", headers: { Accept: "application/json", "X-Requested-With": "XMLHttpRequest" } });
      const self = answer.ok ? await answer.json() : {};
      if (!self.authenticated) return "out";
      return self.can_access_console ? "in" : "no_role";
    } catch (_error) {
      return "out";
    }
  }

  function openChat() {
    // The chat page hides the Console menu while this mark is there.
    try { sessionStorage.setItem("fdai-in-teams", "1"); } catch (_error) { /* The chat then shows its menu. */ }
    location.replace(`/chat?lang=${korean ? "ko" : "en"}`);
  }

  function noRole() {
    view(() => show(t("콘솔 권한이 없습니다", "No access to the Console"),
      t("새 창에서 콘솔을 열어 권한을 요청해 주세요.", "Open the Console in a new window and request access."), [openOutside()]));
  }

  async function signIn() {
    view(() => show(t("로그인 중", "Signing in"), t("열린 창에서 로그인을 마쳐 주세요.", "Finish the sign-in in the window that opened.")));
    try {
      const back = encodeURIComponent("/teams?done=1");
      await teams.authentication.authenticate({ url: `${location.origin}/.auth/login/aad?post_login_redirect_uri=${back}`, width: 600, height: 640 });
    } catch (_error) {
      // A window that was closed by hand can still have finished the sign-in.
      if (await session() === "in") return openChat();
      view(() => show(t("로그인을 마치지 못했습니다", "The sign-in did not finish"),
        t("이 콘솔이 속한 조직의 계정으로 다시 로그인해 주세요. Teams 계정과 다르면 '다른 계정 사용'을 누르세요.", "Sign in again with an account of this Console's organization. If your Teams account is a different one, choose \"Use another account\"."), [signInButton(), openOutside()]));
      return;
    }
    const now = await session();
    if (now === "in") return openChat();
    if (now === "no_role") return noRole();
    // The sign-in worked, but the browser keeps its cookie away from a page inside another site.
    view(() => show(t("Teams 안에서 열 수 없습니다", "The chat cannot open inside Teams"),
      t("InPrivate 창이거나 쿠키가 막혀 있습니다. 일반 창에서 Teams를 열거나, 채팅을 새 창에서 여세요.", "This is an InPrivate window, or cookies are blocked. Open Teams in a normal window, or open the chat in a new window."), [openOutside(), signInButton()]));
  }

  function follow(context) {
    const app = (context && context.app) || {};
    if (!chosen && !koreanBrowser && app.locale) korean = /^ko\b/i.test(app.locale);
    const dark = app.theme === "dark" || app.theme === "contrast";
    if (dark) document.documentElement.setAttribute("data-theme", "dark");
    try { localStorage.setItem("fdai-mockup-theme", dark ? "dark" : "light"); } catch (_error) { /* The chat then keeps its own colors. */ }
  }

  async function start() {
    const inTeams = await Promise.race([
      teams.app.initialize().then(() => true, () => false),
      new Promise((done) => setTimeout(done, 8000, false))
    ]);
    if (query.has("done")) {
      view(() => show(t("로그인했습니다", "Signed in"), t("이 창을 닫고 Teams로 돌아가세요.", "Close this window and go back to Teams.")));
      if (inTeams) teams.authentication.notifySuccess(SIGNED_IN);
      return;
    }
    if (!inTeams) {
      if (window.parent === window) location.replace("/chat");
      else view(() => show(t("Teams와 연결하지 못했습니다", "No connection to Teams"), t("새 창에서 채팅을 열 수 있습니다.", "You can open the chat in a new window."), [openOutside()]));
      return;
    }
    follow(await teams.app.getContext().catch(() => null));
    const now = await session();
    if (now === "in") return openChat();
    if (now === "no_role") return noRole();
    view(() => show(t("FDAI 채팅", "FDAI chat"), t("회사 Microsoft 계정으로 로그인하면 여기서 바로 물어볼 수 있습니다.", "Sign in with your work account to ask FDAI here."), [signInButton(), openOutside()]));
  }

  start();
})();
