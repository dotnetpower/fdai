    function mkCopyLinkBtn(panelId, itemId) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy" },
        text: "링크 복사",
        on: {
          click: (ev) => {
            if (itemId) reflectSelectedItemUrl(itemId);
            const shareUrl = itemId
              ? new URL(buildPanelItemUrl(panelId, itemId), location.origin).href
              : location.href;
            if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
            flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1800);
            showToast("현재 항목의 고유 URL을 복사했습니다.");
          },
        },
      });
    }

    function matchesDeepLinkToken(query, candidates) {
      const q = String(query || "").trim().toLowerCase();
      if (!q) return false;
      const qNorm = q.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
      for (const raw of (candidates || [])) {
        if (raw == null) continue;
        const c = String(raw).trim().toLowerCase();
        if (!c) continue;
        if (c === q || c === qNorm) return true;
        const cNorm = c.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
        if (cNorm && (cNorm === q || cNorm === qNorm)) return true;
        if (q.length >= 4 && c.includes(q)) return true;
        if (qNorm.length >= 4 && c.includes(qNorm)) return true;
      }
      return false;
    }

    function clearDeepLinkNotFound(panelId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      panel.querySelector("[data-deeplink-not-found]")?.remove();
    }

    function showDeepLinkNotFound(panelId, missingId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel || !missingId) return;
      clearDeepLinkNotFound(panelId);
      const panelTitle = panel.getAttribute("data-panel-title") || panelId;
      const msg = panelId === "hil-queue"
        ? `지정한 항목(${missingId})을 현재 승인 대기열에서 찾지 못했습니다. 이미 처리·만료되었거나 다른 운영 화면의 항목일 수 있습니다.`
        : `지정한 항목(${missingId})을 현재 ${panelTitle} 목록에서 찾지 못했습니다. 최근 관측 범위를 벗어났거나 다른 화면의 항목일 수 있습니다.`;
      const banner = mkEmptyBox(
        `요청한 항목을 찾을 수 없음 (${missingId})`,
        msg,
        [
          domEl(
            "div",
            { className: "toolbar-inline" },
            domEl("a", { className: "cs-btn cs-btn-sm cs-btn-accent", href: buildSafeAuditHref(missingId, missingId), attrs: { "data-action-surface": "navigate" }, text: "운영 이력에서 찾기" }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "none" },
              text: "선택 해제",
              on: { click: () => { clearSelectedItemUrl(); clearDeepLinkNotFound(panelId); } },
            })
          ),
        ]
      );
      banner.setAttribute("data-deeplink-not-found", "1");
      panel.prepend(banner);
    }

    const opsPendingConfirms = new WeakSet();
    const opsPendingConfirmScopes = new WeakSet();
    const opsPaintedCode = new WeakMap();

    function setOpsActionHint(button, kind, impact) {
      if (!button) return;
      button.setAttribute("data-ops-action-kind", kind);
      button.setAttribute("data-ut-title", kind === "write" ? "대상·영향 확인 후 요청" : "조회·초안 검토 (즉시 리소스 변경 없음)");
      button.setAttribute("data-ut-body", impact);
      if (kind === "write") button.setAttribute("data-no-float-open", "true");
    }

    function confirmOpsAction({ button, target, impact, reason = "", snapshot = () => "", liveOnly = false }) {
      if (!button || opsPendingConfirms.has(button)) return Promise.resolve(false);
      if (!button.isConnected) {
        showToast("화면이 갱신되어 요청을 확인할 수 없습니다. 현재 항목에서 다시 검토해 주세요.");
        return Promise.resolve(false);
      }
      const panel = button.closest(".panel-view");
      const scope = button.closest("form") || panel || button.parentElement;
      if (opsPendingConfirmScopes.has(scope)) {
        showToast("이 화면에서 다른 요청을 확인 중입니다. 먼저 확인하거나 취소해 주세요.");
        return Promise.resolve(false);
      }
      // A field that loses the focus reports its last change. That must happen before the confirmation watches for changes.
      if (document.activeElement !== button) document.activeElement?.blur?.();
      const initial = `${true}:${activePanelId()}:${snapshot()}`;
      const wasDisabled = button.disabled;
      const bar = domEl("div", { className: "adv-inline-confirm", attrs: { role: "group", "aria-label": "작업 요청 최종 확인", "data-no-float-open": "true" } });
      const title = domEl("strong", { text: `대상 확인: ${target}` });
      const description = domEl("p", { className: "ops-muted", text: impact });
      // Its own element, so that the English page can translate the word before the reason.
      if (reason) description.append(" ", domEl("span", { text: `사유: ${reason}` }));
      const proceed = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", attrs: { "data-action-surface": "modal", "data-action-risk": "write" }, text: "확인 후 요청" });
      const cancel = domEl("button", { type: "button", className: "cs-btn", attrs: { "data-action-surface": "none" }, text: "취소" });
      setOpsActionHint(proceed, "write", impact);
      const actions = domEl("div", { className: "adv-inline-confirm-actions" }, proceed, cancel);
      bar.append(domEl("div", { className: "adv-inline-confirm-head" }, title, actions), description);
      button.parentElement.insertAdjacentElement("afterend", bar);
      button.disabled = true;
      opsPendingConfirms.add(button);
      opsPendingConfirmScopes.add(scope);
      return new Promise((resolve) => {
        let settled = false;
        const finish = (approved, notice = "") => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          scope.removeEventListener("input", invalidate);
          scope.removeEventListener("change", invalidate);
          window.removeEventListener("fdai:panelchange", invalidate);
          window.removeEventListener("popstate", invalidate);
          document.removeEventListener("keydown", cancelOnEscape);
          bar.remove();
          opsPendingConfirms.delete(button);
          opsPendingConfirmScopes.delete(scope);
          button.disabled = wasDisabled;
          if (notice) showToast(notice);
          if (button.isConnected) button.focus();
          resolve(approved);
        };
        const invalidate = () => finish(false, "입력·대상·모드가 변경되어 확인을 취소했습니다.");
        const cancelOnEscape = (event) => { if (event.key === "Escape") finish(false); };
        const timer = setTimeout(() => finish(false, "확인 유효 시간이 지났습니다. 대상을 다시 확인해 주세요."), 120000);
        scope.addEventListener("input", invalidate);
        scope.addEventListener("change", invalidate);
        window.addEventListener("fdai:panelchange", invalidate);
        window.addEventListener("popstate", invalidate);
        document.addEventListener("keydown", cancelOnEscape);
        cancel.addEventListener("click", () => finish(false));
        proceed.addEventListener("click", () => {
          const current = `${true}:${activePanelId()}:${snapshot()}`;
          if (!button.isConnected || button.closest("[hidden]") || panel?.hidden || current !== initial) {
            finish(false, "대상이나 입력이 변경되었습니다. 다시 확인해 주세요.");
            return;
          }
          finish(true);
        });
        proceed.focus();
      });
    }

    function createOpsCodeBlock(source, lang, title, opts) {
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.createBlock) {
        return cb.createBlock(source, lang, Object.assign({ title }, opts || {}));
      }
      return domEl("div", null, domEl("p", { text: "구문 표시기 미연결: 원본 코드만 표시합니다." }), domEl("pre", { text: source }));
    }

    function enhanceOpsPresentation(root) {
      if (!root?.querySelectorAll) return;
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.enhanceAll) {
        cb.enhanceAll(root);
      }
      if (cb?.paint || cb?.highlightElement) {
        root.querySelectorAll("pre, .cs-source-code, .diff-line-del, .diff-line-add").forEach((node) => {
          if (node.closest(".cs-code-block") && (node.dataset.hlDone === "1" || node.classList.contains("ed-hl"))) return;
          // Already painted. The translator may have changed the text since, and painting that would lose the Korean original.
          if (node.matches(".diff-line-del, .diff-line-add") && node.querySelector(':scope > span[class^="hl-"]')) return;
          const source = node.textContent || "";
          if (!source || opsPaintedCode.get(node) === source) return;
          if (node.dataset.hlDone === "1" && node.dataset.hlSourceLen === String(source.length) && node.querySelector('span[class^="hl-"]')) {
            opsPaintedCode.set(node, source);
            return;
          }
          const rawHint = node.getAttribute("data-code-lang") || node.getAttribute("data-ops-code-lang")
            || (node.matches(".diff-line-del, .diff-line-add") ? "diff" : "");
          const hint = rawHint === "log" ? "prompt" : rawHint;
          if (node.tagName === "PRE") {
            const showLineNumbers = source.split("\n").length >= 3;
            if (cb.highlightElement) {
              cb.highlightElement(node, hint, { inline: true, lineNumbers: showLineNumbers });
            } else {
              const code = domEl("code");
              cb.paint(code, source, hint, { lineNumbers: showLineNumbers });
              node.replaceChildren(code);
              node.classList.add("cs-code-pre", "ed-hl");
              if (showLineNumbers) node.classList.add("has-lines");
              node.dataset.hlDone = "1";
            }
            node.dataset.hlSourceLen = String(source.length);
          } else if (cb.paint) {
            cb.paint(node, source, hint, { lineNumbers: false });
            node.classList.add("ed-hl");
          }
          opsPaintedCode.set(node, source);
        });
      }
      root.querySelectorAll("button").forEach((button) => {
        if (!button.hasAttribute("data-ops-action-kind") && !button.hasAttribute("data-ut-body")) {
          setOpsActionHint(button, "read", "화면 보기·필터·복사·초안 검토 기능입니다. 클릭해도 실제 리소스를 즉시 변경하지 않습니다.");
        }
      });
    }

    window.fdaiOpsSafety = { confirm: confirmOpsAction, hint: setOpsActionHint };

    function openDetailDrawer(title, meta, facts, body, opts = {}) {
      const primaryFacts = [];
      const hasExplicitTech = Array.isArray(opts.techFacts);
      const techFacts = hasExplicitTech ? [...opts.techFacts] : [];
      (facts || []).forEach(([k, v]) => {
        if (!k || v == null) return;
        const valStr = String(v).trim();
        if (!valStr || valStr === "-") return;
        const isTech = /식별자|원본|해시|sha256|다이제스트|시퀀스|멱등|리비전|키|ID|URI|correlation/i.test(String(k || ""));
        if (isTech && !hasExplicitTech) techFacts.push([k, valStr]);
        else primaryFacts.push([k, valStr]);
      });
      const itemId = opts.itemId ? String(opts.itemId).trim() : "";
      if (itemId) reflectSelectedItemUrl(itemId);
      const footerLinks = Array.isArray(opts.footerLinks)
        ? opts.footerLinks
        : [buildSafeAuditLink(itemId, itemId)];

      const resolvedAskPrompt = opts.askChatPrompt || `${title} 항목의 실측 상태·원인 근거와 권장 조치를 쉽게 설명해 줘.`;
      const resolvedFocusContext = opts.focusContext && typeof opts.focusContext === "object"
        ? opts.focusContext
        : {
            source_domain: "operations",
            source_panel: typeof activePanelId === "function" ? activePanelId() : "",
            entity_id: itemId,
            display_title: title,
            raw_reason: opts.rawReason || meta || "",
          };
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        window.fdaiOpenFloatingDrawer({
          title,
          subtitle: meta,
          badgeText: opts.badgeText || "운영 상세",
          badgeTone: opts.badgeTone || "live",
          body,
          facts: primaryFacts,
          techFacts,
          itemId: itemId || undefined,
          footerLinks,
          focusContext: resolvedFocusContext,
          rawReason: opts.rawReason || "",
          askChatPrompt: resolvedAskPrompt,
        });
        return;
      }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      const t = document.getElementById("fdaiDrawerTitle");
      const m = document.getElementById("fdaiDrawerMeta");
      const b = document.getElementById("fdaiDrawerBody");
      const f = document.getElementById("fdaiDrawerFacts");
      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (t) t.textContent = title;
      if (m) m.textContent = meta;
      if (b) {
        b.className = body ? "drawer-summary-card" : "drawer-desc";
        b.textContent = body || "";
      }
      if (f) {
        const nodes = [];
        const grid = mkKvGrid(primaryFacts);
        if (grid) nodes.push(grid);
        const tech = mkTechDetails(techFacts);
        if (tech) nodes.push(tech);
        f.replaceChildren(...nodes);
      }
      if (askBtn) {
        askBtn.dataset.askPrompt = resolvedAskPrompt;
      }
      if (bd) bd.hidden = false;
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    const closeLegacyDrawer = () => {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd) bd.hidden = true;
    };
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeLegacyDrawer();
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (bd && !bd.hidden) closeLegacyDrawer();
        if (typeof window.fdaiCloseFloatingDrawer === "function") window.fdaiCloseFloatingDrawer();
      }
    });

    function isOpenLiveIncidentTile(item) {
      return String(item.id || "").startsWith("inc:") && safeTone(item.tone) !== "live";
    }

    /* ---------------- 2. GPU RACK MATRIX ---------------- */
    const GPU_NODES = [];
    let selectedGpuId = "";
    function renderGpu() {
      const grid = document.getElementById("gpuRackGrid");
      const detail = document.getElementById("gpuDetailPane");
      if (!grid || !detail) return;
      const visibleNodes = GPU_NODES.filter((n) => matchesSub(n.sub));
      if (!visibleNodes.length) {
        const isLiveEmpty = !GPU_NODES.length;
        const emptyMsg = isLiveEmpty
          ? "수집된 GPU 관측 노드가 없습니다 (미측정)."
          : `선택한 구독(${currentSub})에 등록된 GPU 노드가 없습니다.`;
        const resetBtn = GPU_NODES.length
          ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "gpuResetSub",
              text: "전체 구독 복원",
              on: {
                click: () => {
                  currentSub = "all";
                  const sel = document.getElementById("opsSubFilter");
                  if (sel) sel.value = "all";
                  renderLiveBoard();
                  renderGpu();
                  renderIncidents();
                  renderHilQueue();
                },
              },
            })
          : null;
        grid.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant", style: "grid-column:1/-1" }, domEl("span", { text: emptyMsg }), resetBtn));
        replaceInspectorBody(
          detail,
          mkEmptyBox(
            "선택 가능한 GPU 노드 없음",
            isLiveEmpty
              ? "GPU 관측 수집기(dcgm-exporter / nvidia-smi)에서 보고된 실시간 데이터가 없습니다. 미수집 값은 0으로 표시하지 않습니다."
              : "구독 필터를 전체로 복원하거나 초기 설정에서 GPU 수집기를 연결하세요."
          )
        );
        return;
      }
      if (!visibleNodes.some((n) => n.id === selectedGpuId)) selectedGpuId = visibleNodes[0].id;
      const frag = document.createDocumentFragment();
      visibleNodes.forEach((n) => {
        const sel = n.id === selectedGpuId ? " is-selected" : "";
        const tone = safeTone(n.tone);
        const hasVram = typeof n.vram === "number" && Number.isFinite(n.vram);
        const hasUtil = typeof n.util === "number" && Number.isFinite(n.util);
        const hasTemp = typeof n.temp === "number" && Number.isFinite(n.temp);
        const hasPower = typeof n.power === "number" && Number.isFinite(n.power);
        const hasPowerMax = typeof n.powerMax === "number" && Number.isFinite(n.powerMax) && n.powerMax > 0;
        const vramNum = hasVram ? Math.max(0, Math.min(100, n.vram)) : null;
        const utilNum = hasUtil ? Math.max(0, Math.min(100, n.util)) : null;
        const tempTxt = hasTemp ? `${n.temp}°C` : "온도 미측정";
        const powerTxt = hasPower ? (hasPowerMax ? `${n.power}W/${n.powerMax}W` : `${n.power}W`) : "전력 미측정";
        const queueTxt = typeof n.queue === "number" ? `대기열 ${n.queue}건` : "대기열 미측정";

        const displayName = n.displayName || n.id;
        const hostLabel = n.hostLabel || n.sub || "-";
        if (!n.connected) {
          frag.appendChild(
            domEl(
              "button",
              {
                type: "button",
                className: `ops-gpu-node is-unconnected${sel}`,
                attrs: {
                  "data-gpu-id": n.id,
                  "data-ut-title": `${displayName} · 미연결`,
                  "data-ut-val": "미측정",
                  "data-ut-meta": `${n.model} · 수집기 연결 대기`,
                  "data-ut-tone": "neutral",
                },
                on: {
                  click: (e) => {
                    selectedGpuId = n.id;
                    clearDeepLinkNotFound("gpu");
                    reflectSelectedItemUrl(n.id);
                    renderGpu();
                    openInlineInspectorPane(detail, e.currentTarget);
                  },
                },
              },
              domEl(
                "div",
                { className: "ops-tile-head" },
                domEl("span", { className: "ops-inline-flex" }, mkIcon("/azure-icons/vm-scale-sets.svg", "ops-ico"), domEl("strong", { text: displayName })),
                mkBadge("neutral", n.status, true)
              ),
              domEl("div", { className: "ops-muted", text: `${n.model} · ${hostLabel}` }),
              mkEmptyBox(
                n.isStopped ? "VM 중지됨 (실시간 지표 미측정)" : "데이터 없음 (미측정)",
                n.disconnectedNotice || "dcgm-exporter 연결 대기 중입니다. 우측에서 수집기 연결 가이드를 확인하세요.",
                [domEl("span", { className: "ops-muted", text: "선택 시 우측 상세 패널에서 연결 가이드를 확인합니다." })]
              )
            )
          );
          return;
        }

        const vramLabel = hasVram ? `${vramNum}% (${n.vramGiB || "-"})` : (n.vramGiB || "미측정");
        const utilLabel = `${hasUtil ? utilNum + "%" : "미측정"} · ${tempTxt} · ${powerTxt}`;
        frag.appendChild(
          domEl(
            "button",
            {
              type: "button",
              className: `ops-gpu-node${sel}`,
              attrs: {
                "data-gpu-id": n.id,
                "data-ut-title": `${displayName} · ${n.status}`,
                "data-ut-val": `VRAM ${hasVram ? vramNum + "%" : "미측정"} · GPU ${hasUtil ? utilNum + "%" : "미측정"}`,
                "data-ut-meta": `${tempTxt} · ${powerTxt} · ${queueTxt}`,
                "data-ut-tone": tone,
              },
              on: {
                click: (e) => {
                  selectedGpuId = n.id;
                  clearDeepLinkNotFound("gpu");
                  reflectSelectedItemUrl(n.id);
                  renderGpu();
                  openInlineInspectorPane(detail, e.currentTarget);
                },
              },
            },
            domEl(
              "div",
              { className: "ops-tile-head" },
              domEl("span", { className: "ops-inline-flex" }, mkIcon("/azure-icons/vm-scale-sets.svg", "ops-ico"), domEl("strong", { text: displayName })),
              mkBadge(tone, n.status, true)
            ),
            domEl("div", { className: "ops-muted", text: `${n.model} · ${hostLabel}` }),
            domEl(
              "div",
              {
                className: "ops-gauge-row",
                attrs: {
                  "data-ut-title": `${displayName} · VRAM 점유`,
                  "data-ut-val": vramLabel,
                  "data-ut-meta": `경고 임계선 85% · 범위 ${hostLabel}`,
                  "data-ut-tone": hasVram && vramNum >= 75 ? "sre" : (hasVram ? "live" : "neutral"),
                },
              },
              domEl("div", { className: "ops-gauge-head" }, domEl("span", { text: "VRAM 점유 (임계 85%)" }), domEl("strong", { text: vramLabel })),
              domEl(
                "div",
                { className: `ops-meter-track${hasVram ? "" : " cs-track-unmeasured"}` },
                hasVram ? domEl("div", { className: `ops-meter-fill ${vramNum >= 75 ? "is-sre" : ""}`, style: `width:${vramNum}%` }) : null,
                domEl("span", { className: "ops-meter-threshold", style: "left:85%" })
              )
            ),
            domEl(
              "div",
              {
                className: "ops-gauge-row",
                attrs: {
                  "data-ut-title": `${displayName} · GPU 사용률`,
                  "data-ut-val": `${hasUtil ? utilNum + "%" : "미측정"} · ${tempTxt}`,
                  "data-ut-meta": `전력 ${powerTxt} · 임계선 90%`,
                  "data-ut-tone": hasUtil && utilNum >= 80 ? "sre" : (hasUtil ? "live" : "neutral"),
                },
              },
              domEl("div", { className: "ops-gauge-head" }, domEl("span", { text: "GPU 사용률 · 온도 · 전력" }), domEl("strong", { text: utilLabel })),
              domEl(
                "div",
                { className: `ops-meter-track${hasUtil ? "" : " cs-track-unmeasured"}` },
                hasUtil ? domEl("div", { className: `ops-meter-fill ${utilNum >= 80 ? "is-sre" : ""}`, style: `width:${utilNum}%` }) : null,
                domEl("span", { className: "ops-meter-threshold", style: "left:90%" })
              )
            )
          )
        );
      });
      grid.replaceChildren(frag);

      const cur = visibleNodes.find((x) => x.id === selectedGpuId) || visibleNodes[0];
      const probeBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "sidebar" },
        text: opsTx("드라이버 조회 미리보기", "Preview the driver check"),
        on: {
          click: async () => {
            const nodeName = cur.displayName || cur.id;
            const title = opsTx("드라이버 조회 미리보기", "Driver check preview");
            const meta = opsTx(`대상 노드: ${nodeName}`, `Node: ${nodeName}`);
            const defaultCommand = "nvidia-smi --query-gpu=driver_version,name --format=csv,noheader";
            try {
              const res = await fetch("/api/v1/operations/gpu/driver-probe/dry-run", {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ targets: [cur.id] }),
              });
              const data = await res.json();
              const plan = data && data.plan ? data.plan : {};
              const command = plan.whitelisted_commands && typeof plan.whitelisted_commands === "object"
                ? Object.values(plan.whitelisted_commands)[0]
                : "";
              const denials = Array.isArray(plan.denial_reasons) ? plan.denial_reasons.filter(Boolean) : [];
              const skipped = Array.isArray(plan.skipped_stopped_targets) ? plan.skipped_stopped_targets : [];
              const seconds = plan.timeout_secs || 15;
              const maxVms = plan.max_blast_radius_vms || 5;
              openDetailDrawer(
                title,
                meta,
                [
                  [opsTx("실행할 명령", "Command it would run"), String(command || defaultCommand)],
                  [opsTx("원격 조회 설정", "Remote check setting"), plan.opt_in_enabled ? opsTx("켜짐 (승인 필요)", "On (approval needed)") : opsTx("꺼짐", "Off")],
                  [opsTx("실행 제한", "Limits"), opsTx(`최대 ${seconds}초, 한 번에 VM ${maxVms}대, 1시간에 한 번`, `Up to ${seconds} seconds, ${maxVms} VMs at a time, once an hour`)],
                  [opsTx("중지된 VM", "Stopped VMs"), skipped.length ? opsTx(`제외함 (${skipped.join(", ")})`, `Left out (${skipped.join(", ")})`) : opsTx("켜지 않음", "Never started")],
                  denials.length ? [opsTx("지금 실행할 수 없는 이유", "Why it cannot run now"), denials.join(" | ")] : null,
                ].filter(Boolean),
                opsTx(
                  "아직 아무것도 실행하지 않았습니다. 실제로 조회하려면 원격 조회 설정을 켠 뒤, 요청한 사람이 아닌 다른 담당자의 승인을 받아야 합니다. 드라이버 설치나 재부팅은 하지 않습니다.",
                  "Nothing has been run yet. To run the check, turn on the remote check setting and get an approval from someone other than the requester. It never installs a driver or restarts a VM."
                ),
                {
                  itemId: cur.id, badgeText: opsTx("미리보기", "Preview"), badgeTone: "live",
                  techFacts: plan.dry_run_digest ? [[opsTx("미리보기 확인값", "Preview digest"), plan.dry_run_digest]] : [], footerLinks: [],
                }
              );
            } catch (_err) {
              openDetailDrawer(
                title,
                meta,
                [[opsTx("상태", "Status"), opsTx("미리보기를 불러오지 못했습니다. VM은 바뀌지 않았습니다.", "The preview could not be loaded. The VM was not changed.")]],
                opsTx("네트워크와 서버 연결을 확인한 뒤 다시 시도하세요.", "Check the network and the server connection, then try again."),
                { itemId: cur.id, badgeText: opsTx("오류", "Error"), badgeTone: "neutral", techFacts: [], footerLinks: [] }
              );
            }
          },
        },
      });
      const guideBtn = cur.isStopped || cur.isStale ? null : domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-accent",
        id: "gpuConnectGuideBtn",
        attrs: { "data-action-surface": "sidebar" },
        text: "수집기(dcgm-exporter) 연결 가이드 열기",
        on: {
          click: () => {
            openDetailDrawer(
              "dcgm-exporter 수집기 연결 가이드",
              `대상 노드: ${cur.displayName || cur.id}`,
              [
                ["대상 GPU 노드", cur.displayName || cur.id],
                ["현재 상태", cur.status || "미연결"],
                ["1단계", "클러스터에 dcgm-exporter DaemonSet 배포"],
                ["2단계", "Prometheus / Azure Monitor 스크래핑 연결"],
                ["3단계", "초기 설정 화면에서 수집기 프로브 재확인"],
              ],
              `${cur.displayName || cur.id} 노드의 GPU 메트릭 수집기가 연결되지 않아 지표가 미측정 상태입니다. 연결 후 60초 이내에 VRAM·온도·전력 지표가 반영됩니다.`,
              {
                itemId: cur.id,
                badgeText: "수집기 가이드",
                badgeTone: "neutral",
                techFacts: [],
                footerLinks: [{ label: "초기 설정으로 이동 →", href: "/settings/scope" }],
              }
            );
          },
        },
      });
      replaceInspectorBody(detail, ...opsGpuBody(cur, {
        guideBtn,
        probeBtn,
        tools: [
          opsAskAiButton(`${cur.displayName || cur.id} GPU 노드의 상태와 이상 징후를 설명해 줘.`, "gpu", cur.id),
          mkCopyLinkBtn("gpu", cur.id),
        ],
      }));
    }
