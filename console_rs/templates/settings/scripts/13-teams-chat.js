// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Integrations > Teams: open the Console chat inside Teams. One switch and the file that a Teams administrator uploads. */
(function () {
  "use strict";
  const API = "/api/v1/settings/environment/variables";
  const SETTING = "FDAI_CONSOLE_TEAMS_TAB";
  const byId = (id) => document.getElementById(id);
  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : document.documentElement.lang === "en" ? en : ko);
  let state = null; // { on, writable, locked } or { problem }
  let busy = false;

  function say(text, tone = "") {
    const note = byId("slTeamsChatNote");
    note.textContent = text;
    note.dataset.tone = tone;
  }

  function render() {
    const known = Boolean(state && !state.problem);
    const on = known && state.on;
    byId("slTeamsChatState").textContent = !state ? t("확인 중", "Checking") : !known ? t("확인하지 못함", "Not known") : on ? t("켜짐", "On") : t("꺼짐", "Off");
    if (known) window.fdaiConnect?.setState("teams", { twoway: on ? { text: t("켜짐", "On"), tone: "live" } : null });
    byId("slTeamsChatMark").textContent = on ? "✓" : "1";
    const button = byId("slTeamsChatSwitch");
    button.textContent = on ? t("끄기", "Turn off") : t("켜기", "Turn on");
    button.classList.toggle("cs-btn-accent", known && !on);
    button.disabled = busy || !known || !state.writable || state.locked;
    // Teams opens only https addresses, so a Console on this computer has no app file.
    const secure = location.protocol === "https:";
    const file = byId("slTeamsChatFile");
    file.hidden = !(on && secure);
    if (on && secure) file.href = "/api/v1/settings/teams-app";
    byId("slTeamsChatFileNote").textContent = !secure
      ? t("https 주소로 여는 콘솔에서 받을 수 있습니다. 이 컴퓨터의 콘솔은 Teams에서 열 수 없습니다.", "Available on a Console with an https address. Teams cannot open the Console of this computer.")
      : on ? t("이 콘솔의 주소가 들어 있는 파일입니다.", "The file holds the address of this Console.") : t("먼저 켜야 받을 수 있습니다.", "Turn it on first.");
    for (const step of document.querySelectorAll("[data-teams-chat-later]")) step.classList.toggle("is-waiting", !on);
  }

  async function load() {
    try {
      const answer = await fetch(API, { headers: { Accept: "application/json" }, cache: "reload" });
      const data = await answer.json();
      const item = answer.ok && data.settings.find((s) => s.name === SETTING);
      if (!item) throw new Error("no_setting");
      const value = item.saved_value ?? item.deployment_value ?? item.default ?? "";
      state = {
        on: ["1", "true", "on", "yes"].includes(String(value).toLowerCase()),
        writable: Boolean(data.writable),
        locked: item.lock === "locked_by_deployment"
      };
      say(state.locked ? t("배포 설정이 이 값을 정합니다.", "The deployment sets this value.")
        : !state.writable ? t("소유자(Owner)만 바꿀 수 있습니다.", "Only an Owner can change this.") : "");
    } catch (_error) {
      state = { problem: true };
      say(t("상태를 불러오지 못했습니다. 화면을 새로 고치세요.", "The state could not be read. Reload the page."), "bad");
    }
    render();
  }

  async function change() {
    const on = !state.on;
    busy = true;
    say(t("저장 중", "Saving"));
    render();
    let answer = null;
    try {
      answer = await fetch(API, {
        method: "PATCH",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ name: SETTING, value: on ? "1" : "0" })
      });
    } catch (_error) { /* Said below. */ }
    busy = false;
    if (!answer?.ok) {
      say([401, 403].includes(answer?.status) ? t("소유자(Owner) 권한으로 로그인해야 바꿀 수 있습니다.", "Sign in with the Owner role to change this.")
        : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "Not saved. Try again in a moment."), "bad");
      return render();
    }
    await load();
    if (state.on === on) say(on ? t("켰습니다. 1분 안에 적용됩니다.", "Turned on. It applies within a minute.") : t("껐습니다. 1분 안에 Teams에서 열리지 않습니다.", "Turned off. Within a minute it no longer opens in Teams."));
  }

  document.addEventListener("DOMContentLoaded", () => {
    const card = byId("slTeamsChat");
    if (!card) return;
    render();
    byId("slTeamsChatSwitch").addEventListener("click", change);
    window.addEventListener("fdai:locale-change", render);
    // The list of settings is read when the card comes into view for the first time.
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      seen.disconnect();
      load();
    });
    seen.observe(card);
  });
})();
