// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    (() => {
      "use strict";

      /* 0. Security & A11y Helpers (escapeHtml, safeRouteHref, WCAG 1.4.13 Escape tooltip dismiss) */
      function escapeHtml(raw) {
        return String(raw == null ? "" : raw)
          .replace(/&/g, "&amp;")
          .replace(/</g, "&lt;")
          .replace(/>/g, "&gt;")
          .replace(/"/g, "&quot;")
          .replace(/'/g, "&#39;");
      }

      function safeRouteHref(raw, fallback) {
        const fb = fallback || "/overview";
        const s = String(raw == null ? "" : raw).trim();
        if (!s) return fb;
        if (s.startsWith("#") || (s.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(s))) {
          return s;
        }
        return fb;
      }

      document.querySelectorAll(".ov-tip-wrap").forEach((wrap, idx) => {
        const btn = wrap.querySelector(".ov-tip-btn");
        const pop = wrap.querySelector(".ov-tip-pop");
        if (!btn || !pop) return;
        const tipId = pop.id || `ovTipPop-${idx + 1}`;
        pop.id = tipId;
        btn.setAttribute("aria-describedby", tipId);
        const clearDismiss = () => wrap.removeAttribute("data-tip-dismissed");
        btn.addEventListener("focus", clearDismiss);
        wrap.addEventListener("pointerenter", clearDismiss);
        btn.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") {
            wrap.setAttribute("data-tip-dismissed", "true");
            btn.blur();
          }
        });
      });

      /* 1. Dashboard: Roving tabindex arrow-key navigation + delegated tip updates for dynamic Live scatter points */
      const scatterSvg = document.getElementById("ovScatterSvg");
      if (scatterSvg) {
        const pts = () => Array.from(scatterSvg.querySelectorAll(".scatter-pt")).filter((el) => {
          const grp = el.closest("[data-series-group]");
          return !grp || grp.style.display !== "none";
        });
        const updateScatterTipFrom = (target) => {
          if (!(target instanceof Element)) return;
          const el = target.closest(".scatter-pt, .forecast-marker");
          if (!el) return;
          const tip = scatterSvg.closest(".chart-box")?.querySelector("[data-chart-tip]");
          if (!tip) return;
          const rawTip = el.getAttribute("data-tip-text");
          if (rawTip) {
            tip.textContent = rawTip;
            return;
          }
          const t = el.getAttribute("data-ut-title") || "";
          const v = el.getAttribute("data-ut-val") || "";
          const m = el.getAttribute("data-ut-meta") || "";
          if (t) {
            tip.textContent = [t, v, m].filter(Boolean).join(" · ");
          }
        };
        scatterSvg.addEventListener("mouseover", (ev) => updateScatterTipFrom(ev.target));
        scatterSvg.addEventListener("focusin", (ev) => updateScatterTipFrom(ev.target));
        scatterSvg.addEventListener("keydown", (ev) => {
          const target = ev.target;
          if (!target || !target.classList?.contains("scatter-pt")) return;
          const list = pts();
          const idx = list.indexOf(target);
          if (idx < 0) return;
          let next = idx;
          if (ev.key === "ArrowRight" || ev.key === "ArrowDown") next = Math.min(list.length - 1, idx + 1);
          else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") next = Math.max(0, idx - 1);
          else if (ev.key === "Home") next = 0;
          else if (ev.key === "End") next = list.length - 1;
          else return;
          ev.preventDefault();
          list.forEach((p, i) => p.setAttribute("tabindex", i === next ? "0" : "-1"));
          list[next]?.focus();
        });
      }

      const LENS_NAMES = {
        resource: "리소스 종합 상태",
        operation: "운영 상태",
        provisioning: "구성·배포 상태",
        serving: "서비스 운영 상태",
        availability: "가용성",
        observation: "수집 최신성",
      };

      const resState = { mode: "", view: "list", lens: "resource", sub: "all", rg: "all", type: "all", status: "all", env: "all", query: "", parts: false, selectedId: "" };

      function resourceTagsText(r) {
        if (!r || !r.tags || typeof r.tags !== "object") return "";
        return Object.entries(r.tags).map(([k, v]) => `${k}=${v}`).join(" ");
      }

      function matchesResourceEnvLocal(r, envVal) {
        const low = String(envVal || "all").trim().toLowerCase();
        if (!low || low === "all") return true;
        const hay = `${r.name || ""} ${r.id || ""} ${r.rg || ""} ${resourceTagsText(r)}`.toLowerCase();
        if (low === "benchmark" || low === "lab" || low === "sandbox") {
          return /sregym|cybergym|benchmark|sandbox|\blab\b/.test(hay);
        }
        if (low === "prod" || low === "production") {
          // Same rule as the server: production needs a mark of its own.
          return /(^|[^a-z])(prod|prd|production)([^a-z]|$)/.test(hay)
            && !/sregym|cybergym|benchmark|sandbox/.test(hay);
        }
        return hay.includes(low);
      }

      function matchesResourceQueryLocal(r, rawQ) {
        const trimmed = String(rawQ || "").trim().toLowerCase();
        if (!trimmed) return true;
        const tagsStr = resourceTagsText(r).toLowerCase();
        const apHay = r.agent_profile && typeof r.agent_profile === "object"
          ? `${r.agent_profile.confidence || ""} ${r.agent_profile.rollout_mode || ""} ${(Array.isArray(r.agent_profile.target_endpoints) ? r.agent_profile.target_endpoints.map((e) => `${(e && e.endpoint_kind) || ""} ${(e && e.serving_engine) || ""} ${(e && e.host_or_resource_ref) || ""}`).join(" ") : "")}`
          : "";
        const gpHay = r.self_hosted_llm_profile && typeof r.self_hosted_llm_profile === "object"
          ? `${r.self_hosted_llm_profile.serving_engine || ""} ${r.self_hosted_llm_profile.provider_sku || ""} ${(Array.isArray(r.self_hosted_llm_profile.model_hints) ? r.self_hosted_llm_profile.model_hints.join(" ") : "")} self-hosted-llm-endpoint`
          : "";
        const fullHay = `${r.name || ""} ${r.id || ""} ${r.type || ""} ${r.resource_type || ""} ${r.category || ""} ${r.rg || ""} ${r.sub || ""} ${r.location || ""} ${tagsStr} ${r.note || ""} ${apHay} ${gpHay}`.toLowerCase();
        const tokens = trimmed.split(/\s+/).filter(Boolean);
        let hasStructured = false;
        const free = [];
        for (const tok of tokens) {
          const ci = tok.indexOf(":");
          if (ci > 0 && ci < tok.length - 1) {
            const pfx = tok.slice(0, ci);
            const val = tok.slice(ci + 1);
            if (pfx === "type" || pfx === "kind") {
              hasStructured = true;
              const rCat = String(r.category || "").toLowerCase();
              const rType = `${r.type || ""} ${r.resource_type || ""}`.toLowerCase();
              if (val === "vm" || val === "compute") {
                if (rCat !== "vm" && !rType.includes("virtualmachine") && !rType.includes("virtual-machine") && !rType.includes("compute.vm")) return false;
              } else if (rCat !== val && !rType.includes(val)) {
                return false;
              }
              continue;
            }
            if (pfx === "rg" || pfx === "resourcegroup") {
              hasStructured = true;
              if (!`${r.rg || ""} ${r.id || ""}`.toLowerCase().includes(val)) return false;
              continue;
            }
            if (pfx === "sub" || pfx === "subscription") {
              hasStructured = true;
              if (!`${r.sub || ""} ${r.subscription_display || ""} ${r.id || ""}`.toLowerCase().includes(val)) return false;
              continue;
            }
            if (pfx === "loc" || pfx === "location" || pfx === "region") {
              hasStructured = true;
              if (!String(r.location || "").toLowerCase().includes(val)) return false;
              continue;
            }
            if (pfx === "tag" || pfx === "tags" || pfx === "label") {
              hasStructured = true;
              if (!tagsStr.includes(val)) return false;
              continue;
            }
            if (pfx === "env" || pfx === "workload") {
              hasStructured = true;
              if (!matchesResourceEnvLocal(r, val)) return false;
              continue;
            }
            if (pfx === "ns" || pfx === "namespace") {
              hasStructured = true;
              if (!`${tagsStr} ${r.id || ""}`.includes(val)) return false;
              continue;
            }
          }
          free.push(tok);
        }
        return free.every((t) => fullHay.includes(t));
      }

      function createEl(tag, className, text) {
        const node = document.createElement(tag);
        if (className) node.className = className;
        if (text !== undefined && text !== null) node.textContent = String(text);
        return node;
      }

      function createSvgEl(tag, attrs) {
        const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
        if (attrs) {
          Object.keys(attrs).forEach((k) => {
            if (attrs[k] !== undefined && attrs[k] !== null) {
              node.setAttribute(k, String(attrs[k]));
            }
          });
        }
        return node;
      }

      function flashBtnFeedback(btn, doneText, durationMs) {
        if (!btn) return;
        const orig = btn.dataset.origLabel || btn.textContent || "";
        btn.dataset.origLabel = orig;
        btn.textContent = doneText;
        if (btn._ovFlashTimer) window.clearTimeout(btn._ovFlashTimer);
        btn._ovFlashTimer = window.setTimeout(() => {
          btn.textContent = btn.dataset.origLabel || orig;
          btn._ovFlashTimer = null;
        }, durationMs || 1800);
      }

      const OV_PREFS_KEY = "fdai_v1_overview_prefs_v1";
      function loadOvViewPrefs() {
        try {
          const raw = window.sessionStorage.getItem(OV_PREFS_KEY);
          if (!raw) return {};
          const parsed = JSON.parse(raw);
          if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
          return parsed;
        } catch (_e) {
          window.__fdaiReportDiag?.("overview", _e);
          return {};
        }
      }
      function saveOvViewPrefs(patch) {
        try {
          const next = Object.assign({}, loadOvViewPrefs(), patch || {});
          window.sessionStorage.setItem(OV_PREFS_KEY, JSON.stringify(next));
        } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
      }

      // R047: Unified ArrowLeft/ArrowRight/Home/End keyboard navigation for all overview tablists
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight" && ev.key !== "Home" && ev.key !== "End") return;
        const tab = ev.target && ev.target.closest ? ev.target.closest('.panel-view [role="tablist"] [role="tab"]') : null;
        if (!tab) return;
        const list = tab.closest('[role="tablist"]');
        const tabs = list ? Array.from(list.querySelectorAll('[role="tab"]:not([disabled])')) : [];
        if (tabs.length < 2) return;
        const idx = tabs.indexOf(tab);
        if (idx < 0) return;
        let nextIdx = idx;
        if (ev.key === "ArrowRight") nextIdx = (idx + 1) % tabs.length;
        else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + tabs.length) % tabs.length;
        else if (ev.key === "Home") nextIdx = 0;
        else if (ev.key === "End") nextIdx = tabs.length - 1;
        ev.preventDefault();
        tabs[nextIdx].focus();
        tabs[nextIdx].click();
      });

      // R046: Micro-feedback on delegated CSV export buttons
      document.addEventListener("click", (ev) => {
        const csvBtn = ev.target && ev.target.closest ? ev.target.closest('.panel-view button[data-csv-table]') : null;
        if (csvBtn && !csvBtn.classList.contains("cs-action-menu-item")) {
          flashBtnFeedback(csvBtn, "저장됨 ✓", 1600);
        }
      });

      function ovDebounce(fn, waitMs) {
        let timer = null;
        return (...args) => {
          if (timer) window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            timer = null;
            fn(...args);
          }, waitMs);
        };
      }

      const svgRenderSig = new WeakMap();
      function shouldRedrawSvg(svgEl, sig) {
        if (!svgEl) return false;
        if (svgRenderSig.get(svgEl) === sig) return false;
        svgRenderSig.set(svgEl, sig);
        return true;
      }
      function clearSvgRenderSig(svgEl) {
        if (svgEl) svgRenderSig.delete(svgEl);
      }

      function setBadgeWithDot(el, className, label) {
        if (!el) return;
        el.className = className;
        const dot = createEl("span", "cs-dot");
        el.replaceChildren(dot, document.createTextNode(String(label == null ? "" : label)));
      }

      function setInlineStatus(el, toneOrColor, label) {
        if (!el) return;
        const colorMap = {
          live: "var(--sig-live)",
          sre: "var(--sig-sre)",
          sec: "var(--sig-sec)",
          human: "var(--sig-human)",
          auto: "var(--sig-auto)",
          neutral: "var(--sig-auto)",
        };
        const col = colorMap[toneOrColor] || toneOrColor || "var(--sig-live)";
        el.className = "cs-status-inline";
        const dot = createEl("span", "cs-dot");
        dot.style.background = col;
        el.replaceChildren(dot, createEl("span", "", String(label == null ? "" : label)));
      }

      // Delegated overflow action menu (.cs-action-menu)
      document.addEventListener("click", (ev) => {
        const btn = ev.target && ev.target.closest ? ev.target.closest("[data-ov-menu-btn]") : null;
        if (btn) {
          const wrap = btn.closest(".cs-action-menu");
          const pop = wrap && wrap.querySelector(".cs-action-menu-pop");
          if (!pop) return;
          const willOpen = pop.hidden;
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
          pop.hidden = !willOpen;
          btn.setAttribute("aria-expanded", String(willOpen));
          return;
        }
        if (ev.target && ev.target.closest && ev.target.closest(".cs-action-menu-item")) {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
          return;
        }
        if (!ev.target || !ev.target.closest || !ev.target.closest(".cs-action-menu")) {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
        }
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
        }
      });

      // <ov-resource-category>
      const OV_CATEGORY_ALIAS = {
        compute: "vm", vmss: "vm", "virtual-machine": "vm", virtualmachine: "vm",
        kubernetes: "aks", k8s: "aks", monitor: "telemetry",
        "ai-agent": "agent", "workload-agent": "agent", "llm-agent": "agent",
        "self-hosted-llm": "agent", "self-hosted-llm-endpoint": "agent",
      };
      const OV_CATEGORY_KEYS = ["agent", "vm", "aks", "db", "network", "security", "storage", "telemetry", "other"];
      /* The server puts every resource in exactly one category. Trust it, so the list holds the same
         resources as the chip count. Any other value names a concrete resource type. */
      function ovMatchesResourceCategory(r, want) {
        const low = String(want || "all").trim().toLowerCase();
        if (!low || low === "all") return true;
        const key = OV_CATEGORY_ALIAS[low] || low;
        if (OV_CATEGORY_KEYS.includes(key)) return String(r.category || "").toLowerCase() === key;
        return `${r.type || ""} ${r.resource_type || ""} ${r.provider_type || ""}`.toLowerCase().includes(low);
      }
      // </ov-resource-category>

      const liveResState = {
        active: false,
        items: [],
        totalCount: 0,
        filteredCount: 0,
        coveragePct: null,
        lastObservedAt: null,
        limit: 50,
        offset: 0,
        sort: null,
        statusCounts: null,
        facets: null,
        serverQuery: "",
        serverEnv: "all",
        serverRg: "all",
      };
      let resSearchDebounce = null;

      function activeResourceList() {
        if (!liveResState.active) return [];
        const items = Array.isArray(liveResState.items) ? liveResState.items : [];
        const st = normalizeResStatusParam(resState.status);
        const q = String(resState.query || "").trim().toLowerCase();
        const envWant = String(resState.env || "all").trim().toLowerCase();
        const rgWant = String(resState.rg || "all").trim().toLowerCase();
        const serverMatchedQ = q && liveResState.serverQuery === q;
        const serverMatchedEnv = envWant !== "all" && liveResState.serverEnv === envWant;
        const serverMatchedRg = rgWant !== "all" && liveResState.serverRg === rgWant;
        return items.filter((r) => {
          if (!r || typeof r !== "object") return false;
          if (st !== "all") {
            const rSt = normalizeResStatusParam(r.status);
            if (rSt !== st) return false;
          }
          if (rgWant !== "all" && !serverMatchedRg) {
            const rRg = String(r.rg || r.resource_group || "").toLowerCase();
            if (rRg !== rgWant && !String(r.id || "").toLowerCase().includes(rgWant)) return false;
          }
          if (resState.type && resState.type !== "all") {
            if (!ovMatchesResourceCategory(r, resState.type)) return false;
          }
          if (!serverMatchedEnv && !matchesResourceEnvLocal(r, envWant)) return false;
          if (q && !serverMatchedQ && !matchesResourceQueryLocal(r, q)) return false;
          return true;
        });
      }

      function buildOvEmptyStateCard(opts) {
        const o = opts || {};
        const box = createEl("div", "cs-empty-state fdai-empty-elegant");
        box.setAttribute("role", "status");
        box.setAttribute("data-no-float-open", "");
        const head = createEl("div", "cs-empty-state-head");
        head.appendChild(createEl("h4", "cs-empty-state-title", o.title || "표시할 데이터가 없습니다"));
        if (o.badge) {
          const bdg = createEl("span", `cs-badge ${o.badgeTone ? "tone-" + o.badgeTone : ""}`.trim());
          setBadgeWithDot(bdg, bdg.className, o.badge);
          head.appendChild(bdg);
        }
        box.appendChild(head);
        if (o.desc) {
          box.appendChild(createEl("p", "cs-empty-state-desc", o.desc));
        }
        if (Array.isArray(o.actions) && o.actions.length) {
          const actWrap = createEl("div", "cs-empty-state-actions");
          o.actions.forEach((a) => {
            if (!a || !a.label) return;
            if (a.href) {
              const cleanLbl = String(a.label || "").replace(/\s*→\s*$/, "").trim();
              const lk = createEl("a", `cs-btn cs-btn-sm${a.accent ? " cs-btn-accent" : ""}`, cleanLbl || a.label);
              lk.href = safeRouteHref(a.href, "/settings/integrations");
              lk.setAttribute("data-action-surface", "navigate");
              actWrap.appendChild(lk);
            } else {
              const btn = createEl("button", `cs-btn cs-btn-sm${a.accent ? " cs-btn-accent" : ""}`, a.label);
              btn.type = "button";
              btn.setAttribute("data-action-surface", "none");
              if (typeof a.onClick === "function") btn.addEventListener("click", a.onClick);
              actWrap.appendChild(btn);
            }
          });
          box.appendChild(actWrap);
        }
        return box;
      }

      function normalizeResStatusParam(raw) {
        const low = String(raw || "").trim().toLowerCase();
        if (!low || low === "all") return "all";
        if (low === "unobserved" || low === "uncollected" || low === "neutral" || low === "미관측" || low === "미수집") {
          return "uncollected";
        }
        if (low === "failed" || low === "degraded" || low === "unhealthy") {
          return "sre";
        }
        if (low === "stopped" || low === "disabled" || low === "deallocated" || low === "중지") {
          return "stopped";
        }
        if (["live", "stateless", "sre", "sec", "delayed", "stopped", "moving"].includes(low)) return low;
        return "all";
      }

      function normalizeResTypeParam(raw) {
        const low = String(raw || "").trim().toLowerCase();
        if (!low || low === "all") return "all";
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) {
          const hit = Array.from(tSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        return low;
      }

