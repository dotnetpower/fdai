// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Site Login Screen Visual Capture & Health/Security Inspection Panel (Operational Reports section 08)
(function () {
  "use strict";

  function isEnLocale() {
    var lang = (document.documentElement && document.documentElement.getAttribute("lang")) || "ko";
    return String(lang).toLowerCase().indexOf("en") === 0;
  }

  function tSite(ko, en) {
    if (window.fdaiV1I18n && window.fdaiV1I18n.t) return window.fdaiV1I18n.t(ko, en);
    return isEnLocale() ? en : ko;
  }

  function el(tag, attrs, text) {
    var node = document.createElement(tag);
    if (attrs) {
      Object.keys(attrs).forEach(function (k) {
        if (attrs[k] !== undefined && attrs[k] !== null) {
          node.setAttribute(k, String(attrs[k]));
        }
      });
    }
    if (text !== undefined && text !== null) {
      node.textContent = String(text);
    }
    return node;
  }

  function setStatusBar(bar, text, isErr) {
    if (!bar) return;
    if (!text) {
      bar.hidden = true;
      bar.textContent = "";
      return;
    }
    bar.hidden = false;
    bar.textContent = text;
    bar.style.borderColor = isErr ? "var(--sig-sec)" : "";
  }

  var SITE_WORDS = {
    name: function (item) {
      // The deployed name says it all; the rest of the label only describes the site.
      return String(tSite(item.display_name_ko || item.site_id, item.display_name_en || item.site_id)).split(" · ")[0].replace(/\s*\((Azure 식별 사이트|Azure Discovered Site)\)$/, "");
    },
    // The picture is a file of the server, which can be gone while its record is still there.
    picture: function (item) {
      var img = el("img", { src: item.screenshot_api_url, alt: tSite(SITE_WORDS.name(item) + " 로그인 화면 캡처", SITE_WORDS.name(item) + " login capture"), loading: "lazy" });
      img.addEventListener("error", function () { img.replaceWith(el("small", null, tSite("저장된 사진을 찾지 못했습니다. 다시 점검하세요.", "The stored picture is gone. Check again."))); });
      return img;
    },
    badge: function (item) {
      var found = (item.findings || []).length;
      if (item.status === "healthy") return { text: tSite("정상", "Healthy"), tone: "live" };
      if (!item.http_status) return { text: tSite("접속 안 됨", "No answer"), tone: "sec" };
      return { text: found ? tSite("문제 " + found + "건", found + (found === 1 ? " problem" : " problems")) : tSite(item.status_label_ko || "확인 필요", item.status_label_en || "To check"), tone: item.status === "warning" ? "sre" : "sec" };
    },
    failure: function (state) { return humanizeCaptureFailure(state); }
  };

  function humanizeCaptureFailure(rawState) {
    var low = String(rawState || "unavailable").trim().toLowerCase();
    if (low.indexOf("chromium_capture_timeout") !== -1) return tSite("응답이 늦어 화면을 찍지 못했습니다", "The page answered too late for a picture");
    if (low.indexOf("chromium_not_found") !== -1 || low.indexOf("browser_unavailable") !== -1) return tSite("화면을 찍을 브라우저가 없습니다", "There is no browser to take the picture");
    if (low.indexOf("capture_failed") === 0) return tSite("화면을 찍지 못했습니다", "The picture could not be taken");
    return tSite("아직 찍지 않았습니다", "No picture yet");
  }

  var lastData = null;

  function renderSnapshot(data) {
    var grid = document.getElementById("evSiteLoginGrid");
    var badge = document.getElementById("evSiteLoginSummaryBadge");
    var hint = document.getElementById("evSiteLoginHint");
    if (!grid) return;

    while (grid.firstChild) {
      grid.removeChild(grid.firstChild);
    }

    var items = Array.isArray(data && data.items) ? data.items : [];
    var healthy = Number((data && data.healthy_count) || 0);
    var warning = Number((data && data.warning_count) || 0);
    var issues = Number((data && data.issue_count) || 0);

    lastData = data;
    if (badge) {
      badge.className = "cs-badge " + (issues > 0 ? "tone-sec" : (items.length > 0 ? "tone-live" : "tone-neutral"));
      badge.textContent = items.length === 0
        ? tSite("점검 전", "Not checked yet")
        : tSite(
          "정상 " + healthy + " · 문제 " + issues + (warning > 0 ? " · 주의 " + warning : ""),
          "Healthy " + healthy + " · Problems " + issues + (warning > 0 ? " · Attention " + warning : "")
        );
    }

    if (hint) {
      hint.textContent = data && data.captured_at_utc
        ? tSite("마지막 점검: " + window.fdaiReportUi.when(data.captured_at_utc) + ". 결과는 보안 보고서 PDF와 Excel에도 들어갑니다.", "Last check: " + window.fdaiReportUi.when(data.captured_at_utc) + ". The result is part of the security report PDF and Excel file.")
        : tSite("인벤토리에서 찾은 웹 사이트의 로그인 화면을 읽기만 하고 정상인지 판정합니다.", "Reads the login pages of the web sites in the inventory and tells whether they are healthy.");
    }

    if (items.length === 0) {
      var noSites = data && data.reason === "no_sites_discovered";
      grid.appendChild(window.FdaiParts.state("empty", {
        title: noSites ? tSite("점검할 웹 사이트를 찾지 못했습니다", "No web site was found") : tSite("아직 점검하지 않았습니다", "Not checked yet"),
        text: noSites
          ? tSite("인벤토리에 공개 주소가 있는 웹 앱이 있어야 합니다.", "The inventory must contain a web app with a public address.")
          : tSite("'지금 로그인 화면 스캔 · 캡처'를 누르면 점검합니다.", "Choose 'Scan & Capture Login Screens' to check them.")
      }));
      return;
    }

    items.forEach(function (item) {
      var name = SITE_WORDS.name(item);
      var card = el("button", { type: "button", "class": "rp-site", "aria-haspopup": "dialog" });
      var shot = el("span", { "class": "rp-site-shot" });
      if (item.capture_state === "captured" && item.screenshot_api_url) {
        shot.appendChild(SITE_WORDS.picture(item));
      } else {
        shot.appendChild(el("small", null, humanizeCaptureFailure(item.capture_state)));
      }
      card.appendChild(shot);
      var text = el("span", { "class": "rp-site-text" });
      text.appendChild(el("strong", null, name));
      text.appendChild(el("small", null, item.display_host || item.target_url || "-"));
      card.appendChild(text);
      var mark = SITE_WORDS.badge(item);
      card.appendChild(window.FdaiParts.badge(mark.text, mark.tone));
      card.addEventListener("click", function () { window.fdaiReportUi.openSite(item, SITE_WORDS, card); });
      grid.appendChild(card);
    });
  }

  function loadCaptures() {
    fetch("/api/v1/evidence/site-login-captures", { credentials: "same-origin" })
      .then(function (r) {
        if (!r.ok) throw new Error("HTTP " + r.status);
        return r.json();
      })
      .then(renderSnapshot)
      .catch(function (err) {
        setStatusBar(document.getElementById("evSiteLoginStatus"), tSite("캡처 목록 조회 실패: " + err, "Failed to load captures: " + err), true);
      });
  }

  function triggerScan() {
    var btn = document.getElementById("evSiteLoginScanBtn");
    var bar = document.getElementById("evSiteLoginStatus");
    if (btn) {
      btn.disabled = true;
      btn.textContent = tSite("점검하는 중", "Checking");
    }
    setStatusBar(bar, tSite("웹 사이트의 로그인 화면을 하나씩 열어 확인하고 있습니다.", "Opening and checking the login pages one by one."), false);
    fetch("/api/v1/evidence/site-login-captures/scan", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({})
    })
      .then(function (r) {
        return r.json().then(function (data) {
          if (!r.ok) {
            if (r.status === 401) throw tSite("로그인한 사람을 확인할 수 없습니다. 다시 로그인하세요.", "Your sign-in could not be confirmed. Sign in again.");
            if (r.status === 403) throw tSite("승인 권한이 있어야 합니다. 소유자에게 요청하세요.", "This needs approval rights. Ask an owner of the Console.");
            if (data && data.error === "site_login_scan_already_running") throw tSite("이미 점검하고 있습니다. 끝나면 결과가 나옵니다.", "A check is already running. Its result shows when it is done.");
            throw tSite("잠시 후 다시 시도해 주세요.", "Try again shortly.");
          }
          return data;
        });
      })
      .then(function (data) {
        renderSnapshot(data);
        setStatusBar(bar, tSite(
          "점검을 마쳤습니다 (총 " + ((data && data.total_sites) || 0) + "건).",
          "The check is done (" + ((data && data.total_sites) || 0) + " sites)."
        ), false);
      })
      .catch(function (err) {
        setStatusBar(bar, tSite("점검하지 못했습니다. " + (typeof err === "string" ? err : tSite("잠시 후 다시 시도해 주세요.", "Try again shortly.")), "The check failed. " + (typeof err === "string" ? err : "Try again shortly.")), true);
      })
      .finally(function () {
        if (btn) {
          btn.disabled = false;
          btn.textContent = tSite("지금 로그인 화면 스캔 · 캡처", "Scan & Capture Login Screens");
        }
      });
  }

  /* Text made here follows the language of the page. */
  window.addEventListener("fdai:i18n-ready", function () { if (lastData) renderSnapshot(lastData); });
  document.addEventListener("DOMContentLoaded", function () {
    var scanBtn = document.getElementById("evSiteLoginScanBtn");
    if (scanBtn) {
      scanBtn.addEventListener("click", triggerScan);
    }
    loadCaptures();
  });
})();
