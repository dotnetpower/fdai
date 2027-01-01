// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Inside Microsoft Teams only the chat opens. Teams has its own menu, and no other page of the Console
// may be shown in its frame, so every link to another page opens a new window.
(function () {
  "use strict";
  try {
    if (window.parent === window || sessionStorage.getItem("fdai-in-teams") !== "1") return;
  } catch (_error) {
    return;
  }
  document.documentElement.setAttribute("data-in-teams", "1");
  const leaves = (url) => /^https?:$/.test(url.protocol) && !(url.origin === location.origin && url.pathname === "/chat");
  function open(url) {
    // The sign-in needs its own window, which only the start page can open.
    if (url.origin === location.origin && url.pathname.startsWith("/.auth/")) location.replace("/teams");
    else window.open(url.href, "_blank", "noopener");
  }
  document.addEventListener("click", (event) => {
    const link = event.target instanceof Element && event.target.closest("a[href]");
    if (!link || link.hasAttribute("download")) return;
    const url = new URL(link.href, location.href);
    if (!leaves(url)) return;
    event.preventDefault();
    event.stopPropagation();
    open(url);
  }, true);
  // The menu with the language button is hidden here, so the chat has its own.
  document.addEventListener("DOMContentLoaded", () => {
    const before = document.getElementById("cdThreadSearchToggleBtn");
    const words = window.fdaiV1I18n;
    if (!before || !words) return;
    const button = document.createElement("button");
    button.type = "button";
    button.id = "cdTeamsLanguage";
    button.className = "cd-icon-toggle";
    button.setAttribute("data-i18n-skip", "");
    const name = () => {
      const english = words.getLang() === "en";
      button.lang = english ? "ko" : "en";
      button.textContent = english ? "한국어" : "English";
    };
    button.addEventListener("click", () => words.setLang(words.getLang() === "en" ? "ko" : "en"));
    window.addEventListener("fdai:locale-change", name);
    name();
    before.before(button);
  });
  // Buttons that change the address themselves.
  if (window.navigation) window.navigation.addEventListener("navigate", (event) => {
    const url = new URL(event.destination.url);
    const start = url.origin === location.origin && url.pathname === "/teams";
    if (!leaves(url) || start || event.downloadRequest !== null || !event.cancelable) return;
    event.preventDefault();
    open(url);
  });
})();
