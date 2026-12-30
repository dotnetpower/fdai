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
  // Buttons that change the address themselves.
  if (window.navigation) window.navigation.addEventListener("navigate", (event) => {
    const url = new URL(event.destination.url);
    const start = url.origin === location.origin && url.pathname === "/teams";
    if (!leaves(url) || start || event.downloadRequest !== null || !event.cancelable) return;
    event.preventDefault();
    open(url);
  });
})();
