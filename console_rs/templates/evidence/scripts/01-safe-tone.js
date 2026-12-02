  (function () {
    "use strict";

    function evTr(text) {
      var s = String(text == null ? "" : text);
      if (!s) return s;
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) {
        return window.fdaiV4I18n.translate(s);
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
      if (typeof window.fdaiAttachColumnPicker === "function") {
        try {
          var ext = window.fdaiAttachColumnPicker(tableEl, {
            storageKey: opts.storageKey,
            button: btnEl,
            popover: popEl
          });
          if (ext) {
            evColPickerInstances[opts.tableId] = ext;
            return ext;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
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
      var m;
      while ((m = re.exec(raw)) !== null) {
        if (m.index > lastIndex) {
          container.appendChild(document.createTextNode(raw.slice(lastIndex, m.index)));
        }
        container.appendChild(mk("mark", { className: "ev-conv-mark", text: m[0] }));
        lastIndex = m.index + m[0].length;
        if (m[0].length === 0) re.lastIndex += 1;
      }
      if (lastIndex < raw.length) {
        container.appendChild(document.createTextNode(raw.slice(lastIndex)));
      }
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

    /* Humanize wrappers backed by window.fdaiV4Humanize (with safe fallbacks) */
    function hzApi() { return window.fdaiV4Humanize || (window.fdaiV4Live && window.fdaiV4Live.humanize) || null; }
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
    function hzRuleId(raw) {
      var s = String(raw || "").trim();
      if (!s) return "";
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

    /* Deep-link Selection wrappers backed by window.fdaiV4Selection */
    function selApi() { return window.fdaiV4Selection || null; }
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
          label: "운영 규칙 카탈로그 →",
          isRule: true
        };
      }
      if (isConcreteResource) {
        return {
          href: buildPanelItemUrl("ontology", t),
          label: "영향 리소스 관계도 →",
          isRule: false
        };
      }
      return {
        href: buildPanelItemUrl("ontology", ""),
        label: "영향 리소스 관계도 →",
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

    /* Unified Component-First Code Highlighting backed by window.fdaiCodeHighlight (DOM API / textContent only) */
    function createHighlightedCodeBlock(src, langHint, opts) {
      var text = String(src === undefined || src === null ? "" : src);
      var o = opts && typeof opts === "object" ? opts : {};
      var hl = window.fdaiCodeHighlight;
      if (hl && typeof hl.createBlock === "function") {
        var block = hl.createBlock(text, langHint || "", o);
        if (o.preId) {
          var preEl = block.querySelector("pre");
          if (preEl) {
            preEl.id = o.preId;
            preEl.tabIndex = 0;
          }
        }
        return block;
      }
      var wrap = mk("div", { className: "cs-code-block", "data-lang": langHint || "plain" }, [
        mk("div", { className: "cs-code-head" }, [
          mk("div", { className: "cs-code-head-left" }, [
            mk("span", { className: "ed-lang", "data-lang": langHint || "plain", text: String(langHint || "TEXT").toUpperCase() }),
            o.title ? mk("span", { className: "cs-code-title", text: String(o.title) }) : null
          ])
        ])
      ]);
      var pre = mk("pre", { className: "cs-code-pre ed-hl", tabindex: "0" });
      if (o.preId) pre.id = o.preId;
      if (o.maxHeight) pre.style.maxHeight = String(o.maxHeight);
      var code = document.createElement("code");
      if (hl && typeof hl.paint === "function") hl.paint(code, text, langHint || "plain");
      else code.textContent = text;
      pre.appendChild(code);
      wrap.appendChild(pre);
      return wrap;
    }

    function renderHighlightedCodeInto(hostEl, src, langHint, opts) {
      if (!hostEl) return;
      hostEl.replaceChildren(createHighlightedCodeBlock(src, langHint, opts));
    }

    function enhanceEvidenceCodeBlocks(root) {
      var hl = window.fdaiCodeHighlight;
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
    function makeKvCell(label, value) {
      return mk("div", { className: "drawer-kv-cell" }, [
        mk("dt", { text: label }),
        mk("dd", { text: value == null || value === "" ? "-" : String(value) })
      ]);
    }
    function makeTechRow(label, value) {
      return mk("div", { className: "drawer-tech-row" }, [
        mk("span", { text: label }),
        mk("code", { className: "cell-mono", text: value == null || value === "" ? "-" : String(value) })
      ]);
    }

    /* Shimmer visual feedback wrappers backed by window.fdaiV4Shimmer (honors reduced motion) */
    function shimmerApi() { return window.fdaiV4Shimmer || (window.fdaiV4Live && window.fdaiV4Live.shimmer) || null; }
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

    function csvCell(val) {
      var s = String(val == null ? "" : val).replace(/\r?\n/g, " ");
      if (/^\s*[=+\-@\t\r]/.test(s)) {
        s = "'" + s;
      }
      return '"' + s.replace(/"/g, '""') + '"';
    }

    function safeInternalHref(url) {
      var raw = String(url || "").trim();
      if (!raw || raw.indexOf("/") !== 0 || raw.indexOf("//") === 0) return "#";
      if (/[\x00-\x1f\x7f]/.test(raw)) return "#";
      return raw;
    }

    function safeAssetSrc(src) {
      var raw = String(src || "").trim();
      if (!raw || raw.indexOf("/") !== 0 || raw.indexOf("//") === 0) return "";
      if (/[\x00-\x1f\x7f]/.test(raw)) return "";
      return raw;
    }

    function currentExportBoundaryMeta() {
      var isLive = !(window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function") || window.fdaiV4Live.isLiveMode();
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
      if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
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
      var allRows = [headers].concat(rows);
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

    function safeToggleFocusMode(triggerBtn) {
      var active = false;
      if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
        try {
          var res = window.fdaiFocusMode.toggle();
          var rootEl = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
          active = typeof res === "boolean" ? res : !!(rootEl && rootEl.getAttribute("data-focus-mode") === "1");
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      } else {
        var appEl = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
        if (appEl) {
          active = appEl.getAttribute("data-focus-mode") !== "1";
          if (active) appEl.setAttribute("data-focus-mode", "1");
          else appEl.removeAttribute("data-focus-mode");
        }
      }
      if (triggerBtn) {
        triggerBtn.setAttribute("aria-pressed", String(active));
        triggerBtn.textContent = evTr(active ? "집중 모드 해제" : "집중 모드");
      }
      showToast(active ? "집중 모드를 활성화했습니다." : "집중 모드를 해제했습니다.");
      return active;
    }

    function safeAppendScratchpad(title, body, meta, triggerBtn) {
      var snap = Object.assign({
        domain: "evidence",
        title: String(title || "감사 · 이력 스냅샷"),
        body: String(body || ""),
        capturedAt: new Date().toISOString()
      }, meta || {});
      var handled = false;
      try {
        if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
          window.fdaiScratchpad.appendSnapshot(snap);
          handled = true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      if (!handled) {
        try {
          var sKey = "fdai-evidence-scratchpad-v1";
          var items = [];
          var prev = localStorage.getItem(sKey);
          if (prev) {
            var p = JSON.parse(prev);
            if (Array.isArray(p)) items = p;
          }
          items.unshift(snap);
          localStorage.setItem(sKey, JSON.stringify(items.slice(0, 40)));
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      safePushActivity({
        panel: snap.panel || activeEvidencePanelId(),
        action: "scratchpad.append",
        title: snap.title
      });
      if (triggerBtn) flashButtonFeedback(triggerBtn, "추가됨 ✓", 1600);
      showToast("메모장에 스냅샷을 추가했습니다: " + snap.title);
    }

    function safeFormatBytes(bytes) {
      if (bytes === null || bytes === undefined || bytes === "") return "미측정";
      var num = Number(bytes);
      if (!Number.isFinite(num) || num < 0) return "미측정";
      if (typeof window.fdaiFormatBytes === "function") {
        try {
          var out = window.fdaiFormatBytes(num);
          if (out && typeof out === "string") return out;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      if (num < 1024) return Math.round(num) + " B";
      var units = ["KB", "MB", "GB", "TB"];
      var v = num / 1024;
      var uIdx = 0;
      while (v >= 1024 && uIdx < units.length - 1) {
        v /= 1024;
        uIdx += 1;
      }
      return v.toFixed(v >= 100 ? 0 : 1) + " " + units[uIdx];
    }

    function safeFormatNumber(n) {
      var num = Number(n);
      if (!Number.isFinite(num)) return "0";
      if (typeof window.fdaiFormatNumber === "function") {
        try {
          var out = window.fdaiFormatNumber(num);
          if (out && typeof out === "string") return out;
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      return num.toLocaleString("ko-KR");
    }

    function safeAddChecklistItem(title, detail, meta, triggerBtn) {
      var item = Object.assign({
        id: "ev-chk-" + Date.now(),
        domain: "evidence",
        title: String(title || "감사 · 이력 점검 항목"),
        detail: String(detail || ""),
        done: false,
        createdAt: new Date().toISOString()
      }, meta || {});
      var handled = false;
      try {
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add(item);
          handled = true;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
      }
      if (!handled) {
        try {
          var key = "fdai-evidence-runbook-checklist-v1";
          var arr = [];
          var prev = localStorage.getItem(key);
          if (prev) {
            var parsed = JSON.parse(prev);
            if (Array.isArray(parsed)) arr = parsed;
          }
          arr.unshift(item);
          localStorage.setItem(key, JSON.stringify(arr.slice(0, 60)));
        } catch (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
        }
      }
      safePushActivity({
        panel: item.panel || activeEvidencePanelId(),
        action: "checklist.add",
        title: item.title
      });
      if (triggerBtn) flashButtonFeedback(triggerBtn, "추가됨 ✓", 1600);
      showToast("운영 체크리스트에 추가했습니다: " + item.title);
    }

    function downloadBlob(filename, blob, msg) {
      try {
        var url = URL.createObjectURL(blob);
        var a = document.createElement("a");
        a.href = url;
        a.download = filename;
        a.rel = "noopener";
        a.style.display = "none";
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(function () { URL.revokeObjectURL(url); }, 10000);
        showToast(msg);
        return true;
      } catch (err) {
        showToast("파일 다운로드에 실패했습니다: " + (err && err.message ? err.message : "브라우저 제한"));
        return false;
      }
    }

    function downloadText(filename, content, mime, msg) {
      var blob = new Blob([content], { type: mime });
      return downloadBlob(filename, blob, msg);
    }

    function asciiBytes(str) {
      var out = new Uint8Array(str.length);
      for (var i = 0; i < str.length; i++) {
        var code = str.charCodeAt(i);
        out[i] = code < 128 ? code : 63;
      }
      return out;
    }

    function base64ToUint8Array(b64) {
      var bin = atob(b64);
      var out = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) {
        out[i] = bin.charCodeAt(i) & 0xff;
      }
      return out;
    }

    function encodeJpegPagesToPdf(pages, titleOrMeta, outlines) {
      var chunks = [];
      var offset = 0;
      function pushBytes(u8) {
        chunks.push(u8);
        offset += u8.length;
      }
      function pushStr(s) {
        pushBytes(asciiBytes(s));
      }
      function pdfUtf16Hex(str) {
        var s = String(str == null ? "" : str);
        var hex = "FEFF";
        for (var i = 0; i < s.length; i++) {
          hex += s.charCodeAt(i).toString(16).toUpperCase().padStart(4, "0");
        }
        return "<" + hex + ">";
      }
      function pdfDateNow() {
        var d = new Date();
        var pad = function (n) { return String(n).padStart(2, "0"); };
        return "D:" + d.getUTCFullYear() + pad(d.getUTCMonth() + 1) + pad(d.getUTCDate()) +
          pad(d.getUTCHours()) + pad(d.getUTCMinutes()) + pad(d.getUTCSeconds()) + "Z";
      }

      var metaObj = (titleOrMeta && typeof titleOrMeta === "object")
        ? titleOrMeta
        : { title: String(titleOrMeta || "FDAI Report") };
      var bmList = Array.isArray(outlines)
        ? outlines.filter(function (b) { return b && b.title && b.pageIndex >= 0 && b.pageIndex < pages.length; })
        : [];
      var n = pages.length;
      /* Object IDs:
         1: Catalog
         2: Pages
         3 + i*3: Page i
         4 + i*3: Content stream i
         5 + i*3: Image XObject i
         infoId: Info dict
         (optional) outlineRootId + outlineItemIds: clickable PDF Bookmarks
      */
      var infoId = 3 + n * 3;
      var hasOutlines = bmList.length > 0;
      var outlineRootId = hasOutlines ? (infoId + 1) : 0;
      var totalObjs = hasOutlines ? (outlineRootId + bmList.length) : infoId;
      var offsets = new Array(totalObjs + 1);

      pushStr("%PDF-1.4\n");
      pushBytes(new Uint8Array([0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]));

      offsets[1] = offset;
      pushStr(
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R" +
        (hasOutlines ? (" /Outlines " + outlineRootId + " 0 R /PageMode /UseOutlines") : "") +
        " >>\nendobj\n"
      );

      var kids = [];
      for (var k = 0; k < n; k++) kids.push((3 + k * 3) + " 0 R");
      offsets[2] = offset;
      pushStr("2 0 obj\n<< /Type /Pages /Count " + n + " /Kids [ " + kids.join(" ") + " ] >>\nendobj\n");

      for (var i = 0; i < n; i++) {
        var pg = pages[i];
        var pageId = 3 + i * 3;
        var contentId = 4 + i * 3;
        var imgId = 5 + i * 3;
        var drawCmd = "q\n595.28 0 0 841.89 0 0 cm\n/Im0 Do\nQ\n";

        offsets[pageId] = offset;
        pushStr(
          pageId + " 0 obj\n" +
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] " +
          "/Resources << /XObject << /Im0 " + imgId + " 0 R >> >> " +
          "/Contents " + contentId + " 0 R >>\nendobj\n"
        );

        offsets[contentId] = offset;
        pushStr(
          contentId + " 0 obj\n<< /Length " + drawCmd.length + " >>\nstream\n" +
          drawCmd +
          "endstream\nendobj\n"
        );

        offsets[imgId] = offset;
        pushStr(
          imgId + " 0 obj\n" +
          "<< /Type /XObject /Subtype /Image /Width " + pg.width + " /Height " + pg.height +
          " /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length " + pg.bytes.length +
          " >>\nstream\n"
        );
        pushBytes(pg.bytes);
        pushStr("\nendstream\nendobj\n");
      }

      offsets[infoId] = offset;
      pushStr(
        infoId + " 0 obj\n<< " +
        "/Title " + pdfUtf16Hex(metaObj.title || "FDAI Report") + " " +
        "/Subject " + pdfUtf16Hex(metaObj.subject || "FDAI Operations Assurance Report (Read-Only Projection)") + " " +
        "/Author " + pdfUtf16Hex(metaObj.author || "FDAI Autonomous Cloud Operations") + " " +
        "/Keywords " + pdfUtf16Hex(metaObj.keywords || "FDAI, Operations Assurance, Read-Only Projection, SHA-256") + " " +
        "/Creator " + pdfUtf16Hex("FDAI Console v4") + " " +
        "/Producer " + pdfUtf16Hex("FDAI Editorial PDF Exporter (300 DPI)") + " " +
        "/CreationDate (" + pdfDateNow() + ") " +
        ">>\nendobj\n"
      );

      if (hasOutlines) {
        var firstItemId = outlineRootId + 1;
        var lastItemId = outlineRootId + bmList.length;
        offsets[outlineRootId] = offset;
        pushStr(
          outlineRootId + " 0 obj\n<< /Type /Outlines /First " + firstItemId + " 0 R /Last " + lastItemId +
          " 0 R /Count " + bmList.length + " >>\nendobj\n"
        );
        for (var bi = 0; bi < bmList.length; bi++) {
          var bm = bmList[bi];
          var itemId = firstItemId + bi;
          var targetPageObjId = 3 + bm.pageIndex * 3;
          offsets[itemId] = offset;
          pushStr(
            itemId + " 0 obj\n<< /Title " + pdfUtf16Hex(bm.title) +
            " /Parent " + outlineRootId + " 0 R" +
            (bi > 0 ? (" /Prev " + (itemId - 1) + " 0 R") : "") +
            (bi < bmList.length - 1 ? (" /Next " + (itemId + 1) + " 0 R") : "") +
            " /Dest [" + targetPageObjId + " 0 R /Fit] >>\nendobj\n"
          );
        }
      }

      var xrefStart = offset;
      pushStr("xref\n0 " + (totalObjs + 1) + "\n");
      pushStr("0000000000 65535 f \n");
      for (var o = 1; o <= totalObjs; o++) {
        var offStr = String(offsets[o]).padStart(10, "0");
        pushStr(offStr + " 00000 n \n");
      }
      pushStr(
        "trailer\n<< /Size " + (totalObjs + 1) + " /Root 1 0 R /Info " + infoId + " 0 R >>\n" +
        "startxref\n" + xrefStart + "\n%%EOF\n"
      );

      var merged = new Uint8Array(offset);
      var pos = 0;
      for (var c = 0; c < chunks.length; c++) {
        merged.set(chunks[c], pos);
        pos += chunks[c].length;
      }
      return merged;
    }

    function truncateToWidth(ctx, text, maxWidth) {
      var s = evTr(String(text == null ? "" : text));
      if (!s || ctx.measureText(s).width <= maxWidth) return s;
      var ell = "…";
      var lo = 0;
      var hi = s.length;
      while (lo < hi) {
        var mid = Math.ceil((lo + hi) / 2);
        if (ctx.measureText(s.slice(0, mid) + ell).width <= maxWidth) {
          lo = mid;
        } else {
          hi = mid - 1;
        }
      }
      return s.slice(0, Math.max(1, lo)).trimEnd() + ell;
    }

    var PDF_HANGUL_RE = /[\uAC00-\uD7A3]/;
    function isPdfEn() {
      return !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    }
    function pdfT(raw) {
      var s = String(raw == null ? "" : raw);
      if (!s || !isPdfEn() || !PDF_HANGUL_RE.test(s)) return s;
      var out = evTr(s);
      if (!PDF_HANGUL_RE.test(out)) return out;
      if (out.indexOf("\n") !== -1) {
        out = out.split("\n").map(function (ln) { return pdfT(ln); }).join("\n");
        if (!PDF_HANGUL_RE.test(out)) return out;
      }
      var seps = ["   ·   ", "  ·  ", " · ", " / "];
      for (var si = 0; si < seps.length; si++) {
        var sep = seps[si];
        if (out.indexOf(sep) !== -1) {
          var parts = out.split(sep).map(function (seg) {
            var trimmed = seg.trim();
            if (!trimmed || !PDF_HANGUL_RE.test(trimmed)) return seg;
            var trSeg = evTr(trimmed);
            if (PDF_HANGUL_RE.test(trSeg) && trSeg.indexOf(" / ") !== -1 && sep !== " / ") {
              trSeg = trSeg.split(" / ").map(function (sub) {
                var st = sub.trim();
                return st && PDF_HANGUL_RE.test(st) ? evTr(st) : sub;
              }).join(" / ");
            }
            return trSeg;
          });
          var joined = parts.join(sep);
          if (joined !== out) {
            out = evTr(joined);
            if (!PDF_HANGUL_RE.test(out)) return out;
          }
        }
      }
      return evTr(out);
    }

    function wrapCanvasLines(ctx, text, maxWidth) {
      var raw = pdfT(String(text == null ? "" : text));
      if (!raw) return [""];
      var lines = [];
      function pushBrokenToken(tokenStr) {
        var chunk = "";
        for (var i = 0; i < tokenStr.length; i++) {
          var ch = tokenStr.charAt(i);
          if (chunk && ctx.measureText(chunk + ch).width > maxWidth) {
            lines.push(chunk);
            chunk = ch;
          } else {
            chunk += ch;
          }
        }
        return chunk;
      }
      raw.split(/\r?\n/).forEach(function (para) {
        if (!para) { lines.push(""); return; }
        var tokens = para.split(/(\s+)/);
        var cur = "";
        tokens.forEach(function (tok) {
          if (!tok) return;
          var candidate = cur + tok;
          if (ctx.measureText(candidate).width > maxWidth) {
            if (cur) {
              lines.push(cur.trimEnd());
              cur = "";
            }
            var cleanTok = tok.trimStart();
            if (!cleanTok) return;
            if (ctx.measureText(cleanTok).width <= maxWidth) {
              cur = cleanTok;
            } else {
              cur = pushBrokenToken(cleanTok);
            }
          } else {
            cur = candidate;
          }
        });
        if (cur.trim()) lines.push(cur.trimEnd());
      });
      return lines.length ? lines : [""];
    }

    var _fdaiLogoCachePromise = null;
    function loadFdaiBrandLogoImage() {
      if (_fdaiLogoCachePromise) return _fdaiLogoCachePromise;
      _fdaiLogoCachePromise = new Promise(function (resolve) {
        var img = new Image();
        var done = false;
        var timer = setTimeout(function () {
          if (!done) { done = true; resolve(null); }
        }, 1200);
        img.onload = function () {
          if (!done) { done = true; clearTimeout(timer); resolve(img); }
        };
        img.onerror = function () {
          if (!done) { done = true; clearTimeout(timer); resolve(null); }
        };
        img.src = "/brand/fdai-logo.png";
      });
      return _fdaiLogoCachePromise;
    }

    function buildReportPdfBlob(rep, contentHash, logoImg, opts) {
      opts = opts || {};
      var pdfVariant = opts.variant === "detailed" ? "detailed" : "executive";
      var detailedData = opts.detailedData || null;
      var SCALE = 2; /* 300 DPI A4 backing store (2480x3508) with 1240x1754 logical Swiss grid */
      var W = 1240;
      var H = 1754;
      var M = 104; /* ~17.6mm editorial A4 frame margin */
      var CW = W - M * 2; /* 1032px -> exact 12-column Swiss grid (86px/col) */
      var FOOTER_H = 74;
      var FONT_SANS = '"Pretendard", "Noto Sans KR", "Apple SD Gothic Neo", "Malgun Gothic", sans-serif';
      var FONT_SERIF = '"Noto Serif KR", "Source Han Serif KR", "Batang", Georgia, serif';
      var FONT_MONO = '"JetBrains Mono", "Consolas", "D2Coding", monospace';

      function fmtPdfDateTime(iso, withSeconds) {
        var dt = parseIsoDateSafe(iso);
        if (!dt) return iso ? String(iso) : "미측정";
        var pad = function (n) { return String(n).padStart(2, "0"); };
        var dStr = dt.getFullYear() + "." + pad(dt.getMonth() + 1) + "." + pad(dt.getDate());
        var tStr = pad(dt.getHours()) + ":" + pad(dt.getMinutes()) + (withSeconds ? (":" + pad(dt.getSeconds())) : "");
        return dStr + " " + tStr + " KST";
      }
      function fmtPdfDateShort(iso) {
        var dt = parseIsoDateSafe(iso);
        if (!dt) return iso ? String(iso) : "-";
        var pad = function (n) { return String(n).padStart(2, "0"); };
        return dt.getFullYear() + "." + pad(dt.getMonth() + 1) + "." + pad(dt.getDate()) + " " + pad(dt.getHours()) + ":" + pad(dt.getMinutes());
      }
      function fmtInlineNumbersKo(text) {
        return String(text == null ? "" : text).replace(/(^|[^\w#.-])(\d{4,})(?=(?:개|건|회|명|원|초|분|시간|%|\s*\/|\s|$|[^\dA-Za-z]))/g, function (full, pre, digits) {
          var n = Number(digits);
          if (!Number.isFinite(n)) return full;
          if (n >= 2020 && n <= 2039 && pre === "") return full;
          return pre + n.toLocaleString("ko-KR");
        });
      }
      function humanizePdfTechText(text) {
        var s = String(text == null ? "" : text);
        s = s.replace(/aks[\s._-]+outbound[\s._-]+connector[\s._-]+private[\s._-]+cluster[\s._-]+observer/gi, "AKS 아웃바운드 커넥터 비공개 클러스터 관측기");
        s = s.replace(/\s*\(침묵은 승인이 아니므로 명시적 승인\/반려 필요\)/g, "*");
        s = s.replace(/지정 필요\s*\(([^)]+)\)/g, "$1 (미지정)");
        return fmtInlineNumbersKo(s);
      }
      function humanizePdfAgentOwner(owner) {
        var roleMap = {
          Saga: "Saga · 운영 이력",
          Odin: "Odin · 자율 통제",
          Var: "Var · 위험 평가",
          Heimdall: "Heimdall · 장애 탐지",
          Mimir: "Mimir · 원인 분석",
          Forseti: "Forseti · 보안 정책",
          Bragi: "Bragi · 알림 전달",
          Muninn: "Muninn · 온톨로지",
          Thor: "Thor · 안전 실행",
          Vidar: "Vidar · 효과 검증",
          Njord: "Njord · 비용 거버넌스"
        };
        return String(owner || "-").split(/\s*·\s*/).map(function (part) {
          var k = part.trim();
          return roleMap[k] || k;
        }).join(" / ");
      }
