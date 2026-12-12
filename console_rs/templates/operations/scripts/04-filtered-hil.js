    let hilSortMode = "ttl";
    function filteredHil() {
      const q = hilQuery.trim().toLowerCase();
      const list = HIL_ITEMS.filter((it) => {
        const subOk = matchesSub(it.sub);
        const done = !it.pending || Boolean(hilDecisions[it.id]);
        const fOk = hilFilter === "all"
          || (hilFilter === "pending" && !done)
          || (hilFilter === "urgent" && !done && it.urgent)
          || (hilFilter === "done" && done);
        const qOk = !q || `${it.id} ${it.rawKey || ""} ${it.rawTarget || ""} ${it.rawRuleId || ""} ${it.title} ${it.action} ${it.sub}`.toLowerCase().includes(q);
        return subOk && fOk && qOk && matchesOpsQuery("hil-queue", it);
      });
      return list.sort((a, b) => {
        const aDone = (!a.pending || Boolean(hilDecisions[a.id])) ? 1 : 0;
        const bDone = (!b.pending || Boolean(hilDecisions[b.id])) ? 1 : 0;
        if (aDone !== bDone) return aDone - bDone;
        if (hilSortMode === "urgency") {
          const aUrg = a.urgent ? 0 : 1;
          const bUrg = b.urgent ? 0 : 1;
          if (aUrg !== bUrg) return aUrg - bUrg;
        }
        const aTtl = typeof a.ttlMin === "number" ? a.ttlMin : 99999;
        const bTtl = typeof b.ttlMin === "number" ? b.ttlMin : 99999;
        return aTtl - bTtl;
      });
    }

    function syncHilCounts() {
      const scoped = HIL_ITEMS.filter((it) => matchesSub(it.sub));
      const pendingCnt = scoped.filter((it) => it.pending && !hilDecisions[it.id]).length;
      const urgentCnt = scoped.filter((it) => it.pending && !hilDecisions[it.id] && it.urgent).length;
      const doneCnt = scoped.filter((it) => !it.pending || Boolean(hilDecisions[it.id])).length;
      const totalLabel = scoped.length;
      const labels = {
        all: `전체 (${totalLabel.toLocaleString()})`,
        pending: `승인 대기 (${pendingCnt})`,
        urgent: `15분 내 만료 (${urgentCnt})`,
        done: `만료 · 완료 (${doneCnt})`,
      };
      document.querySelectorAll("[data-hil-filter]").forEach((btn) => {
        const k = btn.getAttribute("data-hil-filter") || "all";
        if (labels[k]) btn.textContent = labels[k];
        btn.setAttribute("aria-pressed", String(k === hilFilter));
      });
      if (!isLiveDataMode() || hydratedPanels.has("hil-queue")) {
        setHubBadge("hubBadgeHilQueue", String(pendingCnt), `승인 대기 ${pendingCnt}건`);

        if (urgentCnt > 0) {
          opsNotify(
            `hil-urgent:${urgentCnt}`,
            "warning",
            "만료 임박 승인 요청 대기 중",
            `15분 내 만료 예정인 승인 요청이 ${urgentCnt}건 있습니다.`,
            "/operations/hil-queue"
          );
        }
      }
    }

    function renderHilQueue() {
      syncHilCounts();
      const listEl = document.getElementById("hilListBody");
      const centerEl = document.getElementById("hilCenterPane");
      const inspEl = document.getElementById("hilInspectorPane");
      const countEl = document.getElementById("hilListCount");
      if (!listEl || !centerEl || !inspEl) return;
      const rows = filteredHil();
      const pendingInRows = rows.filter((it) => it.pending && !hilDecisions[it.id]).length;
      if (countEl) {
        countEl.textContent = `표시 ${rows.length}건 · 대기 ${pendingInRows}건`;
      }
      if (!rows.length) {
        const resetBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          id: "hilResetAll",
          text: "필터 초기화",
          attrs: { "data-no-float-open": "true" },
          on: {
            click: () => {
              hilFilter = "all"; hilQuery = "";
              const inp = document.getElementById("hilSearchInput"); if (inp) inp.value = "";
              document.getElementById("hilSearchClear")?.setAttribute("hidden", "");
              document.querySelectorAll("[data-hil-filter]").forEach((c) => {
                const on = c.getAttribute("data-hil-filter") === "all";
                c.classList.toggle("is-active", on);
                c.setAttribute("aria-pressed", String(on));
              });
              renderHilQueue();
            },
          },
        });
        listEl.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty" }, domEl("span", { text: "조건에 일치하는 승인 요청이 없습니다." }), resetBtn));
        centerEl.replaceChildren(mkEmptyBox("승인 대기 항목 없음 (0건)", "최근 실측 승인 대기열 또는 선택한 필터 조건에 해당하는 승인 요청이 없습니다."));
        replaceInspectorBody(
          inspEl,
          domEl(
            "div",
            { className: "insp-card" },
            domEl("div", { className: "insp-title", text: "승인 경계 원칙" }),
            domEl("p", { className: "insp-summary", text: "미응답(침묵)은 자동 거부되며, 승인 필수 변경은 7대 안전장치 확인과 명시적 담당자 승인이 필요합니다." })
          )
        );
        return;
      }
      if (!rows.some((r) => r.id === selectedHilId)) selectedHilId = rows[0].id;

      let hilExpanded = false;
      const HIL_INITIAL_LIMIT = 10;
      const hilShowRows = (typeof window._opsHilExpanded === "boolean" ? window._opsHilExpanded : hilExpanded)
        ? rows
        : rows.slice(0, HIL_INITIAL_LIMIT);
      const selectedIdxInRows = rows.findIndex((r) => r.id === selectedHilId);
      const effectiveRows = selectedIdxInRows >= HIL_INITIAL_LIMIT ? rows : hilShowRows;

      const hilListFrag = document.createDocumentFragment();
      effectiveRows.forEach((it) => {
        const dec = hilDecisions[it.id];
        const isSel = it.id === selectedHilId;
        const statusText = dec ? (dec.kind === "approve" ? "승인 기록됨" : "거절 기록됨") : it.status;
        const badgeTone = safeTone(dec ? (dec.kind === "approve" ? "live" : "sec") : it.tone);
        const ttlLabel = typeof it.ttlMin === "number"
          ? (it.ttlMin <= 1 ? "1분 이내 만료" : (it.ttlMin < 60 ? `약 ${it.ttlMin}분 남음` : `약 ${Math.floor(it.ttlMin / 60)}시간 ${it.ttlMin % 60}분 남음`))
          : "유효 기한 미확인";
        const ttlNode = !dec && it.pending
          ? domEl("span", {
              className: `cs-inbox-time ops-ttl-txt${it.urgent ? " is-urgent" : ""}`,
              attrs: it.expiresAt ? { "data-live-reltime": it.expiresAt, title: formatEventClockWithDate(it.expiresAt) } : undefined,
              text: ttlLabel,
            })
          : domEl("span", { className: "cs-inbox-time", attrs: it.expiresAt ? { title: `만료 시각: ${formatEventClockWithDate(it.expiresAt)}` } : undefined, text: it.expired ? "기한 만료" : (it.humanTime || opsFormatTime(it.time)) });
        const primaryTitle = it.listTitle || it.action || it.humanTitle || it.title;
        const subLine = it.listSub || it.humanSubtitle || `${it.targetHuman || it.sub}`;
        const riskMeta = it.riskShort || it.risk;
        const itemSg = Array.isArray(it.safeguards) ? it.safeguards : [];
        const itemSgOk = itemSg.filter(([, v]) => !/미확인|누락|미측정|실패|차단/.test(String(v || ""))).length;
        const sgBadge = itemSg.length
          ? domEl("span", {
              className: `cs-badge tone-${itemSgOk === itemSg.length ? "live" : "sre"}`,
              text: `안전장치 ${itemSgOk}/${itemSg.length}`,
            })
          : null;
        hilListFrag.appendChild(
          domEl(
            "button",
            {
              type: "button",
              className: `wb-item${isSel ? " is-active" : ""}`,
              attrs: {
                role: "option",
                "aria-selected": String(isSel),
                "data-hil-id": it.id,
                "data-fdai-nav-row": "1",
                title: it.rawTarget || it.humanTitle || primaryTitle,
              },
              on: {
                click: () => {
                  selectedHilId = it.id;
                  clearDeepLinkNotFound("hil-queue");
                  reflectSelectedItemUrl(selectedHilId);
                  renderHilQueue();
                },
              },
            },
            domEl(
              "div",
              { className: "wb-item-top" },
              domEl("span", { className: "ops-inline-flex" }, mkIcon(safeIcon(it.icon, "/azure-icons/monitor.svg"), "ops-ico-sm"), domEl("span", { attrs: { title: primaryTitle }, text: primaryTitle })),
              ttlNode
            ),
            domEl("div", { className: "wb-item-sub", text: subLine }),
            domEl("div", { className: "wb-item-meta" }, mkStatusInline(badgeTone, statusText, true), sgBadge, domEl("span", { className: "ops-muted", text: riskMeta }))
          )
        );
      });
      if (rows.length > effectiveRows.length) {
        hilListFrag.appendChild(
          domEl(
            "div",
            { className: "ops-more-row" },
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "hilExpandListBtn",
              text: `나머지 ${rows.length - effectiveRows.length}건 더 보기 (전체 ${rows.length}건)`,
              on: { click: () => { window._opsHilExpanded = true; renderHilQueue(); } },
            })
          )
        );
      } else if (rows.length > HIL_INITIAL_LIMIT) {
        hilListFrag.appendChild(
          domEl(
            "div",
            { className: "ops-more-row" },
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "hilCollapseListBtn",
              text: `상위 ${HIL_INITIAL_LIMIT}건만 보기`,
              on: { click: () => { window._opsHilExpanded = false; renderHilQueue(); } },
            })
          )
        );
      }
      listEl.replaceChildren(hilListFrag);

      const cur = rows.find((r) => r.id === selectedHilId) || rows[0];
      const dec = hilDecisions[cur.id];
      const isClosed = !cur.pending || Boolean(dec);
      const stLabel = dec ? (dec.kind === "approve" ? "승인 기록됨" : "거절 기록됨") : cur.status;
      const stTone = safeTone(dec ? (dec.kind === "approve" ? "live" : "sec") : cur.tone);
      const safeguards = Array.isArray(cur.safeguards) ? cur.safeguards : [];
      const isUnverifiedSg = (v) => /^(?:미확인|미정의|미측정|없음|\u2014|-)$/i.test(String(v || "").trim());
      const unverifiedSgList = safeguards.filter(([, v]) => isUnverifiedSg(v));
      const verifiedSgCount = safeguards.length - unverifiedSgList.length;
      const sgHeaderTxt = unverifiedSgList.length
        ? `7대 안전장치 검증 결과 (${verifiedSgCount} / ${safeguards.length} 확인 · ${unverifiedSgList.map(([k]) => k).join(", ")} 미확인)`
        : `7대 안전장치 검증 결과 (${verifiedSgCount} / ${safeguards.length} 전체 확인)`;
      const hilHeading = hCleanParens(cur.humanTitle || cur.title);
      const hilShortId = /^[0-9a-f]{16,}$/i.test(String(cur.id || "")) ? `요청 ${String(cur.id).slice(0, 8)}…` : cur.id;

      const sgTipMap = {
        "중지 조건": "이상 지표가 기준을 벗어나면 실행을 즉시 중단하는 안전 한계입니다.",
        "롤백 검증": "변경 후 문제가 생기면 이전 정상 상태로 되돌릴 절차가 검증되었는지 확인합니다.",
        "영향 반경": "변경이 영향을 미치는 최대 리소스 범위를 제한합니다.",
        "사전 모의 검증": "실제 변경 전 사전 검증(Dry-Run)으로 부작용 여부를 사전 확인합니다.",
        "대상 잠금": "동일 리소스에 중복 변경이 동시에 겹치지 않도록 논리 잠금을 설정합니다.",
        "중복 실행 방지": "고유 멱등키로 같은 작업이 두 번 적용되는 사고를 막습니다.",
        "2단계 감사": "승인자와 실행 기록을 변조 불가 운영 이력에 분리 기록합니다.",
      };
      const hilShareUrl = new URL(buildPanelItemUrl("hil-queue", cur.id), location.origin).href;
      const hilTraceUrl = buildPanelItemUrl("trace", cur.linkedInc || cur.id);
      const hilOntoUrl = buildPanelItemUrl("ontology", cur.rawTarget || cur.id);
      const hilAuditUrl = buildSafeAuditHref(cur.auditSeq ? `audit-${cur.auditSeq}` : (cur.linkedInc || cur.id), cur.rawTarget || cur.id);
      const sortedSafeguards = [...safeguards].sort((a, b) => Number(isUnverifiedSg(b[1])) - Number(isUnverifiedSg(a[1])));
      const actLabelClean = hCleanParens(hAct(cur.rawAction || cur.action));
      const targetLabelClean = cur.targetHuman || hilHeading;
      const decisionBlufText = isClosed
        ? `'${actLabelClean}' 요청(${targetLabelClean})이 ${stLabel} 상태로 확정되어 변경 불가 운영 이력에 기록되었습니다.`
        : `'${actLabelClean}' 조치를 ${targetLabelClean}에 적용할지 승인 여부를 결정해 주세요.`;
      const recommendationText = unverifiedSgList.length
        ? `미확인 안전장치(${unverifiedSgList.map(([k]) => k).join(", ")})를 먼저 확인한 뒤 승인하거나, 조건 충족 전까지 보류·거절할 것을 권장합니다.`
        : `7대 안전장치 검증이 모두 완료되었습니다. 변경 영향 범위를 확인한 뒤 대안 B(제안 조치 적용) 승인을 검토할 수 있습니다.`;
      const ruleTextClean = hCleanParens(cur.ruleName || hRule(cur.rawRuleId) || (cur.before && cur.before[0] ? cur.before[0].replace(/^-\s*위반 기준:\s*/, "") : "정책 기준"));
      const rollbackTextClean = hCleanParens(cur.rollbackSummary || (cur.after && cur.after[1] ? cur.after[1].replace(/^\+\s*롤백 기준:\s*/, "") : "미확인"));
      const hilBriefText = [
        `[의사결정 보고 · ${hilShortId}] ${hilHeading}`,
        ``,
        `■ 핵심 결정 사항`,
        `${decisionBlufText}`,
        `- 상태: ${stLabel}${!isClosed && typeof cur.ttlMin === "number" ? ` · 만료 ${cur.ttlMin}분 전 (미응답 시 자동 거부)` : ""}`,
        ``,
        `■ 1. 문제 및 검증된 사실`,
        `- 대상: ${targetLabelClean} (${hSub(cur.sub)})`,
        `- 위험 등급: ${hCleanParens(cur.risk)} · 모드: ${hCleanParens(cur.mode)}`,
        `- 무엇을: ${hCleanParens(cur.what)}`,
        `- 왜: ${hCleanParens(cur.why)}`,
        ``,
        `■ 2. 선택지 비교`,
        `- 대안 A (현 상태 유지 · 보류/거절): 변경 위험 없음 · '${ruleTextClean}' 위반 유지`,
        `- 대안 B (제안 조치 적용 · 권고): ${actLabelClean} (${hCleanParens(cur.modeClean || cur.mode)}) · 롤백 기준 ${rollbackTextClean}`,
        ``,
        `■ 3. 위험 및 7대 안전장치 (${verifiedSgCount} / ${safeguards.length} 확인)`,
        ...sortedSafeguards.map(([k, v]) => `- [${isUnverifiedSg(v) ? "미확인" : "확인"}] ${k}: ${hCleanParens(v)}`),
        ``,
        `■ 4. 권고 및 결정 요청`,
        `- 권고: ${recommendationText}`,
        `- 권한 분리: 승인자 ≠ 격리 실행기 · 침묵 시 자동 거부`,
      ].join("\n");

      const buildSafeguardsSection = () =>
        domEl(
          "section",
          { className: "cs-brief-section", attrs: { "aria-label": "위험 및 7대 안전장치 통제" } },
          domEl(
            "div",
            { className: "cs-brief-head" },
            domEl(
              "div",
              { className: "cs-brief-title-wrap" },
              domEl("span", { className: "cs-brief-num", text: "03" }),
              domEl("h4", { className: "cs-brief-title", text: "위험 및 7대 안전장치 통제" })
            ),
            domEl("span", {
              className: `cs-brief-tag ${unverifiedSgList.length ? "is-warn" : "is-ok"}`,
              text: `${verifiedSgCount} / ${safeguards.length} ${unverifiedSgList.length ? "미확인 항목 우선 표시" : "전체 통과"}`,
            })
          ),
          domEl(
            "div",
            {
              className: "cs-safeguard-matrix",
              attrs: { role: "list", "aria-label": "7대 안전장치 체크리스트" },
              on: {
                keydown: (e) => {
                  if (!["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"].includes(e.key)) return;
                  const cells = Array.from(e.currentTarget.querySelectorAll(".cs-safeguard-cell[tabindex]"));
                  const idx = cells.indexOf(document.activeElement);
                  if (idx < 0 || !cells.length) return;
                  e.preventDefault();
                  const step = (e.key === "ArrowRight" || e.key === "ArrowDown") ? 1 : -1;
                  const next = cells[(idx + step + cells.length) % cells.length];
                  if (next instanceof HTMLElement) next.focus();
                },
              },
            },
            ...sortedSafeguards.map(([k, v]) => {
              const unv = isUnverifiedSg(v);
              const tipDesc = sgTipMap[k] || (unv ? "추가 확인이 필요한 안전장치 항목입니다." : "검증이 완료된 안전장치 항목입니다.");
              return domEl(
                "div",
                {
                  className: `cs-safeguard-cell${unv ? " is-unverified" : ""}`,
                  attrs: {
                    role: "listitem",
                    tabindex: "0",
                    "aria-label": `${k}: ${unv ? "미확인" : "확인"} - ${hCleanParens(v)}`,
                    "data-ut-title": `안전장치 · ${k}`,
                    "data-ut-val": String(v ?? ""),
                    "data-ut-meta": tipDesc,
                    "data-ut-tone": unv ? "sre" : "live",
                  },
                },
                domEl("strong", { text: `${unv ? "○" : "✓"} ${k}` }),
                domEl("span", { text: hCleanParens(v) })
              );
            })
          )
        );

      const buildProblemAndOptionsNodes = () => [
        domEl(
          "section",
          { className: "cs-brief-section", attrs: { "aria-label": "문제 및 검증된 사실" } },
          domEl(
            "div",
            { className: "cs-brief-head" },
            domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "01" }), domEl("h4", { className: "cs-brief-title", text: "문제 및 검증된 사실" })),
            domEl("span", { className: "cs-brief-tag", text: "검증된 사실" })
          ),
          domEl(
            "dl",
            { className: "cs-fact-grid" },
            domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "위험 등급" }), domEl("dd", { text: hCleanParens(cur.risk) })),
            domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "실행 모드" }), domEl("dd", { text: hCleanParens(cur.mode) })),
            domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "요청 시각" }), domEl("dd", { text: cur.humanTime || cur.time })),
            domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "권한 분리" }), domEl("dd", { text: "승인자 ≠ 격리 실행기" }))
          ),
          domEl(
            "dl",
            { className: "cs-editorial-dl" },
            domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: "무엇을" }), domEl("dd", { text: hCleanParens(cur.what) })),
            domEl("div", { className: "cs-editorial-row" }, domEl("dt", { text: "왜" }), domEl("dd", { text: hCleanParens(cur.why) }))
          )
        ),
        domEl(
          "section",
          { className: "cs-brief-section", attrs: { "aria-label": "선택지 비교" } },
          domEl(
            "div",
            { className: "cs-brief-head" },
            domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "02" }), domEl("h4", { className: "cs-brief-title", text: "선택지 비교" })),
            domEl("span", { className: "cs-brief-tag", text: "대안 검토" })
          ),
          domEl(
            "div",
            { className: "cs-option-grid" },
            domEl(
              "div",
              { className: "cs-option-col" },
              domEl("div", { className: "cs-option-head" }, domEl("h5", { className: "cs-option-title", text: "대안 A · 현 상태 유지 (보류 / 거절)" }), domEl("span", { className: "cs-brief-tag", text: "변경 없음" })),
              domEl("p", { className: "cs-option-summary", text: "클라우드 변경 위험은 없지만 현재 감지된 정책 위반 상태가 유지됩니다." }),
              domEl(
                "ul",
                { className: "cs-option-points" },
                domEl("li", null, domEl("span", { text: "위반 기준" }), domEl("span", { text: ruleTextClean })),
                domEl("li", null, domEl("span", { text: "대상 리소스" }), domEl("span", { text: targetLabelClean }))
              )
            ),
            domEl(
              "div",
              { className: "cs-option-col is-recommended" },
              domEl("div", { className: "cs-option-head" }, domEl("h5", { className: "cs-option-title", text: "대안 B · 제안 조치 적용" }), domEl("span", { className: `cs-brief-tag ${unverifiedSgList.length ? "is-warn" : "is-ok"}`, text: unverifiedSgList.length ? "조건부 검토" : "검토 권고" })),
              domEl("p", { className: "cs-option-summary", text: "명시적 승인 시 사전 모의 검증 범위 내에서만 격리 실행기가 적용합니다." }),
              domEl(
                "ul",
                { className: "cs-option-points" },
                domEl("li", null, domEl("span", { text: "제안 조치" }), domEl("span", { text: `${actLabelClean} · ${hCleanParens(cur.modeClean || cur.mode)}` })),
                domEl("li", null, domEl("span", { text: "롤백 기준" }), domEl("span", { className: rollbackTextClean === "미확인" ? "" : "ops-mono", text: rollbackTextClean }))
              )
            )
          )
        ),
      ];

      const hilHeaderEl = domEl(
        "div",
        { className: "cs-workbench-header wb-center-head" },
        domEl(
          "div",
          { className: "cs-wb-head-row" },
          domEl(
            "div",
            { className: "cs-wb-title-col" },
            domEl(
              "h3",
              { className: "cs-wb-title" },
              domEl("img", { className: "ops-ico", src: safeIcon(cur.icon, "/azure-icons/monitor.svg"), alt: "" }),
              domEl("span", { text: hilHeading })
            ),
            domEl("p", { className: "cs-wb-meta" }, `${ruleTextClean} · ${hSub(cur.sub)} · `, domEl("span", { className: "insp-kv-wrap", attrs: { "data-ut-tip": String(cur.id || hilShortId) }, text: hilShortId }))
          ),
          domEl(
            "div",
            { className: "cs-wb-actions" },
            domEl("span", { className: `cs-badge tone-${safeTone(stTone)}` }, domEl("span", { className: "cs-dot" }), stLabel),
            !isClosed ? domEl("a", { className: "cs-btn cs-btn-sm cs-btn-accent", href: "#hilDecisionSection", attrs: { "data-no-float-open": "true", "data-action-surface": "none" }, text: "결정으로 이동 ↓" }) : null,
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", id: "hilOpenInspectorBtn", attrs: { "data-action-surface": "sidebar" }, text: "AI 요약 · 상세 보기" })
          )
        ),
        domEl(
          "div",
          { className: "cs-wb-linkbar", attrs: { "aria-label": "승인 요청 교차 추적 바로가기" } },
          domEl(
            "div",
            { className: "cs-wb-links" },
            domEl("a", { className: "cs-wb-link", href: hilOntoUrl, attrs: { "data-action-surface": "navigate" }, text: "연결 리소스 영향" }),
            domEl("a", { className: "cs-wb-link", href: hilTraceUrl, attrs: { "data-action-surface": "navigate" }, text: "실행 추적" }),
            domEl("a", { className: "cs-wb-link", href: hilAuditUrl, attrs: { "data-action-surface": "navigate" }, text: "운영 이력" })
          ),
          domEl(
            "div",
            { className: "cs-wb-links" },
            domEl("button", { type: "button", className: "cs-wb-link", id: "hilCopyBriefBtn", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: "결정 보고서 복사" }),
            domEl("button", { type: "button", className: "cs-wb-link", id: "hilQuickCopyLink", attrs: { "data-no-float-open": "true", "data-action-surface": "copy" }, text: "링크 복사" })
          )
        )
      );

      const hilBlufSection = domEl(
        "section",
        { className: "cs-bluf-summary", attrs: { "aria-label": isClosed ? "확정된 결정 요약" : "핵심 결정 요청" } },
        domEl(
          "div",
          { className: "cs-bluf-main" },
          domEl(
            "span",
            { className: "cs-bluf-kicker" },
            domEl("span", { className: "cs-dot", style: `background:var(--sig-${safeTone(stTone)})` }),
            cur.expired
              ? "기한 만료 · 자동 거부 (실행 차단됨)"
              : (isClosed ? "결정 완료 · 변경 불가 운영 이력 기록됨" : "결정 필요 · 담당자 명시적 승인 요청")
          ),
          domEl("p", {
            className: "cs-bluf-text",
            text: cur.expired
              ? `'${actLabelClean}' 승인 요청의 유효 기한이 지나 자동 거부(실행 차단)되었습니다. 조치가 여전히 필요하면 새 승인 요청을 생성해야 합니다.`
              : decisionBlufText,
          })
        ),
        domEl(
          "div",
          { className: "cs-bluf-aside" },
          domEl("span", { className: "cs-bluf-meta-strong", text: !isClosed ? (typeof cur.ttlMin === "number" ? `만료 ${cur.ttlMin}분 전` : "승인 대기 중") : stLabel }),
          domEl("span", {
            className: "cs-bluf-deadline",
            text: cur.expired
              ? `만료 시각 · ${cur.expiresAt ? formatEventClockWithDate(cur.expiresAt) : (cur.humanTime || cur.time)}`
              : (!isClosed ? "미응답 시 자동 거부" : `기록 시각 · ${cur.localDecision?.recorded_at ? formatEventClockWithDate(cur.localDecision.recorded_at) : (cur.humanTime || cur.time)}`),
          })
        )
      );

      const hilMainSections = [];
      if (isClosed) {
        const closedSummaryText = dec
          ? `결정 기록 완료 (${dec.kind === "approve" ? "승인" : "거절"}): "${dec.reason}"`
          : (cur.localDecision && cur.localDecision.reason
            ? `결정 기록 완료 (${cur.localDecision.decision === "approve" ? "승인" : "거절"} · ${cur.localDecision.actor || "운영자"}): "${cur.localDecision.reason}"`
            : (cur.expired
              ? `유효 기한(${cur.expiresAt ? formatEventClockWithDate(cur.expiresAt) : "만료"})이 지나 침묵=자동 거부 원칙에 따라 실행이 차단되었습니다. 동일 조치가 필요하면 새 승인 요청으로 다시 검토해야 합니다.`
              : "이미 처리 완료되어 변경 불가 운영 이력에 기록된 항목입니다. 추가 변경이나 재요청은 신규 승인 절차로 진행합니다."));
        hilMainSections.push(
          domEl(
            "section",
            { className: "cs-decision-panel", id: "hilDecisionSection", attrs: { "aria-label": cur.expired ? "만료 및 차단 안내" : "확정된 결정 영수증" } },
            domEl(
              "div",
              { className: "cs-brief-head" },
              domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "01" }), domEl("h4", { className: "cs-brief-title", text: cur.expired ? "기한 만료 · 자동 거부 기록" : "확정된 결정 영수증" })),
              domEl("span", { className: "cs-brief-tag", text: stLabel })
            ),
            domEl("p", { className: "cs-recommendation-line", text: closedSummaryText }),
            domEl("div", { className: "cs-wb-links" }, domEl("a", { className: "cs-wb-link", href: hilAuditUrl, attrs: { "data-action-surface": "navigate" }, text: "운영 이력에서 확인" }))
          ),
          domEl(
            "details",
            { className: "cs-disclosure" },
            domEl("summary", { text: `원래 검토 근거 · 선택지 비교 · 7대 안전장치 (${verifiedSgCount}/${safeguards.length} 확인) 펼치기` }),
            domEl("div", { className: "cs-disclosure-body", style: "display:grid;gap:18px;padding-top:14px;" }, ...buildProblemAndOptionsNodes(), buildSafeguardsSection())
          )
        );
      } else {
        const previewNoteEl = domEl("div", { className: "ops-hil-preview-note", id: "hilDecisionPreview" });
        previewNoteEl.hidden = true;
        const approveBtnEl = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", id: "hilApproveBtn", attrs: { "data-action-surface": "modal", "data-action-risk": "write" }, text: "승인 결정 기록 (운영 이력 저장)" });
        approveBtnEl.disabled = true;
        const rejectBtnEl = domEl("button", { type: "button", className: "cs-btn", id: "hilRejectBtn", attrs: { "data-action-surface": "modal", "data-action-risk": "write" }, text: "거절 결정 기록 (실행 차단)" });
        rejectBtnEl.disabled = true;
        hilMainSections.push(
          ...buildProblemAndOptionsNodes(),
          buildSafeguardsSection(),
          domEl(
            "section",
            { className: "cs-brief-section", id: "hilDecisionSection", attrs: { "aria-label": "권고 및 명시적 결정 요청" } },
            domEl(
              "div",
              { className: "cs-brief-head" },
              domEl("div", { className: "cs-brief-title-wrap" }, domEl("span", { className: "cs-brief-num", text: "04" }), domEl("h4", { className: "cs-brief-title", text: "권고 및 명시적 결정 요청" })),
              domEl("span", { className: "cs-brief-tag", text: "승인자 ≠ 실행자 · 침묵=거부" })
            ),
            domEl("p", { className: "cs-recommendation-line" }, domEl("strong", { text: "권고:" }), ` ${recommendationText}`),
            domEl(
              "div",
              { className: "cs-decision-panel ops-proposal-boundary" },
              domEl("textarea", {
                className: "chat-textarea",
                id: "hilReasonInput",
                attrs: {
                  rows: "2",
                  maxlength: "2000",
                  "aria-label": "승인 또는 거절 사유 입력",
                  placeholder: "승인 또는 거절 사유를 5자 이상 입력하세요 (침묵 시 만료와 함께 자동 거부됩니다)",
                },
              }),
              domEl(
                "div",
                { className: "ops-reason-foot" },
                domEl("span", { id: "hilReasonHint", text: "사유 5자 이상 입력 후 승인·거절 버튼이 활성화됩니다." }),
                domEl("span", { className: "ops-mono", id: "hilReasonCount", text: "0 / 2000" })
              ),
              previewNoteEl,
              domEl("div", { className: "toolbar-inline" }, approveBtnEl, rejectBtnEl)
            )
          )
        );
      }

      const hilBodyEl = domEl(
        "div",
        { className: "wb-center-body ops-hil-body" },
        hilBlufSection,
        ...hilMainSections,
        domEl(
          "details",
          { className: "cs-disclosure", id: "hilPayloadDisclosure" },
          domEl("summary", { text: "요청 상세 메타 정보" }),
          domEl("div", { className: "cs-disclosure-body", id: "hilPayloadBody" })
        )
      );
      centerEl.replaceChildren(hilHeaderEl, hilBodyEl);

      document.getElementById("hilOpenInspectorBtn")?.addEventListener("click", (e) => {
        openInlineInspectorPane(inspEl, e.currentTarget);
      });
      document.getElementById("hilCopyBriefBtn")?.addEventListener("click", async (e) => {
        try {
          if (typeof window.fdaiCopyText === "function") {
            await window.fdaiCopyText(hilBriefText, "승인 요약 마크다운");
          } else if (navigator.clipboard?.writeText) {
            await navigator.clipboard.writeText(hilBriefText);
          }
          flashBtnFeedback(e.currentTarget, "보고서 복사됨 ✓", 1800);
          showToast("의사결정 보고서를 클립보드에 복사했습니다.");
        } catch (_err) {
          window.__fdaiReportDiag?.("operations", _err);
          showToast("클립보드 복사 권한을 확인해 주세요.");
        }
      });
      document.getElementById("hilQuickCopyLink")?.addEventListener("click", async (e) => {
        try {
          reflectSelectedItemUrl(cur.id);
          if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(hilShareUrl);
          flashBtnFeedback(e.currentTarget, "복사됨 ✓", 1800);
          showToast("현재 승인 요청의 고유 URL을 복사했습니다.");
        } catch (_err) {
          showToast(hilShareUrl);
        }
      });

      const hilPayloadHost = document.getElementById("hilPayloadBody") || centerEl.querySelector(".wb-center-body") || centerEl;
      hilPayloadHost.replaceChildren(
        domEl(
          "dl",
          { className: "cs-fact-grid", style: "margin-top:8px" },
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "요청 번호" }), domEl("dd", { className: "ops-mono insp-kv-wrap", text: String(cur.id || "-") })),
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "제안 조치" }), domEl("dd", { text: actLabelClean })),
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "대상 리소스" }), domEl("dd", { className: "ops-mono insp-kv-wrap", text: String(cur.rawTarget || cur.targetHuman || "-") })),
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "유효 기한" }), domEl("dd", { text: cur.expiresAt ? formatEventClockWithDate(cur.expiresAt) : "미지정" })),
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "롤백 기준" }), domEl("dd", { className: cur.rawRollbackRef ? "ops-mono insp-kv-wrap" : "", text: rollbackTextClean })),
          domEl("div", { className: "cs-fact-row" }, domEl("dt", { text: "실행 모드" }), domEl("dd", { text: hCleanParens(cur.mode) }))
        )
      );
      const reasonInp = document.getElementById("hilReasonInput");
      const countTxt = document.getElementById("hilReasonCount");
      const hintTxt = document.getElementById("hilReasonHint");
      const previewEl = document.getElementById("hilDecisionPreview");
      const approveBtn = document.getElementById("hilApproveBtn");
      const rejectBtn = document.getElementById("hilRejectBtn");
      setOpsActionHint(approveBtn, "write", "대상·영향·사유 확인 후 승인 결정을 기록합니다. 유효한 승인 뒤 격리 실행기가 승인 범위의 조치를 수행할 수 있습니다.");
      setOpsActionHint(rejectBtn, "write", "대상과 사유 확인 후 거절 결정을 기록하고 해당 요청의 실행을 차단합니다.");
      let hilDecisionInFlight = false;
      reasonInp?.addEventListener("input", () => {
        const len = reasonInp.value.trim().length;
        const remaining = Math.max(0, 5 - len);
        if (countTxt) countTxt.textContent = `${reasonInp.value.length} / 2000`;
        const ok = len >= 5 && !hilDecisionInFlight;
        reasonInp.setAttribute("aria-invalid", String(len > 0 && !ok));
        if (approveBtn) approveBtn.disabled = !ok;
        if (rejectBtn) rejectBtn.disabled = !ok;
        if (hintTxt) {
          hintTxt.textContent = ok
            ? `사유 입력 완료 (${len}자) · 명시적 결정을 기록할 수 있습니다.`
            : (len > 0
              ? `최소 5자 중 ${remaining}자 더 입력하면 승인·거절 버튼이 활성화됩니다.`
              : "사유 5자 이상 입력 후 승인·거절 버튼이 활성화됩니다.");
          hintTxt.style.color = ok ? "var(--sig-live)" : (len > 0 ? "var(--sig-sre)" : "");
        }
        if (previewEl) {
          previewEl.hidden = !ok;
          if (ok) previewEl.textContent = `확인: '${hilHeading}'에 대한 명시적 결정이 2단계 운영 이력에 기록됩니다 (승인자 ≠ 격리 실행기 분리).`;
        }
      });
      const recordDecision = async (kind) => {
        if (hilDecisionInFlight) return;
        const reason = (reasonInp?.value || "").trim();
        if (reason.length < 5) { showToast("결정 사유를 5자 이상 입력해 주세요."); return; }
        if (!await confirmOpsAction({
          button: kind === "approve" ? approveBtn : rejectBtn,
          target: `${cur.id} · ${hilHeading}`,
          impact: kind === "approve" ? `승인 결정을 기록합니다. 승인 범위: ${cur.action} · ${cur.rawTarget || cur.targetHuman || cur.title}. 격리 실행기가 유효한 승인 범위에서 실행할 수 있습니다.` : "거절 결정을 기록하고 해당 승인 요청의 실행을 차단합니다.",
          reason, snapshot: () => JSON.stringify([selectedHilId, reasonInp?.value.trim(), kind]),
        })) return;
        if (hilDecisionInFlight) {
          showToast("이미 다른 결정을 기록 중입니다. 원장 결과를 확인해 주세요.");
          return;
        }
        hilDecisionInFlight = true;
        opsSetBusy(centerEl, true);
        if (approveBtn) { approveBtn.disabled = true; if (kind === "approve") approveBtn.textContent = "승인 기록 중…"; }
        if (rejectBtn) { rejectBtn.disabled = true; if (kind === "reject") rejectBtn.textContent = "거절 기록 중…"; }
        try {
          const live = window.fdaiV4Live;
          if (isLiveDataMode()) {
            if (!live?.isLiveMode?.() || typeof live.fetchJson !== "function") throw new Error("Live request client unavailable");
            const res = await live.fetchJson("/api/v4/operations/hil-queue/decision", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({ approval_id: cur.id, decision: kind, reason }),
            });
            if (!res.ok || !res.data?.recorded) {
              showToast(`${cur.id} 운영 제어 서비스 미연결로 결정이 기록되지 않았습니다. 서비스 연결 후 다시 시도하거나 Sample 모드에서 시연하세요.`);
              return;
            }
            hilDecisions[cur.id] = { kind, reason };
            opsPushActivity("hil_decision", `${cur.id} ${kind === "approve" ? "승인" : "거절"}`);
            showToast(`${cur.id} ${kind === "approve" ? "승인" : "거절"} 결정이 2단계 운영 이력에 기록되었습니다.`);
            renderHilQueue();
            opsPanelFetchedAt.delete("hil-queue");
            probeActivePanelApi("hil-queue", { force: true });
            probeSummaryForBadges();
            return;
          }
          hilDecisions[cur.id] = { kind, reason };
          opsPushActivity("hil_decision_sample", `${cur.id} ${kind === "approve" ? "승인" : "거절"}`);
          showToast(`${cur.id} ${kind === "approve" ? "승인" : "거절"} 결정이 2단계 운영 이력 시안에 기록되었습니다 (Sample 모드).`);
          renderHilQueue();
        } catch (_err) {
          window.__fdaiReportDiag?.("operations", _err);
          showToast("승인·거절 결정 결과를 확인하지 못했습니다. 결정이 저장되었는지 원장에서 확인해 주세요.");
        } finally {
          hilDecisionInFlight = false;
          opsSetBusy(centerEl, false);
          const ok = (reasonInp?.value || "").trim().length >= 5;
          if (approveBtn) { approveBtn.disabled = !ok; approveBtn.textContent = "승인 결정 기록 (운영 이력 저장)"; }
          if (rejectBtn) { rejectBtn.disabled = !ok; rejectBtn.textContent = "거절 결정 기록 (실행 차단)"; }
        }
      };
      approveBtn?.addEventListener("click", () => recordDecision("approve"));
      rejectBtn?.addEventListener("click", () => recordDecision("reject"));

      const hilTechRows = [
        cur.auditSeq ? ["이력 번호", `#${cur.auditSeq}`] : (cur.rawCorrelationId ? ["상관 ID", cur.rawCorrelationId] : null),
        cur.rawRuleId ? ["규칙 ID", cur.rawRuleId] : null,
      ].filter(Boolean).slice(0, 2);

      const hilActionChildren = [
        domEl("div", { className: "insp-title", text: "AI 지원 · 연결 항목" }),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            attrs: { "data-action-surface": "chat" },
            text: "AI 채팅으로 영향 검토",
            on: {
              click: () => openChatWithPrompt(
                `${hilHeading} 승인 요청(${hilShortId})의 영향 범위와 안전장치 검증 상태를 설명해 줘.`,
                {
                  source_domain: "operations",
                  source_panel: "hil-queue",
                  entity_kind: "hil_approval",
                  entity_id: String(cur.id || cur.rawKey || hilShortId || ""),
                  actor: "Var",
                  display_title: `${hilHeading} (${hilShortId})`,
                }
              ),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "copy" },
            text: "링크 복사",
            on: {
              click: () => {
                reflectSelectedItemUrl(cur.id);
                if (navigator.clipboard?.writeText) navigator.clipboard.writeText(hilShareUrl).catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
                showToast("현재 승인 요청의 고유 URL을 복사했습니다.");
              },
            },
          })
        ),
      ];
      if (cur.linkedInc) {
        hilActionChildren.push(
          domEl(
            "button",
            {
              type: "button",
              className: "insp-action-item",
              on: {
                click: () => {
                  const dstId = cur.linkedInc || selectedIncId;
                  selectedIncId = dstId;
                  if (window.fdaiNavigatePanel) window.fdaiNavigatePanel("incidents");
                  else location.hash = "tab=incidents";
                  window.setTimeout(() => {
                    reflectSelectedItemUrl(dstId);
                    applyDeepLinkSelection("incidents", dstId);
                  }, 40);
                },
              },
            },
            domEl("span", { text: "연결 장애 대응 화면 열기" }),
            domEl("span", { text: "→" })
          )
        );
      }

      const hilTargetCopyVal = String(cur.rawTarget || cur.targetHuman || cur.sub || "").trim();
      const mkHilCopyChip = (label, rawVal, kindLabel) => domEl("button", {
        type: "button",
        className: "fdai-copy-chip",
        text: label,
        attrs: {
          "data-copy-value": rawVal,
          "data-ut-tip": rawVal,
          "data-no-float-open": "true",
          "aria-label": `${kindLabel} 복사: ${rawVal}`,
        },
        on: {
          click: async (ev) => {
            ev.stopPropagation();
            try {
              if (typeof window.fdaiCopyText === "function") {
                await window.fdaiCopyText(rawVal, kindLabel);
              } else if (navigator.clipboard?.writeText) {
                await navigator.clipboard.writeText(rawVal);
              }
              flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1500);
              window.fdaiAnnounce?.(`${kindLabel} 복사 완료`);
              showToast(`${kindLabel}을(를) 클립보드에 복사했습니다.`);
            } catch (_e) {
              window.__fdaiReportDiag?.("operations", _e);
              showToast("클립보드 복사 권한을 확인해 주세요.");
            }
          },
        },
      });
      const hilCopyChipsRow = domEl(
        "div",
        { className: "ops-hil-copy-chips", attrs: { "aria-label": "요청 및 대상 식별자 복사" } },
        cur.id ? mkHilCopyChip("요청 번호 복사", String(cur.id), "요청 번호") : null,
        hilTargetCopyVal ? mkHilCopyChip("대상 리소스 복사", hilTargetCopyVal, "대상 리소스") : null
      );

      replaceInspectorBody(
        inspEl,
        mkSummaryCard(hCleanParens(cur.aiSummary)),
        domEl("div", { className: "insp-card" }, ...hilActionChildren, hilCopyChipsRow),
        hilTechRows.length ? mkTechDetails(hilTechRows) : null
      );
      window.fdaiTip?.enhance?.(centerEl);
    }

    document.querySelectorAll("[data-hil-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        hilFilter = chip.getAttribute("data-hil-filter") || "all";
        document.querySelectorAll("[data-hil-filter]").forEach((c) => c.classList.toggle("is-active", c === chip));
        renderHilQueue();
      });
    });
    const hilSearch = document.getElementById("hilSearchInput");
    const hilClear = document.getElementById("hilSearchClear");
    const hilSearchDebounced = opsDebounce(() => renderHilQueue(), 220);
    hilSearch?.addEventListener("input", () => {
      hilQuery = hilSearch.value || "";
      if (hilClear) hilClear.hidden = !hilQuery;
      hilSearchDebounced();
    });
    hilClear?.addEventListener("click", () => {
      if (hilSearch) { hilSearch.value = ""; hilSearch.focus(); }
      hilQuery = "";
      hilClear.hidden = true;
      renderHilQueue();
    });

    document.getElementById("hilExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(filteredHil(), "fdai-hil-queue.jsonl", ev.currentTarget);
    });
    document.getElementById("hilSortToggleBtn")?.addEventListener("click", (ev) => {
      hilSortMode = hilSortMode === "ttl" ? "urgency" : "ttl";
      const btn = ev.currentTarget;
      if (btn instanceof HTMLElement) {
        btn.setAttribute("data-hil-sort", hilSortMode);
        btn.textContent = hilSortMode === "ttl" ? "정렬: 만료 임박순" : "정렬: 긴급도 우선";
      }
      renderHilQueue();
    });

    /* Keyboard navigation (↑/↓, j/k, Enter & / search focus across all searchable operations panels) */
    document.addEventListener("keydown", (e) => {
      const tag = document.activeElement?.tagName;
      const isEditable = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || document.activeElement?.isContentEditable;
      if (isEditable || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "/") {
        const searchMap = {
          incidents: "incSearchInput",
          "hil-queue": "hilSearchInput",
          "code-security": "csSearchInput",
          "vulnerability-risk": "vrSearchInput",
          "workflow-apps": "wfSearchInput",
        };
        const targetId = searchMap[activePanelId()];
        const inp = targetId ? document.getElementById(targetId) : null;
        if (inp && inp.offsetParent !== null) { e.preventDefault(); inp.focus(); return; }
      }
      if (e.key === "Enter") {
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden && selectedIncId) {
          const activeRow = document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`);
          const insp = document.getElementById("incInspectorPane");
          if (insp && typeof openInlineInspectorPane === "function") {
            e.preventDefault();
            openInlineInspectorPane(insp, activeRow);
            return;
          }
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        if (hilPanel && !hilPanel.hidden && selectedHilId) {
          const activeRow = document.querySelector(`[data-hil-id="${CSS.escape(selectedHilId)}"]`);
          const insp = document.getElementById("hilInspectorPane");
          if (insp && typeof openInlineInspectorPane === "function") {
            e.preventDefault();
            openInlineInspectorPane(insp, activeRow);
            return;
          }
        }
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "j" || e.key === "k") {
        const step = (e.key === "ArrowDown" || e.key === "j") ? 1 : -1;
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden) {
          const rows = filteredIncidents();
          if (rows.length) {
            e.preventDefault();
            const idx = Math.max(0, rows.findIndex((r) => r.id === selectedIncId));
            selectedIncId = rows[(idx + step + rows.length) % rows.length].id;
            reflectSelectedItemUrl(selectedIncId);
            renderIncidents();
            document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`)?.scrollIntoView({ block: "nearest" });
          }
          return;
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        if (hilPanel && !hilPanel.hidden) {
          const rows = filteredHil();
          if (rows.length) {
            e.preventDefault();
            const idx = Math.max(0, rows.findIndex((r) => r.id === selectedHilId));
            selectedHilId = rows[(idx + step + rows.length) % rows.length].id;
            reflectSelectedItemUrl(selectedHilId);
            renderHilQueue();
            document.querySelector(`[data-hil-id="${CSS.escape(selectedHilId)}"]`)?.scrollIntoView({ block: "nearest" });
          }
        }
      }
    });
    /* deferred via registerPanelRenderer("incidents" / "hil-queue") (Wave 4 R040) */

    /* ---------------- 5. CODE-SECURITY FACET + DIFF INSPECTOR ---------------- */
    function replaceInspectorBody(inspEl, ...nodes) {
      if (!inspEl) return;
      if (typeof window.fdaiSetInlineInspectorContent === "function") {
        window.fdaiSetInlineInspectorContent(inspEl, nodes);
        return;
      }
      const inlineHead = inspEl.querySelector(":scope > .cs-float-inline-head");
      if (inlineHead) {
        inspEl.replaceChildren(inlineHead, ...nodes.filter(Boolean));
      } else {
        inspEl.replaceChildren(...nodes.filter(Boolean));
      }
    }
    function openInlineInspectorPane(inspEl, triggerEl, opts) {
      if (!inspEl) return;
      if (typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(inspEl, triggerEl || null, opts);
      }
    }
    function normalizeCsPriority(sev) {
      const s = String(sev || "").toLowerCase();
      if (s === "critical") return { prio: "P0", cls: "prio-p0", tone: "sec", label: "치명", bucket: "critical" };
      if (s === "high") return { prio: "P1", cls: "prio-p1", tone: "sre", label: "높음", bucket: "high" };
      if (s === "medium") return { prio: "P2", cls: "prio-p2", tone: "neutral", label: "보통", bucket: "medium" };
      if (s === "low" || s === "info" || s === "clear") return { prio: "P3", cls: "prio-p3", tone: "live", label: s === "clear" ? "안전" : "낮음", bucket: "clear" };
      return { prio: "검토", cls: "prio-tbd", tone: "neutral", label: "미판정", bucket: "undetermined" };
    }
    function csPriorityPill(prio, prioCls) {
      const cls = prioCls || (prio === "P0" ? "prio-p0" : prio === "P1" ? "prio-p1" : prio === "P2" ? "prio-p2" : prio === "P3" ? "prio-p3" : "prio-tbd");
      return domEl("span", { className: `cs-prio-pill ${cls}`, text: prio || "검토" });
    }
    function csCategoryInfo(ruleId, weaknessClass, producers) {
      const r = `${ruleId || ""} ${weaknessClass || ""}`.toLowerCase();
      const p = Array.isArray(producers) ? producers.join(",").toLowerCase() : String(producers || "").toLowerCase();
      if (r.includes("gitleaks") || r.includes("secret") || p.includes("gitleaks")) {
        return { kind: "secret", label: "시크릿 점검", heading: "시크릿 노출 의심" };
      }
      if (r.includes("insecure_configuration") || r.includes("misconfig") || r.includes(".iac.") || p.includes("trivy config") || p.includes("fdai-rust-iac")) {
        return { kind: "config", label: "IaC · 보안 설정", heading: "보안 설정 기준 위반" };
      }
      if (p.includes("fdai-sca") || r.includes("vulnerable_dependency") || window.fdaiCodeSecurityUI.category(ruleId, weaknessClass, producers) === "dependency") {
        return { kind: "dependency", label: "패키지 의존성", heading: "취약한 패키지 의존성" };
      }
      return { kind: "sast", label: "정적 보안 검사", heading: hRes(weaknessClass || ruleId || "코드 보안 이슈") };
    }
    function csAdvisoryLinks(advIds) {
      const list = Array.isArray(advIds) ? advIds : [];
      const links = [];
      list.forEach((raw) => {
        const id = String(raw || "").trim();
        if (!id) return;
        if (/^CVE-\d{4}-\d+$/i.test(id)) {
          links.push({ label: `NVD ${id} ↗`, href: `https://nvd.nist.gov/vuln/detail/${encodeURIComponent(id)}` });
        } else if (/^GHSA-[a-z0-9-]+$/i.test(id)) {
          links.push({ label: `GitHub 권고 ${id} ↗`, href: `https://github.com/advisories/${encodeURIComponent(id)}` });
        } else if (/^GO-\d{4}-\d+$/i.test(id)) {
          links.push({ label: `Go 취약점 DB ${id} ↗`, href: `https://pkg.go.dev/vuln/${encodeURIComponent(id)}` });
        }
      });
      return links;
    }
    function translateDecidingFact(fact) {
      const m = {
        impact: "영향 범위 (impact)",
        attack_vector: "공격 경로 (attack_vector)",
        attack_complexity: "공격 복잡도 (attack_complexity)",
        privileges_required: "필요 권한 (privileges_required)",
        user_interaction: "사용자 상호작용 (user_interaction)",
      };
      return m[String(fact || "").toLowerCase()] || String(fact || "");
    }
    function openChatWithPrompt(questionText, focusContext) {
      if (focusContext && typeof window.fdaiAskChatWithContext === "function") {
        window.fdaiAskChatWithContext(questionText, focusContext);
        return true;
      }
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(questionText);
        return true;
      }
      showToast("채팅 연동이 준비되지 않았습니다. 채팅 패널 연결 상태를 확인해 주세요.");
      return false;
    }

    const CS_ISSUES = [
      { id: "CVE-2026-1842", prio: "P0", prioCls: "prio-p0", rawPriority: "P0", sev: "critical", tone: "sec", sevLabel: "치명", repo: "orders-api", commitSha: "8c41b2a0", filePath: "src/repo/order_query.py", startLine: 142, path: "src/repo/order_query.py:142", lang: "Python", tool: "CodeQL", producers: ["CodeQL"], confidence: "verified", cvssScore: 9.8, knownExploited: true, dueDays: 7, ruleId: "sql_injection", weaknessClass: "sql_injection", advisoryIds: ["CVE-2026-1842"], cweIds: ["CWE-89"], time: "19:15:00", title: "SQL 쿼리 바인딩 누락 (SQL Injection)", humanTitle: "SQL 쿼리 바인딩 누락 (SQL Injection)", reason: "외부 노출(exposed) 결제 조회 경로에서 사용자 입력이 문자열 보간으로 SQL에 직접 전달됩니다.", del: 'cur.execute(f"SELECT * FROM orders WHERE id = {order_id}")', add: 'cur.execute("SELECT * FROM orders WHERE id = %s", (order_id,))', pack: "수정 검증 4 · 잔존 1 · 오탐 0", codeContext: { start_line: 140, highlight_start: 142, highlight_end: 142, redacted: false, lines: [{ number: 140, text: "def load_order(cur, order_id: str):" }, { number: 141, text: "    # 결제 주문 단건 조회" }, { number: 142, text: '    cur.execute(f"SELECT * FROM orders WHERE id = {order_id}")' }, { number: 143, text: "    return cur.fetchone()" }] }, flowSteps: [{ kind: "source", path: "src/api/orders.py", line: 48 }, { kind: "sink", path: "src/repo/order_query.py", line: 142 }] },
      { id: "CWE-798", prio: "P1", prioCls: "prio-p1", rawPriority: "P1", sev: "high", tone: "sre", sevLabel: "높음", repo: "infra-tf", commitSha: "2f91e04d", filePath: "modules/kv/main.tf", startLine: 38, path: "modules/kv/main.tf:38", lang: "Terraform", tool: "Semgrep", producers: ["Semgrep"], confidence: "reported", cvssScore: 7.5, knownExploited: false, dueDays: 14, ruleId: "hardcoded_secret", weaknessClass: "hardcoded_secret", advisoryIds: [], cweIds: ["CWE-798"], time: "18:40:00", title: "하드코딩 자격 증명 패턴 의심", humanTitle: "하드코딩 자격 증명 패턴 의심", reason: "Terraform 변수 기본값에 토큰 유사 문자열이 포함되어 비밀 유출 위험으로 분류되었습니다.", del: 'variable "fallback_token" { default = "<sensitive value redacted>" }', add: 'variable "fallback_token" { type = string, sensitive = true }', pack: "수정 검증 2 · 잔존 1 · 검토 중 1", codeContext: { start_line: 37, highlight_start: 38, highlight_end: 38, redacted: true, lines: [{ number: 37, text: 'variable "fallback_token" {' }, { number: 38, text: '  default = "<sensitive value redacted>"' }, { number: 39, text: "}" }] } },
      { id: "CVE-2026-1104", prio: "P1", prioCls: "prio-p1", rawPriority: "P1", sev: "high", tone: "sre", sevLabel: "높음", repo: "payments-gateway", commitSha: "9d103bc2", filePath: "package-lock.json", startLine: 812, path: "package-lock.json:812", lang: "Node.js", tool: "Trivy", producers: ["Trivy", "osv-scanner"], confidence: "corroborated", cvssScore: 8.1, knownExploited: false, dueDays: 14, packageName: "jose@4.1.0", ruleId: "vulnerable_dependency", weaknessClass: "vulnerable_dependency", advisoryIds: ["CVE-2026-1104"], cweIds: ["CWE-347"], time: "18:22:00", title: "JWT 서명 검증 라이브러리 구버전", humanTitle: "JWT 서명 검증 라이브러리 구버전", reason: "알고리즘 혼동 취약점이 보고된 종속성 버전(jose@4.1.0)이 감지되었습니다.", del: '"jose": "4.1.0"', add: '"jose": "5.9.6"', pack: "패치 PR 초안 준비됨" },
      { id: "CWE-209", prio: "P2", prioCls: "prio-p2", rawPriority: "P2", sev: "medium", tone: "neutral", sevLabel: "보통", repo: "orders-api", commitSha: "8c41b2a0", filePath: "src/api/errors.py", startLine: 64, path: "src/api/errors.py:64", lang: "Python", tool: "CodeQL", producers: ["CodeQL"], confidence: "reported", cvssScore: 5.3, knownExploited: false, dueDays: 30, ruleId: "info_exposure", weaknessClass: "info_exposure", advisoryIds: [], cweIds: ["CWE-209"], time: "18:10:00", title: "오류 응답 내 내부 스택 정보 노출", humanTitle: "오류 응답 내 내부 스택 정보 노출", reason: "예외 메시지가 HTTP 500 응답 본문에 그대로 직렬화될 수 있습니다.", del: 'return JSONResponse({"error": str(exc)}, status_code=500)', add: 'return JSONResponse({"error": "internal_error", "trace_id": tid}, status_code=500)', pack: "내부 전용 엔드포인트" },
      { id: "SCAN-CLEAR-09", prio: "P3", prioCls: "prio-p3", rawPriority: "P3", sev: "clear", tone: "live", sevLabel: "안전", repo: "billing-worker", commitSha: "a94f12c0", filePath: "uv.lock", startLine: null, path: "uv.lock (전체 스캔)", lang: "Python", tool: "CodeQL", producers: ["CodeQL"], confidence: "verified", cvssScore: null, knownExploited: false, dueDays: null, ruleId: "scan_clear", weaknessClass: "scan_clear", advisoryIds: [], cweIds: [], time: "18:05:00", title: "전체 의존성·정적 스캔 통과", humanTitle: "전체 의존성·정적 스캔 통과", reason: "최근 커밋(a94f12c) 기준 치명·높음 취약점 0건, 비밀 유출 0건 확인.", del: "# 변경 필요 없음", add: "# 모든 보안 기준선 충족 (gitleaks 0건)", pack: "검증 완료" },
    ];
    let csSev = "all", csLang = "all", csQuery = "", selectedCsId = CS_ISSUES[0].id;
    let csVisibleRows = [];
    function syncCodeSecCounts() {
      const counts = {
        all: CS_ISSUES.length,
        critical: CS_ISSUES.filter((x) => x.sev === "critical").length,
        high: CS_ISSUES.filter((x) => x.sev === "high").length,
        medium: CS_ISSUES.filter((x) => x.sev === "medium").length,
        undetermined: CS_ISSUES.filter((x) => x.sev === "undetermined").length,
        clear: CS_ISSUES.filter((x) => x.sev === "clear").length,
      };
      document.querySelectorAll("[data-cs-sev]").forEach((b) => {
        const k = b.getAttribute("data-cs-sev") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(counts, k)) {
          badge.textContent = String(counts[k]);
        }
      });
      if (!isLiveDataMode() || hydratedPanels.has("code-security") || hydratedPanels.has("vulnerability-risk")) {
        const critHigh = counts.critical + counts.high;
        setHubBadge("hubBadgeCodeSecurity", String(critHigh), `치명·높음 ${critHigh}건`);
      }
    }
    function normalizeCodeSecDisplayPath(rawPath) {
      let s = String(rawPath || "").trim();
      if (!s) return "";
      s = s.replace(/\\/g, "/");
      s = s.replace(/^(?:\.\/|\/)?(?:\.fdai\/)?code-security-work\/sources\/[0-9a-f]{7,64}\//i, "");
      s = s.replace(/^(?:\.\/|\/)?sources\/[0-9a-f]{16,64}\//i, "");
      s = s.replace(/^\.\//, "");
      return s;
    }
    function normalizeCodeSecTextPaths(rawText) {
      return String(rawText || "")
        .replace(/(?:\.fdai\/)?code-security-work\/sources\/[0-9a-f]{7,64}\//gi, "")
        .replace(/\bsources\/[0-9a-f]{16,64}\//gi, "");
    }
    function sanitizeCodeSecTitle(rawTitle) {
      let s = String(rawTitle || "");
      s = s.replace(/·\s*(?:\\r\\n|\\r|\\n|r\\n-?|[\r\n\t])+\s*\*\*\*\[REDACTED/gi, "· ***[REDACTED");
      s = s.replace(/(?:\\r\\n|\\r|\\n|r\\n-?|[\r\n\t])+/g, " ");
      s = s.replace(/\s{2,}/g, " ").trim();
      return normalizeCodeSecTextPaths(s);
    }

    const csSourceCache = new Map();
    const csSourceSelection = new Map();
    function buildCodeSecuritySourceCard(cur, reviewOpts = {}) {
      const card = domEl("section", { className: "cs-workbench-wrap", attrs: { "aria-label": csEntT("문제 코드", "Finding source") } });
      let requestSequence = 0;
      let displayedContext = cur.codeContext || { lines: [] };
      const fetchSourceContext = async (step = null, line = null, radius = 12) => {
        const key = JSON.stringify([cur.id, cur.commitSha, step, line, radius]);
        if (csSourceCache.has(key)) return csSourceCache.get(key);
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 10000);
        try {
          const query = new URLSearchParams({ radius: String(radius) });
          if (step != null) query.set("step", String(step));
          if (line != null) query.set("line", String(line));
          const response = await fetch(`/api/v4/operations/code-security/issues/${encodeURIComponent(cur.id)}/source-context?${query}`, {
            headers: { Accept: "application/json" }, signal: controller.signal,
          });
          const payload = await response.json();
          if (!response.ok) throw new Error(payload.reason || `HTTP ${response.status}`);
          const ctx = payload.data;
          if (!ctx || !Array.isArray(ctx.lines) || ctx.commit_sha !== cur.commitSha) throw new Error("source_context_identity_mismatch");
          if (csSourceCache.size >= 48) csSourceCache.delete(csSourceCache.keys().next().value);
          csSourceCache.set(key, ctx);
          return ctx;
        } finally {
          clearTimeout(timer);
        }
      };
      const show = (ctx) => {
        if (window.fdaiCodeSecurityUI.category(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool) === "secret") {
          ctx = { ...ctx, lines: [], redacted: true };
        }
        displayedContext = ctx;
        const headerActions = [];
        if (isLiveDataMode() && !["git-blob", "retained-scan-snapshot"].includes(ctx.context_source)) {
          headerActions.push(domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: csEntT("스캔 커밋의 원문 보기", "View source at scan commit"),
            on: { click: () => load(null, null, true) },
          }));
        }
        let inlineComment = null;
        if (typeof window.fdaiCodeSecurityUI.reviewCommentCard === "function") {
          const extraNodes = typeof reviewOpts.getExtraNodes === "function"
            ? reviewOpts.getExtraNodes((stepIdx, lineOverride) => fetchSourceContext(stepIdx, lineOverride, 6))
            : (reviewOpts.extraNodes || []);
          inlineComment = window.fdaiCodeSecurityUI.reviewCommentCard(cur, ctx, {
            ...reviewOpts,
            extraNodes,
          });
        }
        card.replaceChildren(
          window.fdaiCodeSecurityUI.sourceViewer(ctx, {
            label: ctx.file_path || normalizeCodeSecDisplayPath(cur.filePath || cur.path),
            language: cur.lang,
            headerActions,
            inlineComment,
            navigate: isLiveDataMode() ? (line) => load(null, line, true) : null,
          })
        );
      };
      const load = async (step = null, line = null, focusSource = false) => {
        if (!isLiveDataMode()) return;
        const accept = (context) => {
          if (csSourceSelection.size >= 32 && !csSourceSelection.has(cur.id)) {
            csSourceSelection.delete(csSourceSelection.keys().next().value);
          }
          csSourceSelection.set(cur.id, { revision: cur.commitSha, step: null, line });
          show(context);
          if (focusSource) {
            const codeRegion = card.querySelector(".cs-workbench-code");
            const shell = card.querySelector(".cs-wb-file-shell");
            const pane = card.closest?.('[data-float-inspector="panel"], .wb-col-inspector');
            if (pane && shell && typeof pane.scrollTo === "function") {
              const stickyH = pane.querySelector(":scope > .cs-float-inline-head")?.getBoundingClientRect().height || 0;
              const targetTop = shell.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop - stickyH - 12;
              pane.scrollTo({ top: Math.max(0, targetTop), behavior: "auto" });
            } else {
              shell?.scrollIntoView?.({ block: "start" });
            }
            codeRegion?.focus?.({ preventScroll: true });
          }
        };
        const sequence = ++requestSequence;
        const key = JSON.stringify([cur.id, cur.commitSha, step, line, 12]);
        if (csSourceCache.has(key)) {
          accept(csSourceCache.get(key));
          return;
        }
        card.querySelector("[data-source-feedback]")?.remove();
        const loading = domEl("div", {
          className: "cs-source-loading", attrs: { role: "status", "aria-busy": "true", "data-source-feedback": "" },
          text: csEntT("스캔 커밋의 코드 컨텍스트를 불러오는 중입니다.", "Loading source context at the scan commit."),
        });
        if (displayedContext.lines?.length) card.append(loading);
        else card.replaceChildren(loading);
        try {
          const ctx = await fetchSourceContext(step, line, 12);
          if (sequence !== requestSequence || !card.isConnected) return;
          accept(ctx);
        } catch (error) {
          if (sequence !== requestSequence || !card.isConnected) return;
          show(displayedContext);
          const feedback = domEl("div", { className: "insp-card", attrs: { role: "alert", "data-source-feedback": "" } },
            domEl("strong", { text: csEntT("스캔 커밋의 소스를 확인하지 못했습니다.", "Source at the scan commit is unavailable.") }),
            domEl("p", { className: "insp-summary", text: csEntT("현재 코드 표시는 유지했습니다. 저장소 등록 경로와 스캔 시 보존된 원문을 확인하세요. 현재 작업 파일로 대체하지 않습니다.", "The existing source display is retained. Check the repository binding and retained scan source. Current worktree files are not substituted.") }),
            domEl("code", { text: String(error.message || "source_unavailable") }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: csEntT("다시 조회", "Retry"),
              on: { click: () => load(step, line, true) } }),
          );
          card.append(feedback);
          if (focusSource) feedback.querySelector("button")?.focus();
        }
      };
      show(cur.codeContext || { lines: [] });
      return { card, load };
    }

    function renderCodeSecurityInspector(cur) {
      const insp = document.getElementById("csInspectorPane");
      if (!insp) return;
      if (!cur) {
        replaceInspectorBody(
          insp,
          mkEmptyBox(
            "선택된 코드 보안 항목 없음",
            !CS_ISSUES.length && isLiveDataMode()
              ? "수집된 스캔 이력이 없거나 수집 대기 중입니다 (미측정)."
              : "심각도·언어 필터 또는 검색어를 초기화해 다른 항목을 확인하세요."
          )
        );
        return;
      }
      const cat = csCategoryInfo(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool);
      const producers = Array.isArray(cur.producers) && cur.producers.length ? cur.producers : [cur.tool || "스캐너 미기재"];
      const isCorroborated = String(cur.confidence || "").toLowerCase() === "corroborated" || producers.length > 1;
      const rawLocLabel = cur.filePath
        ? (cur.startLine ? `${cur.filePath}:${cur.startLine}` : cur.filePath)
        : (cur.path || "위치 정보 미수집");
      const cleanFilePath = normalizeCodeSecDisplayPath(cur.filePath);
      const cleanLocLabel = cleanFilePath
        ? (cur.startLine ? `${cleanFilePath}:${cur.startLine}` : cleanFilePath)
        : normalizeCodeSecDisplayPath(cur.path || "위치 정보 미수집");
      const locLabel = cleanLocLabel;
      const rawOriginalTitle = sanitizeCodeSecTitle(cur.humanTitle || cur.title || cur.id);
      const cleanTitle = typeof window.fdaiCodeSecurityUI?.localizeFindingTitle === "function"
        ? sanitizeCodeSecTitle(window.fdaiCodeSecurityUI.localizeFindingTitle({ ...cur, rawTitle: rawOriginalTitle }))
        : rawOriginalTitle;
      const shortCommit = cur.commitSha ? String(cur.commitSha).slice(0, 8) : "";

      const cleanHeading = typeof window.fdaiCodeSecurityUI?.localizeWeakness === "function"
        ? window.fdaiCodeSecurityUI.localizeWeakness(cur.weaknessClass, cur.ruleId)
        : (String(cat.heading || "").trim() || "보안 취약점");
      const producerDisplay = producers
        .map((p) => (String(p).toLowerCase() === "trivy" ? "Trivy" : p))
        .join(", ");

      // Concise, non-redundant summary line inside Hero Card (removes duplicate gray summary box)
      const heroSummaryText = (() => {
        if (cat.kind === "secret") {
          return `${producerDisplay}가 민감 자격 증명 패턴을 탐지했습니다. 원문은 자동 마스킹되었으며 키 폐기·회전 및 안전 저장소 이관 검토가 필요합니다.`;
        }
        if (cat.kind === "config") {
          return `${producerDisplay}가 보안 기준선 위반 구성을 탐지했습니다. 추가 접근 경로가 미확정인 항목은 보수적으로 '${cur.sevLabel}' 등급을 유지합니다.`;
        }
        const pkgPart = cur.packageName ? `'${cur.packageName}' 패키지에서 ` : "";
        const cvssPart = typeof cur.cvssScore === "number" ? ` (CVSS ${cur.cvssScore.toFixed(1)})` : "";
        const kevPart = cur.knownExploited ? "악용 확인(KEV)" : "KEV 미확인";
        const duePart = cur.dueDays != null ? `권장 기한 D-${cur.dueDays}` : "조치 기한 미지정";
        return `${producerDisplay}가 ${pkgPart}${cleanHeading} 취약점${cvssPart}을 탐지했습니다 · ${duePart} · ${kevPart}.`;
      })();

      // 1. Hero Header Card (clean relative path + single-row copy button + concise inline summary)
      const heroBadges = [
        mkBadge(cur.tone, `${cur.sevLabel} · ${cur.prio}`, true),
        domEl("span", { className: "cs-mini-tag", text: cat.label }),
      ];
      if (typeof cur.cvssScore === "number") {
        heroBadges.push(domEl("span", { className: "cs-cvss-chip", text: `CVSS ${cur.cvssScore.toFixed(1)}` }));
      }
      if (cur.knownExploited) {
        heroBadges.push(domEl("span", { className: "cs-mini-tag is-kev", text: "악용 확인 (KEV)" }));
      }
      if (isCorroborated) {
        heroBadges.push(domEl("span", { className: "cs-mini-tag is-corroborated", text: "다중 스캐너 교차 검증" }));
      }
      const copyPathBtn = cleanFilePath
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-hero-copy-btn",
            attrs: { "data-action-surface": "copy" },
            text: "경로 복사",
            on: {
              click: (ev) => {
                const b = ev.currentTarget;
                navigator.clipboard?.writeText(cleanLocLabel).then(
                  () => { flashBtnFeedback(b, "복사됨 ✓", 1800); showToast(`파일 경로를 복사했습니다: ${cleanLocLabel}`); },
                  () => showToast(cleanLocLabel)
                );
              },
            },
          })
        : null;

      const heroCard = domEl(
        "div",
        { className: "insp-card cs-hero-card" },
        domEl(
          "div",
          { className: "ops-tile-head" },
          domEl("div", { className: "cs-hero-badges" }, ...heroBadges),
          mkCopyLinkBtn("code-security", cur.id)
        ),
        domEl("strong", { className: "cs-hero-title", text: cleanTitle }),
        domEl(
          "div",
          { className: "cs-hero-meta" },
          domEl("span", {
            className: "ops-mono cs-hero-path insp-kv-wrap",
            attrs: {
              title: rawLocLabel,
              "data-ut-tip": `${cur.repo}${cur.commitSha ? ` @ ${cur.commitSha}` : ""} · ${rawLocLabel}`,
            },
            text: `${cur.repo}${shortCommit ? ` @ ${shortCommit}` : ""} · ${cleanLocLabel}`,
          }),
          copyPathBtn
        ),
        domEl("p", { className: "cs-hero-summary", text: heroSummaryText })
      );

      // 2. 2x2 Scorecard + Optional SLA bar
      const sevScoreVal = typeof cur.cvssScore === "number"
        ? `${cur.sevLabel} (${cur.prio}) · CVSS ${cur.cvssScore.toFixed(1)}`
        : (cur.severityFloor && cur.severityCeiling
          ? `${cur.sevLabel} (${cur.prio}) · 범위 ${cur.severityFloor}~${cur.severityCeiling}`
          : `${cur.sevLabel} (${cur.prio})`);
      const pkgBase = cur.packageName
        ? `${cur.packageName}${cur.installedVersion ? `@${cur.installedVersion}` : ""}${cur.fixedVersion ? ` → 패치 ${cur.fixedVersion}` : ""}`
        : "";
      const pkgVal = pkgBase
        ? (cur.packageInferred ? `${pkgBase} (코드 컨텍스트 추출)` : pkgBase)
        : (cat.kind === "dependency" ? "세부 패키지명 미수집" : cleanLocLabel);
      const scannerVal = `${producers.join(", ")} · ${isCorroborated ? "교차 검증됨" : (String(cur.confidence || "").toLowerCase() === "reported" ? "단일 보고" : hMode(cur.confidence || "단일 보고"))}`;
      const slaVal = cur.dueDays != null
        ? `D-${cur.dueDays} · KEV ${cur.knownExploited ? "확인됨" : "미확인"}`
        : `기한 미지정 · KEV ${cur.knownExploited ? "확인됨" : "미확인"}`;
      const codeReachLabel = cur.codeReachability === "reachable"
        ? "코드 직접 도달 (Reachable)"
        : cur.codeReachability === "direct_unused"
        ? "직접 의존성 · 미호출 (Direct Unused)"
        : cur.codeReachability === "transitive_only"
        ? "전이 의존성 전용 (Transitive Only)"
        : "";

      const kvRows = [
        ["심각도 · 우선순위", sevScoreVal],
        [cat.kind === "dependency" ? "감지 패키지 · 패치 버전" : "대상 위치", pkgVal],
        ["스캐너 · 신뢰도", scannerVal],
        ["조치 기한 · 악용 여부", slaVal],
      ];
      if (codeReachLabel) {
        kvRows.push(["코드 도달성 (Reachable SCA)", codeReachLabel]);
      }
      const scoreChildren = [mkKvGrid(kvRows)];
      if (cur.dueDays != null) {
        const pct = cur.sev === "critical" ? 90 : cur.sev === "high" ? 68 : cur.sev === "medium" ? 42 : 25;
        scoreChildren.push(
          domEl(
            "div",
            { className: "cs-sla-wrap" },
            domEl(
              "div",
              { className: "cs-sla-head" },
              domEl("span", { text: `권장 조치 SLA 창 (${cur.dueDays}일)` }),
              domEl("span", { className: "ops-muted", text: `최근 관측 ${cur.time}` })
            ),
            domEl(
              "div",
              { className: "cs-sla-track" },
              domEl("div", { className: `cs-sla-fill tone-${cur.tone || "neutral"}`, style: `width:${pct}%` })
            )
          )
        );
      }

      const cveFromRule = /^(?:CVE|GHSA)-/i.test(String(cur.ruleId || "").trim()) ? String(cur.ruleId).trim() : "";
      const advPrimary = (Array.isArray(cur.advisoryIds) && cur.advisoryIds[0]) || cveFromRule || cur.id;
      const aiPrompt = `${cur.repo} 저장소의 ${cleanLocLabel}에서 탐지된 ${cleanTitle} (${cur.sevLabel} · ${cur.prio}, ${advPrimary})의 실제 영향 범위와 안전한 패치 방법을 알려줘.`;
      const focusDisplayTitle = advPrimary && !cleanTitle.includes(advPrimary)
        ? `${advPrimary} · ${cleanTitle}`
        : cleanTitle;
      const openAiReview = () => openChatWithPrompt(aiPrompt, {
        source_domain: "operations",
        source_panel: "code-security",
        entity_kind: "code_finding",
        entity_id: String(cur.id || advPrimary || ""),
        display_title: focusDisplayTitle,
        raw_reason: String(advPrimary || cur.ruleId || cur.weaknessClass || ""),
      });

      const decidingFacts = Array.isArray(cur.decidingFacts) ? cur.decidingFacts.filter(Boolean) : [];
      const flowSteps = Array.isArray(cur.flowSteps) ? cur.flowSteps : [];
      const advLinks = csAdvisoryLinks(cur.advisoryIds);

      const sourceWorkbench = buildCodeSecuritySourceCard(cur, {
        advisoryLinks: advLinks,
        renderCommandBlock: (cmd, lang, title) => createOpsCodeBlock(cmd, lang, title),
        onCopyDiff: (diffText, btn) => {
          navigator.clipboard?.writeText(diffText).then(
            () => { flashBtnFeedback(btn, csEntT("Diff 복사됨 ✓", "Copied ✓"), 1800); showToast(csEntT("권장 수정안 Diff를 복사했습니다.", "Copied suggested diff.")); },
            () => showToast(diffText)
          );
        },
        onCopyCommand: (cmdText, btn) => {
          navigator.clipboard?.writeText(cmdText).then(
            () => { flashBtnFeedback(btn, csEntT("복사됨 ✓", "Copied ✓"), 1800); showToast(csEntT("로컬 확인 명령을 복사했습니다.", "Copied local command.")); },
            () => showToast(cmdText)
          );
        },
        onAskAi: openAiReview,
        getExtraNodes: (loadStepSourceFn) => {
          const extras = [];
          if (decidingFacts.length) {
            extras.push(
              domEl(
                "div",
                { style: "display:grid;gap:6px" },
                domEl("div", { className: "insp-title", style: "margin:0", text: "심각도 확정을 위해 필요한 추가 판단 항목 (미판정 사유)" }),
                domEl("div", { className: "cs-chip-row" }, ...decidingFacts.map((f) => domEl("span", { className: "cs-mini-tag", text: translateDecidingFact(f) })))
              )
            );
          }
          if (flowSteps.length && typeof window.fdaiCodeSecurityUI?.flowTimeline === "function") {
            const timeline = window.fdaiCodeSecurityUI.flowTimeline(flowSteps, {
              findingKind: cat.kind,
              primaryFile: cleanFilePath,
              primaryLine: cur.startLine,
              interactive: isLiveDataMode(),
              language: cur.lang,
              normalizePath: normalizeCodeSecDisplayPath,
              loadStepSource: loadStepSourceFn,
            });
            if (timeline) extras.push(timeline);
          }
          if (advLinks.length && !(cat.kind === "dependency" && !cur.fixedVersion)) {
            extras.push(
              domEl(
                "div",
                { className: "cs-chip-row" },
                ...advLinks.map((lk) =>
                  domEl("a", {
                    className: "cs-advisory-link",
                    href: lk.href,
                    attrs: { target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
                    text: lk.label,
                  })
                )
              )
            );
          }
          return extras;
        },
      });
      const codeCard = sourceWorkbench.card;

      // 5. Action Bridge Card
      const actionCard = domEl(
        "div",
        { className: "insp-card" },
        domEl("div", { className: "insp-title", text: "연계 화면 · 분석 질의 (조회 전용 경계)" }),
        domEl("a", { className: "insp-action-item", href: buildPanelItemUrl("vulnerability-risk", advPrimary), attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "취약점 · 노출 위험에서 영향 경로 보기" })),
        domEl("a", { className: "insp-action-item", href: buildPanelItemUrl("hil-queue", cur.repo), attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: "승인 요청 대기열에서 관련 변경 확인" })),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "근거 JSON 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                id: cur.id,
                title: cleanTitle,
                severity: cur.sev,
                priority: cur.prio,
                rule_id: cur.ruleId || cur.weaknessClass || null,
                advisory_ids: cur.advisoryIds || [],
                cwe_ids: cur.cweIds || [],
                file_path: cleanLocLabel,
                commit_sha: cur.commitSha || null,
                repo: cur.repo || null,
                time: cur.time || null,
              }, "코드 보안 근거 JSON", ev.currentTarget),
            },
          }),
          cur.sev
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: `심각도(${cur.sev}) 필터`,
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: () => {
                    const sevBtn = document.querySelector(`[data-cs-sev="${CSS.escape(cur.sev)}"]`);
                    if (sevBtn instanceof HTMLElement) sevBtn.click();
                  },
                },
              })
            : null,
          cur.ruleId
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: "동일 규칙 필터",
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: () => {
                    const inp = document.getElementById("csSearchInput");
                    if (inp) {
                      inp.value = String(cur.ruleId);
                      inp.dispatchEvent(new Event("input", { bubbles: true }));
                    }
                  },
                },
              })
            : null,
          (cur.sev === "critical" || cur.sev === "high")
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: "체크리스트 추가",
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: (ev) => opsAddChecklist(
                    `[코드보안 ${cur.prio}] ${cleanTitle} (${cleanLocLabel})`,
                    { panel: "code-security", entityId: cur.id, severity: cur.sev },
                    ev.currentTarget
                  ),
                },
              })
            : null,
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "chat" },
            text: "AI에게 이 취약점 패치·영향 질문",
            on: { click: openAiReview },
          })
        )
      );

      // 6. Collapsible Technical Details (only 1-2 essential operational IDs)
      const primaryRefId = (Array.isArray(cur.advisoryIds) && cur.advisoryIds.length)
        ? cur.advisoryIds.join(", ")
        : (cur.ruleId || cur.weaknessClass || cur.id);
      const techRows = [
        primaryRefId ? ["CVE / 규칙 ID", primaryRefId] : null,
        cur.commitSha
          ? ["스캔 커밋 SHA", cur.commitSha]
          : (rawLocLabel && rawLocLabel !== cleanLocLabel ? ["원본 파일 경로", rawLocLabel] : null),
      ].filter(Boolean).slice(0, 2);

      const entCards = typeof window.fdaiBuildCsEnterpriseInspectorCards === "function"
        ? window.fdaiBuildCsEnterpriseInspectorCards(cur)
        : [];
      const linkParams = new URLSearchParams(location.search);
      const conflictingLink = linkParams.get("item") === cur.id
        && ((linkParams.has("sev") && linkParams.get("sev") !== cur.sev)
          || (linkParams.has("lang") && linkParams.get("lang") !== cur.lang));
      const selectionNotice = conflictingLink ? domEl("p", {
        className: "insp-summary", attrs: { role: "status" },
        text: csEntT("요청한 항목을 정확히 표시하기 위해 링크의 언어·심각도 필터보다 항목 선택을 우선했습니다.", "The exact linked finding takes precedence over conflicting language and severity filters."),
      }) : null;
      replaceInspectorBody(
        insp,
        heroCard,
        selectionNotice,
        codeCard,
        ...entCards,
        ...scoreChildren,
        actionCard,
        mkTechDetails(techRows)
      );
      const sourceSelection = csSourceSelection.get(cur.id);
      if (isLiveDataMode() && (!cur.codeContext?.lines?.length || sourceSelection?.revision === cur.commitSha)) {
        queueMicrotask(() => {
          if (codeCard.isConnected) sourceWorkbench.load(
            sourceSelection?.revision === cur.commitSha ? sourceSelection.step : null,
            sourceSelection?.revision === cur.commitSha ? sourceSelection.line : null,
          );
        });
      }
    }
    function selectCodeSecurityRow(itemId, triggerEl, openDrawer) {
      const key = String(itemId || "");
      const hit = csVisibleRows.find((r) => String(r.id) === key) || CS_ISSUES.find((r) => String(r.id) === key);
      if (!hit) return;
      selectedCsId = hit.id;
      const tbody = document.getElementById("csTableBody");
      const insp = document.getElementById("csInspectorPane");
      if (tbody) {
        tbody.querySelectorAll("tr[data-cs-id]").forEach((row) => {
          const on = row.getAttribute("data-cs-id") === String(hit.id);
          row.classList.toggle("row-active", on);
          row.setAttribute("aria-selected", String(on));
        });
      }
      renderCodeSecurityInspector(hit);
      clearDeepLinkNotFound("code-security");
      reflectSelectedItemUrl(hit.id);
      if (openDrawer && insp) {
        openInlineInspectorPane(
          insp,
          triggerEl || tbody?.querySelector(`tr[data-cs-id="${CSS.escape(String(hit.id))}"]`),
          { userGesture: true }
        );
      }
    }
    let csPage = 1;
    const CS_PAGE_SIZE = 25;
    function renderCodeSecurity() {
      syncCodeSecCounts();
      const tbody = document.getElementById("csTableBody");
      const insp = document.getElementById("csInspectorPane");
      const sum = document.getElementById("csResultSummary");
      const pagerHost = document.getElementById("csTablePager");
      if (!tbody || !insp) return;
      const q = csQuery.trim().toLowerCase();
      const csResetBtn = document.getElementById("csResetFiltersBtn");
      if (csResetBtn) csResetBtn.hidden = csSev === "all" && csLang === "all" && !q;
      const rows = CS_ISSUES.filter((it) => {
        const sOk = csSev === "all" || it.sev === csSev;
        const lOk = csLang === "all" || it.lang === csLang;
        const qOk = !q || `${it.id} ${it.humanTitle || ""} ${it.title} ${it.repo} ${it.filePath || ""} ${it.path} ${it.packageName || ""} ${it.tool} ${(it.advisoryIds || []).join(" ")}`.toLowerCase().includes(q);
        return sOk && lOk && qOk && matchesOpsQuery("code-security", it);
      });
      csVisibleRows = rows;
      if (!rows.length) {
        if (sum) sum.textContent = `표시 0 / 전체 ${CS_ISSUES.length}건 · 조건을 조정하거나 검색어를 초기화하세요.`;
        if (pagerHost) pagerHost.replaceChildren();
        const emptyText = !CS_ISSUES.length && isLiveDataMode()
          ? "수집된 코드 보안 스캔 결과가 없습니다 (미측정 또는 0건)."
          : "조건에 일치하는 취약점이 없습니다.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: emptyText }))
        );
        renderCodeSecurityInspector(null);
        return;
      }
      const totalPages = Math.max(1, Math.ceil(rows.length / CS_PAGE_SIZE));
      if (csPage > totalPages) csPage = totalPages;
      if (csPage < 1) csPage = 1;
      const pageStart = (csPage - 1) * CS_PAGE_SIZE;
      const pageRows = rows.slice(pageStart, pageStart + CS_PAGE_SIZE);
      if (!rows.some((r) => r.id === selectedCsId)) selectedCsId = pageRows[0].id;
      if (sum) {
        sum.textContent = rows.length > CS_PAGE_SIZE
          ? `표시 ${opsFormatNumber(pageStart + 1)}–${opsFormatNumber(pageStart + pageRows.length)} / 필터 ${opsFormatNumber(rows.length)}건 (전체 ${opsFormatNumber(CS_ISSUES.length)}건) · 행을 클릭하면 우측 상세 드로어가 열립니다.`
          : `표시 ${opsFormatNumber(rows.length)} / 전체 ${opsFormatNumber(CS_ISSUES.length)}건 · 행을 클릭하면 우측 상세 드로어에서 실측 코드 컨텍스트와 권장 조치를 확인할 수 있습니다.`;
      }
      const frag = document.createDocumentFragment();
      pageRows.forEach((it) => {
        const isActive = it.id === selectedCsId;
        const rawRowTitle = sanitizeCodeSecTitle(it.humanTitle || it.title);
        const titleText = typeof window.fdaiCodeSecurityUI?.localizeFindingTitle === "function"
          ? sanitizeCodeSecTitle(window.fdaiCodeSecurityUI.localizeFindingTitle({ ...it, rawTitle: rawRowTitle }))
          : rawRowTitle;
        const pkgDup = it.packageName && titleText.includes(it.packageName);
        const rowCleanPath = normalizeCodeSecDisplayPath(it.filePath);
        const locSub = rowCleanPath
          ? `${it.repo} · ${rowCleanPath}${it.startLine ? `:${it.startLine}` : ""}${it.packageName && !pkgDup ? ` · ${it.packageName}` : ""}`
          : `${it.repo}/${normalizeCodeSecDisplayPath(it.path)}`;
        const titleChips = [];
        if (it.knownExploited) titleChips.push(domEl("span", { className: "cs-mini-tag is-kev", text: "KEV" }));
        if (String(it.confidence || "").toLowerCase() === "corroborated") titleChips.push(domEl("span", { className: "cs-mini-tag is-corroborated", text: "교차검증" }));
        const expLbl = it.reachability?.exposure_label || "";
        if (expLbl === "deployed_internet_exposed") titleChips.push(domEl("span", { className: "cs-mini-tag is-kev", text: "외부노출" }));
        else if (expLbl === "deployed_internet_waf_mitigated") titleChips.push(domEl("span", { className: "cs-mini-tag", text: "WAF보호" }));
        else if (expLbl === "deployed_internal_only") titleChips.push(domEl("span", { className: "cs-mini-tag", text: "내부배포" }));
        if (it.triageState && it.triageState !== "open") {
          titleChips.push(domEl("span", { className: "cs-mini-tag", text: it.triageState }));
        }
        const sevCellNodes = [mkStatusInline(it.tone, it.sevLabel, true)];
        if (typeof it.cvssScore === "number") {
          sevCellNodes.push(domEl("span", { className: "cs-cvss-chip", text: it.cvssScore.toFixed(1) }));
        }
        const tr = domEl(
          "tr",
          {
            className: isActive ? "row-active" : "",
            style: "cursor:pointer",
            attrs: { "data-cs-id": it.id, tabindex: "0", "aria-selected": String(isActive) },
          },
          domEl("td", null, csPriorityPill(it.prio, it.prioCls)),
          domEl(
            "td",
            null,
            domEl("div", { className: "cs-row-title-line" }, domEl("span", { className: "cell-strong", attrs: { title: titleText } }, opsHighlightNode(titleText, csQuery)), ...titleChips),
            domEl("div", { className: "ops-muted ops-mono", attrs: { title: locSub } }, opsHighlightNode(locSub, csQuery))
          ),
          domEl("td", { text: `${it.lang} · ${it.tool}` }),
          domEl("td", null, domEl("div", { className: "cs-sev-cell" }, ...sevCellNodes)),
          domEl("td", { className: "ops-mono", text: opsFormatTime(it.time) })
        );
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
      if (!tbody.dataset.delegatedBound) {
        tbody.dataset.delegatedBound = "1";
        tbody.addEventListener("click", (ev) => {
          const tr = ev.target instanceof Element ? ev.target.closest("tr[data-cs-id]") : null;
          if (!tr) return;
          ev.stopPropagation();
          selectCodeSecurityRow(tr.getAttribute("data-cs-id"), tr, true);
        });
        tbody.addEventListener("keydown", (ev) => {
          const tr = ev.target instanceof Element ? ev.target.closest("tr[data-cs-id]") : null;
          if (!tr) return;
          const cid = tr.getAttribute("data-cs-id");
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            ev.stopPropagation();
            selectCodeSecurityRow(cid, tr, true);
          } else if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
            ev.preventDefault();
            ev.stopPropagation();
            const trs = Array.from(tbody.querySelectorAll("tr[data-cs-id]"));
            const idx = trs.indexOf(tr);
            if (idx >= 0 && trs.length) {
              const nextTr = trs[(idx + (ev.key === "ArrowDown" ? 1 : -1) + trs.length) % trs.length];
              selectCodeSecurityRow(nextTr.getAttribute("data-cs-id"), nextTr, true);
              nextTr.focus();
            }
          }
        });
      }
      if (pagerHost) {
        if (rows.length > CS_PAGE_SIZE) {
          pagerHost.replaceChildren(
            buildTablePager(rows.length, CS_PAGE_SIZE, csPage, (nextPage) => {
              csPage = nextPage;
              renderCodeSecurity();
            })
          );
        } else {
          pagerHost.replaceChildren();
        }
      }
      const cur = rows.find((r) => r.id === selectedCsId) || pageRows[0];
      renderCodeSecurityInspector(cur);
    }
    document.querySelectorAll("[data-cs-sev]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      csSev = b.getAttribute("data-cs-sev") || "all";
      csPage = 1;
      document.querySelectorAll("[data-cs-sev]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ sev: csSev === "all" ? null : csSev });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ sev: csSev === "all" ? null : csSev });
      }
      renderCodeSecurity();
      const cnt = document.querySelectorAll("#csTableBody tr[data-cs-id]").length;
      window.fdaiAnnounce?.(`코드 보안 심각도 필터 적용: ${cnt}건 표시`);
    }));
    document.querySelectorAll("[data-cs-lang]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      csLang = b.getAttribute("data-cs-lang") || "all";
      csPage = 1;
      document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ lang: csLang === "all" ? null : csLang });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ lang: csLang === "all" ? null : csLang });
      }
      renderCodeSecurity();
      const cnt = document.querySelectorAll("#csTableBody tr[data-cs-id]").length;
      window.fdaiAnnounce?.(`코드 보안 언어 필터 적용: ${cnt}건 표시`);
    }));
    const csSearch = document.getElementById("csSearchInput");
    const csClear = document.getElementById("csSearchClear");
    const csSearchDebounced = opsDebounce(() => renderCodeSecurity(), 220);
    csSearch?.addEventListener("input", () => { csQuery = csSearch.value || ""; csPage = 1; if (csClear) csClear.hidden = !csQuery; csSearchDebounced(); });
    csClear?.addEventListener("click", () => { if (csSearch) csSearch.value = ""; csQuery = ""; csPage = 1; csClear.hidden = true; renderCodeSecurity(); });
    document.getElementById("csResetFiltersBtn")?.addEventListener("click", () => {
      csSev = "all"; csLang = "all"; csQuery = ""; csPage = 1;
      if (csSearch) csSearch.value = "";
      if (csClear) csClear.hidden = true;
      document.querySelectorAll("[data-cs-sev]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-sev") === "all"));
      document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-lang") === "all"));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ sev: null, lang: null, severity: null, status: null, scope: null, q: null });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ sev: null, lang: null, severity: null, status: null, scope: null, q: null });
      }
      renderCodeSecurity();
      window.fdaiAnnounce?.("코드 보안 필터를 초기화했습니다.");
      showToast("코드 보안 필터를 초기화했습니다.");
    });
    document.getElementById("csExportCsvBtn")?.addEventListener("click", (ev) => {
      const tbl = document.getElementById("csTable");
      if (!tbl) return;
      const filename = "fdai-code-security.csv";
      if (typeof window.fdaiExportTableCsv === "function") {
        window.fdaiExportTableCsv(tbl, filename);
      } else if (window.fdaiV4Table?.exportCsv) {
        window.fdaiV4Table.exportCsv(tbl, filename);
      } else {
        const csvLines = Array.from(tbl.querySelectorAll("tr")).map((tr) =>
          Array.from(tr.querySelectorAll("th, td"))
            .map((cell) => `"${String(cell.textContent || "").replace(/"/g, '""').trim()}"`)
            .join(",")
        );
        const blob = new Blob(["\uFEFF" + csvLines.join("\n")], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = domEl("a", { attrs: { href: url, download: filename } });
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      }
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showToast("현재 표시된 코드 보안 목록을 CSV로 내보냈습니다.");
    });
    document.getElementById("csExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(csVisibleRows, "fdai-code-security.jsonl", ev.currentTarget);
    });
    document.getElementById("codeSecScanForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const repo = document.getElementById("codeSecRepoSelect")?.value || "";
      const refInput = document.getElementById("codeSecRefInput");
      const ref = (refInput?.value || "HEAD").trim() || "HEAD";
      if (!repo) {
        showToast("스캔 대상 저장소를 먼저 선택해 주세요.");
        return;
      }
      if (!/^[A-Za-z0-9._/@-]{1,80}$/.test(ref)) {
        showToast("브랜치 또는 커밋 참조 형식이 올바르지 않습니다 (영문·숫자·._/- 허용).");
        refInput?.focus();
        return;
      }
      const submitBtn = e.currentTarget?.querySelector('button[type="submit"]');
      if (!openChatWithPrompt(`${repo} 저장소의 ${ref} 참조에 대한 보안 스캔 요청 초안을 검토해 줘. 실제 스캔 등록이나 저장소 변경은 하지 마.`)) return;
      flashBtnFeedback(submitBtn, "초안 검토", 1800);
      showToast("스캔 요청 초안을 채팅에서 검토하세요. 스캔 큐 등록이나 실제 실행은 수행하지 않았습니다.");
    });
    /* deferred via registerPanelRenderer("code-security") (Wave 4 R040) */

    /* ---------------- 5B. VULNERABILITY-RISK (확인됨 · 노출 연계 · 사전 점검 통합) ---------------- */
    const VR_ITEMS = [
      {
        id: "CVE-2026-1842", tier: "confirmed", tierLabel: "확인됨 · KEV", tone: "sec",
        title: "orders-api SQL 바인딩 누락 (실제 악용 확인)", resource: "prod-aks-02 / orders-api",
        icon: "/azure-icons/kubernetes-services.svg", exposure: "exposed", expLabel: "외부 노출",
        conf: "proven", confLabel: "실행 입증", time: "19:20:00", agents: ["Heimdall", "Forseti"],
        hops: ["Internet (WAF)", "prod-gw-kr", "orders-api (AKS-02)", "pg-orders-kr (주문 DB)"],
        evidence: "CodeQL 데이터흐름 입증 + CISA KEV 목록 일치 + 운영 파드 리비전 a94f12c 배포 확인.",
        limitation: "WAF OWASP 규칙이 1차 차단 중이나 인코딩 우회 가능성이 남아 코드 패치 PR이 필수입니다.",
        nextAction: "code-security", nextLabel: "코드 보안 Diff에서 패치 검토 →",
      },
      {
        id: "CVE-2026-1104", tier: "confirmed", tierLabel: "확인됨 · CVE", tone: "sec",
        title: "payments-gateway JWT 검증 라이브러리(jose 4.1.0)", resource: "prod-aks-02 / payments-gateway",
        icon: "/azure-icons/container-apps.svg", exposure: "exposed", expLabel: "외부 노출",
        conf: "verified", confLabel: "규칙 검증", time: "18:45:00", agents: ["Heimdall"],
        hops: ["Internet (TLS 1.3)", "payments-gateway", "인증 토큰 검증 모듈"],
        evidence: "SBOM 패키지 매니페스트 및 컨테이너 이미지 다이제스트에서 취약 버전 4.1.0 확인.",
        limitation: "현재 환경에서는 RS256 고정 검증을 사용 중이나 5.9.6 업그레이드 PR이 권장됩니다.",
        nextAction: "code-security", nextLabel: "코드 보안 취약점 상세 열기 →",
      },
      {
        id: "CVE-2025-9402", tier: "confirmed", tierLabel: "확인됨 · OS", tone: "sec",
        title: "OpenSSL 베이스 이미지 패치 지연 (billing-worker)", resource: "acr-prod / billing-worker:2.4",
        icon: "/azure-icons/container-registry.svg", exposure: "internal", expLabel: "내부망",
        conf: "verified", confLabel: "규칙 검증", time: "18:10:00", agents: ["Heimdall"],
        hops: ["vnet-prod-kr (내부망)", "billing-worker 컨테이너"],
        evidence: "Trivy 이미지 스캔 결과 Debian 베이스 libssl 구버전 확인.",
        limitation: "외부 공용 접점이 없어 우선순위 P2로 분류되었으며 차기 정기 빌드에 포함 예정입니다.",
        nextAction: "code-security", nextLabel: "저장소 스캔 요청으로 이동 →",
      },
      {
        id: "LATENT-01", tier: "latent", tierLabel: "노출 · 연계 경로", tone: "sre",
        title: "외부 노출 WAF + 과권한 Managed ID + Key Vault 비밀 접근 결합", resource: "kv-prod-kr / id-orders-wl",
        icon: "/azure-icons/key-vault.svg", exposure: "exposed", expLabel: "외부 노출",
        conf: "corroborated", confLabel: "교차 확인", time: "19:12:00", agents: ["Forseti", "Muninn"],
        hops: ["Front Door WAF", "orders-api", "id-orders-wl (Contributor)", "kv-prod-kr (전체 비밀 읽기)"],
        evidence: "단독 CVE는 없으나 온톨로지 토폴로지 3-hop 경로와 RBAC 과권한이 결합되어 측면 이동 경로를 형성합니다.",
        limitation: "확인된 CVE가 아닌 구성·권한 연계 위험입니다. 최근 24시간 비정상 비밀 접근은 0건입니다.",
        nextAction: "hil-queue", nextLabel: "승인 요청 #8839에서 완화 검토 →",
      },
      {
        id: "LATENT-02", tier: "latent", tierLabel: "노출 · 기준선 이탈", tone: "sre",
        title: "만료된 임시 방화벽 IP 예외 2건 잔존 (기준선 이탈)", resource: "sec-shared-hub / kv-prod-kr",
        icon: "/azure-icons/network-security-group.svg", exposure: "exposed", expLabel: "외부 노출",
        conf: "corroborated", confLabel: "교차 확인", time: "19:08:00", agents: ["Forseti", "Var"],
        hops: ["외부 임시 IP (만료 45분 경과)", "kv-prod-kr 방화벽 예외", "운영 비밀 저장소"],
        evidence: "설정 기준선 v2026.11.24 대비 허용 IP 2건 초과 잔존. HIL-8839 회수 요청과 연계됨.",
        limitation: "최근 1시간 해당 IP 접근 트래픽 0건. 승인 후 즉시 회수 시 서비스 영향 없음.",
        nextAction: "configuration-baselines", nextLabel: "설정 기준선 Diff 열기 →",
      },
      {
        id: "LATENT-03", tier: "latent", tierLabel: "노출 · 내부 권한", tone: "sre",
        title: "배치 워커 서비스 계정의 교차 구독 읽기 범위 과다", resource: "prod-data-platform / batch-sa",
        icon: "/azure-icons/managed-identity.svg", exposure: "internal", expLabel: "내부망",
        conf: "corroborated", confLabel: "교차 확인", time: "18:30:00", agents: ["Forseti"],
        hops: ["aks-batch-pool", "batch-sa (구독 전체 Reader)", "prod-core-kr 스토리지 메타"],
        evidence: "실제 호출 로그는 단일 리소스 그룹만 사용하나 권한은 구독 전체로 부여되어 있습니다.",
        limitation: "내부망 격리 워크로드이므로 즉각 악용 위험은 낮으나 최소 권한 축소가 권장됩니다.",
        nextAction: "hil-queue", nextLabel: "권한 축소 승인 초안 보기 →",
      },
      {
        id: "PRED-01", tier: "predictive", tierLabel: "점검 · 조기 주의", tone: "human",
        title: "비표준 역직렬화 패턴 + 7일 코드 변경 밀도 급증 (사전 점검 신호)", resource: "billing-worker / parser_v3.py",
        icon: "/azure-icons/azure-openai.svg", exposure: "internal", expLabel: "내부망",
        conf: "hypothesis", confLabel: "상관 신호 (검토 필요)", time: "19:05:00", agents: ["Freyr", "Mimir"],
        hops: ["신규 PR 6건 집중", "동적 직렬화 호출 증가", "과거 CWE-502 군집과 유사도 0.84"],
        evidence: "Freyr 변경 밀도 급증(상위 5%) + Mimir 과거 CWE-502(안전하지 않은 역직렬화) 결함 패턴과 구조 유사.",
        limitation: "상관 신호 기반 사전 점검 항목이며 확인된 취약점(CVE)이 아닙니다. 자동 차단·수정 없이 심층 조사만 권장합니다.",
        nextAction: "background-tasks", nextLabel: "백그라운드 심층 조사 등록 →",
      },
      {
        id: "PRED-02", tier: "predictive", tierLabel: "점검 · 조기 주의", tone: "human",
        title: "외부 API 게이트웨이 신규 엔드포인트 인증 미들웨어 누락 점검 필요", resource: "payments-gateway / routes/v3",
        icon: "/azure-icons/application-gateway.svg", exposure: "not_deployed", expLabel: "미배포",
        conf: "hypothesis", confLabel: "상관 신호 (검토 필요)", time: "18:52:00", agents: ["Freyr", "Mimir"],
        hops: ["릴리스 후보 브랜치", "신규 라우트 4개 추가", "공통 인증 데코레이터 미참조 징후"],
        evidence: "동일 저장소의 기존 라우트 28개와 달리 신규 4개 핸들러가 표준 인증 래퍼를 호출하지 않는 정적 그래프 신호.",
        limitation: "아직 운영 미배포(not_deployed) 상태의 사전 점검 신호입니다. 배포 전 수동 리뷰가 필요합니다.",
        nextAction: "background-tasks", nextLabel: "배포 전 심층 조사 요청 →",
      },
      {
        id: "PRED-03", tier: "predictive", tierLabel: "점검 · 조기 주의", tone: "human",
        title: "타사 webhook 서명 검증 패턴(CWE-347 군집) 조기 주의", resource: "operator-hooks / webhook_rx.ts",
        icon: "/azure-icons/service-bus.svg", exposure: "internal", expLabel: "내부망",
        conf: "hypothesis", confLabel: "상관 신호 (검토 필요)", time: "18:25:00", agents: ["Freyr", "Mimir"],
        hops: ["수신 Webhook 페이로드", "비표준 HMAC 문자열 비교", "타이밍 편차 점검 대상"],
        evidence: "상수시간 비교(timingSafeEqual) 대신 일반 문자열 비교 사용 신호 감지.",
        limitation: "감시 전용 사전 점검 단계이며 실제 영향 가능성은 독립 검증 전까지 단정하지 않습니다.",
        nextAction: "background-tasks", nextLabel: "조회 전용 검증 작업 등록 →",
      },
    ];
    let vrTier = "all", vrExp = "all", vrConf = "all", vrQuery = "", selectedVrId = VR_ITEMS[0].id;
