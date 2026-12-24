    let VR_BACKEND_SUMMARY = null;
    function syncVulnRiskCounts() {
      const tc = VR_BACKEND_SUMMARY?.tier_counts && typeof VR_BACKEND_SUMMARY.tier_counts === "object"
        ? VR_BACKEND_SUMMARY.tier_counts
        : null;
      const confCnt = tc && Number.isFinite(Number(tc.confirmed)) ? Number(tc.confirmed) : VR_ITEMS.filter((x) => x.tier === "confirmed").length;
      const latCnt = tc && Number.isFinite(Number(tc.latent)) ? Number(tc.latent) : VR_ITEMS.filter((x) => x.tier === "latent").length;
      const predCnt = tc && Number.isFinite(Number(tc.predictive)) ? Number(tc.predictive) : VR_ITEMS.filter((x) => x.tier === "predictive").length;
      const totalCnt = tc && Number.isFinite(Number(tc.total)) ? Number(tc.total) : VR_ITEMS.length;
      const qNorm = typeof vrQuery === "string" ? vrQuery.trim().toLowerCase() : "";
      const kevOn = typeof vrKevOnly === "boolean" ? vrKevOnly : false;
      const tierKey = typeof vrTier === "string" ? vrTier : "all";
      const expKey = typeof vrExp === "string" ? vrExp : "all";
      const matchBase = (it) => {
        const tOk = tierKey === "all" || it.tier === tierKey;
        const kevOk = !kevOn || Boolean(it.knownExploited) || (it.tier === "confirmed" && /kev|악용/i.test(`${it.tierLabel || ""} ${it.title || ""} ${it.evidence || ""}`));
        const qOk = !qNorm || `${it.id} ${it.title} ${it.resource} ${it.tierLabel} ${it.confLabel}`.toLowerCase().includes(qNorm);
        return tOk && kevOk && qOk && (typeof matchesOpsQuery !== "function" || matchesOpsQuery("vulnerability-risk", it));
      };
      const tierScoped = VR_ITEMS.filter(matchBase);
      const expCounts = {
        all: tierScoped.length,
        exposed: tierScoped.filter((x) => x.exposure === "exposed").length,
        internal: tierScoped.filter((x) => x.exposure === "internal").length,
        not_deployed: tierScoped.filter((x) => x.exposure === "not_deployed").length,
      };
      const expScoped = expKey === "all" ? tierScoped : tierScoped.filter((x) => x.exposure === expKey);
      const confCounts = {
        all: expScoped.length,
        proven: expScoped.filter((x) => x.conf === "proven").length,
        verified: expScoped.filter((x) => x.conf === "verified").length,
        corroborated: expScoped.filter((x) => x.conf === "corroborated").length,
        reported: expScoped.filter((x) => x.conf === "reported").length,
        hypothesis: expScoped.filter((x) => x.conf === "hypothesis").length,
      };
      const tierLabels = {
        all: `전체 계층 (${opsFormatNumber(totalCnt)})`,
        confirmed: `① 확인된 취약점 · CVE/KEV (${opsFormatNumber(confCnt)})`,
        latent: `② 노출 · 연계 위험 (${opsFormatNumber(latCnt)})`,
        predictive: `③ 사전 점검 신호 · 조기 주의 (${opsFormatNumber(predCnt)})`,
      };
      document.querySelectorAll("[data-vr-tier]").forEach((b) => {
        const k = b.getAttribute("data-vr-tier") || "all";
        if (tierLabels[k]) b.textContent = tierLabels[k];
      });
      const vrRiskTabBadge = document.getElementById("vrViewBadgeRisk");
      if (vrRiskTabBadge) vrRiskTabBadge.textContent = opsFormatNumber(totalCnt);
      document.querySelectorAll("[data-vr-exp]").forEach((b) => {
        const k = b.getAttribute("data-vr-exp") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(expCounts, k)) {
          badge.textContent = opsFormatNumber(expCounts[k]);
        }
      });
      document.querySelectorAll("[data-vr-conf]").forEach((b) => {
        const k = b.getAttribute("data-vr-conf") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(confCounts, k)) {
          badge.textContent = opsFormatNumber(confCounts[k]);
        }
      });
      const covEl = document.getElementById("vrCoverageItems");
      if (covEl) {
        if (isLiveDataMode() && !hydratedPanels.has("vulnerability-risk") && !hydratedPanels.has("code-security") && !VR_ITEMS.length) {
          covEl.replaceChildren(
            mkBadge("neutral", "확인된 취약점 미측정", true),
            mkBadge("neutral", "노출 · 연계 위험 미측정", true),
            mkBadge("neutral", "사전 점검 신호 미측정", true)
          );
        } else {
          const easmProj = VR_BACKEND_SUMMARY?.easm_outside_in_projection && typeof VR_BACKEND_SUMMARY.easm_outside_in_projection === "object"
            ? VR_BACKEND_SUMMARY.easm_outside_in_projection
            : null;
          const easmTotal = Number(easmProj?.tier_counts?.total || 0);
          const easmShadow = Number(easmProj?.reconciliation_counts?.unmanaged_shadow_it || 0);
          const _easmEn = String(document.documentElement.lang || "").toLowerCase().startsWith("en");
          const easmBadge = easmTotal > 0
            ? mkBadge(
                easmShadow > 0 ? "sec" : "sre",
                _easmEn
                  ? `EASM External Surface ${opsFormatNumber(easmTotal)}${easmShadow > 0 ? ` (Shadow IT ${opsFormatNumber(easmShadow)})` : ""}`
                  : `EASM 외부 표면 ${opsFormatNumber(easmTotal)}건${easmShadow > 0 ? ` (Shadow IT ${opsFormatNumber(easmShadow)})` : ""}`,
                true
              )
            : mkBadge("neutral", _easmEn ? "EASM External Surface not collected (0)" : "EASM 외부 표면 미수집 (0건)", true);
          easmBadge.setAttribute(
            "data-ut-tip",
            _easmEn
              ? "Outside-in EASM public IP/FQDN surface count (tracked separately from the vulnerability item list's exposed count)."
              : "외부 관점(EASM) 공인 IP·FQDN 공격 표면 자산 수입니다. 좌측 '외부 노출' 필터(취약점 항목 수)와 별도 집계됩니다."
          );
          const exposedItemCnt = VR_ITEMS.filter((x) => x.exposure === "exposed").length;
          covEl.replaceChildren(
            mkBadge("sec", `실측 취약점 ${opsFormatNumber(confCnt)}건`, true),
            mkBadge("sre", `노출·연계 ${opsFormatNumber(latCnt)}건`, true),
            mkBadge("human", `사전 신호 ${opsFormatNumber(predCnt)}건`, true),
            easmBadge,
            exposedItemCnt > 0 ? mkBadge("neutral", `인터넷 노출 항목 ${opsFormatNumber(exposedItemCnt)}건`, false) : null
          );
        }
      }
      if (!isLiveDataMode() || hydratedPanels.has("vulnerability-risk") || hydratedPanels.has("code-security") || VR_ITEMS.length) {
        const riskCnt = confCnt + latCnt;
        setHubBadge("hubBadgeSecurity", String(riskCnt), `취약점 · 노출 위험 ${opsFormatNumber(riskCnt)}건`);
      }
    }
    function renderVulnRiskInspector(cur) {
      const insp = document.getElementById("vrInspectorPane");
      if (!insp) return;
      if (!cur) {
        replaceInspectorBody(
          insp,
          mkEmptyBox(
            "선택된 위험 항목 없음",
            !VR_ITEMS.length && isLiveDataMode()
              ? "수집된 취약점·노출 위험 신호가 없습니다 (미측정)."
              : "필터 조건을 조정하거나 검색어를 초기화하세요."
          )
        );
        return;
      }
      const hopStageLabels = ["1단계 · 진입 / 조건", "2단계 · 주요 지점", "3단계 · 예상 영향", "4단계 · 확산 자산"];
      const tierCategoryLabel = cur.tier === "confirmed"
        ? "확인된 취약점 (CVE · 스캔 실측)"
        : cur.tier === "latent"
        ? "노출 · 연계 위험 (구성·권한 경로)"
        : "사전 점검 신호 (조기 주의 · 취약점 미합산)";
      const vrTargetLabel = (() => {
        const raw = String(cur.resource || "").trim();
        if (!raw) return "대상 미지정";
        if (raw.includes(" · ") || raw.includes("/")) return raw;
        return hRes(raw);
      })();
      const verifyRows = Array.isArray(cur.verificationChecks) && cur.verificationChecks.length
        ? cur.verificationChecks
        : [
            ["탐지 출처", cur.confLabel || cur.conf || "점검 기록"],
            ["노출 · 경계", `${cur.expLabel} (${vrTargetLabel})`],
            ["확인 수준", cur.tier === "confirmed" ? "확인된 취약점 · 패치 우선 검토" : (cur.tier === "latent" ? "노출 · 구성 연계 위험 · 선제 완화 권고" : "사전 점검 신호 · 읽기 전용 조사 및 검토 대상")],
          ];
      const stepList = Array.isArray(cur.recommendedSteps) && cur.recommendedSteps.length
        ? cur.recommendedSteps
        : (cur.tier === "confirmed"
          ? [
              "코드 보안 화면에서 취약 코드 위치와 권장 패치 버전을 확인하세요.",
              "외부 노출·도달성 범위를 점검하고 패치 PR 및 테스트 검증을 진행하세요.",
              "배포 후 재스캔으로 취약점 해소를 최종 확인하세요.",
            ]
          : cur.tier === "latent"
          ? [
              "노출 경로에 연결된 접근 규칙·과권한 설정을 기준선과 대조하세요.",
              "승인 대기함 또는 설정 기준선에서 최소 권한·접근 제한 완화를 검토하세요.",
              "완화 적용 후 노출 경로 해소 여부를 재측정하세요.",
            ]
          : [
              "해당 대상의 실제 구성·코드와 최근 변경 이력을 읽기 전용으로 확인하세요.",
              "단순 상관 신호인지 실제 노출·영향 경로인지 심층 조사로 판별하세요.",
              "필요 시 감시 전용 검토를 거쳐 승인 절차로 완화 정책을 반영하세요.",
            ]);
      const techPairs = [
        ["CVE / 규칙 ID", cur.rawSignal || cur.id],
        (cur.rawTargetId || cur.resource) ? ["대상 리소스 ID", cur.rawTargetId || cur.resource] : null,
      ].filter(Boolean).slice(0, 2);

      replaceInspectorBody(
        insp,
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "ops-tile-head" }, mkBadge(cur.tone, cur.tierLabel, true), mkCopyLinkBtn("vulnerability-risk", cur.id)),
          domEl("strong", { style: "font-size:14px;line-height:1.4", text: cur.humanTitle || cur.title }),
          domEl("span", { className: "ops-muted insp-kv-wrap", attrs: { "data-ut-tip": cur.rawTargetId || cur.resource }, text: `영향 대상: ${vrTargetLabel} · ${cur.expLabel}` })
        ),
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "insp-title", text: "1. 핵심 위험 요약" }),
          mkSummaryCard(cur.evidence)
        ),
        mkKvGrid([
          ["위험 계층", tierCategoryLabel],
          ["영향 대상", vrTargetLabel, cur.rawTargetId || cur.resource],
          ["노출 상태", cur.expLabel],
          ["확인 신뢰도", cur.confLabel],
          ["담당 에이전트", (cur.agents || []).map(hActor).join(", ")],
        ]),
        domEl(
          "div",
          { className: "insp-card" },
          domEl(
            "div",
            { className: "ops-tile-head" },
            domEl("div", { className: "insp-title", style: "margin:0", text: "2. 영향 경로 및 확산 단계" }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              text: "영향 경로 복사",
              attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
              on: {
                click: (ev) => opsCopyJson({
                  id: cur.id,
                  tier: cur.tier,
                  tier_label: cur.tierLabel,
                  title: cur.humanTitle || cur.title,
                  resource: cur.resource,
                  exposure: cur.exposure,
                  confidence: cur.conf,
                  hops: cur.hops || [],
                  evidence: cur.evidence,
                  recommended_steps: stepList,
                  limitation: cur.limitation,
                  time: cur.time,
                }, "영향 경로 요약", ev.currentTarget),
              },
            })
          ),
          ...(cur.hops || []).map((h, i) => mkKv(hopStageLabels[i] || `${i + 1}단계`, h, { wrap: true }))
        ),
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "insp-title", text: "3. 확인 수준 및 경계" }),
          ...verifyRows.map(([k, v]) => mkKv(k, v, { wrap: true }))
        ),
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "insp-title", text: "4. 지금 운영자가 할 일 (권장 조치)" }),
          domEl(
            "ol",
            { style: "margin:0 0 8px 18px;padding:0;display:grid;gap:4px;font-size:12.5px;line-height:1.5;color:var(--cs-text)" },
            ...stepList.map((st) => domEl("li", { text: st }))
          ),
          domEl("p", { className: "ops-muted", style: "margin:0 0 8px;font-size:12px", text: `판단 한계: ${cur.limitation}` }),
          domEl(
            "div",
            { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
            domEl("a", {
              className: "cs-btn cs-btn-accent",
              href: buildPanelItemUrl(cur.nextAction || "code-security", cur.rawTargetId || cur.id),
              attrs: { "data-action-surface": "navigate" },
              text: String(cur.nextLabel || "상세 화면 열기").replace(/\s*→\s*$/, ""),
            }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "chat" },
              text: "이 위험 항목 AI 채팅 질의",
              on: {
                click: () => openChatWithPrompt(
                  `${cur.id} · ${cur.humanTitle || cur.title} 위험 항목의 근거와 안전한 대응 초안을 검토해 줘.`,
                  { source_domain: "operations", source_panel: "vulnerability-risk", entity_id: cur.id, display_title: cur.humanTitle || cur.title }
                ),
              },
            }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              text: "체크리스트 추가",
              attrs: { "data-no-float-open": "true", "data-action-surface": "none" },
              on: {
                click: (ev) => opsAddChecklist(
                  `[취약점 ${cur.id}] ${cur.humanTitle || cur.title} (${cur.resource})`,
                  { panel: "vulnerability-risk", entityId: cur.id, tier: cur.tier },
                  ev.currentTarget
                ),
              },
            })
          )
        ),
        mkTechDetails(techPairs)
      );
    }
    let vrPage = 1;
    let vrKevOnly = false;
    let vrSort = null;
    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("vrTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      vrSort = ev.detail;
      vrPage = 1;
      renderVulnRisk();
    });
    const VR_PAGE_SIZE = 15;
    function renderVulnRisk() {
      syncVulnRiskCounts();
      const tbody = document.getElementById("vrTableBody");
      const insp = document.getElementById("vrInspectorPane");
      const sum = document.getElementById("vrResultSummary");
      const pagerHost = document.getElementById("vrTablePager");
      if (!tbody || !insp) return;
      const q = vrQuery.trim().toLowerCase();
      const vrResetBtn = document.getElementById("vrResetFiltersBtn");
      if (vrResetBtn) vrResetBtn.hidden = vrTier === "all" && vrExp === "all" && vrConf === "all" && !vrKevOnly && !q;
      const rows = VR_ITEMS.filter((it) => {
        const tOk = vrTier === "all" || it.tier === vrTier;
        const eOk = vrExp === "all" || it.exposure === vrExp;
        const cOk = vrConf === "all" || it.conf === vrConf;
        const kevOk = !vrKevOnly || Boolean(it.knownExploited) || (it.tier === "confirmed" && /kev|악용/i.test(`${it.tierLabel || ""} ${it.title || ""} ${it.evidence || ""}`));
        const qOk = !q || `${it.id} ${it.title} ${it.resource} ${it.tierLabel} ${it.confLabel}`.toLowerCase().includes(q);
        return tOk && eOk && cOk && kevOk && qOk && matchesOpsQuery("vulnerability-risk", it);
      });
      if (vrSort) rows.sort((a, b) => compareVulnRiskRows(a, b, vrSort));
      if (!rows.length) {
        if (sum) sum.textContent = `표시 0 / 전체 ${VR_ITEMS.length}건 · 필터 조건을 조정하거나 검색어를 초기화하세요.`;
        if (pagerHost) pagerHost.replaceChildren();
        const emptyText = !VR_ITEMS.length && isLiveDataMode()
          ? "수집된 취약점·노출 위험 항목이 없습니다 (미측정 또는 0건)."
          : "선택한 계층·노출·신뢰도 조건에 일치하는 항목이 없습니다.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: emptyText }))
        );
        renderVulnRiskInspector(null);
        return;
      }
      const totalPages = Math.max(1, Math.ceil(rows.length / VR_PAGE_SIZE));
      if (vrPage > totalPages) vrPage = totalPages;
      if (vrPage < 1) vrPage = 1;
      const pageStart = (vrPage - 1) * VR_PAGE_SIZE;
      const pageRows = rows.slice(pageStart, pageStart + VR_PAGE_SIZE);
      if (!rows.some((r) => r.id === selectedVrId)) selectedVrId = pageRows[0].id;
      if (sum) {
        sum.textContent = rows.length > VR_PAGE_SIZE
          ? `표시 ${pageStart + 1}–${pageStart + pageRows.length} / 필터 ${rows.length}건 (전체 ${VR_ITEMS.length}건) · 항목을 선택하면 우측에 영향 경로·판단 한계·권장 조치가 열립니다.`
          : `표시 ${rows.length} / 전체 ${VR_ITEMS.length}건 · 항목을 선택하면 우측에 영향 경로·판단 한계·권장 조치가 열립니다.`;
      }
      const frag = document.createDocumentFragment();
      pageRows.forEach((it) => {
        const expTone = it.exposure === "exposed" ? "sec" : it.exposure === "internal" ? "sre" : "neutral";
        const isActive = it.id === selectedVrId;
        const selectVr = (triggerEl) => {
          selectedVrId = it.id;
          tbody.querySelectorAll("tr[data-vr-id]").forEach((r) => {
            const on = r.getAttribute("data-vr-id") === it.id;
            r.classList.toggle("row-active", on);
            r.setAttribute("aria-selected", String(on));
          });
          renderVulnRiskInspector(it);
          clearDeepLinkNotFound("vulnerability-risk");
          reflectSelectedItemUrl(it.id);
          openInlineInspectorPane(insp, triggerEl, { userGesture: true });
        };
        const rowTitle = it.humanTitle || it.title;
        const rowHint = it.listHint || (String(it.evidence || "").split(/(?<=[.!?])\s+/)[0] || "");
        const baseVrId = String(it.id || "").replace(/#\d+$/, "");
        const showCodePrefix = /^(?:CVE-|GHSA-|CWE-|LATENT-|PRED-)/i.test(baseVrId) && !String(rowTitle).includes(baseVrId);
        const displayTitle = showCodePrefix ? `${baseVrId} · ${rowTitle}` : rowTitle;
        frag.appendChild(
          domEl(
            "tr",
            {
              className: isActive ? "row-active" : "",
              style: "cursor:pointer",
              attrs: { "data-vr-id": it.id, tabindex: "0", "aria-selected": String(isActive) },
              on: {
                click: (e) => {
                  e.stopPropagation();
                  selectVr(e.currentTarget);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.stopPropagation();
                    selectVr(e.currentTarget);
                  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    e.stopPropagation();
                    const trs = Array.from(tbody.querySelectorAll("tr[data-vr-id]"));
                    const idx = trs.indexOf(e.currentTarget);
                    if (idx >= 0 && trs.length) {
                      const nextTr = trs[(idx + (e.key === "ArrowDown" ? 1 : -1) + trs.length) % trs.length];
                      nextTr.focus();
                      nextTr.click();
                    }
                  }
                },
              },
            },
            domEl("td", null, mkStatusInline(it.tone, it.tierLabel, true)),
            domEl(
              "td",
              null,
              domEl(
                "div",
                { className: "ops-inline-flex" },
                mkIcon(it.icon, "ops-ico-sm"),
                (() => {
                  const strongEl = domEl("strong", { attrs: { "data-ut-tip": displayTitle } });
                  const parts = String(displayTitle || "").split(/(\((?:CVE|GHSA|CWE)-[A-Za-z0-9_-]+\)|(?:CVE|GHSA|CWE)-[A-Za-z0-9_-]+)/g);
                  parts.forEach((part) => {
                    if (!part) return;
                    if (/^\(?(?:CVE|GHSA|CWE)-[A-Za-z0-9_-]+\)?$/.test(part)) {
                      strongEl.appendChild(domEl("span", { className: "ops-nowrap-code", text: part }));
                    } else {
                      strongEl.appendChild(document.createTextNode(part));
                    }
                  });
                  return strongEl;
                })()
              ),
              rowHint ? domEl("div", { className: "ops-muted", style: "font-size:12px;margin-top:2px;line-height:1.4", text: rowHint }) : null,
              domEl("div", { className: "ops-muted ops-mono", style: "font-size:12px;margin-top:2px;overflow-wrap:anywhere", attrs: { "data-ut-tip": it.rawTargetId || it.resource }, text: it.resource })
            ),
            domEl("td", null, mkStatusInline(expTone, it.expLabel, true)),
            domEl("td", { text: it.confLabel }),
            domEl("td", { className: "ops-mono", text: it.time })
          )
        );
      });
      tbody.replaceChildren(frag);
      if (pagerHost) {
        if (rows.length > VR_PAGE_SIZE) {
          pagerHost.replaceChildren(
            buildTablePager(rows.length, VR_PAGE_SIZE, vrPage, (nextPage) => {
              vrPage = nextPage;
              renderVulnRisk();
            })
          );
        } else {
          pagerHost.replaceChildren();
        }
      }
      const cur = rows.find((r) => r.id === selectedVrId) || pageRows[0];
      renderVulnRiskInspector(cur);
    }
    let vrActiveView = "risk";
    const VR_VIEW_HINTS = {
      risk: "항목을 클릭하면 우측 상세 사이드바에 영향 경로 · 판단 한계 · 권장 조치가 표시됩니다.",
      entra: "이상 신호 행 · 일자별 추이 · 가명화 액터를 클릭하면 우측 상세 사이드바에 분석 상세가 표시됩니다.",
      shield: "구독 경계 · 차단점 · 탐지 시그니처 · 분석 카드를 클릭하면 우측 상세 사이드바가 열립니다.",
      advisor: "보안 권장사항 행을 클릭하면 우측 상세 사이드바에 영향 리소스 및 Fix PR 검토 패널이 열립니다.",
    };
    function setVrActiveView(viewKey, opts = {}) {
      const valid = new Set(["risk", "entra", "shield", "advisor"]);
      const next = valid.has(String(viewKey || "")) ? String(viewKey) : "risk";
      const changed = next !== vrActiveView;
      vrActiveView = next;
      document.querySelectorAll("[data-vr-view]").forEach((btn) => {
        const on = btn.getAttribute("data-vr-view") === next;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      document.querySelectorAll("[data-vr-view-pane]").forEach((pane) => {
        pane.hidden = pane.getAttribute("data-vr-view-pane") !== next;
      });
      const hintEl = document.getElementById("vrSubviewHint");
      if (hintEl && VR_VIEW_HINTS[next]) hintEl.textContent = VR_VIEW_HINTS[next];
      const filterHost = document.getElementById("vrFilterCollapseHost");
      if (filterHost) filterHost.hidden = next !== "risk";
      if (changed && !opts.keepDrawer && typeof window.fdaiCloseFloatingDrawer === "function") {
        window.fdaiCloseFloatingDrawer(false);
      }
      if (!opts.skipUrl) {
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ view: next === "risk" ? null : next });
        } else if (typeof window.fdaiOpsUrlSet === "function") {
          window.fdaiOpsUrlSet({ view: next === "risk" ? null : next });
        }
      }
    }
    window.fdaiSetVrSubView = setVrActiveView;
    document.querySelectorAll("[data-vr-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.getAttribute("data-vr-view") || "risk";
        setVrActiveView(next);
        window.fdaiAnnounce?.(`보안 하위 보기 전환: ${btn.textContent?.trim() || next}`);
      });
    });
    (() => {
      try {
        const initView = new URLSearchParams(location.search || "").get("view");
        if (initView && ["risk", "entra", "shield", "advisor"].includes(initView)) {
          setVrActiveView(initView, { skipUrl: true, keepDrawer: true });
        }
      } catch (_e) { /* ignore malformed query */ }
    })();

    document.querySelectorAll("[data-vr-tier]").forEach((b) => b.addEventListener("click", () => {
      vrTier = b.getAttribute("data-vr-tier") || "all";
      vrPage = 1;
      document.querySelectorAll("[data-vr-tier]").forEach((x) => { const on = x === b; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ tier: vrTier === "all" ? null : vrTier });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ tier: vrTier === "all" ? null : vrTier });
      }
      renderVulnRisk();
      window.fdaiAnnounce?.(`취약점 등급 필터 적용: ${document.querySelectorAll("#vrTableBody tr[data-vr-id]").length}건 표시`);
    }));
    document.querySelectorAll("[data-vr-exp]").forEach((b) => b.addEventListener("click", () => {
      vrExp = b.getAttribute("data-vr-exp") || "all";
      vrPage = 1;
      document.querySelectorAll("[data-vr-exp]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ exp: vrExp === "all" ? null : vrExp });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ exp: vrExp === "all" ? null : vrExp });
      }
      renderVulnRisk();
      window.fdaiAnnounce?.(`취약점 노출 필터 적용: ${document.querySelectorAll("#vrTableBody tr[data-vr-id]").length}건 표시`);
    }));
    document.querySelectorAll("[data-vr-conf]").forEach((b) => b.addEventListener("click", () => {
      vrConf = b.getAttribute("data-vr-conf") || "all";
      vrPage = 1;
      document.querySelectorAll("[data-vr-conf]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ conf: vrConf === "all" ? null : vrConf });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ conf: vrConf === "all" ? null : vrConf });
      }
      renderVulnRisk();
      window.fdaiAnnounce?.(`취약점 신뢰도 필터 적용: ${document.querySelectorAll("#vrTableBody tr[data-vr-id]").length}건 표시`);
    }));
    const vrSearch = document.getElementById("vrSearchInput");
    const vrClear = document.getElementById("vrSearchClear");
    const vrSearchDebounced = opsDebounce(() => renderVulnRisk(), 220);
    vrSearch?.addEventListener("input", () => { vrQuery = vrSearch.value || ""; vrPage = 1; if (vrClear) vrClear.hidden = !vrQuery; vrSearchDebounced(); });
    vrSearch?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        vrSearch.value = "";
        vrQuery = "";
        vrPage = 1;
        if (vrClear) vrClear.hidden = true;
        renderVulnRisk();
      }
    });
    vrClear?.addEventListener("click", () => { if (vrSearch) vrSearch.value = ""; vrQuery = ""; vrPage = 1; vrClear.hidden = true; renderVulnRisk(); });
    document.getElementById("vrKevOnlyBtn")?.addEventListener("click", (ev) => {
      vrKevOnly = !vrKevOnly;
      vrPage = 1;
      const btn = ev.currentTarget;
      if (btn instanceof HTMLElement) {
        btn.classList.toggle("is-active", vrKevOnly);
        btn.setAttribute("aria-pressed", String(vrKevOnly));
        btn.setAttribute("data-vr-kev-only", String(vrKevOnly));
      }
      renderVulnRisk();
    });
    document.getElementById("vrResetFiltersBtn")?.addEventListener("click", () => {
      vrTier = "all"; vrExp = "all"; vrConf = "all"; vrKevOnly = false; vrQuery = ""; vrPage = 1;
      const kevBtn = document.getElementById("vrKevOnlyBtn");
      if (kevBtn) { kevBtn.classList.remove("is-active"); kevBtn.setAttribute("aria-pressed", "false"); kevBtn.setAttribute("data-vr-kev-only", "false"); }
      if (vrSearch) vrSearch.value = "";
      if (vrClear) vrClear.hidden = true;
      document.querySelectorAll("[data-vr-tier]").forEach((x) => { const on = x.getAttribute("data-vr-tier") === "all"; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      document.querySelectorAll("[data-vr-exp]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-vr-exp") === "all"));
      document.querySelectorAll("[data-vr-conf]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-vr-conf") === "all"));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ tier: null, exp: null, conf: null, kev: null, q: null });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ tier: null, exp: null, conf: null, kev: null, q: null });
      }
      renderVulnRisk();
      window.fdaiAnnounce?.("취약점·노출 위험 필터를 초기화했습니다.");
      showToast("취약점·노출 위험 필터를 초기화했습니다.");
    });
    document.getElementById("vrBriefBtn")?.addEventListener("click", (ev) => {
      const confCnt = VR_ITEMS.filter((x) => x.tier === "confirmed").length;
      const latCnt = VR_ITEMS.filter((x) => x.tier === "latent").length;
      const predCnt = VR_ITEMS.filter((x) => x.tier === "predictive").length;
      opsExportBrief(
        "FDAI 취약점 · 노출 위험 브리핑",
        [
          `- 전체: ${opsFormatNumber(VR_ITEMS.length)}건 (확인됨 ${opsFormatNumber(confCnt)} · 노출·연계 ${opsFormatNumber(latCnt)} · 사전 점검 ${opsFormatNumber(predCnt)})`,
          ...VR_ITEMS.slice(0, 10).map((it) => `- **${it.id}** [${it.tierLabel}] ${it.humanTitle || it.title} (${it.resource})`),
        ],
        ev.currentTarget
      );
    });
    document.getElementById("vrExportCsvBtn")?.addEventListener("click", (ev) => {
      const tbl = document.getElementById("vrTable");
      if (tbl) {
        opsExportTableCsv(tbl, "fdai-vulnerability-risk.csv");
        flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
        showToast("현재 표시된 취약점·노출 위험 목록을 CSV로 내보냈습니다.");
      }
    });
    document.getElementById("vrExportJsonlBtn")?.addEventListener("click", (ev) => {
      const q = vrQuery.trim().toLowerCase();
      const rows = VR_ITEMS.filter((it) => {
        const tOk = vrTier === "all" || it.tier === vrTier;
        const eOk = vrExp === "all" || it.exposure === vrExp;
        const cOk = vrConf === "all" || it.conf === vrConf;
        const kevOk = !vrKevOnly || Boolean(it.knownExploited) || (it.tier === "confirmed" && /kev|악용/i.test(`${it.tierLabel || ""} ${it.title || ""} ${it.evidence || ""}`));
        const qOk = !q || `${it.id} ${it.title} ${it.resource} ${it.tierLabel} ${it.confLabel}`.toLowerCase().includes(q);
        return tOk && eOk && cOk && kevOk && qOk && matchesOpsQuery("vulnerability-risk", it);
      });
      opsExportJsonl(rows, "fdai-vulnerability-risk.jsonl", ev.currentTarget);
    });
    document.getElementById("vrTierTabs")?.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft" && e.key !== "Home" && e.key !== "End") return;
      const tabs = Array.from(document.querySelectorAll("#vrTierTabs [data-vr-tier]"));
      if (!tabs.length) return;
      const curIdx = Math.max(0, tabs.indexOf(document.activeElement));
      e.preventDefault();
      const nextIdx = e.key === "Home"
        ? 0
        : e.key === "End"
          ? tabs.length - 1
          : (curIdx + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
      const nextTab = tabs[nextIdx];
      if (nextTab instanceof HTMLElement) {
        nextTab.focus();
        nextTab.click();
      }
    });
    document.getElementById("blExportCsvBtn")?.addEventListener("click", (ev) => {
      const tbl = document.getElementById("blTable");
      if (tbl) {
        opsExportTableCsv(tbl, "fdai-configuration-baselines.csv");
        flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
        showToast("현재 표시된 설정 기준선 목록을 CSV로 내보냈습니다.");
      }
    });
    document.getElementById("blExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(baselineVisibleRows(), "fdai-configuration-baselines.jsonl", ev.currentTarget);
    });
    /* deferred via registerPanelRenderer("vulnerability-risk") (Wave 4 R040) */

    /* ---------------- 6. CONFIGURATION-BASELINES ---------------- */
    const BASELINES = [
      { id: "kv-prod-kr/firewall", icon: "/azure-icons/key-vault.svg", ver: "v2026.11.24", tone: "sec", label: "보안 이탈", count: "2건", time: "19:35:00", before: "publicNetworkAccess: Disabled\nipRules: []", after: "publicNetworkAccess: Enabled (예외 2건 만료)\nipRules: [203.0.113.42/32, 198.51.100.14/32]", note: "HIL-8839 회수 승인으로 기준선 복원 가능" },
      { id: "prod-aks-02/autoscale", icon: "/azure-icons/kubernetes-services.svg", ver: "v2026.11.24", tone: "sre", label: "운영 이탈", count: "1건", time: "19:35:00", before: "maxCount: 12\nminCount: 4", after: "maxCount: 10 (수동 축소 감지)\nminCount: 4", note: "피크 시간대 여유 용량 부족 위험" },
      { id: "nsg-web-kr/inbound", icon: "/azure-icons/network-security-group.svg", ver: "v2026.11.24", tone: "sre", label: "검토 필요", count: "1건", time: "19:20:00", before: "rule-health-probe: priority 200", after: "rule-health-probe: priority 180", note: "우선순위 순서 변경 감지 · 영향 없음 확인 중" },
      { id: "pg-orders-kr/tls", icon: "/azure-icons/postgresql.svg", ver: "v2026.11.24", tone: "live", label: "기준 일치", count: "0건", time: "19:35:00", before: "minimalTlsVersion: TLS1_2\nrequireSecureTransport: ON", after: "minimalTlsVersion: TLS1_2\nrequireSecureTransport: ON", note: "모든 보안·운영 기준선 항목 일치" },
    ];
    let blFilter = "all", selectedBlId = BASELINES[0].id;
    let baselineCoverageFromDb = null;
    let blView = "drift";
    let blSort = null;
    /** The list behind the current tab: one row per rule for the baselines tab, else one per check. */
    function baselineViewRows() {
      const rows = BASELINES.filter((b) => matchesOpsQuery("configuration-baselines", b));
      return blView === "baseline" ? groupBaselinesByRule(rows) : rows;
    }
    function baselineVisibleRows() {
      const bq = blQuery.trim().toLowerCase();
      const rows = baselineViewRows().filter((b) => (blFilter === "all" || b.tone === blFilter)
        && (!bq || `${b.id} ${b.humanTitle || ""} ${b.ver || ""} ${b.label || ""} ${b.note || ""}`.toLowerCase().includes(bq)));
      return blSort ? rows.sort((a, b) => compareBaselineRows(a, b, blSort)) : rows;
    }
    function syncBaselineCounts() {
      const viewRows = baselineViewRows();
      const counts = {
        all: viewRows.length,
        sec: viewRows.filter((b) => b.tone === "sec").length,
        sre: viewRows.filter((b) => b.tone === "sre").length,
        live: viewRows.filter((b) => b.tone === "live").length,
      };
      document.querySelectorAll("[data-bl-filter]").forEach((b) => {
        const k = b.getAttribute("data-bl-filter") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(counts, k)) {
          badge.textContent = String(counts[k]);
        }
      });
      const driftTab = document.querySelector('[data-bl-view="drift"]');
      if (driftTab) {
        const driftCnt = baselineCoverageFromDb && typeof baselineCoverageFromDb.violated_count === "number"
          ? baselineCoverageFromDb.violated_count
          : BASELINES.filter((b) => b.tone === "sec" || b.tone === "sre").length;
        driftTab.textContent = `기준 평가 (이탈 ${driftCnt})`;
      }
      const baseTab = document.querySelector('[data-bl-view="baseline"]');
      if (baseTab && isLiveDataMode()) {
        baseTab.textContent = hydratedPanels.has("configuration-baselines")
          ? `활성 기준선 (규칙 ${groupBaselinesByRule(BASELINES).length}개)`
          : "활성 기준선";
      }
      const heading = document.getElementById("blViewHeading");
      if (heading && (!isLiveDataMode() || hydratedPanels.has("configuration-baselines"))) {
        const days = baselineCoverageFromDb?.window_days;
        const evalHeading = !isLiveDataMode()
          ? "설정 변경 감지 목록"
          : (baselineCoverageFromDb ? `설정 기준 평가${days ? ` (최근 ${days}일)` : ""}` : "설정 기준 평가 (커버리지 미측정)");
        heading.textContent = { baseline: "규칙별 기준선 평가", review: "운영 기준 이탈 검토 목록" }[blView] || evalHeading;
      }
    }
    function renderBaselineInspector(cur) {
      const insp = document.getElementById("blInspectorPane");
      if (!insp) return;
      if (!cur) {
        const isLiveLoading = isLiveDataMode() && !hydratedPanels.has("configuration-baselines");
        replaceInspectorBody(
          insp,
          domEl(
            "div",
            { className: "insp-card" },
            domEl("div", { className: "insp-title", text: isLiveLoading ? "실측 기준선 드리프트 조회 중" : "기준선 상태 요약" }),
            domEl("p", {
              className: "insp-summary",
              text: isLiveLoading
                ? "최신 설정 기준 평가 원장을 불러오는 중입니다..."
                : "현재 실측된 기준선 이탈(Drift) 항목이 없습니다. 조회 전용 경계가 유지되며 미수집 항목은 0건으로 대체하지 않습니다.",
            })
          )
        );
        return;
      }
      // Live checks store a verdict and a reason, not the expected and actual setting values.
      const beforeTitle = cur.valuesCollected === false ? "적용 규칙" : "기준 설정";
      const afterTitle = cur.isRuleGroup ? "리소스별 판정" : (cur.valuesCollected === false ? "평가 결과" : "현재 상태");
      const copyDiffBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: cur.valuesCollected === false ? "평가 내용 복사" : "비교 내용 복사",
        attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
        on: {
          click: async (ev) => {
            const diffText = [
              `# ${cur.humanTitle || cur.id} (${cur.label})`,
              `--- ${beforeTitle} (${cur.ver || "baseline"})`,
              String(cur.before || ""),
              `+++ ${afterTitle}`,
              String(cur.after || ""),
            ].join("\n");
            try {
              if (navigator.clipboard && navigator.clipboard.writeText) {
                await navigator.clipboard.writeText(diffText);
              }
              flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1600);
              showToast(cur.valuesCollected === false ? "설정 평가 내용을 클립보드에 복사했습니다." : "설정 비교 내용을 클립보드에 복사했습니다.");
            } catch (_e) {
              window.__fdaiReportDiag?.("operations", _e);
            }
          },
        },
      });
      const copyBaselineJsonBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "요약 데이터 복사",
        attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
        on: {
          click: (ev) => opsCopyJson({
            id: cur.id,
            title: cur.humanTitle || cur.id,
            version: cur.ver,
            verdict: cur.label,
            drift_count: cur.count,
            observed_at: cur.time,
            note: cur.note,
            before: cur.before,
            after: cur.after,
          }, "설정 기준 요약 데이터", ev.currentTarget),
        },
      });
      const chkBaselineBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "체크리스트 추가",
        attrs: { "data-no-float-open": "true", "data-action-surface": "none" },
        on: {
          click: (ev) => opsAddChecklist(
            `[기준선 복구] ${cur.humanTitle || cur.id} (${cur.label} · ${cur.count})`,
            { panel: "configuration-baselines", entityId: cur.id },
            ev.currentTarget
          ),
        },
      });
      replaceInspectorBody(
        insp,
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "ops-tile-head" }, domEl("span", { className: "ops-inline-flex" }, mkIcon(cur.icon, "ops-ico-sm", "/azure-icons/key-vault.svg"), domEl("strong", { text: cur.humanTitle || cur.id, attrs: { title: cur.humanTitle || cur.id, "data-ut-tip": cur.humanTitle || cur.id } })), domEl("div", { className: "toolbar-inline" }, mkBadge(cur.tone, cur.label, false), copyDiffBtn, copyBaselineJsonBtn, chkBaselineBtn, cur.isRuleGroup ? null : mkCopyLinkBtn("configuration-baselines", cur.id)))
        ),
        mkSummaryCard(cur.note),
        mkKvGrid([
          ["평가 판정", cur.label],
          [cur.isRuleGroup ? "평가 결과" : "변경 건수", cur.count],
          ["기준 버전", cur.ver],
          ["확인 시각", opsFormatTime(cur.time)],
          cur.valuesCollected === false && !cur.isRuleGroup ? ["설정 값 비교", "설정 값 미수집 (비교 불가)"] : null,
        ].filter(Boolean)),
        domEl("div", { className: "insp-card" }, createOpsCodeBlock(cur.before, "yaml", beforeTitle, { prose: true })),
        domEl("div", { className: "insp-card" }, createOpsCodeBlock(cur.after, "yaml", afterTitle, { prose: true })),
        mkTechDetails([
          cur.rawRuleRef ? ["규칙 ID", cur.rawRuleRef] : null,
          cur.rawResourceRef ? ["대상 리소스 ID", cur.rawResourceRef] : null,
        ].filter(Boolean).slice(0, 2))
      );
    }
    let blPage = 1;
    let blQuery = "";
    const BL_PAGE_SIZE = 15;
    function renderBaselines() {
      syncBaselineCounts();
      opsAttachColumnPicker(document.getElementById("blTable"), document.getElementById("blColPickerHost"), "ops-baselines");
      const tbody = document.getElementById("blTableBody");
      const insp = document.getElementById("blInspectorPane");
      const pagerHost = document.getElementById("blTablePager");
      if (!tbody || !insp) return;
      if (isLiveDataMode() && !hydratedPanels.has("configuration-baselines")) {
        if (pagerHost) pagerHost.replaceChildren();
        tbody.replaceChildren(
          domEl(
            "tr",
            null,
            domEl(
              "td",
              { attrs: { colspan: "5" } },
              domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: "실측 기준선 드리프트 조회 중..." }))
            )
          )
        );
        renderBaselineInspector(null);
        return;
      }
      const bq = blQuery.trim().toLowerCase();
      const blSummaryEl = document.getElementById("blActiveFilterSummary");
      if (blSummaryEl) {
        const filterLbl = { all: "전체", sec: "보안 이탈", sre: "운영 이탈", live: "기준 일치" }[blFilter] || blFilter;
        blSummaryEl.textContent = bq ? `필터: ${filterLbl} · 검색 '${blQuery.trim()}'` : `필터: ${filterLbl}`;
      }
      const rows = baselineVisibleRows();
      if (!rows.length) {
        if (pagerHost) pagerHost.replaceChildren();
        tbody.replaceChildren(
          domEl(
            "tr",
            null,
            domEl(
              "td",
              { attrs: { colspan: "5" } },
              domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: "최근 7일 범위 또는 선택한 조건에 해당하는 기준선 이탈 항목이 없습니다." }))
            )
          )
        );
        renderBaselineInspector(null);
        return;
      }
      const totalPages = Math.max(1, Math.ceil(rows.length / BL_PAGE_SIZE));
      if (blPage > totalPages) blPage = totalPages;
      if (blPage < 1) blPage = 1;
      const pageRows = rows.slice((blPage - 1) * BL_PAGE_SIZE, blPage * BL_PAGE_SIZE);
      if (!rows.some((r) => r.id === selectedBlId)) selectedBlId = pageRows[0].id;
      const frag = document.createDocumentFragment();
      pageRows.forEach((b) => {
        const isActive = b.id === selectedBlId;
        const selectBl = (triggerEl) => {
          selectedBlId = b.id;
          tbody.querySelectorAll("tr[data-bl-id]").forEach((r) => {
            const on = r.getAttribute("data-bl-id") === b.id;
            r.classList.toggle("row-active", on);
            r.setAttribute("aria-selected", String(on));
          });
          renderBaselineInspector(b);
          clearDeepLinkNotFound("configuration-baselines");
          if (!b.isRuleGroup) reflectSelectedItemUrl(b.id);
          openInlineInspectorPane(insp, triggerEl, { userGesture: true });
        };
        frag.appendChild(
          domEl(
            "tr",
            {
              className: isActive ? "row-active" : "",
              style: "cursor:pointer",
              attrs: { "data-bl-id": b.id, tabindex: "0", "aria-selected": String(isActive) },
              on: {
                click: (e) => {
                  e.stopPropagation();
                  selectBl(e.currentTarget);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.stopPropagation();
                    selectBl(e.currentTarget);
                  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    e.stopPropagation();
                    const trs = Array.from(tbody.querySelectorAll("tr[data-bl-id]"));
                    const idx = trs.indexOf(e.currentTarget);
                    if (idx >= 0 && trs.length) {
                      const nextTr = trs[(idx + (e.key === "ArrowDown" ? 1 : -1) + trs.length) % trs.length];
                      nextTr.focus();
                      nextTr.click();
                    }
                  }
                },
              },
            },
            domEl(
              "td",
              null,
              domEl("div", { className: "ops-inline-flex" }, mkIcon(b.icon, "ops-ico-sm", "/azure-icons/key-vault.svg"), domEl("strong", { attrs: { title: b.humanTitle || b.id } }, opsHighlightNode(b.ruleLabel || b.humanTitle || b.id, blQuery))),
              b.resourceLeaf ? domEl("div", { className: "ops-muted ops-mono", style: "font-size:12px;margin-top:2px", attrs: { title: b.rawResourceRef || b.resourceLeaf } }, opsHighlightNode(b.resourceLeaf, blQuery)) : null
            ),
            domEl("td", { className: "ops-mono", text: b.ver }),
            domEl("td", null, mkStatusInline(b.tone, b.label, true)),
            domEl("td", { text: b.count }),
            domEl("td", { className: "ops-mono", text: opsFormatTime(b.time) })
          )
        );
      });
      tbody.replaceChildren(frag);
      if (pagerHost) {
        if (rows.length > BL_PAGE_SIZE) {
          pagerHost.replaceChildren(
            buildTablePager(rows.length, BL_PAGE_SIZE, blPage, (np) => {
              blPage = np;
              renderBaselines();
            })
          );
        } else {
          pagerHost.replaceChildren();
        }
      }
      const cur = rows.find((r) => r.id === selectedBlId) || pageRows[0];
      renderBaselineInspector(cur);
    }
    document.querySelectorAll("[data-bl-filter]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      blFilter = b.getAttribute("data-bl-filter") || "all";
      blPage = 1;
      document.querySelectorAll("[data-bl-filter]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ filter: blFilter === "all" ? null : blFilter });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ filter: blFilter === "all" ? null : blFilter });
      }
      renderBaselines();
    }));
    const blSearchInp = document.getElementById("blSearchInput");
    const blSearchDebounced = opsDebounce(() => renderBaselines(), 180);
    blSearchInp?.addEventListener("input", () => {
      blQuery = blSearchInp.value || "";
      blPage = 1;
      blSearchDebounced();
    });
    blSearchInp?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        blSearchInp.value = "";
        blQuery = "";
        blPage = 1;
        renderBaselines();
      }
    });
    document.querySelectorAll("[data-bl-view]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const v = b.getAttribute("data-bl-view");
      blView = v || "drift";
      document.querySelectorAll("[data-bl-view]").forEach((x) => { const on = x === b; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      const nextFilter = v === "review" ? "sre" : "all";
      blFilter = nextFilter;
      blPage = 1;
      document.querySelectorAll("[data-bl-filter]").forEach((x) => x.classList.toggle("is-active", (x.getAttribute("data-bl-filter") || "all") === nextFilter));
      renderBaselines();
    }));
    // The table shows one page, so a column sort has to order the whole list before paging.
    document.getElementById("blTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      blSort = ev.detail;
      blPage = 1;
      renderBaselines();
    });
    /* deferred via registerPanelRenderer("configuration-baselines") (Wave 4 R040) */

    /* ---------------- 7. ALERT-QUALITY PROPOSAL FORM ---------------- */
    let aqViewMode = "core";
    let aqViewChosen = false;
    const AQ_AXIS_HINTS = {
      evaluation: {
        hint: "예: 15분 내 5회 이상 재시작 시 알림 (또는 임계치 180ms)",
        placeholder: "예: 15분 내 5회 이상 재시작 시 알림",
      },
      routing: {
        hint: "예: oncall-sre-primary (알림을 받을 담당 팀 또는 채널)",
        placeholder: "예: oncall-sre-primary",
      },
      suppression: {
        hint: "예: 15m, 30m 또는 야간 억제 창 02:00-04:00",
        placeholder: "예: 15m 또는 02:00-04:00",
      },
    };
    function syncAqViewChips(coreCnt, sigCnt) {
      const totalCnt = (coreCnt || 0) + (sigCnt || 0);
      const coreBtn = document.getElementById("aqViewCoreBtn");
      const sigBtn = document.getElementById("aqViewSignalsBtn");
      const allBtn = document.getElementById("aqViewAllBtn");
      if (coreBtn) coreBtn.textContent = typeof coreCnt === "number" ? `핵심 알림 규칙만 (${coreCnt})` : "핵심 알림 규칙만";
      if (sigBtn) sigBtn.textContent = typeof sigCnt === "number" ? `분석기 세부 신호 (${sigCnt})` : "분석기 세부 신호";
      if (allBtn) allBtn.textContent = typeof coreCnt === "number" ? `전체 보기 (${totalCnt})` : "전체 보기";
      document.querySelectorAll("[data-aq-view]").forEach((btn) => {
        const on = (btn.getAttribute("data-aq-view") || "core") === aqViewMode;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    document.querySelectorAll("[data-aq-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        aqViewMode = btn.getAttribute("data-aq-view") || "core";
        aqViewChosen = true;
        syncAqViewChips();
        if (isLiveDataMode() && opsAlertQualityData) {
          hydrateAlertQualityPanel(opsAlertQualityData);
        }
      });
    });
    function updateAqPreview() {
      const rule = document.getElementById("aqRuleSelect")?.value || "";
      const axis = document.getElementById("aqAxisSelect")?.value || "evaluation";
      const valInput = document.getElementById("aqValueInput");
      const val = valInput?.value || "";
      const axisMeta = AQ_AXIS_HINTS[axis] || AQ_AXIS_HINTS.evaluation;
      const hintEl = document.getElementById("aqAxisHint");
      if (hintEl) hintEl.textContent = axisMeta.hint;
      if (valInput) valInput.setAttribute("placeholder", axisMeta.placeholder);
      const box = document.getElementById("aqPreviewBox");
      if (box) {
        if (!rule) {
          box.replaceChildren(
            domEl("strong", { text: `제안 미리보기 (${axis})` }),
            domEl("div", { className: "ops-muted", text: "선택 가능한 실측 규칙이 없습니다." })
          );
        } else {
          const ruleLabel = hRule(rule);
          const axisMap = { evaluation: "평가 임계·주기", routing: "수신 그룹 라우팅", suppression: "억제 규칙" };
          box.replaceChildren(
            domEl("strong", { text: `제안 미리보기 (${axisMap[axis] || axis})` }),
            domEl("div", { className: "diff-line-del", text: `- ${ruleLabel} (기존 기준 유지)` }),
            domEl("div", { className: "diff-line-add", text: `+ ${ruleLabel} → ${val || "(값 입력 필요)"} (관찰 전용 검토 초안)` })
          );
        }
      }
    }
    document.querySelectorAll("[data-aq-pick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const [rule, axis, val] = (btn.getAttribute("data-aq-pick") || "").split("|");
        const rEl = document.getElementById("aqRuleSelect");
        const aEl = document.getElementById("aqAxisSelect");
        const vEl = document.getElementById("aqValueInput");
        if (rEl && rule) rEl.value = rule;
        if (aEl && axis) aEl.value = axis;
        if (vEl && val) vEl.value = val;
        updateAqPreview();
        showToast(`${hRule(rule)} 항목을 개선 제안 폼에 불러왔습니다.`);
      });
    });
    ["aqRuleSelect", "aqAxisSelect", "aqValueInput"].forEach((id) => {
      const el = document.getElementById(id);
      el?.addEventListener("input", updateAqPreview);
      el?.addEventListener("change", updateAqPreview);
    });
    document.getElementById("aqProposalForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const ruleVal = (document.getElementById("aqRuleSelect")?.value || "").trim();
      const propVal = (document.getElementById("aqValueInput")?.value || "").trim();
      if (!ruleVal) {
        showToast("대상 규칙을 먼저 선택해 주세요.");
        return;
      }
      if (!propVal) {
        showToast("제안 값(임계치·수신 그룹·억제 시간)을 입력해 주세요.");
        document.getElementById("aqValueInput")?.focus();
        return;
      }
      if (!document.getElementById("aqPrecheck")?.checked) {
        showToast("사전 준비된 처리 규칙 확인 체크박스를 선택해 주세요.");
        return;
      }
      const submitBtn = e.currentTarget?.querySelector('button[type="submit"]');
      const axis = document.getElementById("aqAxisSelect")?.value || "evaluation";
      if (!openChatWithPrompt(`${ruleVal} 규칙의 ${axis} 개선안(${propVal})을 모의 검증 초안으로 검토해 줘. 실제 규칙을 변경하거나 큐에 등록하지 마.`)) return;
      flashBtnFeedback(submitBtn, "초안 검토", 1800);
      showToast("개선안 초안을 채팅에서 검토하세요. 규칙 변경·초안 저장·큐 등록은 수행하지 않았습니다.");
    });

    /* ---------------- 8. DETECTION-READINESS COVERAGE MATRIX ---------------- */
    const DET_ROWS = [
      { type: "AKS 클러스터", icon: "/azure-icons/kubernetes-services.svg", pct: 100, count: "14/14", cells: [["정상", "live"], ["정상", "live"], ["정상", "live"], ["정상", "live"], ["검증됨", "live"]], detail: "모든 클러스터 파드 수명주기·메트릭·활동 로그가 정상 수집되고 있습니다." },
      { type: "PostgreSQL", icon: "/azure-icons/postgresql.svg", pct: 83, count: "10/12", cells: [["정상", "live"], ["정상", "live"], ["지연", "sre"], ["정상", "live"], ["해당없음", "neutral"]], detail: "진단 로그 2개 인스턴스(pg-analytics-kr 외 1)가 30분 지연 상태입니다." },
      { type: "Key Vault", icon: "/azure-icons/key-vault.svg", pct: 100, count: "8/8", cells: [["정상", "live"], ["정상", "live"], ["정상", "live"], ["정상", "live"], ["해당없음", "neutral"]], detail: "감사 로그·비밀 접근 규칙 100% 연결 완료." },
      { type: "Front Door WAF", icon: "/azure-icons/waf-policy.svg", pct: 40, count: "2/5", cells: [["누락", "sec"], ["만료", "sre"], ["미수집", "neutral"], ["부분", "sre"], ["해당없음", "neutral"]], detail: "WAF 메트릭 수집기 미연결 및 진단 설정 누락 3건: 미수집 상태는 0으로 대체하지 않습니다." },
    ];
    let detSel = { row: 3, col: "진단 설정" };
    let detQuery = "";
    const DET_SAMPLE_COLS = ["메트릭", "활동 로그", "진단 설정", "규칙 연결", "복구 검증"];
    // What the API reports per source. It has no per-signal coverage, so no column claims one.
    const DET_LIVE_COLS = ["수집 상태", "수집 범위", "최신 기록", "담당", "제한 사항"];
    let DET_COLS = DET_LIVE_COLS;
    function renderDetectionMatrix() {
      DET_COLS = isLiveDataMode() ? DET_LIVE_COLS : DET_SAMPLE_COLS;
      document.querySelectorAll("#detMatrixTable thead th[data-det-col]").forEach((th, i) => { th.textContent = DET_COLS[i]; });
      if (!DET_COLS.includes(detSel.col)) detSel.col = DET_COLS[0];
      const body = document.getElementById("detMatrixBody");
      const pane = document.getElementById("detDetailPane");
      if (!body || !pane) return;
      if (!DET_ROWS.length) {
        body.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "7" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: "수집된 탐지 커버리지 매트릭스 레코드가 없습니다 (미측정)." }))
        );
        replaceInspectorBody(
          pane,
          mkEmptyBox(
            "탐지 커버리지 데이터 없음 (미측정)",
            "상태 전이 커버리지 원장 또는 관측 캠페인 소스가 아직 수집되지 않았습니다. 미수집 항목은 0% 또는 정상으로 대체하지 않습니다."
          )
        );
        return;
      }
      const dq = detQuery.trim().toLowerCase();
      const visibleEntries = DET_ROWS.map((r, ri) => ({ r, ri })).filter(({ r }) => {
        if (!dq) return true;
        const cellTxt = (r.cells || []).map(([lbl]) => lbl).join(" ");
        return `${r.type || ""} ${r.rawId || ""} ${r.detail || ""} ${r.rawLimitation || ""} ${cellTxt}`.toLowerCase().includes(dq);
      });
      if (!visibleEntries.length) {
        body.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "7" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: "검색 조건에 일치하는 탐지 커버리지 항목이 없습니다." }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      visibleEntries.forEach(({ r, ri }) => {
        const hasPct = typeof r.pct === "number" && Number.isFinite(r.pct);
        const pct = hasPct ? Math.max(0, Math.min(100, r.pct)) : null;
        const isRowActive = detSel.row === ri;
        const selectDetRow = (colOverride) => {
          const nextCol = colOverride || detSel.col || DET_COLS[0];
          detSel = { row: ri, col: nextCol };
          clearDeepLinkNotFound("detection-readiness");
          reflectSelectedItemUrl(r.rawId || r.type);
          renderDetectionMatrix();
          const freshTrigger = colOverride
            ? body.querySelector(`.ops-matrix-btn[data-det-r="${ri}"][data-det-c="${CSS.escape(nextCol)}"]`)
            : body.querySelector(`tr[data-det-row-idx="${ri}"]`);
          openInlineInspectorPane(pane, freshTrigger || body.querySelector(`tr[data-det-row-idx="${ri}"]`), { userGesture: true });
        };
        const tr = domEl("tr", {
          className: isRowActive ? "row-active" : "",
          style: "cursor:pointer",
          attrs: {
            "data-det-row-id": r.rawId || r.type,
            "data-det-row-idx": String(ri),
            tabindex: "0",
            "aria-selected": String(isRowActive),
          },
          on: {
            click: (e) => {
              if (e.target instanceof Element && e.target.closest(".ops-matrix-btn")) return;
              selectDetRow(null);
            },
            keydown: (e) => {
              if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
                e.preventDefault();
                selectDetRow(null);
              }
            },
          },
        });
        tr.appendChild(domEl("td", null, domEl("span", { className: "ops-inline-flex" }, mkIcon(r.icon, "ops-ico-sm"), domEl("strong", { text: r.type }))));
        (r.cells || []).forEach(([lbl, tone], ci) => {
          const st = safeTone(tone);
          const colName = DET_COLS[ci] || "";
          // In live data "없음" under the limitation column is a known good value, not missing data.
          const isUnm = st === "neutral" || (st !== "live" && /미측정|미수집|공백|누락|없음/.test(String(lbl || "")));
          const sym = isUnm ? "○" : (st === "live" ? "✓" : st === "sec" ? "×" : "!");
          const btn = domEl(
            "div",
            {
              className: `ops-matrix-btn${isUnm ? " is-unmeasured" : ""}${detSel.row === ri && detSel.col === colName ? " is-active" : ""}`,
              attrs: {
                role: "gridcell",
                tabindex: detSel.row === ri && detSel.col === colName ? "0" : "-1",
                "data-det-r": String(ri),
                "data-det-c": colName,
                "data-ut-title": `${r.type} · ${colName}`,
                "data-ut-val": `${sym} ${lbl}`,
                "data-ut-meta": hasPct ? `전체 평가율 ${pct}% (${r.count})` : `상태: ${r.count || "미측정 (0%와 구분)"}`,
                "data-ut-tone": isUnm ? "neutral" : st,
              },
              on: {
                click: (e) => {
                  e.stopPropagation();
                  selectDetRow(colName || DET_COLS[0]);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.stopPropagation();
                    selectDetRow(colName || DET_COLS[0]);
                  }
                },
              },
            },
            domEl("span", { className: "ops-matrix-sym", style: `color:var(--sig-${isUnm ? "auto" : st})`, text: sym }),
            lbl
          );
          tr.appendChild(domEl("td", null, btn));
        });
        tr.appendChild(
          domEl(
            "td",
            null,
            hasPct
              ? domEl(
                  "div",
                  { className: "ops-inline-flex" },
                  domEl("div", { className: "ops-meter-track", style: "width:68px" }, domEl("div", { className: `ops-meter-fill ${pct < 70 ? "is-sec" : pct < 95 ? "is-sre" : ""}`, style: `width:${pct}%` })),
                  domEl("span", { className: "ops-mono", text: `${pct}%` })
                )
              : domEl(
                  "div",
                  { className: "ops-inline-flex", attrs: { "data-ut-title": `${r.type} · 평가율 미측정`, "data-ut-val": r.pctNote ? "미측정 (0% 아님)" : "미수집 (0% 아님)", "data-ut-meta": r.pctNote || "관측 소스가 연결되지 않아 0%로 대체하지 않았습니다.", "data-ut-tone": "neutral" } },
                  domEl("div", { className: "ops-meter-track cs-track-unmeasured", style: "width:68px" }),
                  domEl("span", { className: "ops-muted", text: r.pctLabel || "미수집" })
                )
          )
        );
        frag.appendChild(tr);
      });
      body.replaceChildren(frag);
      const cur = DET_ROWS[detSel.row] || DET_ROWS[0];
      if (!cur) return;
      const hasCurPct = typeof cur.pct === "number" && Number.isFinite(cur.pct);
      const curPct = hasCurPct ? Math.max(0, Math.min(100, cur.pct)) : null;
      const badgeTone = !hasCurPct ? (cur.stateTone || "neutral") : (curPct === 100 ? "live" : curPct >= 80 ? "sre" : "sec");
      const badgeLabel = !hasCurPct ? (cur.stateLabel || cur.pctLabel || "미측정") : (curPct === 100 ? "준비됨" : "공백 확인");
      const signalSummary = (cur.cells || [])
        .map(([lbl], ci) => `${DET_COLS[ci] || `신호 ${ci + 1}`}: ${lbl}`)
        .join(" · ");
      replaceInspectorBody(
        pane,
        domEl(
          "div",
          { className: "card-head" },
          domEl("div", null, domEl("h3", { className: "card-title", text: `${cur.type} · ${detSel.col}` }), domEl("p", { className: "card-desc", text: hasCurPct ? `평가율 ${curPct}% (${cur.count})` : `상태: ${cur.count || "미측정"}` })),
          domEl("div", { className: "toolbar-inline" }, mkBadge(badgeTone, badgeLabel, true), mkCopyLinkBtn("detection-readiness", cur.rawId || cur.type))
        ),
        mkSummaryCard(cur.detail || `${cur.type} 대상의 ${detSel.col} 항목을 실측 기준으로 점검합니다.`),
        mkKvGrid([
          ["선택 항목", detSel.col || DET_COLS[0]],
          ["평가율 · 커버리지", hasCurPct ? `${curPct}% (${cur.count})` : (cur.pctLabel || cur.count || "미측정")],
          ["항목별 실측 값", signalSummary || "미측정"],
          ["복구 · 점검 포인트", cur.rawLimitation ? `${cur.limitationLabel || cur.rawLimitation} · 수집 권한·규칙 연결 점검 필요` : "보고된 제한 없음"],
        ]),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            attrs: { "data-action-surface": "chat" },
            text: "탐지 공백 원인 AI 질문",
            on: {
              click: () => openChatWithPrompt(
                `탐지 커버리지 '${cur.type}' (${detSel.col}) 항목의 공백(${hasCurPct ? `${curPct}%` : (cur.count || "미측정")}) 원인과 보완할 대응 규칙을 설명해 줘.`,
                { source_domain: "operations", source_panel: "detection-readiness", entity_id: cur.rawId || cur.type }
              ),
            },
          }),
          domEl("a", {
            className: "cs-btn cs-btn-sm",
            href: cur.rawId
              ? `/settings/scope?item=${encodeURIComponent(String(cur.rawId))}`
              : "/settings/scope",
            attrs: { "data-action-surface": "navigate" },
            text: "수집 권한 확인",
          }),
          domEl("a", {
            className: "cs-btn cs-btn-sm",
            href: cur.rawId
              ? `/governance/rules?q=${encodeURIComponent(String(cur.rawId))}`
              : "/governance/rules",
            attrs: { "data-action-surface": "navigate" },
            text: "대응 규칙 보기",
          })
        )
      );
    }
    /* 15-trend Fleet Threat Coverage Matrix hydrated in 12-threat-coverage-matrix.js (SRP split) */
    const detSearch = document.getElementById("detSearchInput");
    const detClear = document.getElementById("detSearchClear");
    const detSearchDebounced = opsDebounce(() => renderDetectionMatrix(), 180);
    detSearch?.addEventListener("input", () => {
      detQuery = detSearch.value || "";
      if (detClear) detClear.hidden = !detQuery;
      detSearchDebounced();
    });
    detClear?.addEventListener("click", () => {
      if (detSearch) detSearch.value = "";
      detQuery = "";
      if (detClear) detClear.hidden = true;
      renderDetectionMatrix();
    });
    document.getElementById("detResetFilter")?.addEventListener("click", () => {
      detQuery = "";
      if (detSearch) detSearch.value = "";
      if (detClear) detClear.hidden = true;
      detSel = { row: 0, col: "메트릭" };
      renderDetectionMatrix();
    });
    /* deferred via registerPanelRenderer("detection-readiness") (Wave 4 R040) */

    /* ---------------- 9. CONVERSATION-DELIVERY ---------------- */
    const DELIV_ROWS = [
      { id: "deliv-4091", ch: "Teams", ref: "HIL-8841 (연결 풀 증설)", tone: "live", status: "전송 완료", latency: "240ms", time: "19:40:02" },
      { id: "deliv-4090", ch: "Slack", ref: "INC-2026-439 (AKS OOMKill)", tone: "live", status: "전송 완료", latency: "190ms", time: "19:24:09" },
      { id: "deliv-4088", ch: "Webhook", ref: "HIL-8839 (KV IP 회수)", tone: "sre", status: "재시도 2/3", latency: "1,420ms", time: "19:37:12" },
      { id: "deliv-4084", ch: "Email", ref: "주간 운영 요약 리포트", tone: "live", status: "전송 완료", latency: "510ms", time: "19:00:04" },
      { id: "deliv-4079", ch: "Webhook", ref: "알림 테스트 엔드포인트", tone: "sec", status: "전송 실패 (DLQ)", latency: "데이터 없음", time: "18:42:18" },
    ];
    let delivCh = "all";
    function syncDeliveryCounts() {
      const total = DELIV_ROWS.length;
      document.querySelectorAll("[data-deliv-ch]").forEach((btn) => {
        const ch = btn.getAttribute("data-deliv-ch") || "all";
        const cnt = ch === "all"
          ? total
          : DELIV_ROWS.filter((r) => String(r.ch || "").toLowerCase() === ch.toLowerCase()).length;
        btn.textContent = ch === "all" ? `전체 채널 (${cnt})` : `${ch} (${cnt})`;
        const on = ch.toLowerCase() === delivCh.toLowerCase();
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    function renderDelivery() {
      syncDeliveryCounts();
      const tbody = document.getElementById("delivTableBody");
      if (!tbody) return;
      const rows = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase());
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) {
        const chLabel = delivCh === "all" ? "전체 채널" : delivCh;
        sumEl.textContent = `표시 ${rows.length} / 전체 ${DELIV_ROWS.length}건 · 선택 채널: ${chLabel}`;
      }
      if (!rows.length) {
        const msg = !DELIV_ROWS.length && isLiveDataMode()
          ? "수집된 알림 전송 이력이 없습니다 (미측정 또는 0건)."
          : `선택한 채널(${delivCh})에 전송 이력이 없습니다.`;
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((r) => {
        frag.appendChild(
          domEl(
            "tr",
            {
              style: "cursor:pointer",
              attrs: { "data-deliv-id": r.id },
              on: {
                click: () => {
                  clearDeepLinkNotFound("conversation-delivery");
                  openDetailDrawer(
                    `${r.ch} 채널 알림 전송 · ${r.status}`,
                    `전송 시각 ${r.time} · 채널 ${r.ch}`,
                    [
                      ["연계 항목", r.ref],
                      ["완료/지연", r.latency],
                    ],
                    `${r.ch} 채널 알림 전송 결과(${r.status})입니다.`,
                    {
                      itemId: r.id,
                      badgeText: r.status,
                      badgeTone: r.tone,
                      techFacts: [["전송 ID", r.id]],
                      footerLinks: [{ label: "대화 검색에서 보기 →", href: buildPanelItemUrl("conversation-search", r.rawConversationId || r.id) }],
                    }
                  );
                },
              },
            },
            domEl("td", { className: "ops-mono" }, domEl("strong", { text: r.id })),
            domEl("td", null, domEl("span", { className: "ops-muted", text: r.ch })),
            domEl("td", { text: r.ref }),
            domEl("td", null, mkStatusInline(r.tone, r.status, true)),
            domEl("td", { className: "ops-mono", text: r.latency }),
            domEl("td", { className: "ops-mono", text: r.time })
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    let delivFilterSeq = 0;
    document.querySelectorAll("[data-deliv-ch]").forEach((b) => b.addEventListener("click", () => {
      delivCh = b.getAttribute("data-deliv-ch") || "all";
      delivFilterSeq += 1;
      renderDelivery();
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) sumEl.setAttribute("data-filter-seq", String(delivFilterSeq));
      const cnt = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase()).length;
      showToast(delivCh === "all" ? `전체 채널 전송 이력 ${cnt}건 표시` : `${delivCh} 채널 필터 적용 (${cnt}건)`);
    }));
    /* deferred via registerPanelRenderer("conversation-delivery") (Wave 4 R040) */

    /* ---------------- 10. WORKFLOW-APPS KANBAN ---------------- */
    const WF_CARDS = [
      { col: "대기 · 계획", mode: "shadow", tone: "neutral", status: "감시 전용", title: "wf-kv-acl-reconcile", meta: "Forseti · kv-prod-kr", desc: "만료된 방화벽 예외 일일 기준선 점검" },
      { col: "대기 · 계획", mode: "shadow", tone: "neutral", status: "감시 전용", title: "wf-idle-disk-audit", meta: "Njord · 주간 FinOps", desc: "미연결 디스크 비용 절감 후보 집계" },
      { col: "실행 중", mode: "enforce", tone: "sre", status: "실행 78%", title: "wf-aks-capacity-forecast", meta: "Freyr · prod-aks-02", desc: "EWMA 추세 기반 5분 포화 사전 예측" },
      { col: "실행 중", mode: "enforce", tone: "live", status: "실행 중", title: "wf-ontology-sync", meta: "Muninn · 3개 구독", desc: "리소스 관계 그래프 증분 동기화" },
      { col: "승인 요청 대기", mode: "enforce", tone: "human", status: "12분 남음", title: "wf-pg-pool-scale (HIL-8841)", meta: "Var · pg-orders-kr", desc: "연결 풀 증설 150 → 240 승인 대기" },
      { col: "승인 요청 대기", mode: "shadow", tone: "sec", status: "6분 남음", title: "wf-kv-ip-revoke (HIL-8839)", meta: "Var · kv-prod-kr", desc: "만료 임시 IP 회수 보안 승인 대기" },
      { col: "검증 완료", mode: "enforce", tone: "live", status: "효과 검증됨", title: "wf-redis-cache-recover", meta: "Vidar · kr-central-redis", desc: "응답 지연 18ms 회복 독립 검증 완료" },
      { col: "검증 완료", mode: "enforce", tone: "live", status: "서명 봉인", title: "wf-weekly-ops-report", meta: "Saga · 운영 보고서", desc: "주간 SRE·보안·비용 보고서 해시 봉인" },
    ];
    let wfMode = "all";
    let wfViewMode = "board";
    let wfQuery = "";
    let wfStageFilter = "all";
    let wfPage = 1;
    const WF_PAGE_SIZE = 9;
    function filteredWfCards() {
      const q = wfQuery.trim().toLowerCase();
      return WF_CARDS.filter((c) => {
        const isFailedWf = c.tone === "sec" || c.tone === "sre" || /실패|오류|차단|지연|fail|error|warn/i.test(`${c.status || ""} ${c.desc || ""}`);
        const mOk = wfMode === "all" || (wfMode === "failed" ? isFailedWf : c.mode === wfMode);
        const qOk = !q || `${c.title} ${c.rawSlug || ""} ${c.id || ""} ${c.meta || ""} ${c.status || ""}`.toLowerCase().includes(q);
        return mOk && qOk;
      });
    }
    function syncWfSummary() {
      const filtered = filteredWfCards();
      const enforceCnt = WF_CARDS.filter((c) => c.mode === "enforce").length;
      const shadowCnt = WF_CARDS.filter((c) => c.mode === "shadow").length;
      const failedCnt = WF_CARDS.filter((c) => c.tone === "sec" || c.tone === "sre" || /실패|오류|차단|지연|fail|error|warn/i.test(`${c.status || ""} ${c.desc || ""}`)).length;
      document.querySelectorAll("[data-wf-mode]").forEach((btn) => {
        const m = btn.getAttribute("data-wf-mode") || "all";
        if (m === "all") btn.textContent = `전체 (${WF_CARDS.length})`;
        else if (m === "enforce") btn.textContent = `실제 적용 (${enforceCnt})`;
        else if (m === "shadow") btn.textContent = `감시 전용 (${shadowCnt})`;
        else if (m === "failed") btn.textContent = `실패 · 주의 (${failedCnt})`;
        const on = m === wfMode;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) {
        const modeLbl = wfMode === "all" ? "전체" : (wfMode === "enforce" ? "실제 적용" : (wfMode === "failed" ? "실패 · 주의" : "관찰 전용"));
        const viewLbl = wfViewMode === "schedule" ? "스케줄 타임라인" : "단계 보드";
        sumEl.textContent = `표시 ${filtered.length} / 전체 ${WF_CARDS.length}건 · 모드: ${modeLbl} · 보기: ${viewLbl}`;
      }
      const boardShell = document.getElementById("wfBoardShell");
      const sched = document.getElementById("wfSchedulePane");
      if (boardShell) boardShell.hidden = wfViewMode !== "board";
      if (sched) sched.hidden = wfViewMode !== "schedule";
      document.querySelectorAll('[data-panel-id="workflow-apps"] [data-mode-switch-btn]').forEach((b) => {
        const on = (b.getAttribute("data-mode-switch-btn") || "board") === wfViewMode;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
    }
    function makeWfCardButton(c) {
      const wfId = c.id || c.title;
      const displayTitle = c.humanTitle || c.title;
      const slugSub = c.meta;
      return domEl(
        "button",
        {
          type: "button",
          className: "kanban-card",
          attrs: { "data-wf-id": wfId },
          on: {
            click: () => {
              clearDeepLinkNotFound("workflow-apps");
              openDetailDrawer(
                displayTitle,
                `${c.col} · ${c.meta}`,
                [
                  ["실행 단계", c.col],
                  ["운영 모드", c.mode === "enforce" ? "실제 적용 (Enforce)" : "감시 전용 (Shadow)"],
                  ["출처 · 범위", c.meta],
                ],
                c.desc,
                {
                  itemId: wfId,
                  badgeText: hCleanParens(c.status),
                  badgeTone: c.tone,
                  techFacts: [["워크플로 ID", wfId]],
                  footerLinks: [{ label: "실행 중인 작업 보기 →", href: buildPanelItemUrl("processes", wfId) }],
                }
              );
            },
          },
        },
        domEl("strong", { text: displayTitle }),
        domEl("span", { className: "wb-item-sub", text: slugSub }),
        mkStatusInline(c.tone, hCleanParens(c.status), true)
      );
    }
    function resetWfFilters() {
      wfMode = "all";
      wfStageFilter = "all";
      wfQuery = "";
      wfPage = 1;
      const wfInp = document.getElementById("wfSearchInput");
      if (wfInp) wfInp.value = "";
      document.querySelectorAll("[data-wf-mode]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-wf-mode") === "all"));
      renderWfKanban();
      renderWfSchedule();
      showToast("워크플로 필터를 초기화했습니다.");
    }
    function renderWfSchedule() {
      const sched = document.getElementById("wfSchedulePane");
      if (!sched) return;
      const items = filteredWfCards();
      if (!items.length) {
        const msg = !WF_CARDS.length && isLiveDataMode()
          ? "수집된 자동화 워크플로 일정이 없습니다 (미측정 또는 0건)."
          : "선택한 조건에 해당하는 워크플로가 없습니다.";
        const resetBtn = WF_CARDS.length
          ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: "필터 초기화", attrs: { "data-no-float-open": "true" }, on: { click: resetWfFilters } })
          : null;
        sched.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant" }, domEl("span", { text: msg }), resetBtn));
        return;
      }
      const frag = document.createDocumentFragment();
      items.forEach((c) => {
        const wfId = c.id || c.title;
        const displayTitle = c.humanTitle || c.title;
        frag.appendChild(
          domEl(
            "div",
            { className: "ops-timeline-lane", attrs: { "data-wf-sched-id": wfId } },
            domEl("strong", { text: displayTitle }),
            domEl(
              "div",
              { className: "ops-timeline-slots", style: "grid-template-columns:repeat(4,minmax(0,1fr))" },
              domEl("button", {
                type: "button",
                className: "ops-slot-pill",
                text: c.col,
                on: { click: () => makeWfCardButton(c).click() },
              }),
              domEl("span", { className: "ops-slot-pill", text: hCleanParens(c.status) }),
              domEl("span", { className: "ops-slot-pill", text: c.meta }),
              domEl("span", { className: "ops-slot-pill is-future", text: c.mode === "enforce" ? "실제 적용" : "관찰 전용" })
            )
          )
        );
      });
      sched.replaceChildren(frag);
    }
    function renderWfKanban() {
      syncWfSummary();
      const board = document.getElementById("wfKanbanBoard");
      const kpiBar = document.getElementById("wfStageKpiBar");
      const pagerHost = document.getElementById("wfBoardPager");
      if (!board) return;
      const cols = ["대기 · 계획", "실행 중", "승인 요청 대기", "검증 완료"];
      const filtered = filteredWfCards();
      const colCounts = cols.map((col) => filtered.filter((c) => c.col === col).length);
      const nonEmptyCols = colCounts.filter((n) => n > 0).length;
      const maxColCount = Math.max(0, ...colCounts);
      const useAdaptiveGrid = filtered.length > 0 && nonEmptyCols <= 1 && maxColCount >= 6;

      if (useAdaptiveGrid) {
        if (kpiBar) {
          kpiBar.hidden = false;
          kpiBar.replaceChildren(
            ...cols.map((col, idx) => {
              const cnt = colCounts[idx];
              const active = wfStageFilter === col || (wfStageFilter === "all" && cnt > 0);
              return domEl(
                "button",
                {
                  type: "button",
                  className: `ops-wf-kpi-btn${active ? " is-active" : ""}`,
                  attrs: { "aria-pressed": String(active) },
                  on: {
                    click: () => {
                      wfStageFilter = wfStageFilter === col ? "all" : col;
                      wfPage = 1;
                      renderWfKanban();
                    },
                  },
                },
                domEl("span", { text: col }),
                domEl("span", { className: `cs-badge tone-${cnt > 0 ? "live" : "neutral"}`, text: `${cnt}건` })
              );
            })
          );
        }
        const stageItems = wfStageFilter === "all" ? filtered : filtered.filter((c) => c.col === wfStageFilter);
        const totalPages = Math.max(1, Math.ceil(stageItems.length / WF_PAGE_SIZE));
        if (wfPage > totalPages) wfPage = totalPages;
        if (wfPage < 1) wfPage = 1;
        const pageRows = stageItems.slice((wfPage - 1) * WF_PAGE_SIZE, wfPage * WF_PAGE_SIZE);
        board.className = "ops-wf-adaptive-grid";
        if (!pageRows.length) {
          const resetBtn = WF_CARDS.length
            ? domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: "필터 초기화", attrs: { "data-no-float-open": "true" }, on: { click: resetWfFilters } })
            : null;
          board.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty", style: "grid-column:1/-1" }, domEl("span", { text: "선택한 단계·검색 조건에 해당하는 워크플로가 없습니다." }), resetBtn));
        } else {
          board.replaceChildren(...pageRows.map((c) => makeWfCardButton(c)));
        }
        if (pagerHost) {
          if (stageItems.length > WF_PAGE_SIZE) {
            pagerHost.replaceChildren(
              buildTablePager(stageItems.length, WF_PAGE_SIZE, wfPage, (np) => {
                wfPage = np;
                renderWfKanban();
              })
            );
          } else {
            pagerHost.replaceChildren();
          }
        }
        renderWfSchedule();
        return;
      }

      if (kpiBar) kpiBar.hidden = true;
      if (pagerHost) pagerHost.replaceChildren();
      board.className = "kanban-board";
      const frag = document.createDocumentFragment();
      cols.forEach((col) => {
        const items = filtered.filter((c) => c.col === col);
        const colEl = domEl(
          "div",
          { className: "kanban-col" },
          domEl("div", { className: "kanban-col-head" }, domEl("span", { text: col }), domEl("span", { className: "tab-count", text: String(items.length) }))
        );
        if (!items.length) {
          colEl.appendChild(domEl("span", { className: "ops-muted", style: "padding:8px", text: "해당 모드 항목 없음" }));
        } else {
          items.forEach((c) => colEl.appendChild(makeWfCardButton(c)));
        }
        frag.appendChild(colEl);
      });
      board.replaceChildren(frag);
      renderWfSchedule();
    }
    const wfSearch = document.getElementById("wfSearchInput");
    const wfClear = document.getElementById("wfSearchClear");
    const wfSearchDebounced = opsDebounce(() => renderWfKanban(), 220);
    wfSearch?.addEventListener("input", () => { wfQuery = wfSearch.value || ""; wfPage = 1; if (wfClear) wfClear.hidden = !wfQuery; wfSearchDebounced(); });
    wfSearch?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        wfSearch.value = "";
        wfQuery = "";
        wfPage = 1;
        if (wfClear) wfClear.hidden = true;
        renderWfKanban();
      }
    });
    wfClear?.addEventListener("click", () => { if (wfSearch) wfSearch.value = ""; wfQuery = ""; wfPage = 1; wfClear.hidden = true; renderWfKanban(); });
    document.getElementById("wfExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(filteredWfCards(), "fdai-workflow-apps.jsonl", ev.currentTarget);
    });
    let wfActionSeq = 0;
    document.querySelectorAll("[data-wf-mode]").forEach((b) => b.addEventListener("click", () => {
      wfMode = b.getAttribute("data-wf-mode") || "all";
      wfPage = 1;
      wfActionSeq += 1;
      renderWfKanban();
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) sumEl.setAttribute("data-action-seq", String(wfActionSeq));
      const cnt = filteredWfCards().length;
      showToast(`자동화 실행 필터 적용: ${b.textContent || wfMode} (${cnt}건)`);
    }));
    document.querySelectorAll('[data-panel-id="workflow-apps"] [data-mode-switch-btn]').forEach((b) => b.addEventListener("click", () => {
      wfViewMode = b.getAttribute("data-mode-switch-btn") || "board";
      wfActionSeq += 1;
      renderWfKanban();
      const sumEl = document.getElementById("wfFilterSummary");
      if (sumEl) sumEl.setAttribute("data-action-seq", String(wfActionSeq));
      showToast(wfViewMode === "schedule" ? `스케줄 타임라인 보기 (${WF_CARDS.length}건)` : `칸반 단계 보드 보기 (${WF_CARDS.length}건)`);
    }));
    /* deferred via registerPanelRenderer("workflow-apps") (Wave 4 R040) */

    /* ---------------- 11. AUTOMATION-BLUEPRINTS ---------------- */
    const BLUEPRINTS = [
      { id: "bp-sre-01", state: "materialized", tone: "live", stateLabel: "승격 완료", title: "AKS 파드 OOMKill 원인 분석 · 롤백 초안", scope: "prod-core-kr/aks", iso: "엄격 샌드박스 격리 (60초)", tools: "쿠버네티스 조회, 메트릭 조회", cost: "$0.012/회", mode: "실제 적용 (Enforce)" },
      { id: "bp-sec-04", state: "materialized", tone: "live", stateLabel: "승격 완료", title: "Key Vault 만료 방화벽 예외 점검 및 회수 제안", scope: "sec-shared-hub/kv", iso: "보안 샌드박스 격리 (45초)", tools: "접근 권한 조회, 정책 평가", cost: "$0.008/회", mode: "실제 적용 (Enforce)" },
      { id: "bp-fin-02", state: "draft", tone: "neutral", stateLabel: "초안 · 관찰 전용", title: "야간 유휴 배치 노드 풀 비용 절감 제안", scope: "prod-data-platform/aks", iso: "조회 전용 격리 (90초)", tools: "비용 조회, 노드 풀 조회", cost: "$0.015/회", mode: "관찰 전용 (Shadow)" },
      { id: "bp-db-07", state: "draft", tone: "sre", stateLabel: "심사 대기", title: "PostgreSQL 연결 풀 포화 대응 사전 검증", scope: "prod-core-kr/postgres", iso: "DB 샌드박스 격리 (60초)", tools: "DB 통계 조회, 모의 검증", cost: "$0.011/회", mode: "관찰 전용 (Shadow)" },
    ];
    function renderBlueprints() {
      const grid = document.getElementById("bpCardGrid");
      if (!grid) return;
      const q = (document.getElementById("bpSearchInput")?.value || "").trim().toLowerCase();
      const st = document.getElementById("bpStateFilter")?.value || "all";
      const rows = BLUEPRINTS.filter((b) => (st === "all" || b.state === st) && (!q || `${b.id} ${b.title} ${b.scope} ${b.tools}`.toLowerCase().includes(q)));
      if (!rows.length) {
        const msg = !BLUEPRINTS.length && isLiveDataMode()
          ? "수집된 자동화 템플릿이 없습니다 (미측정 또는 0건)."
          : "조건에 일치하는 자동화 템플릿이 없습니다.";
        grid.replaceChildren(domEl("div", { className: "ops-wb-empty", style: "grid-column:1/-1", text: msg }));
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((bp) => {
        frag.appendChild(
          domEl(
            "article",
            { className: "surface-card", attrs: { "data-bp-id": bp.id } },
            domEl("div", { className: "ops-tile-head" }, domEl("span", { className: "ops-muted", text: bp.mode }), mkBadge(bp.tone, bp.stateLabel, true)),
            domEl("strong", { style: "font-size:14px", text: bp.title }),
            mkKv("적용 범위", bp.scope, { mono: true }),
            mkKv("격리 프로필", bp.iso, { mono: true }),
            mkKv("허용 도구", bp.tools, { mono: true }),
            mkKv("추정 비용 · 모드", `${bp.cost} · ${bp.mode}`),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "sidebar" },
              text: "상세 · 격리 정책 확인",
              on: {
                click: () => {
                  clearDeepLinkNotFound("automation-blueprints");
                  openDetailDrawer(
                    bp.title,
                    `상태: ${bp.stateLabel} · ${bp.mode}`,
                    [["적용 범위", bp.scope], ["격리 프로필", bp.iso], ["허용 도구", bp.tools], ["추정 비용", bp.cost]],
                    "자동화 템플릿 후보의 격리 프로필과 허용 도구 경계입니다. 신규 템플릿은 기본 감시 전용 (Shadow) 모드로 시작합니다.",
                    {
                      itemId: bp.id,
                      badgeText: bp.stateLabel,
                      badgeTone: bp.tone,
                      techFacts: [["템플릿 ID", bp.id]],
                      footerLinks: [{ label: "승격 게이트 확인 →", href: buildPanelItemUrl("promotion-gates", bp.id) }],
                    }
                  );
                },
              },
            })
          )
        );
      });
      grid.replaceChildren(frag);
    }
    document.getElementById("bpSearchInput")?.addEventListener("input", opsDebounce(() => renderBlueprints(), 220));
    document.getElementById("bpStateFilter")?.addEventListener("change", renderBlueprints);
    /* deferred via registerPanelRenderer("automation-blueprints") (Wave 4 R040) */

    /* ---------------- 12. PROCESSES (EXECUTION DAG + ROOMS) ---------------- */
    const PROCESSES = {
      "proc-aks-01": {
        title: "proc-aks-01 · prod-aks-02 용량 보호 워크플로", status: "승인 대기", tone: "human",
        steps: [["1. 관측", "완료 · 120ms", "live"], ["2. 조사", "완료 · 1.4s", "live"], ["3. 계획", "완료 · 0.8s", "live"], ["4. 승인", "대기 중", "human"], ["5. 검증", "예정", "neutral"]],
        rounds: "2 / 4 라운드", queries: "6 / 20 쿼리", cost: "14 / 50 단위",
        candidates: [["opt-scale-out", "ops.scale-out", "선택됨", "live"], ["opt-restart", "ops.restart-pod", "제외됨", "neutral"]],
        target: "prod-core-kr / prod-aks-02", workflow: "wf-aks-autoscale@2.1.0", revision: "rev-14",
      },
      "proc-pg-02": {
        title: "proc-pg-02 · pg-orders-kr 연결 풀 포화 대응", status: "실행 중", tone: "sre",
        steps: [["1. 관측", "완료 · 95ms", "live"], ["2. 조사", "완료 · 1.1s", "live"], ["3. 계획", "진행 중", "sre"], ["4. 승인", "예정", "neutral"], ["5. 검증", "예정", "neutral"]],
        rounds: "1 / 4 라운드", queries: "4 / 20 쿼리", cost: "9 / 50 단위",
        candidates: [["opt-pool-240", "ops.scale-connection-pool", "평가 중", "sre"], ["opt-read-replica", "ops.route-readonly", "보류", "neutral"]],
        target: "prod-core-kr / pg-orders-kr", workflow: "wf-pg-pool-guard@1.4.0", revision: "rev-08",
      },
      "proc-redis-03": {
        title: "proc-redis-03 · kr-central-redis 지연 회복", status: "검증 완료", tone: "live",
        steps: [["1. 관측", "완료 · 80ms", "live"], ["2. 조사", "완료 · 0.6s", "live"], ["3. 계획", "완료 · 0.4s", "live"], ["4. 실행", "완료 · 2.1s", "live"], ["5. 검증", "검증됨", "live"]],
        rounds: "1 / 4 라운드", queries: "3 / 20 쿼리", cost: "5 / 50 단위",
        candidates: [["opt-flush-expired", "ops.flush-cache", "선택됨", "live"]],
        target: "prod-core-kr / kr-central-redis", workflow: "wf-redis-recover@1.2.0", revision: "rev-19",
      },
    };
    let selectedProcId = "proc-aks-01";
    let procQuery = "";
    let lastProcDagSig = "";
    let selectedProcStepIdx = -1;
    function renderProcesses() {
      const selEl = document.getElementById("procSelector");
      const dag = document.getElementById("procDagStrip");
      const rooms = document.getElementById("procRoomsGrid");
      const meta = document.getElementById("procMetaPane");
      const allIds = Object.keys(PROCESSES);
      const pq = procQuery.trim().toLowerCase();
      const ids = pq
        ? allIds.filter((id) => {
            const it = PROCESSES[id] || {};
            return `${id} ${it.humanTitle || ""} ${it.title || ""} ${it.target || ""} ${it.workflow || ""} ${it.status || ""}`.toLowerCase().includes(pq);
          })
        : allIds;
      const nextSig = `${pq}|${selectedProcId}|${selectedProcStepIdx}|${ids.map((id) => `${id}:${PROCESSES[id]?.status}:${PROCESSES[id]?.revision}`).join(",")}`;
      if (nextSig === lastProcDagSig && dag && dag.childElementCount > 0) return;
      lastProcDagSig = nextSig;
      if (!allIds.length) {
        if (selEl) selEl.replaceChildren(domEl("span", { className: "ops-muted", text: "실행 중인 프로세스 없음" }));
        if (dag) dag.replaceChildren(mkEmptyBox("실행 중인 작업 없음", "운영 이력에 기록된 활성·최근 실행 작업이 없습니다."));
        if (rooms) rooms.replaceChildren();
        if (meta) replaceInspectorBody(meta, mkEmptyBox("선택된 프로세스 없음", "실행 인스턴스가 기록되면 대상 리소스, 워크플로 버전 및 저널 리비전이 표시됩니다."));
        return;
      }
      if (!ids.length) {
        if (selEl) selEl.replaceChildren(domEl("span", { className: "ops-muted", text: "검색 결과 없음" }));
        return;
      }
      if (!PROCESSES[selectedProcId] || !ids.includes(selectedProcId)) selectedProcId = ids[0];
      if (selEl) {
        selEl.replaceChildren(
          ...ids.map((id) => {
            const item = PROCESSES[id];
            return domEl("button", {
              type: "button",
              className: `wb-chip ${id === selectedProcId ? "is-active" : ""}`,
              text: item.chipLabel || `${id} (${item.status})`,
              attrs: { "data-proc-id": id },
              on: {
                click: (e) => {
                  selectedProcId = id;
                  selectedProcStepIdx = -1;
                  clearDeepLinkNotFound("processes");
                  reflectSelectedItemUrl(id);
                  renderProcesses();
                  openInlineInspectorPane(meta, e.currentTarget);
                },
              },
            });
          })
        );
      }
      const p = PROCESSES[selectedProcId];
      if (!p || !dag || !rooms || !meta) return;
      const steps = p.steps || [];
      dag.replaceChildren(
        ...steps.map(([name, sub, tone], idx) => {
          const st = safeTone(tone);
          const sym = st === "live" ? "✓" : st === "sec" ? "×" : (st === "sre" || st === "human") ? "●" : "○";
          const isSel = selectedProcStepIdx === idx;
          return domEl(
            "div",
            {
              className: `ops-dag-node ${st === "human" || st === "sre" ? "is-active" : ""}${isSel ? " is-selected" : ""}`,
              attrs: {
                role: "button",
                tabindex: "0",
                "data-proc-step": String(idx),
                "data-ut-title": `${idx + 1}/${steps.length}단계 · ${name}`,
                "data-ut-val": `${sym} ${sub}`,
                "data-ut-meta": `${p.humanTitle || p.title} · 워크플로 ${p.workflow}`,
                "data-ut-tone": st,
              },
              on: {
                click: (e) => {
                  selectedProcStepIdx = idx;
                  renderProcesses();
                  openInlineInspectorPane(meta, e.currentTarget);
                },
                keydown: (e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    e.currentTarget.click();
                  }
                },
              },
            },
            domEl(
              "div",
              { className: "ops-dag-head" },
              domEl("span", { className: "ops-dag-step-idx", text: `${idx + 1}/${steps.length}` }),
              domEl("span", { className: "ops-matrix-sym", style: `color:var(--sig-${st === "neutral" ? "auto" : st})`, text: sym })
            ),
            domEl("strong", { text: name }),
            mkStatusInline(st, sub, false)
          );
        })
      );
      const selStep = selectedProcStepIdx >= 0 ? steps[selectedProcStepIdx] : null;
      const candRows = (p.candidates || []).length
        ? (p.candidates || []).map(([cid, act, disp, tone]) => mkKv(`${cid} (${act})`, mkBadge(tone, disp, false)))
        : [domEl("span", { className: "ops-muted", text: "기록된 이벤트/후보 없음" })];
      rooms.replaceChildren(
        domEl(
          "div",
          { className: "diff-box" },
          domEl("strong", { text: "조사 단계 (Mimir)" }),
          mkKv("조사 현황", p.rounds),
          mkKv(p.queriesLabel || "확인 항목", p.queries),
          mkKv(p.costLabel || "리비전 · 예산", p.cost)
        ),
        domEl("div", { className: "diff-box" }, domEl("strong", { text: "계획 단계 (후보 비교)" }), ...candRows)
      );
      replaceInspectorBody(
        meta,
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: p.humanTitle || p.title })), domEl("div", { className: "toolbar-inline" }, mkBadge(p.tone, p.status, true), mkCopyLinkBtn("processes", selectedProcId))),
        mkSummaryCard(
          selStep
            ? `[${selectedProcStepIdx + 1}/${steps.length}단계 · ${selStep[0]}] 현재 '${selStep[1]}' 상태입니다. (${hRes(p.target)})`
            : `${hRes(p.target)} 대상으로 자동화 프로세스가 '${p.status}' 상태에 있습니다.`
        ),
        mkKvGrid([
          ["대상 리소스", hRes(p.target)],
          ["현재 상태", p.status],
          ["조사 · 단계", `${p.rounds} · ${p.queries}`],
          ["워크플로", p.workflow],
        ]),
        domEl("a", { className: "insp-action-item", href: buildPanelItemUrl("trace", p.correlationId || selectedProcId), attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "실행 추적 보기" })),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "요약 데이터 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                process_id: selectedProcId,
                title: p.humanTitle || p.title,
                status: p.status,
                target: p.target,
                workflow: p.rawWorkflow || p.workflow,
                rounds: p.rounds,
                queries: p.queries,
                cost: p.cost,
                revision: p.revision,
                steps: p.steps || [],
              }, "작업 실행 요약 데이터", ev.currentTarget),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "체크리스트 추가",
            attrs: { "data-no-float-open": "true" },
            on: {
              click: (ev) => opsAddChecklist(
                `[프로세스 ${selectedProcId}] ${p.humanTitle || p.title} (${p.status})`,
                { panel: "processes", entityId: selectedProcId },
                ev.currentTarget
              ),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            attrs: { "data-action-surface": "chat" },
            text: "실행 지연·실패 원인 AI 질문",
            on: {
              click: () => openChatWithPrompt(
                `프로세스 '${selectedProcId}' (${hRes(p.target)}, 상태: ${p.status})의 실행 단계별 병목·실패 원인과 안전한 조치 방향을 설명해 줘.`,
                { source_domain: "operations", source_panel: "processes", entity_id: selectedProcId }
              ),
            },
          })
        ),
        mkTechDetails([
          ["프로세스 ID", selectedProcId],
          p.correlationId ? ["상관 ID", p.correlationId] : (p.target ? ["대상 리소스 ID", p.target] : null),
        ].filter(Boolean).slice(0, 2))
      );
    }
    const procSearch = document.getElementById("procSearchInput");
    const procClear = document.getElementById("procSearchClear");
    const procSearchDebounced = opsDebounce(() => { lastProcDagSig = ""; renderProcesses(); }, 180);
    procSearch?.addEventListener("input", () => {
      procQuery = procSearch.value || "";
      if (procClear) procClear.hidden = !procQuery;
      procSearchDebounced();
    });
    procClear?.addEventListener("click", () => {
      if (procSearch) procSearch.value = "";
      procQuery = "";
      if (procClear) procClear.hidden = true;
      lastProcDagSig = "";
      renderProcesses();
    });
    document.querySelectorAll("[data-proc-id]").forEach((b) => b.addEventListener("click", () => {
      selectedProcId = b.getAttribute("data-proc-id") || "proc-aks-01";
      document.querySelectorAll("[data-proc-id]").forEach((x) => x.classList.toggle("is-active", x === b));
      renderProcesses();
    }));
