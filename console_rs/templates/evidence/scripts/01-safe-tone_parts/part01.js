  (function () {
    "use strict";
/* @include: shared/rule-text.js */
/* @include: evidence/scripts/01-item-names.js */

    function evTr(text) {
      var s = String(text == null ? "" : text);
      if (!s) return s;
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) {
        return window.fdaiV1I18n.translate(s);
      }
      return s;
    }

    function safeTone(tone) {
      var t = String(tone || "").trim().toLowerCase();
      if (t === "live" || t === "human" || t === "sec" || t === "sre" || t === "auto" || t === "neutral") {
        return t;
      }
      return "neutral";
    }

    function mk(tag, attrs, children) {
      var el = document.createElement(tag);
      if (attrs) {
        Object.keys(attrs).forEach(function (k) {
          var v = attrs[k];
          if (v === null || v === undefined || v === false) return;
          if (k === "className") el.className = String(v);
          else if (k === "text") el.textContent = String(v);
          else if (k === "disabled") el.disabled = !!v;
          else if (k === "hidden") el.hidden = !!v;
          else if (k === "tabIndex") el.tabIndex = Number(v);
          else if (k === "style" && typeof v === "object") {
            Object.keys(v).forEach(function (sk) { el.style[sk] = String(v[sk]); });
          } else if (k === "onClick" && typeof v === "function") {
            el.addEventListener("click", v);
          } else if (k === "onKeydown" && typeof v === "function") {
            el.addEventListener("keydown", v);
          } else {
            el.setAttribute(k, String(v));
          }
        });
      }
      if (Array.isArray(children)) {
        children.forEach(function (ch) {
          if (ch === null || ch === undefined || ch === false) return;
          if (typeof ch === "string" || typeof ch === "number") {
            el.appendChild(document.createTextNode(String(ch)));
          } else {
            el.appendChild(ch);
          }
        });
      } else if (typeof children === "string" || typeof children === "number") {
        el.textContent = String(children);
      } else if (children) {
        el.appendChild(children);
      }
      return el;
    }

    var SVG_NS = "http://www.w3.org/2000/svg";
    function mkSvg(tag, attrs, children) {
      var el = document.createElementNS(SVG_NS, tag);
      if (attrs) {
        Object.keys(attrs).forEach(function (k) {
          var v = attrs[k];
          if (v === null || v === undefined || v === false) return;
          if (k === "text") el.textContent = String(v);
          else if (k === "onClick" && typeof v === "function") el.addEventListener("click", v);
          else if (k === "onKeydown" && typeof v === "function") el.addEventListener("keydown", v);
          else el.setAttribute(k, String(v));
        });
      }
      if (Array.isArray(children)) {
        children.forEach(function (ch) {
          if (ch === null || ch === undefined || ch === false) return;
          if (typeof ch === "string" || typeof ch === "number") {
            el.appendChild(document.createTextNode(String(ch)));
          } else {
            el.appendChild(ch);
          }
        });
      } else if (typeof children === "string" || typeof children === "number") {
        el.textContent = String(children);
      } else if (children) {
        el.appendChild(children);
      }
      return el;
    }

    function setBadge(el, tone, text) {
      if (!el) return;
      el.className = "cs-badge tone-" + safeTone(tone);
      el.replaceChildren(mk("span", { className: "cs-dot" }), document.createTextNode(String(text == null ? "" : text)));
    }

    function makeBadgeEl(tone, text) {
      return mk("span", { className: "cs-badge tone-" + safeTone(tone) }, [
        mk("span", { className: "cs-dot" }),
        String(text == null ? "" : text)
      ]);
    }

    function statusDotColor(tone) {
      var t = safeTone(tone);
      if (t === "live") return "var(--sig-live)";
      if (t === "human") return "var(--sig-human)";
      if (t === "sec") return "var(--sig-sec)";
      if (t === "sre") return "var(--sig-sre)";
      if (t === "auto") return "var(--sig-auto)";
      return "var(--cs-hairline)";
    }

    function switchToSamplePreview() {
      var sampleBtn = document.querySelector('[data-data-mode="sample"]');
      if (sampleBtn) {
        sampleBtn.click();
        showToast("Sample 체험 모드로 전환했습니다.");
      }
    }

    function makeEmptyStateCard(cfg) {
      cfg = cfg || {};
      var nodes = [
        mk("div", { className: "cs-empty-state-head" }, [
          mk("h4", { className: "cs-empty-state-title", text: cfg.title || "표시할 데이터가 없습니다" }),
          cfg.badge ? makeBadgeEl(cfg.badgeTone || "neutral", cfg.badge) : null
        ]),
        mk("p", { className: "cs-empty-state-desc", text: cfg.desc || "" })
      ];
      if (Array.isArray(cfg.actions) && cfg.actions.length > 0) {
        nodes.push(mk("div", { className: "cs-empty-state-actions" }, cfg.actions.map(function (act) {
          return mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm" + (act.accent ? " cs-btn-accent" : ""),
            id: act.id || null,
            "data-action-surface": act.surface || "none",
            text: act.label,
            onClick: act.onClick
          });
        })));
      }
      return mk("div", { className: "cs-empty-state fdai-empty-elegant" }, nodes);
    }

    function makeCopyChip(label, value, toastMsg) {
      var rawVal = String(value == null ? "" : value).trim();
      var shortVal = rawVal.length > 26 ? (rawVal.slice(0, 14) + ".." + rawVal.slice(-8)) : rawVal;
      var chipLabel = label ? (label + ": " + shortVal) : shortVal;
      var copyBadge = mk("span", { className: "ev-copy-chip-state", "aria-hidden": "true", text: "복사" });
      var btn = mk("button", {
        type: "button",
        className: "fdai-copy-chip",
        "data-action-surface": "copy",
        "data-copy-value": rawVal,
        "aria-label": (label || "추적 ID") + " " + rawVal + " 복사",
        "data-ut-title": (label || "추적 ID") + " 복사",
        "data-ut-body": "클릭하면 " + rawVal + " 값을 클립보드에 복사합니다.",
        "data-ut-tone": "neutral",
        onClick: function () {
          if (!rawVal) return;
          copyText(rawVal, toastMsg || ((label || "추적 ID") + "를 클립보드에 복사했습니다."), btn);
          btn.classList.add("is-copied");
          copyBadge.textContent = "✓ 복사됨";
          setTimeout(function () {
            btn.classList.remove("is-copied");
            copyBadge.textContent = "복사";
          }, 1500);
        }
      }, [
        mk("span", { text: chipLabel }),
        copyBadge
      ]);
      return btn;
    }

    function makeRelTimeEl(isoRaw, displayText, extraClass) {
      var raw = String(isoRaw == null ? "" : isoRaw).trim();
      var dt = raw ? parseIsoDateSafe(raw) : null;
      var iso = dt ? dt.toISOString() : "";
      var attrs = {
        className: extraClass || null,
        text: displayText != null ? String(displayText) : (raw ? safeFormatTimezone(raw, "full") : "-")
      };
      if (iso) {
        attrs["data-fdai-reltime"] = iso;
        attrs["data-live-reltime"] = iso;
        attrs.dateTime = iso;
        attrs.title = safeFormatTimezone(iso, "full") + " (" + formatRelTimeKo(iso) + ")";
      }
      return mk("time", attrs);
    }

    function setPanelBusy(panelId, busy) {
      var isBusy = !!busy;
      var map = {
        audit: "evAuditTable",
        trace: "evTraceWb",
        rca: "evRcaWb",
        "browser-evidence": "evBrowserWb",
        "conversation-search": "evConvWb",
        reports: "evRepCenterHead"
      };
      var el = document.getElementById(map[panelId] || "");
      var sec = document.querySelector('section.panel-view[data-panel-id="' + panelId + '"]');
      [el, sec].forEach(function (target) {
        if (!target) return;
        target.classList.add("ev-busy-surface");
        if (typeof window.fdaiSetBusy === "function") {
          try { window.fdaiSetBusy(target, isBusy); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
        }
        target.setAttribute("aria-busy", isBusy ? "true" : "false");
      });
    }

    function safeHighlightText(container, text, query, mode) {
      if (!container) return;
      var raw = String(text == null ? "" : text);
      var q = String(query || "").trim();
      if (!q) {
        container.appendChild(document.createTextNode(raw));
        return;
      }
      if (typeof window.fdaiHighlightText === "function") {
        try {
          var out = window.fdaiHighlightText(raw, q, mode);
          if (out && typeof out === "object" && out.nodeType) {
            container.appendChild(out);
            return;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      appendHighlightedText(container, raw, q, mode);
    }

    function safePushActivity(entry) {
      var payload = Object.assign({
        domain: "evidence",
        timestamp: new Date().toISOString()
      }, entry || {});
      if (typeof window.fdaiPushActivity === "function") {
        try {
          window.fdaiPushActivity(payload);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      try {
        var key = "fdai-evidence-activity-log-v1";
        var arr = [];
        var raw = sessionStorage.getItem(key);
        if (raw) {
          var parsed = JSON.parse(raw);
          if (Array.isArray(parsed)) arr = parsed;
        }
        arr.unshift(payload);
        sessionStorage.setItem(key, JSON.stringify(arr.slice(0, 50)));
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
    }

    function safeSaveView(panelId, label, params, triggerBtn) {
      var viewObj = {
        id: "ev-" + panelId + "-" + Date.now(),
        domain: "evidence",
        panel: panelId,
        label: String(label || panelId),
        url: location.pathname + (location.search || ""),
        params: params || {},
        savedAt: new Date().toISOString()
      };
      var handled = false;
      try {
        var sv = window.fdaiSavedViews;
        if (sv && typeof sv.save === "function") {
          sv.save(viewObj);
          handled = true;
        } else if (sv && typeof sv.add === "function") {
          sv.add(viewObj);
          handled = true;
        } else if (typeof sv === "function") {
          sv(viewObj);
          handled = true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      if (!handled) {
        try {
          var sKey = "fdai-evidence-saved-views-v1";
          var list = [];
          var prev = localStorage.getItem(sKey);
          if (prev) {
            var p = JSON.parse(prev);
            if (Array.isArray(p)) list = p;
          }
          list.unshift(viewObj);
          localStorage.setItem(sKey, JSON.stringify(list.slice(0, 30)));
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      safePushActivity({
        panel: panelId,
        action: "view.saved",
        title: viewObj.label
      });
      if (triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1600);
      showToast("현재 필터 보기를 저장했습니다: " + viewObj.label);
    }

    var evColPickerInstances = {};
    function safeAttachColumnPicker(opts) {
      if (!opts || !opts.tableId) return null;
      var tableEl = document.getElementById(opts.tableId);
      var btnEl = document.getElementById(opts.btnId);
      var popEl = document.getElementById(opts.popId);
      if (!tableEl) return null;
      /* The panel owns the button and the list, so the shared picker, which builds its own button
         and list, does not apply here. */
      if (!btnEl || !popEl) return null;
      var hiddenMap = {};
      try {
        var saved = localStorage.getItem(opts.storageKey || ("fdai-col-picker:" + opts.tableId));
        if (saved) {
          var parsed = JSON.parse(saved);
          if (parsed && typeof parsed === "object") hiddenMap = parsed;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      function applyCols() {
        var ths = tableEl.querySelectorAll("thead th");
        var cols = tableEl.querySelectorAll("colgroup col");
        Array.prototype.forEach.call(ths, function (th, idx) {
          var hide = !!hiddenMap[String(idx)];
          th.hidden = hide;
          if (cols[idx]) cols[idx].style.display = hide ? "none" : "";
        });
        Array.prototype.forEach.call(tableEl.querySelectorAll("tbody tr"), function (tr) {
          if (tr.classList.contains("aud-date-row")) return;
          var tds = tr.children;
          if (!tds || tds.length <= 1) return;
          Array.prototype.forEach.call(tds, function (td, idx) {
            td.hidden = !!hiddenMap[String(idx)];
          });
        });
      }
      function renderPicker() {
        var ths = tableEl.querySelectorAll("thead th");
        var items = Array.prototype.map.call(ths, function (th, idx) {
          var checked = !hiddenMap[String(idx)];
          var cb = mk("input", {
            type: "checkbox",
            checked: checked ? "checked" : null
          });
          cb.checked = checked;
          cb.addEventListener("change", function () {
            var visibleCnt = Array.prototype.filter.call(ths, function (_t, i) {
              return i === idx ? cb.checked : !hiddenMap[String(i)];
            }).length;
            if (visibleCnt === 0) {
              cb.checked = true;
              showToast("최소 1개 이상의 열은 표시되어야 합니다.");
              return;
            }
            hiddenMap[String(idx)] = !cb.checked;
            try {
              localStorage.setItem(opts.storageKey || ("fdai-col-picker:" + opts.tableId), JSON.stringify(hiddenMap));
            } catch (_e) {
              window.__fdaiReportDiag?.("evidence", _e);
            }
            applyCols();
          });
          return mk("label", { className: "ev-col-picker-item" }, [
            cb,
            mk("span", { text: (th.textContent || "").trim() || ("열 " + (idx + 1)) })
          ]);
        });
        popEl.replaceChildren.apply(popEl, items);
      }
      if (!btnEl.dataset.colPickerBound) {
        btnEl.dataset.colPickerBound = "1";
        btnEl.addEventListener("click", function (ev) {
          ev.stopPropagation();
          var open = popEl.hidden;
          if (open) renderPicker();
          popEl.hidden = !open;
          btnEl.setAttribute("aria-expanded", String(open));
        });
        document.addEventListener("click", function (ev) {
          if (!popEl.hidden && !popEl.contains(ev.target) && ev.target !== btnEl) {
            popEl.hidden = true;
            btnEl.setAttribute("aria-expanded", "false");
          }
        });
      }
      applyCols();
      var inst = { apply: applyCols, render: renderPicker };
      evColPickerInstances[opts.tableId] = inst;
      return inst;
    }

    function makeStatusInlineEl(tone, text) {
      var t = safeTone(tone);
      return mk("span", { className: "cs-status-inline tone-" + t }, [
        mk("span", { className: "cs-dot", style: { background: statusDotColor(t) } }),
        String(text == null ? "" : text)
      ]);
    }

    var registeredActionMenus = [];
    function closeAllActionMenus(exceptPop) {
      registeredActionMenus.forEach(function (m) {
        if (m.pop !== exceptPop && !m.pop.hidden) {
          m.setOpen(false);
        }
      });
    }
    function bindActionMenu(menuId, btnId, popId) {
      var menu = document.getElementById(menuId);
      var btn = document.getElementById(btnId);
      var pop = document.getElementById(popId);
      if (!menu || !btn || !pop) return function () {};
      function setOpen(open) {
        if (open) closeAllActionMenus(pop);
        pop.hidden = !open;
        btn.setAttribute("aria-expanded", String(!!open));
        if (open) {
          var first = pop.querySelector(".cs-action-menu-item");
          if (first) first.focus();
        }
      }
      registeredActionMenus.push({ menu: menu, btn: btn, pop: pop, setOpen: setOpen });
      btn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        setOpen(pop.hidden);
      });
      btn.addEventListener("keydown", function (ev) {
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          setOpen(true);
        }
      });
      pop.addEventListener("keydown", function (ev) {
        var items = Array.prototype.slice.call(pop.querySelectorAll(".cs-action-menu-item"));
        var idx = items.indexOf(document.activeElement);
        if (ev.key === "Escape") {
          ev.preventDefault();
          setOpen(false);
          btn.focus();
        } else if (ev.key === "ArrowDown" && items.length) {
          ev.preventDefault();
          items[(idx + 1) % items.length].focus();
        } else if (ev.key === "ArrowUp" && items.length) {
          ev.preventDefault();
          items[(idx - 1 + items.length) % items.length].focus();
        }
      });
      pop.addEventListener("click", function (ev) {
        if (ev.target && ev.target.closest && ev.target.closest(".cs-action-menu-item")) {
          setOpen(false);
        }
      });
      document.addEventListener("click", function (ev) {
        if (!pop.hidden && ev.target && !ev.target.closest("#" + menuId)) {
          setOpen(false);
        }
      });
      return setOpen;
    }

    function setSelectOptions(sel, items, selectedValue) {
      if (!sel) return;
      var frag = document.createDocumentFragment();
      (items || []).forEach(function (it) {
        var opt = document.createElement("option");
        opt.value = String(it.value == null ? "" : it.value);
        opt.textContent = String(it.label == null ? it.value : it.label);
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      if (selectedValue !== undefined && selectedValue !== null) {
        var targetVal = String(selectedValue);
        if (Array.prototype.some.call(sel.options, function (o) { return o.value === targetVal; })) {
          sel.value = targetVal;
        }
      }
    }

    function appendHighlightedText(container, text, query, mode) {
      var raw = String(text == null ? "" : text);
      var q = String(query || "").trim().slice(0, 120);
      if (!q) {
        container.appendChild(document.createTextNode(raw));
        return;
      }
      var rawTerms = mode === "phrase" ? [q] : q.split(/\s+/).filter(Boolean).slice(0, 8);
      var uniq = [];
      rawTerms.forEach(function (t) {
        var low = t.toLowerCase();
        if (uniq.every(function (u) { return u.toLowerCase() !== low; })) uniq.push(t);
      });
      if (!uniq.length) {
        container.appendChild(document.createTextNode(raw));
        return;
      }
      uniq.sort(function (a, b) { return b.length - a.length; });
      var pattern = uniq.map(function (t) {
        return t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      }).join("|");
      var re = new RegExp("(" + pattern + ")", "gi");
      var lastIndex = 0;
      var maxMarks = 64;
      var markCount = 0;
      var m;
      while ((m = re.exec(raw)) !== null && markCount < maxMarks) {
        if (m.index > lastIndex) {
          container.appendChild(document.createTextNode(raw.slice(lastIndex, m.index)));
        }
        container.appendChild(mk("mark", { className: "ev-conv-mark", text: m[0] }));
        markCount += 1;
        lastIndex = m.index + m[0].length;
        if (m[0].length === 0) re.lastIndex += 1;
      }
      if (lastIndex < raw.length) {
        container.appendChild(document.createTextNode(raw.slice(lastIndex)));
      }
    }

    function splitReadableParagraphs(rawText) {
      var text = String(rawText == null ? "" : rawText).trim();
      if (!text) return [];
      var blocks = text.split(/\n{2,}/).map(function (b) { return b.trim(); }).filter(Boolean);
      var out = [];
      blocks.forEach(function (blk) {
        if (blk.length <= 220) {
          out.push(blk);
          return;
        }
        var sentences = blk.split(/(?<=[.!?。])\s+|(?<=다\.)\s+|(?<=요\.)\s+/).map(function (s) { return s.trim(); }).filter(Boolean);
        if (sentences.length <= 1) {
          out.push(blk);
          return;
        }
        var cur = "";
        sentences.forEach(function (sent) {
          if (cur && (cur.length + sent.length) > 190) {
            out.push(cur);
            cur = sent;
          } else {
            cur = cur ? (cur + " " + sent) : sent;
          }
        });
        if (cur) out.push(cur);
      });
      return out;
    }

    function extractEvidenceHighlights(rawText) {
      var text = String(rawText == null ? "" : rawText);
      var entities = [];
      var metrics = [];
      var seen = Object.create(null);
      var entRe = /\b(?:INC-\d{4}-\d+|HIL-\d+|HYP-\d+|corr-[a-z0-9-]+|scope-[a-z0-9-]+|[a-z]{2,12}-[a-z0-9]+-[a-z0-9-]{2,})\b|#\d{3,}/gi;
      var metRe = /(?:\$[\d,]+(?:\.\d+)?(?:\/[가-힣a-zA-Z]+)?|\d+(?:\.\d+)?%|\d[\d,]*(?:\.\d+)?\s*(?:ms|초|분|시간|건|개|일))/g;
      var m;
      while ((m = entRe.exec(text)) !== null && entities.length < 4) {
        var tok = m[0].trim();
        var key = "e:" + tok.toLowerCase();
        if (tok.length >= 4 && !seen[key]) {
          seen[key] = true;
          entities.push(tok);
        }
      }
      while ((m = metRe.exec(text)) !== null && metrics.length < 4) {
        var mt = m[0].trim();
        var mkKey = "m:" + mt.toLowerCase();
        if (!seen[mkKey]) {
          seen[mkKey] = true;
          metrics.push(mt);
        }
      }
      return { entities: entities, metrics: metrics };
    }

    function renderRichProseInto(container, text, query, mode) {
      if (!container) return;
      var raw = String(text == null ? "" : text).trim();
      container.replaceChildren();
      if (!raw) return;
      var paras = splitReadableParagraphs(raw);
      var hl = extractEvidenceHighlights(raw);
      if ((raw.length >= 160 || paras.length > 1) && (hl.entities.length > 0 || hl.metrics.length > 0)) {
        var stripChildren = [];
        hl.entities.forEach(function (ent) {
          stripChildren.push(mk("span", { className: "cs-delib-entity-chip", "data-ut-tip": ent, text: ent }));
        });
        hl.metrics.forEach(function (met) {
          stripChildren.push(mk("span", { className: "cs-delib-metric-pill", text: met }));
        });
        container.appendChild(mk("div", { className: "cs-delib-evidence-strip" }, stripChildren));
      }
      paras.forEach(function (para, pIdx) {
        var pCls = (paras.length > 1 && pIdx === 0 && raw.length >= 220) ? "cs-delib-rich-lead" : "cs-delib-rich-p";
        var pEl = mk("p", { className: pCls });
        appendHighlightedText(pEl, para, query, mode);
        if (window.fdaiConsoleRouteButtons && typeof window.fdaiConsoleRouteButtons.upgradeElement === "function") {
          window.fdaiConsoleRouteButtons.upgradeElement(pEl);
        }
        container.appendChild(pEl);
      });
    }

    function setPillDrawerAttrs(valElId, meta, facts, tech) {
      var el = document.getElementById(valElId);
      if (!el) return;
      var pill = el.closest(".stat-pill");
      if (!pill) return;
      if (meta !== undefined && meta !== null) pill.setAttribute("data-drawer-meta", String(meta));
      if (facts !== undefined && facts !== null) pill.setAttribute("data-drawer-facts", String(facts));
      if (tech !== undefined && tech !== null) {
        if (tech === "") pill.removeAttribute("data-drawer-tech");
        else pill.setAttribute("data-drawer-tech", String(tech));
      }
    }

    /* Humanize wrappers backed by window.fdaiV1Humanize (with safe fallbacks) */
    function hzApi() { return window.fdaiV1Humanize || (window.fdaiV1Live && window.fdaiV1Live.humanize) || null; }
    var LOCAL_RESOURCE_KO = {
      "network.load-balancer": "부하 분산 장치",
      "network.interface": "네트워크 인터페이스",
      "network.application-gateway": "애플리케이션 게이트웨이",
      "network.firewall": "Azure 방화벽",
      "network.virtual-network": "가상 네트워크 (VNet)",
      "network.private-endpoint": "프라이빗 엔드포인트",
      "network.security-group": "네트워크 보안 그룹 (NSG)",
      "compute.vm-scale-set": "가상 머신 확장 집합 (VMSS)",
      "compute.container-app-job": "컨테이너 앱 작업",
      "compute.container-app": "컨테이너 앱",
      "compute.vm": "가상 머신",
      "compute.aks": "AKS 클러스터",
      "compute.vm.environment-tag.required": "가상 머신 환경 태그 필수 정책",
      "disk": "관리 디스크",
      "storage.disk": "관리 디스크",
      "*.rego": "전체 정책 규칙 (OPA Rego)",
      "system": "플랫폼 시스템"
    };
    var LOCAL_ACTOR_KO = {
      "fdai.core.rca": "원인 분석 엔진 (Mimir)",
      "fdai.measurement": "관측 수집기 (Heimdall)",
      "fdai.core.hil_resume": "승인 워크플로 (Var)",
      "fdai.core.control_loop": "제어 루프 엔진 (Odin)",
      "saga": "운영 이력 (Saga)"
    };
    var LOCAL_ACTION_KO = {
      "remediate.tag-add": "필수 태그 자동 추가",
      "process.created": "워크플로 실행 시작",
      "process.completed": "워크플로 실행 완료",
      "process.failed": "워크플로 실행 실패",
      "process.waiting": "승인 또는 후속 응답 대기",
      "step.started": "실행 단계 시작",
      "step.completed": "실행 단계 완료",
      "step.waiting": "승인 또는 후속 응답 대기",
      "control_loop.abstain": "근거 부족으로 조치 보류",
      "control_loop.compliant": "정책 준수 확인 완료",
      "control_loop.t0_evaluate": "T0 OPA 정책 규칙 평가",
      "control_loop.t1_evaluate": "과거 유사 사례 비교 평가",
      "analyzer.finding.detected": "정책·이상 항목 탐지",
      "inventory.observer.sync": "인벤토리 동기화",
      "observation_campaign.inventory": "정기 관측 캠페인",
      "observation_campaign.rules": "정기 관측 캠페인",
      "risk_gate.unified": "통합 위험 게이트 평가",
      "rca.hypothesis": "원인 분석 가설 도출",
      "chat_session_save": "채팅 대화 저장",
      "observation-campaign.source-transition": "관측 캠페인 상태 전이"
    };
    function hzClean(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var api = hzApi();
      if (api && typeof api.cleanParens === "function") return api.cleanParens(s);
      return s.replace(/\(([^()]*\([^()]+\)[^()]*)\)/g, "$1").replace(/\s{2,}/g, " ").trim();
    }
    function hzShortSub(raw) {
      var s = String(raw || "").trim();
      if (!s || s === "all") return "전체 연결 범위";
      var api = hzApi();
      if (api && typeof api.shortSubscription === "function") return api.shortSubscription(s);
      if (s.indexOf("scope-") === 0 && s.length > 18) return "구독 " + s.slice(6, 12) + "…" + s.slice(-4);
      return s.length > 28 ? (s.slice(0, 18) + "…" + s.slice(-6)) : s;
    }
    function hzShortResId(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var api = hzApi();
      if (api && typeof api.shortResourceId === "function") return api.shortResourceId(s);
      return s.length > 36 ? (s.slice(0, 22) + "…" + s.slice(-8)) : s;
    }
    function windowLabelKo(win) {
      if (win === "24h") return "최근 24시간";
      if (win === "7d") return "최근 7일";
      if (win === "30d") return "최근 30일";
      if (win === "90d") return "최근 90일";
      return "전체 기간";
    }
    function hzResourceType(raw) {
      var s = String(raw || "").trim();
      if (!s) return "관측 대상";
      var low = s.toLowerCase();
      if (low === "*.rego" || low.slice(-7) === "/*.rego") return "전체 정책 규칙 (OPA Rego)";
      if (LOCAL_RESOURCE_KO[low]) return LOCAL_RESOURCE_KO[low];
      var api = hzApi();
      if (api && typeof api.resourceType === "function") {
        var out = api.resourceType(s);
        return hzClean(hzShortResId(out));
      }
      return hzClean(hzShortResId(s));
    }
    function hzAction(raw) {
      var s = String(raw || "").trim();
      if (!s) return "운영 이벤트 기록";
      var low = s.toLowerCase();
      if (LOCAL_ACTION_KO[low]) return LOCAL_ACTION_KO[low];
      var api = hzApi();
      if (api && typeof api.action === "function") return api.action(s);
      return s;
    }
    var PANTHEON_ACTOR_TABLE = [
      { key: "saga", label: "Saga", role: "운영 이력 (Saga)", icon: "/agent-icons/saga.svg", subs: ["auditor"] },
      { key: "forseti", label: "Forseti", role: "정책 심의 엔진 (Forseti)", icon: "/agent-icons/forseti.svg", subs: ["policy"] },
      { key: "heimdall", label: "Heimdall", role: "관측 수집기 (Heimdall)", icon: "/agent-icons/heimdall.svg", subs: ["measurement", "observation", "azure_log_observer"] },
      { key: "huginn", label: "Huginn", role: "이벤트 수집기 (Huginn)", icon: "/agent-icons/huginn.svg", subs: ["event_collector", "inventory_observer", "inventory_delta"] },
      { key: "mimir", label: "Mimir", role: "원인 분석 엔진 (Mimir)", icon: "/agent-icons/mimir.svg", subs: [".rca", "fdai.core.rca", "rule_evaluator"] },
      { key: "var", label: "Var", role: "승인 워크플로 (Var)", icon: "/agent-icons/var.svg", subs: ["risk", "hil_resume"] },
      { key: "thor", label: "Thor", role: "격리 실행기 (Thor)", icon: "/agent-icons/thor.svg", subs: ["executor"] },
      { key: "vidar", label: "Vidar", role: "독립 효과 검증 (Vidar)", icon: "/agent-icons/vidar.svg", subs: ["effect_verif"] },
      { key: "odin", label: "Odin", role: "제어 루프 엔진 (Odin)", icon: "/agent-icons/odin.svg", subs: ["control_loop"] },
      { key: "bragi", label: "Bragi", role: "알림 · 내레이터 (Bragi)", icon: "/agent-icons/bragi.svg", subs: ["handover", "narrator"] },
      { key: "muninn", label: "Muninn", role: "온톨로지 · 메모리 (Muninn)", icon: "/agent-icons/muninn.svg", subs: ["ontology"] },
      { key: "norns", label: "Norns", role: "학습 엔진 (Norns)", icon: "/agent-icons/norns.svg", subs: ["learner"] },
      { key: "njord", label: "Njord", role: "비용 거버넌스 (Njord)", icon: "/agent-icons/njord.svg", subs: ["finops"] },
      { key: "freyr", label: "Freyr", role: "용량 · 예측 (Freyr)", icon: "/agent-icons/freyr.svg", subs: ["capacity", "forecast"] },
      { key: "loki", label: "Loki", role: "카오스 검증 (Loki)", icon: "/agent-icons/loki.svg", subs: ["chaos"] }
    ];
    function resolvePantheonActorMeta(raw, entry) {
      var candidates = [raw];
      if (entry && typeof entry === "object") {
        candidates.push(entry.owner_agent, entry.producer_principal, entry.agent, entry.audit_writer);
      }
      for (var ci = 0; ci < candidates.length; ci++) {
        var s = String(candidates[ci] || "").trim().toLowerCase();
        if (!s) continue;
        var tokens = s.split(/[^a-z0-9]+/).filter(Boolean);
        for (var pi = 0; pi < PANTHEON_ACTOR_TABLE.length; pi++) {
          var p = PANTHEON_ACTOR_TABLE[pi];
          if (s === p.key || tokens.indexOf(p.key) !== -1) return p;
          for (var si = 0; si < p.subs.length; si++) {
            if (s.indexOf(p.subs[si]) !== -1) return p;
          }
        }
      }
      return null;
    }
    function hzActor(raw) {
      var s = String(raw || "").trim();
      if (!s) return "FDAI 시스템";
      var low = s.toLowerCase();
      if (LOCAL_ACTOR_KO[low]) return LOCAL_ACTOR_KO[low];
      var pantheon = resolvePantheonActorMeta(s);
      if (pantheon) return pantheon.role;
      var api = hzApi();
      if (api && typeof api.actor === "function") return api.actor(s);
      return s;
    }
    function hzTableName(raw) {
      var s = String(raw || "").trim();
      if (!s) return "운영 원장";
      var api = hzApi();
      if (api && typeof api.tableName === "function") return api.tableName(s);
      return s;
    }
    function hzMode(raw) {
      var s = String(raw || "").trim();
      if (!s) return "미측정";
      var api = hzApi();
      if (api && typeof api.mode === "function") return api.mode(s);
      return s;
    }
    function hzReason(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var low = s.toLowerCase();
      if (low === "no_neighbour_found") return "유사 과거 사례 없음";
      if (low === "no_rule_matches_resource_and_signal_type") return "일치하는 자동화 규칙 없음";
      if (low.indexOf("config_drift control violated") === 0 || low.indexOf(".rego") !== -1) {
        return "구성 기준선 이탈(Config Drift) 정책 위반이 감지되었습니다.";
      }
      if (low === "hil") return "담당자 승인 필요";
      if (low === "deny" || low === "block") return "정책 차단";
      if (low === "allow") return "허용";
      if (low === "abstain") return "판단 보류";
      return s;
    }
    function pickEventTimestamp(obj) {
      if (!obj || typeof obj !== "object") return "";
      var raw = obj.recorded_at || obj.timestamp || obj.occurred_at || obj.created_at || obj.event_time || obj.effective_at || obj.opened_at || obj.captured_at || "";
      return raw == null ? "" : String(raw).trim();
    }
    function parseIsoDateSafe(raw) {
      if (raw == null || raw === "") return null;
      var s = String(raw).trim();
      var iso = s;
      if (/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}(:\d{2}(\.\d+)?)?(\s*UTC)?$/i.test(s)) {
        iso = s.replace(/\s*UTC$/i, "Z").replace(" ", "T");
        if (!/(Z|[+-]\d{2}:?\d{2})$/i.test(iso)) iso += "Z";
      }
      iso = iso.replace(/(\.\d{3})\d+/, "$1");
      var d = new Date(iso);
      return Number.isNaN(d.getTime()) ? null : d;
    }
    var evidenceTzOverride = "";
    function getActiveEvidenceTz() {
      try {
        if (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function") {
          var g = String(window.fdaiTimezone.get() || "").trim().toUpperCase();
          if (g === "UTC" || g === "KST") return g;
        }
        if (window.fdaiTimezone && typeof window.fdaiTimezone.current === "string") {
          var c = window.fdaiTimezone.current.trim().toUpperCase();
          if (c === "UTC" || c === "KST") return c;
        }
        var attr = document.documentElement && document.documentElement.getAttribute("data-timezone");
        if (attr) {
          var a = String(attr).trim().toUpperCase();
          if (a === "UTC" || a === "KST") return a;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      return evidenceTzOverride === "UTC" ? "UTC" : "KST";
    }
    function formatKstParts(d) {
      var tz = getActiveEvidenceTz();
      try {
        var fmt = new Intl.DateTimeFormat("en-GB", {
          timeZone: tz === "UTC" ? "UTC" : "Asia/Seoul",
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hour12: false
        });
        var parts = fmt.formatToParts(d);
        var map = {};
        for (var i = 0; i < parts.length; i++) map[parts[i].type] = parts[i].value;
        var hh = map.hour === "24" ? "00" : map.hour;
        return {
          year: map.year,
          month: map.month,
          day: map.day,
          hour: hh,
          minute: map.minute,
          second: map.second
        };
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        var pad = function (n) { return String(n).padStart(2, "0"); };
        if (tz === "UTC") {
          return {
            year: String(d.getUTCFullYear()),
            month: pad(d.getUTCMonth() + 1),
            day: pad(d.getUTCDate()),
            hour: pad(d.getUTCHours()),
            minute: pad(d.getUTCMinutes()),
            second: pad(d.getUTCSeconds())
          };
        }
        return {
          year: String(d.getFullYear()),
          month: pad(d.getMonth() + 1),
          day: pad(d.getDate()),
          hour: pad(d.getHours()),
          minute: pad(d.getMinutes()),
          second: pad(d.getSeconds())
        };
      }
    }
    function safeFormatTimezone(raw, kind) {
      var fmtKind = kind || "full";
      if (raw == null || raw === "") return fmtKind === "clock" ? "-" : (fmtKind === "date" ? "실시간" : "미측정");
      var s = String(raw).trim();
      if (!s || s === "-" || s === "\u2014") return fmtKind === "clock" ? "-" : (fmtKind === "date" ? "실시간" : "미측정");
      var tz = getActiveEvidenceTz();
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          var ext = window.fdaiTimezone.format(s, fmtKind);
          if (ext && typeof ext === "string") return ext;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      var d = parseIsoDateSafe(s);
      if (!d) {
        if (fmtKind === "clock") return s;
        if (fmtKind === "date") return "실시간";
        return s;
      }
      var p = formatKstParts(d);
      if (fmtKind === "clock") return p.hour + ":" + p.minute + ":" + p.second;
      if (fmtKind === "date") return p.year + "-" + p.month + "-" + p.day;
      if (fmtKind === "human") {
        return Number(p.month) + "월 " + Number(p.day) + "일 " + p.hour + ":" + p.minute + ":" + p.second + (tz === "UTC" ? " UTC" : "");
      }
      return p.year + "-" + p.month + "-" + p.day + " " + p.hour + ":" + p.minute + ":" + p.second + " " + tz;
    }
    function hzKstTimestamp(raw) {
      return safeFormatTimezone(raw, "full");
    }
    function formatRelTimeKo(raw) {
      if (raw == null || raw === "") return "미측정";
      var d = parseIsoDateSafe(raw);
      if (!d) return "미측정";
      var diffSec = Math.floor((Date.now() - d.getTime()) / 1000);
      if (!Number.isFinite(diffSec)) return "미측정";
      if (diffSec < 0) return "방금 전";
      if (diffSec < 60) return "방금 전";
      var min = Math.floor(diffSec / 60);
      if (min < 60) return min + "분 전";
      var hr = Math.floor(min / 60);
      if (hr < 24) return hr + "시간 전";
      var day = Math.floor(hr / 24);
      return day + "일 전";
    }
    function hzTimestamp(raw) {
      if (raw == null || raw === "") return "미측정";
      var d = parseIsoDateSafe(raw);
      if (d) {
        return safeFormatTimezone(raw, "human");
      }
      var api = hzApi();
      var iso = String(raw).replace(" UTC", "Z").replace(" ", "T");
      if (api && typeof api.localClock === "function") {
        var clk = api.localClock(iso);
        if (clk && clk !== iso && clk !== "\u2014") return clk;
      }
      if (api && typeof api.timestamp === "function") {
        var out = api.timestamp(iso);
        if (out && out !== iso) return out;
      }
      return String(raw);
    }
    // <causal-concepts>
    /* Canonical concepts written by the temporal causal worker (telemetry_concept_map.rs). */
    var CAUSAL_CONCEPT_KO = {
      cpu_saturation: "CPU 포화",
      memory_pressure: "메모리 부족",
      error_rate_spike: "오류율 급증",
      latency_degradation: "응답 지연 증가",
      availability_drop: "가용성 저하",
      config_change_event: "구성 변경",
      cost_anomaly_spike: "비용 급증",
      traffic_load_surge: "트래픽 급증",
      recovery_readiness_gap: "복구 준비 부족"
    };
    function hzCausalConcepts(raw) {
      return String(raw || "").replace(/\b([a-z0-9_]+)\s*(?:->|→)\s*([a-z0-9_]+)\b/g, function (whole, a, b) {
        return CAUSAL_CONCEPT_KO[a] && CAUSAL_CONCEPT_KO[b] ? CAUSAL_CONCEPT_KO[a] + " → " + CAUSAL_CONCEPT_KO[b] : whole;
      });
    }
    // </causal-concepts>
    function hzRuleId(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var causal = hzCausalConcepts(s);
      if (causal !== s) return causal;
      var low = s.toLowerCase();
      if (low === "compute.vm.environment-tag.required") return "가상 머신 필수 environment 태그 기준";
      if (low === "postgresql-server.direct-query-tool-access") return "PostgreSQL 직접 쿼리 도구 접속 금지 기준";
      if (low.indexOf("outbound-connector") !== -1 || low.indexOf("private-cluster-observer") !== -1 || low.indexOf("private_cluster_observer") !== -1) {
        return "AKS 아웃바운드 커넥터 비공개 클러스터 관측기";
      }
      if (low === "kubernetes.cluster.private-cluster" || low.indexOf("private-cluster") !== -1 || low.indexOf("private cluster") !== -1) {
        return "AKS 비공개 클러스터 구성 기준";
      }
      if (low === "object-storage.private-endpoint.required" || low.indexOf("private-endpoint") !== -1 || low.indexOf("private endpoint") !== -1) {
        return "스토리지 프라이빗 엔드포인트 필수 기준";
      }
      if (low.indexOf("managed-identity") !== -1) return "가상 머신 관리 ID 할당 기준";
      if (low.indexOf("environment-tag") !== -1) return "필수 environment 태그 기준";
      if (low.indexOf("snapshot") !== -1) return "디스크 스냅샷 정책 기준";
      if (low.indexOf("zone-redundancy") !== -1) return "가용성 영역 이중화 기준";
      if (low.indexOf("ddos") !== -1) return "DDoS 보호 정책 기준";
      if (low.indexOf("public-access") !== -1) return "공용 접근 차단 기준";
      if (low.indexOf("defender.assessment.") === 0) {
        return "Defender 권장 사항 · " + s.slice("defender.assessment.".length).replace(/[._-]+/g, " ");
      }
      var api = hzApi();
      if (api && typeof api.ruleId === "function") return api.ruleId(s);
      return s.replace(/[._-]+/g, " ");
    }
    function hzRemediationAction(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var api = hzApi();
      if (api && typeof api.remediationAction === "function") return api.remediationAction(s);
      return hzAction(s);
    }
    function hzSeverity(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
      var api = hzApi();
      if (api && typeof api.severity === "function") return api.severity(s);
      var k = s.toLowerCase();
      if (k === "critical" || k === "sev1" || k === "p0") return "긴급";
      if (k === "high" || k === "sev2" || k === "p1") return "높음";
      if (k === "medium" || k === "moderate" || k === "sev3" || k === "p2") return "보통";
      if (k === "low" || k === "sev4" || k === "p3") return "낮음";
      if (k === "info" || k === "informational") return "정보";
      return s;
    }
    function hzLocalClock(raw) {
      return safeFormatTimezone(raw, "clock");
    }
    function hzLocalShortClock(raw) {
      var c = hzLocalClock(raw);
      return /^\d{2}:\d{2}:\d{2}$/.test(c) ? c.slice(0, 5) : c;
    }
    function hzLocalDate(raw) {
      return safeFormatTimezone(raw, "date");
    }
    function hzEventSummary(ev) {
      var api = hzApi();
      if (api && typeof api.eventSummary === "function") return api.eventSummary(ev || {});
      return {
        title: hzAction(ev && (ev.action_kind || ev.action)),
        actorKo: hzActor(ev && ev.actor),
        actionKo: hzAction(ev && (ev.action_kind || ev.action)),
        targetKo: hzResourceType(ev && (ev.target || ev.resource_type)),
        modeKo: hzMode(ev && (ev.mode || ev.status)),
        description: "",
        techRows: []
      };
    }

    /* Deep-link Selection wrappers backed by window.fdaiV1Selection */
    function selApi() { return window.fdaiV1Selection || null; }
    function getUrlSelectedItem() {
      var api = selApi();
      if (api && typeof api.getSelectedItem === "function") return api.getSelectedItem() || "";
      try {
        return (new URLSearchParams(location.search || "").get("item") || "").trim();
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        return "";
      }
    }
    var _evidenceWritingUrl = false;
    var evAppliedDeepLinkKeys = {};
    var evDismissedDeepLinkKeys = {};

    function isEvidenceChatOpen() {
      try {
        if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      var chatEl = document.getElementById("fdaiChatSidebar") || document.querySelector(".chat-sidebar");
      return !!(chatEl && chatEl.classList.contains("is-open") && !chatEl.hidden);
    }

    function isEvidenceAnyOverlayOpen() {
      if (typeof auditState !== "undefined" && auditState && auditState.drawerOpen) return true;
      var audDr = document.getElementById("evAuditDrawer");
      if (audDr && audDr.classList.contains("is-open") && !audDr.hidden) return true;
      if (document.querySelector('[data-float-inspector="panel"].is-float-open')) return true;
      if (document.querySelector(".drawer-panel.is-open, .cs-drawer.is-open, .cs-modal.is-open")) return true;
      return false;
    }

    function normalizeEvidenceDeepLinkKey(panelId, itemId) {
      var pid = String(panelId || "").trim();
      var raw = String(itemId == null ? "" : itemId).trim();
      if (!pid || !raw) return "";
      return pid + "::" + raw;
    }

    function markEvidenceDeepLinkApplied(panelId, itemId) {
      var k = normalizeEvidenceDeepLinkKey(panelId, itemId);
      if (k) evAppliedDeepLinkKeys[k] = true;
    }

    function markEvidenceDeepLinkDismissed(panelId, itemId) {
      var k = normalizeEvidenceDeepLinkKey(panelId, itemId);
      if (k) evDismissedDeepLinkKeys[k] = true;
      try {
        if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function") {
          window.fdaiMarkDeepLinkInspectorDismissed(panelId, itemId);
        }
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
    }

    function clearEvidenceDeepLinkDismissed(panelId, itemId) {
      var k = normalizeEvidenceDeepLinkKey(panelId, itemId);
      if (k) delete evDismissedDeepLinkKeys[k];
    }

    function isEvidenceDeepLinkAutoOpenAllowed(panelId, itemId, opts) {
      opts = opts || {};
      if (opts.fromPulse) return false;
      if (isEvidenceChatOpen()) return false;
      try {
        if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function" &&
            window.fdaiIsDeepLinkInspectorSuppressed(panelId, itemId)) {
          return false;
        }
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      var k = normalizeEvidenceDeepLinkKey(panelId, itemId);
      if (k && evDismissedDeepLinkKeys[k]) return false;
      if (k && !opts.force && evAppliedDeepLinkKeys[k]) return false;
      return true;
    }

    function syncEvidenceUrlParams(patch, opts) {
      if (!patch || typeof patch !== "object") return;
      _evidenceWritingUrl = true;
      try {
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, opts || {});
        } else if (typeof history !== "undefined" && typeof history.replaceState === "function") {
          var sp = new URLSearchParams(location.search || "");
          var changed = false;
          Object.keys(patch).forEach(function (k) {
            var v = patch[k];
            if (v === null || v === undefined || v === "") {
              if (sp.has(k)) { sp.delete(k); changed = true; }
            } else {
              var next = String(v);
              if (sp.get(k) !== next) { sp.set(k, next); changed = true; }
            }
          });
          if (changed) {
            var qs = sp.toString();
            history.replaceState({ panelId: activeEvidencePanelId() }, "", qs ? (location.pathname + "?" + qs) : location.pathname);
          }
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      } finally {
        setTimeout(function () { _evidenceWritingUrl = false; }, 60);
      }
    }
    function auditModeToUrlParam(modeKo) {
      if (!modeKo || modeKo === "all") return null;
      if (modeKo === "감시 전용") return "shadow";
      if (modeKo === "승인 후 조치") return "enforce";
      if (modeKo === "자동 조치") return "auto";
      return modeKo;
    }
    function setUrlSelectedItem(itemId, opts) {
      _evidenceWritingUrl = true;
      try {
        var api = selApi();
        if (api && typeof api.setSelectedItem === "function") {
          api.setSelectedItem(itemId, opts || {});
        } else {
          var patch = { item: itemId || null };
          if (opts && opts.extraParams && typeof opts.extraParams === "object") {
            Object.keys(opts.extraParams).forEach(function (k) { patch[k] = opts.extraParams[k]; });
          }
          syncEvidenceUrlParams(patch, opts);
        }
      } finally {
        setTimeout(function () { _evidenceWritingUrl = false; }, 60);
      }
    }
    function clearUrlSelectedItem(opts) {
      _evidenceWritingUrl = true;
      try {
        var api = selApi();
        if (api && typeof api.clearSelectedItem === "function") {
          api.clearSelectedItem(opts || {});
        } else {
          syncEvidenceUrlParams({ item: null }, opts);
        }
      } finally {
        setTimeout(function () { _evidenceWritingUrl = false; }, 60);
      }
    }
    var CANONICAL_PANEL_PATHS = {
      audit: "/evidence/audit",
      trace: "/evidence/trace",
      rca: "/evidence/rca",
      "browser-evidence": "/evidence/browser-evidence",
      "conversation-search": "/evidence/conversation-search",
      reports: "/evidence/reports",
      incidents: "/operations/incidents",
      "hil-queue": "/operations/hil-queue",
      ontology: "/governance/ontology",
      rules: "/governance/rules",
      dashboard: "/overview/dashboard"
    };
    function resolveTargetCrossLink(rawTarget, ruleId) {
      var t = String(rawTarget || "").trim();
      var r = String(ruleId || "").trim();
      var isPolicyTarget = /\.rego$/i.test(t) || /^policies\//i.test(t) || t === "*.rego";
      var isConcreteResource = !!(t && !isPolicyTarget && !/[\uAC00-\uD7A3]/.test(t) && !/^(all|none|unknown|-|\u2014|n\/a|\*)$/i.test(t) && !/\s/.test(t));
      if (isPolicyTarget || (!isConcreteResource && r)) {
        var isConcreteRule = !!(r && !/\.rego$/i.test(r) && !/^policies\//i.test(r) && !/\*/.test(r));
        return {
          href: isConcreteRule ? buildPanelItemUrl("rules", "", { q: r }) : buildPanelItemUrl("rules", ""),
          label: "운영 규칙 카탈로그",
          isRule: true
        };
      }
      if (isConcreteResource) {
        return {
          href: buildPanelItemUrl("ontology", t),
          label: "영향 리소스 관계도",
          isRule: false
        };
      }
      return {
        href: buildPanelItemUrl("ontology", ""),
        label: "영향 리소스 관계도",
        isRule: false
      };
    }
    function canonicalPanelPath(panelId) {
      if (typeof window.fdaiPanelUrl === "function") {
        var resolved = window.fdaiPanelUrl(panelId);
        if (resolved) return resolved;
      }
      return CANONICAL_PANEL_PATHS[panelId] || ("/evidence/" + panelId);
    }
    function buildPanelItemUrl(panelId, itemId, extraParams) {
      var api = selApi();
      if (api && typeof api.buildItemUrl === "function") {
        return api.buildItemUrl(panelId, itemId, extraParams);
      }
      var base = canonicalPanelPath(panelId);
      var sp = new URLSearchParams();
      var clean = itemId ? String(itemId).trim() : "";
      if (clean) sp.set("item", clean);
      if (extraParams && typeof extraParams === "object") {
        Object.keys(extraParams).forEach(function (k) {
          var v = extraParams[k];
          if (v !== null && v !== undefined && String(v).trim() !== "") {
            sp.set(k, String(v));
          }
        });
      }
      var qs = sp.toString();
      return qs ? (base + "?" + qs) : base;
    }
    function focusDeepLinkElement(el) {
      if (!el || isEvidenceChatOpen()) return;
      var api = selApi();
      if (api && typeof api.focusItemElement === "function") {
        api.focusItemElement(el);
      } else {
        try { el.scrollIntoView({ block: "center", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      }
    }
    function flashButtonFeedback(btn, label, durationMs) {
      if (!btn || !btn.isConnected) return;
      if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
      if (btn._evFlashTimer) clearTimeout(btn._evFlashTimer);
      btn.textContent = evTr(label || "복사됨 ✓");
      btn.classList.add("ev-btn-copied");
      btn._evFlashTimer = setTimeout(function () {
        btn.textContent = btn.dataset.origLabel || btn.textContent;
        btn.classList.remove("ev-btn-copied");
        btn._evFlashTimer = null;
      }, durationMs || 1800);
    }

    /* Unified Component-First Code Highlighting backed by window.FdaiCodeBlock / window.fdaiCodeHighlight (DOM API / textContent only) */
    function createHighlightedCodeBlock(src, langHint, opts) {
      var text = String(src === undefined || src === null ? "" : src);
      var o = opts && typeof opts === "object" ? opts : {};
      var hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl && typeof hl.createBlock === "function") {
        var block = hl.createBlock(text, langHint || "", o);
        if (o.preId) {
          var preEl = block.querySelector("pre");
          if (preEl) preEl.tabIndex = 0;
        }
        return block;
      }
      var pre = mk("pre", { className: "cs-code-pre ed-hl", tabindex: "0" });
      if (o.preId) pre.id = String(o.preId);
      if (o.maxHeight) pre.style.maxHeight = String(o.maxHeight);
      var code = document.createElement("code");
      code.textContent = text;
      pre.appendChild(code);
      return pre;
    }

    function renderHighlightedCodeInto(hostEl, src, langHint, opts) {
      if (!hostEl) return;
      var o = opts && typeof opts === "object" ? opts : {};
      var hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (o.rich && hl && typeof hl.renderRichContent === "function") {
        var rich = hl.renderRichContent(String(src === undefined || src === null ? "" : src), Object.assign({ lang: langHint || "" }, o));
        if (rich) {
          hostEl.replaceChildren(rich);
          return;
        }
      }
      hostEl.replaceChildren(createHighlightedCodeBlock(src, langHint, o));
    }

    function enhanceEvidenceCodeBlocks(root) {
      var hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl && typeof hl.enhanceAll === "function") {
        hl.enhanceAll(root || document.getElementById("fdaiMain") || document);
      }
    }

    var EV_PREFS_KEY = "fdai-evidence-ui-prefs-v1";
    function saveEvidenceUiPrefs() {
      try {
        sessionStorage.setItem(EV_PREFS_KEY, JSON.stringify({
          auditWin: auditState.win,
          auditMode: auditState.mode,
          auditCat: auditState.cat,
          auditSev: auditState.sev,
          repWin: repState.win,
          repScope: repState.scope,
          repId: repState.selectedId
        }));
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
    }
    function restoreEvidenceUiPrefs() {
      try {
        var raw = sessionStorage.getItem(EV_PREFS_KEY);
        if (!raw) return;
        var p = JSON.parse(raw);
        if (!p || typeof p !== "object") return;
        if (["all", "24h", "7d", "30d"].indexOf(p.auditWin) !== -1) {
          auditState.win = p.auditWin;
          var aw = document.getElementById("evAuditWindow");
          if (aw) aw.value = p.auditWin;
        }
        if (["all", "승인 후 조치", "자동 조치", "감시 전용"].indexOf(p.auditMode) !== -1) {
          auditState.mode = p.auditMode;
          var am = document.getElementById("evAuditMode");
          if (am) am.value = p.auditMode;
        }
        if (["all", "approval", "action", "observe", "shadow"].indexOf(p.auditCat) !== -1) {
          auditState.cat = p.auditCat;
        }
        if (["all", "critical", "attention", "normal"].indexOf(p.auditSev) !== -1) {
          auditState.sev = p.auditSev;
          var as = document.getElementById("evAuditSeverity");
          if (as) as.value = p.auditSev;
        }
        if (["7d", "30d", "90d"].indexOf(p.repWin) !== -1) {
          repState.win = p.repWin;
          var rw = document.getElementById("evRepWindow");
          if (rw) rw.value = p.repWin;
        }
        if (typeof p.repScope === "string" && p.repScope) repState.scope = p.repScope;
        if (typeof p.repId === "string" && p.repId && !getUrlSelectedItem()) repState.selectedId = p.repId;
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
    }

    function copyPanelItemLink(panelId, itemId, label, triggerBtn) {
      if (!itemId) {
        showToast("공유할 선택 항목이 없습니다.");
        return;
      }
      var relUrl = buildPanelItemUrl(panelId, itemId);
      var absUrl = relUrl;
      try { absUrl = new URL(relUrl, location.origin).href; } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      copyText(absUrl, (label || "선택 항목") + "의 고유 URL을 복사했습니다.", triggerBtn);
    }
    function makeKvCell(label, value, fullTip) {
      var valStr = value == null || value === "" ? "-" : String(value);
      var tipStr = fullTip ? String(fullTip) : (valStr.indexOf("…") !== -1 || valStr.length > 36 ? valStr : null);
      return mk("div", { className: "drawer-kv-cell" }, [
        mk("dt", { text: label }),
        mk("dd", { className: "insp-kv-wrap", "data-ut-tip": tipStr, text: valStr })
      ]);
    }
    function makeTechRow(label, value) {
      var valStr = value == null || value === "" ? "-" : String(value);
      return mk("div", { className: "drawer-tech-row" }, [
        mk("span", { text: label }),
        mk("code", { className: "cell-mono insp-kv-wrap", "data-ut-tip": valStr.length > 24 ? valStr : null, text: valStr })
      ]);
    }

    /* Shimmer visual feedback wrappers backed by window.fdaiV1Shimmer (honors reduced motion) */
    function shimmerApi() { return window.fdaiV1Shimmer || (window.fdaiV1Live && window.fdaiV1Live.shimmer) || null; }
    function shimmerBorder(el, ms) {
      if (prefersReducedMotion()) return;
      var api = shimmerApi();
      if (api && typeof api.border === "function" && el) api.border(el, ms);
    }
    function shimmerBg(el, ms) {
      if (prefersReducedMotion()) return;
      var api = shimmerApi();
      if (api && typeof api.bg === "function" && el) api.bg(el, ms);
    }
    function shimmerPulse(el, ms) {
      if (prefersReducedMotion()) return;
      var api = shimmerApi();
      if (api && typeof api.pulse === "function" && el) api.pulse(el, ms);
    }
    function markStreamingEl(el, active) {
      var api = shimmerApi();
      if (api && typeof api.markStreaming === "function" && el) api.markStreaming(el, !!active);
    }
    function syncStreamingIndicators(active) {
      var on = !!active && isEvidenceLiveMode() && !liveBridgeState.integrityAlert;
      markStreamingEl(document.getElementById("evLiveBridgeBadge"), on);
      ["evTraceWb", "evRcaWb", "evBrowserWb", "evConvWb", "evReportsWb"].forEach(function (id) {
        markStreamingEl(document.getElementById(id), on);
      });
      var auditCard = document.querySelector(".aud-stream-card");
      if (auditCard) markStreamingEl(auditCard, on);
    }
    function prefersReducedMotion() {
      try {
        if (document.documentElement && document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
        return !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        return false;
      }
    }

    function debounce(fn, waitMs) {
      var timer = null;
      return function () {
        var ctx = this;
        var args = arguments;
        if (timer) clearTimeout(timer);
        timer = setTimeout(function () {
          timer = null;
          fn.apply(ctx, args);
        }, waitMs);
      };
    }

    function preserveScroll(el, fn) {
      var top = el ? el.scrollTop : 0;
      fn();
      if (el && top > 0) {
        if (typeof requestAnimationFrame === "function") {
          requestAnimationFrame(function () { el.scrollTop = top; });
        } else {
          el.scrollTop = top;
        }
      }
    }

    var evResizeRaf = 0;
    window.addEventListener("resize", function () {
      if (evResizeRaf) return;
      evResizeRaf = requestAnimationFrame(function () {
        evResizeRaf = 0;
        closeAllActionMenus();
      });
    }, { passive: true });

    var toastTimer = null;
    function announceEvidenceLive(msg) {
      var txt = evTr(msg || "");
      if (txt && typeof window.fdaiAnnounce === "function") {
        try { window.fdaiAnnounce(txt); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      }
      var sr = document.getElementById("evSrLive");
      if (!sr) return;
      sr.textContent = "";
      if (txt) {
        setTimeout(function () { sr.textContent = txt; }, 20);
      }
    }
    function showToast(msg) {
      var el = document.getElementById("evToast");
      if (el) {
        el.textContent = evTr(msg);
        el.classList.add("is-visible");
        if (toastTimer) clearTimeout(toastTimer);
        toastTimer = setTimeout(function () {
          el.classList.remove("is-visible");
        }, 2200);
      }
      announceEvidenceLive(msg);
    }

    function sanitizeCsvVal(val) {
      var s = String(val == null ? "" : val).replace(/\r?\n/g, " ");
      if (/^\s*[=+\-@\t\r]/.test(s)) {
        return "'" + s;
      }
      return s;
    }

    function csvCell(val) {
      var s = sanitizeCsvVal(val);
      return '"' + s.replace(/"/g, '""') + '"';
    }

    function safeInternalHref(url) {
      var raw = String(url || "").trim();
      if (!raw || raw.indexOf("/") !== 0 || raw.indexOf("//") === 0 || raw.indexOf("\\") !== -1) return "#";
      if (/[\x00-\x1f\x7f]/.test(raw)) return "#";
      return raw;
    }

    function safeAssetSrc(src) {
      var raw = String(src || "").trim();
      if (!raw || raw.indexOf("/") !== 0 || raw.indexOf("//") === 0 || raw.indexOf("\\") !== -1) return "";
      if (/[\x00-\x1f\x7f]/.test(raw)) return "";
      return raw;
    }

    function currentExportBoundaryMeta() {
      var isLive = !(window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") || window.fdaiV1Live.isLiveMode();
      return {
        export_mode: isLive ? "live" : "sample",
        sample_boundary: !isLive,
        measurement_state: liveBridgeState.measurement_state || "not-measured",
        exported_at: new Date().toISOString()
      };
    }

    var liveBridgeState = { measurement_state: "not-measured", integrity: "not-measured", panel: "audit" };
    var livePanelStatus = {
      audit: "loading",
      trace: "loading",
      rca: "loading",
      "browser-evidence": "loading",
      "conversation-search": "loading",
      reports: "loading"
    };
    var livePanelReason = {};

    function copyText(text, successMsg, triggerBtn) {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text)
          .then(function () {
            if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
            showToast(successMsg);
          })
          .catch(function (_e) {
            window.__fdaiReportDiag?.("evidence", _e);
            showToast("클립보드 권한이 제한되어 자동 복사에 실패했습니다. 항목을 선택해 직접 복사해 주세요.");
          });
        return;
      }
      showToast("이 환경에서는 자동 복사가 지원되지 않습니다. 지문 영역을 직접 선택해 복사해 주세요.");
    }

    function safeCopyText(text, successMsg, triggerBtn) {
      var raw = String(text == null ? "" : text);
      if (typeof window.fdaiCopyText === "function") {
        try {
          var res = window.fdaiCopyText(raw);
          if (res && typeof res.then === "function") {
            res.then(function () {
              if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
              showToast(successMsg);
            }).catch(function (_e) {
              window.__fdaiReportDiag?.("evidence", _e);
              copyText(raw, successMsg, triggerBtn);
            });
            return;
          }
          if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
          showToast(successMsg);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      copyText(raw, successMsg, triggerBtn);
    }

    function safeCopyJson(obj, successMsg, triggerBtn) {
      if (typeof window.fdaiCopyJson === "function") {
        try {
          var res = window.fdaiCopyJson(obj);
          if (res && typeof res.then === "function") {
            res.then(function () {
              if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
              showToast(successMsg);
            }).catch(function (_e) {
              window.__fdaiReportDiag?.("evidence", _e);
              copyText(JSON.stringify(obj, null, 2), successMsg, triggerBtn);
            });
            return;
          }
          if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
          showToast(successMsg);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      copyText(JSON.stringify(obj, null, 2), successMsg, triggerBtn);
    }

    function safeExportCsvRows(headers, rows, filename, successMsg, triggerBtn) {
      var safeHeaders = (headers || []).map(sanitizeCsvVal);
      var safeRows = (rows || []).map(function (vals) {
        return (vals || []).map(sanitizeCsvVal);
      });
      var allRows = [safeHeaders].concat(safeRows);
      if (typeof window.fdaiExportTableCsv === "function") {
        try {
          var ok = window.fdaiExportTableCsv(allRows, filename);
          if (ok !== false) {
            if (triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
            if (successMsg) announceEvidenceLive(successMsg);
            return true;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      var headerLine = headers.map(csvCell).join(",");
      var bodyLines = rows.map(function (vals) {
        return vals.map(csvCell).join(",");
      }).join("\n");
      var saved = downloadText(filename, "\uFEFF" + headerLine + "\n" + bodyLines, "text/csv;charset=utf-8", successMsg || "CSV 파일을 내보냈습니다.");
      if (saved && triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
      return saved;
    }

    function safeExportJsonl(records, filename, successMsg, triggerBtn) {
      var list = Array.isArray(records) ? records : [];
      if (!list.length) {
        showToast("내보낼 데이터가 없습니다.");
        return false;
      }
      if (typeof window.fdaiExportJsonl === "function") {
        try {
          var ok = window.fdaiExportJsonl(list, filename);
          if (ok !== false) {
            if (triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
            if (successMsg) announceEvidenceLive(successMsg);
            return true;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      var lines = list.map(function (item) {
        try { return JSON.stringify(item); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); return "{}"; }
      }).join("\n") + "\n";
      var saved = downloadText(filename, lines, "application/x-ndjson;charset=utf-8", successMsg || "JSONL 파일을 내보냈습니다.");
      if (saved && triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
      return saved;
    }

    function safeFormatDurationMs(ms) {
      if (typeof ms !== "number" || !Number.isFinite(ms) || ms < 0) return "";
      if (typeof window.fdaiFormatDurationMs === "function") {
        try {
          var formatted = window.fdaiFormatDurationMs(ms);
          if (formatted && typeof formatted === "string") return formatted;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      var rounded = Math.round(ms);
      if (rounded < 1000) return rounded + "ms";
      if (rounded < 60000) return (rounded / 1000).toFixed(2) + "s";
      var totalSec = Math.round(rounded / 1000);
      var mins = Math.floor(totalSec / 60);
      var remSec = totalSec % 60;
      return remSec > 0 ? (mins + "m " + remSec + "s") : (mins + "m");
    }

    function safeExportExecutiveBrief(briefObj, fallbackMd, filename, successMsg, triggerBtn) {
      if (typeof window.fdaiExportExecutiveBrief === "function") {
        try {
          var ok = window.fdaiExportExecutiveBrief(briefObj, filename);
          if (ok !== false) {
            if (triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
            if (successMsg) showToast(successMsg);
            return true;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      var saved = downloadText(filename, String(fallbackMd || ""), "text/markdown;charset=utf-8", successMsg || "Executive Brief 마크다운을 내보냈습니다.");
      if (saved && triggerBtn) flashButtonFeedback(triggerBtn, "저장됨 ✓", 1800);
      return saved;
    }

    function safeNotifyGlobal(payload) {
      try {
        window.fdaiNotifications?.push?.(Object.assign({
          domain: "evidence",
          timestamp: new Date().toISOString()
        }, payload || {}));
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
    }

    function safePrintView(title, panelId) {
      safePushActivity({
        panel: panelId || activeEvidencePanelId(),
        action: "view.print",
        title: String(title || "감사 · 이력 인쇄")
      });
      if (typeof window.fdaiPrintView === "function") {
        try {
          window.fdaiPrintView({ domain: "evidence", panel: panelId || activeEvidencePanelId(), title: title });
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      try {
        window.print();
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        showToast("이 환경에서는 인쇄 기능을 호출할 수 없습니다.");
      }
    }

