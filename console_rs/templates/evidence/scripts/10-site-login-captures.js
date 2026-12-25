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
    bar.style.borderColor = isErr ? "var(--danger, #dc2626)" : "var(--border-subtle, #cbd5e1)";
  }

  function badgeTone(status) {
    if (status === "healthy") return "tone-ok";
    if (status === "warning") return "tone-warn";
    return "tone-danger";
  }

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

    if (badge) {
      while (badge.firstChild) badge.removeChild(badge.firstChild);
      badge.className = "cs-badge " + (issues > 0 ? "tone-danger" : (items.length > 0 ? "tone-ok" : "tone-neutral"));
      badge.appendChild(el("span", { "class": "cs-dot" }));
      if (items.length === 0) {
        badge.appendChild(document.createTextNode(tSite("미실행 · 스캔 필요", "Not Scanned Yet")));
      } else {
        badge.appendChild(document.createTextNode(
          tSite(
            "정상 " + healthy + " · 문제 " + issues + (warning > 0 ? " · 주의 " + warning : ""),
            "Healthy " + healthy + " · Issues " + issues + (warning > 0 ? " · Warning " + warning : "")
          )
        ));
      }
    }

    function formatCaptureTimeKst(rawUtc) {
      if (!rawUtc) return "-";
      try {
        var d = new Date(String(rawUtc));
        if (Number.isNaN(d.getTime())) return String(rawUtc);
        return d.toLocaleString("ko-KR", {
          timeZone: "Asia/Seoul",
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hour12: false
        }) + " KST";
      } catch (_e) {
        return String(rawUtc);
      }
    }

    function humanizeCaptureFailure(rawState) {
      var st = String(rawState || "unavailable").trim();
      var low = st.toLowerCase();
      if (low.indexOf("chromium_capture_timeout") !== -1) {
        return tSite("브라우저 캡처 시간 초과 (응답 지연)", "Browser capture timed out");
      }
      if (low.indexOf("chromium_not_found") !== -1 || low.indexOf("browser_unavailable") !== -1) {
        return tSite("캡처 브라우저 엔진 미설치", "Capture browser unavailable");
      }
      if (low.indexOf("capture_failed") === 0) {
        return tSite("화면 캡처 실패 (재스캔 필요)", "Screenshot capture failed");
      }
      if (low === "unavailable" || low === "not_captured") {
        return tSite("미수집", "Not captured");
      }
      return st;
    }

    if (hint && data && data.captured_at_utc) {
      var kstTs = formatCaptureTimeKst(data.captured_at_utc);
      hint.textContent = tSite(
        "최근 캡처 시각: " + kstTs + " · 브라우저 엔진: " + (data.chromium_binary_label || "-") + " · 보안 보고서 PDF/Excel 생성 시 이 캡처 이미지와 판정 결과가 자동 포함됩니다.",
        "Last captured: " + kstTs + " · Engine: " + (data.chromium_binary_label || "-") + " · Captured screenshots and verdicts are automatically embedded in Security PDF/Excel exports."
      );
      hint.title = "UTC: " + data.captured_at_utc;
    }

    if (items.length === 0) {
      var emptyBox = el("div", {
        style: "grid-column:1 / -1;padding:16px;border:1px solid var(--border-subtle,var(--line,#e2e8f0));border-radius:8px;font-size:13px"
      });
      emptyBox.appendChild(el("div", { style: "font-weight:600;margin-bottom:6px" }, tSite(
        "아직 캡처된 로그인 화면 점검 결과가 없습니다.",
        "No login screen captures have been recorded yet."
      )));
      emptyBox.appendChild(el("div", { "class": "ops-muted", style: "margin-bottom:10px" }, tSite(
        "우측 상단의 '지금 로그인 화면 스캔 · 캡처' 버튼을 누르면 배포된 로컬 예제 로그인 사이트 3종(정상 / 보안 위험 / 503 장애)과 식별된 웹 사이트를 실제로 캡처하고 판정합니다.",
        "Click 'Scan & Capture Login Screens' above to probe and screenshot the 3 built-in demo login sites plus discovered web sites."
      )));
      var demos = Array.isArray(data && data.available_demo_sites) ? data.available_demo_sites : [];
      if (demos.length > 0) {
        var linkRow = el("div", { style: "display:flex;flex-wrap:wrap;gap:8px" });
        demos.forEach(function (d) {
          var a = el("a", {
            href: d.path,
            target: "_blank",
            rel: "noopener noreferrer",
            "class": "cs-btn cs-btn-sm"
          }, tSite(d.display_name_ko || d.site_id, d.display_name_en || d.site_id));
          linkRow.appendChild(a);
        });
        emptyBox.appendChild(linkRow);
      }
      grid.appendChild(emptyBox);
      return;
    }

    var tsBust = Date.now();
    items.forEach(function (item) {
      var card = el("article", {
        style: "border:1px solid var(--border-subtle,var(--line,#e2e8f0));border-radius:8px;padding:12px;display:flex;flex-direction:column;gap:10px;background:var(--surface-1,#ffffff)"
      });

      var head = el("div", { style: "display:flex;justify-content:space-between;align-items:flex-start;gap:8px" });
      var titleCol = el("div", { style: "min-width:0" });
      titleCol.appendChild(el("div", { style: "font-weight:700;font-size:13.5px;line-height:1.35" },
        tSite(item.display_name_ko || item.site_id, item.display_name_en || item.site_id)
      ));
      titleCol.appendChild(el("div", { "class": "ops-muted", style: "font-size:12px;word-break:break-all;margin-top:2px" },
        (item.display_host || item.target_url || "-") + " · " + (item.resource_type || "web")
      ));
      head.appendChild(titleCol);

      var statusBadge = el("span", { "class": "cs-badge " + badgeTone(item.status), style: "white-space:nowrap" });
      statusBadge.appendChild(el("span", { "class": "cs-dot" }));
      statusBadge.appendChild(document.createTextNode(
        tSite(item.status_label_ko || item.status, item.status_label_en || item.status) + " · " + item.health_score + "/100"
      ));
      head.appendChild(statusBadge);
      card.appendChild(head);

      var shotWrap = el("div", {
        style: "border:1px solid var(--border-subtle,var(--line,#e2e8f0));border-radius:6px;overflow:hidden;background:#f8fafc;aspect-ratio:16 / 10;display:flex;align-items:center;justify-content:center"
      });
      if (item.capture_state === "captured" && item.screenshot_api_url) {
        var imgLink = el("a", {
          href: item.screenshot_api_url + "?t=" + tsBust,
          target: "_blank",
          rel: "noopener noreferrer",
          style: "display:block;width:100%;height:100%"
        });
        var img = el("img", {
          src: item.screenshot_api_url + "?t=" + tsBust,
          alt: tSite((item.display_name_ko || item.site_id) + " 로그인 화면 캡처", (item.display_name_en || item.site_id) + " login capture"),
          loading: "lazy",
          style: "width:100%;height:100%;object-fit:cover;display:block"
        });
        imgLink.appendChild(img);
        shotWrap.appendChild(imgLink);
      } else {
        shotWrap.appendChild(el("span", {
          "class": "ops-muted",
          style: "font-size:12px;padding:12px;text-align:center",
          title: String(item.capture_state || "unavailable")
        },
          tSite("스크린샷 미캡처 · " + humanizeCaptureFailure(item.capture_state), "No screenshot · " + humanizeCaptureFailure(item.capture_state))
        ));
      }
      card.appendChild(shotWrap);

      var sec = item.security_headers || {};
      var chips = el("div", { style: "display:flex;flex-wrap:wrap;gap:6px;font-size:12px" });
      chips.appendChild(el("span", { "class": "cs-badge " + (item.http_status >= 200 && item.http_status < 400 ? "tone-ok" : "tone-danger") },
        "HTTP " + (item.http_status || "ERR")
      ));
      chips.appendChild(el("span", { "class": "cs-badge tone-neutral" }, (item.latency_ms || 0) + "ms"));
      chips.appendChild(el("span", { "class": "cs-badge " + ((sec.passed_count || 0) >= 4 ? "tone-ok" : "tone-warn") },
        tSite("보안 헤더 " + (sec.passed_count || 0) + "/" + (sec.total_count || 5), "Headers " + (sec.passed_count || 0) + "/" + (sec.total_count || 5))
      ));
      if (item.sso_detected) {
        chips.appendChild(el("span", { "class": "cs-badge tone-ok" }, "Entra SSO"));
      }
      chips.appendChild(el("span", {
        "class": "cs-badge " + (item.source_kind === "ontology_discovered" ? "tone-ok" : "tone-neutral")
      }, item.source_kind === "ontology_discovered"
        ? tSite("Azure 온톨로지 식별", "Azure Ontology")
        : tSite("로컬 예제", "Local Demo")));
      card.appendChild(chips);

      card.appendChild(el("p", { style: "margin:0;font-size:12.5px;line-height:1.5" },
        tSite(item.verdict_ko || "", item.verdict_en || "")
      ));

      var findings = Array.isArray(item.findings) ? item.findings : [];
      if (findings.length > 0) {
        var ul = el("ul", { style: "margin:0;padding-left:18px;font-size:12px;line-height:1.5;color:var(--text-secondary,#475569)" });
        findings.forEach(function (f) {
          ul.appendChild(el("li", null, "[" + String(f.severity || "info").toUpperCase() + "] " + tSite(f.message_ko || f.code, f.message_en || f.code)));
        });
        card.appendChild(ul);
      }

      var foot = el("div", { style: "margin-top:auto;padding-top:8px;border-top:1px solid var(--border-subtle,var(--line,#e2e8f0));display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap" });
      foot.appendChild(el("span", { "class": "ops-muted", style: "font-size:12px;font-family:var(--font-mono,monospace)" },
        item.screenshot_sha256 ? String(item.screenshot_sha256).slice(0, 23) : tSite("해시 없음", "No digest")
      ));
      if (item.target_url) {
        foot.appendChild(el("a", {
          href: item.target_url,
          target: "_blank",
          rel: "noopener noreferrer",
          "class": "cs-btn cs-btn-sm"
        }, tSite("대상 사이트 열기", "Open Site")));
      }
      card.appendChild(foot);

      grid.appendChild(card);
    });
  }

  function loadCaptures() {
    fetch("/api/v1/evidence/site-login-captures", { credentials: "same-origin" })
      .then(function (r) { return r.json(); })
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
      btn.textContent = tSite("Chromium 캡처 · 점검 중", "Scanning & Capturing");
    }
    setStatusBar(bar, tSite("온톨로지 식별 Azure 사이트의 로그인 화면을 헤드리스 브라우저로 캡처·진단하고 있습니다.", "Capturing and evaluating ontology-discovered Azure login screens via headless Chromium."), false);
    fetch("/api/v1/evidence/site-login-captures/scan", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({})
    })
      .then(function (r) {
        return r.json().then(function (data) {
          if (!r.ok) { throw new Error((data && data.error) || ("HTTP " + r.status)); }
          return data;
        });
      })
      .then(function (data) {
        renderSnapshot(data);
        setStatusBar(bar, tSite(
          "로그인 화면 캡처 및 정상/문제 판정이 완료되었습니다 (총 " + ((data && data.total_sites) || 0) + "건). 상단의 보안 보고서 PDF/Excel 다운로드에 즉시 반영됩니다.",
          "Login screen capture & audit completed (" + ((data && data.total_sites) || 0) + " sites). Included immediately in Security PDF/Excel downloads."
        ), false);
      })
      .catch(function (err) {
        setStatusBar(bar, tSite("로그인 화면 스캔 실패: " + err, "Scan failed: " + err), true);
      })
      .finally(function () {
        if (btn) {
          btn.disabled = false;
          btn.textContent = tSite("지금 로그인 화면 스캔 · 캡처", "Scan & Capture Login Screens");
        }
      });
  }

  document.addEventListener("DOMContentLoaded", function () {
    var scanBtn = document.getElementById("evSiteLoginScanBtn");
    if (scanBtn) {
      scanBtn.addEventListener("click", triggerScan);
    }
    loadCaptures();
  });
})();
