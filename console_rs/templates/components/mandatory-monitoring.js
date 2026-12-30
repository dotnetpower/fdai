// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* Shared by Operations (readiness), Governance (definitions) and Settings (alert intake). */
    window.fdaiMandatoryMonitoring = (() => {
      const DEFINITIONS_HREF = "/governance/rules?framework=mandatory-monitoring";
      const READINESS_URL = "/api/v1/operations/mandatory-monitoring-readiness";

      function isEn() {
        return Boolean(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
      }
      function tr(ko, en) {
        return isEn() ? en : ko;
      }
      /** Picks `<key>_en` or `<key>_ko`, falling back to the other language. */
      function pick(obj, key) {
        const [first, second] = isEn() ? ["en", "ko"] : ["ko", "en"];
        return String(obj?.[`${key}_${first}`] || obj?.[`${key}_${second}`] || "");
      }

      /** Values only reach the page as text nodes or attributes, never as markup. */
      function el(tag, opts, ...children) {
        const node = document.createElement(tag);
        const { cls, text, on, ...attrs } = opts || {};
        if (cls) node.className = cls;
        if (text != null) node.textContent = String(text);
        Object.entries(attrs).forEach(([k, v]) => {
          if (v == null || v === false) return;
          node.setAttribute(k, v === true ? "" : String(v));
        });
        Object.entries(on || {}).forEach(([ev, fn]) => node.addEventListener(ev, fn));
        children.flat().forEach((ch) => {
          if (ch != null && ch !== false) node.append(ch);
        });
        return node;
      }

      function badge(tone, label) {
        return el("span", { cls: `cs-badge tone-${tone}` }, el("span", { cls: "cs-dot", "aria-hidden": "true" }), label);
      }
      function setBadge(node, tone, label) {
        if (!node) return;
        node.className = `cs-status-inline tone-${tone}`;
        node.replaceChildren(el("span", { cls: "cs-dot", "aria-hidden": "true" }), label);
      }

      // <fdai-mandatory-counts>
      /** How the server judged a control: whether it can find something now, and whether a setting would make it more exact. */
      const WATCH_WORD = {
        gap: ["sre", "탐지 못 함", "Detects nothing"], check: ["neutral", "확인 중", "Checking"],
        tune: ["live", "탐지 중", "Detecting"], part: ["live", "탐지 중", "Detecting"], on: ["live", "탐지 중", "Detecting"],
      };
      const watchOf = (control) => (WATCH_WORD[control?.watch] ? control.watch : "check");
      const detects = (control) => ["on", "tune", "part"].includes(control?.watch);
      const canImprove = (control) => ["tune", "part"].includes(control?.watch);
      // </fdai-mandatory-counts>
      function tierLabel(tier) {
        return tier === "extended" ? tr("확장", "Extended") : tr("기본", "Core");
      }
      function shortId(id) {
        return String(id || "").replace(/^fdai\.mon\./, "").toUpperCase();
      }
      function definitionHref(id) {
        return `${DEFINITIONS_HREF}&control=${encodeURIComponent(String(id || ""))}`;
      }

      function unavailableText(reason) {
        switch (String(reason || "")) {
          case "core_not_configured":
            return tr("관제 서비스(core) 주소가 이 콘솔에 설정되어 있지 않습니다.", "The monitoring service (core) address is not configured in this console.");
          case "core_unreachable":
            return tr("관제 서비스(core)에 연결할 수 없거나 제시간에 응답하지 않았습니다.", "The monitoring service (core) is unreachable or did not answer in time.");
          case "core_refused":
            return tr("관제 서비스(core)가 이 콘솔의 인증을 거부했습니다.", "The monitoring service (core) refused this console's sign-in.");
          case "core_unsupported":
            return tr("관제 서비스(core)가 이 기능이 없는 이전 버전입니다. core를 업데이트하세요.", "The monitoring service (core) is an older version without this feature. Update core.");
          case "core_invalid_response":
            return tr("관제 서비스(core)가 오류 또는 읽을 수 없는 응답을 보냈습니다.", "The monitoring service (core) returned an error or an unreadable answer.");
          default:
            return tr("콘솔 서버에 요청하지 못했습니다.", "The request to the console server failed.");
        }
      }

      function copyButton(text, label) {
        const idle = () => label || tr("복사", "Copy");
        const btn = el("button", { type: "button", cls: "cs-btn cs-btn-sm", "data-action-surface": "copy", text: idle() });
        const status = el("span", { cls: "mm-sr", role: "status" });
        btn.addEventListener("click", async () => {
          let message;
          try {
            await navigator.clipboard.writeText(text);
            message = tr("복사됨", "Copied");
          } catch (_e) {
            message = tr("복사 실패: 직접 선택해 복사하세요", "Copy failed: select the text instead");
          }
          btn.textContent = message;
          status.textContent = message;
          window.setTimeout(() => {
            btn.textContent = idle();
            status.textContent = "";
          }, 2500);
        });
        return el("span", { cls: "mm-copy" }, btn, status);
      }
      function codeBlock(text) {
        return el("div", { cls: "mm-code" }, el("pre", { cls: "cs-code-pre", tabindex: "0", text }), copyButton(text));
      }

      /** The one next action of a cause. Only same-origin paths and the Entra admin center become links. */
      function fixNode(fix) {
        if (!fix) return null;
        const label = pick(fix, "label");
        const href = String(fix.href || "");
        if (fix.kind === "link" && /^\/(?!\/)/.test(href)) {
          return el("a", { cls: "cs-btn cs-btn-sm mm-fix-link", href, text: label });
        }
        const text = pick(fix, "copy");
        if (fix.kind === "instruction" && text) {
          const place = /^https:\/\/entra\.microsoft\.com(?:\/|$)/.test(href)
            ? el("a", { href, target: "_blank", rel: "noopener noreferrer", text: label })
            : el("p", { cls: "mm-muted", text: label });
          return el("div", { cls: "mm-instruction" }, place, codeBlock(text));
        }
        return el("p", { cls: "mm-muted", text: label });
      }

      function notice(title, detail, onRetry) {
        return el(
          "div",
          { cls: "mm-notice", role: "alert" },
          el("strong", { text: title }),
          el("p", { text: detail }),
          onRetry ? el("button", { type: "button", cls: "cs-btn cs-btn-sm", "data-mm-retry": true, "data-action-surface": "none", text: tr("다시 시도", "Retry"), on: { click: onRetry } }) : null
        );
      }

      async function getJson(url) {
        // The shell reuses a GET answer for 4 s, which would hide a retry or refresh. "reload" skips that.
        const res = await fetch(url, { credentials: "same-origin", cache: "reload", headers: { accept: "application/json" } });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      }
      /** `{live: true, data}` only for a live Core answer; otherwise `{live: false, reason}`. */
      async function loadReadiness() {
        const first = await readReadiness();
        // A service that is just starting misses its first call. Ask once more before reporting it.
        if (first.live || !["core_unreachable", "request_failed"].includes(first.reason)) return first;
        await new Promise((resolve) => window.setTimeout(resolve, 2000));
        return readReadiness();
      }
      async function readReadiness() {
        try {
          const data = await getJson(READINESS_URL);
          if (data?.snapshot_kind === "live" && data.console_summary) return { live: true, data };
          return { live: false, reason: data?.unavailable_reason || "core_invalid_response" };
        } catch (_e) {
          return { live: false, reason: "request_failed" };
        }
      }

      function onReady(fn) {
        if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fn, { once: true });
        else fn();
      }

      /**
       * Opens the card a link names in its hash. The shell runs first and drops the hash from the
       * address, so the link is read from the URL the browser loaded. The returned function reveals
       * the card, at most once per link.
       */
      function linkedCard(id) {
        const loadedUrl = performance.getEntriesByType("navigation")[0]?.name || "";
        let pending = location.hash === `#${id}` || loadedUrl.endsWith(`#${id}`);
        return () => {
          if (!pending && location.hash !== `#${id}`) return;
          pending = false;
          const card = document.getElementById(id);
          if (!card) return;
          if (!card.hasAttribute("tabindex")) card.setAttribute("tabindex", "-1");
          card.focus({ preventScroll: true });
          // The shell scrolls to the top and the cards above grow while the page starts, so hold the
          // position for a moment. Any input from the user ends it at once.
          const until = Date.now() + 4000;
          const inputs = ["wheel", "touchstart", "pointerdown", "keydown"];
          let timer = 0;
          const stop = () => {
            window.clearInterval(timer);
            inputs.forEach((name) => window.removeEventListener(name, stop));
          };
          const hold = () => {
            if (Date.now() > until || card.closest(".panel-view")?.hidden) stop();
            else card.scrollIntoView({ block: "start" });
          };
          inputs.forEach((name) => window.addEventListener(name, stop, { passive: true }));
          card.scrollIntoView({ block: "start" });
          timer = window.setInterval(hold, 150);
        };
      }

      return {
        DEFINITIONS_HREF, WATCH_WORD, badge, canImprove, codeBlock, copyButton, definitionHref, detects, el, fixNode, getJson, isEn,
        linkedCard, loadReadiness, notice, onReady, pick, setBadge, shortId, tierLabel, tr, unavailableText, watchOf,
      };
    })();
