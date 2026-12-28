    function renderAgentsPanel() {
      const agentsMeasured = panelMeasurementState.agents === "measured";
      const list = filteredAgents();
      const visibleSet = new Set(list.map((a) => a.name));
      if (list.length > 0 && !visibleSet.has(agState.selected)) {
        agState.selected = list[0].name;
      }

      // View toggle visibility
      const panes = {
        constellation: document.getElementById("agPaneConstellation"),
        table: document.getElementById("agPaneTable"),
        cards: document.getElementById("agPaneCards")
      };
      Object.entries(panes).forEach(([k, el]) => { if (el) el.hidden = agState.view !== k; });

      // Count label & unified status filter chip values (preserve dots/labels inside chips)
      const cnt = document.getElementById("agVisibleCount");
      if (cnt) cnt.textContent = `${list.length} / ${AGENTS.length} 표시`;
      const countsByStatus = {
        all: AGENTS.length,
        active: AGENTS.filter((x) => x.status === "working" || x.status === "watching").length,
        working: AGENTS.filter((x) => x.status === "working").length,
        watching: AGENTS.filter((x) => x.status === "watching").length,
        idle: AGENTS.filter((x) => x.status === "idle").length,
        stopped: AGENTS.filter((x) => x.status === "stopped").length,
        unobserved: AGENTS.filter((x) => x.status === "unobserved").length
      };
      document.querySelectorAll("[data-ag-status]").forEach((btn) => {
        const key = btn.getAttribute("data-ag-status") || "all";
        const valEl = btn.querySelector(".stat-pill-v");
        if (valEl && Object.prototype.hasOwnProperty.call(countsByStatus, key)) {
          valEl.textContent = key === "all"
            ? String(countsByStatus.all)
            : (agentsMeasured ? String(countsByStatus[key]) : "-");
        }
      });

      const maxEv = getMaxAgentEvents();

      // Left 15-agent list (with org/activity sort toggle + micro activity bar)
      const rosterEl = document.getElementById("agRosterList");
      if (rosterEl) {
        const frag = document.createDocumentFragment();
        const sortBar = createEl("div", { className: "ag-roster-head" },
          createEl("span", { className: "ag-roster-head-title", text: `에이전트 (${list.length})` }),
          createEl("div", { className: "ag-sort-seg", attrs: { role: "group", "aria-label": "목록 정렬" } },
            createEl("button", {
              type: "button",
              className: `ag-sort-btn${agState.sort === "org" ? " is-active" : ""}`,
              text: "조직순",
              onClick: () => { agState.sort = "org"; writeSessionPref("fdai:agents:sort", "org"); syncAgentUrlParams({ sort: null }); renderAgentsPanel(); }
            }),
            createEl("button", {
              type: "button",
              className: `ag-sort-btn${agState.sort === "activity" ? " is-active" : ""}`,
              text: "활성순",
              onClick: () => { agState.sort = "activity"; writeSessionPref("fdai:agents:sort", "activity"); syncAgentUrlParams({ sort: "activity" }); renderAgentsPanel(); }
            })
          )
        );
        frag.appendChild(sortBar);

        const buildRosterBtn = (a) => {
          const evCount = agentWorkCount(a);
          const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
          const cntLabel = evCount != null ? evCount.toLocaleString() : "-";
          return createEl("button", {
            type: "button",
            className: `ag-list-btn${a.name === agState.selected ? " is-active is-selected" : ""}`,
            attrs: {
              "aria-selected": String(a.name === agState.selected),
              "data-ag-pick": a.name,
              "data-no-float-open": "true",
              "data-ut-title": `${a.name} · ${a.shortRole}`,
              "data-ut-val": evCount != null ? `${a.statusLabel} · ${evCount.toLocaleString()}건` : a.statusLabel,
              "data-ut-body": a.work,
              "data-ut-tone": safeTone(a.tone),
              title: `${a.name} · ${a.shortRole} (${a.statusLabel})`
            },
            onClick: (ev) => selectAgentAndOpen(a, ev.currentTarget)
          },
            createEl("span", { className: "ag-list-btn-inner" },
              createEl("span", { className: "ag-list-btn-top" },
                createEl("span", { className: "ag-list-left" },
                  createIconEl(a.name, "ag-icon"),
                  createEl("span", { className: "ag-list-copy", attrs: { title: `${a.name} · ${a.shortRole}` } },
                    createEl("strong", null, renderHighlightedNode(a.name, agState.q)),
                    createEl("span", null, renderHighlightedNode(a.shortRole, agState.q))
                  )
                ),
                createEl("span", { className: "ag-list-right" },
                  cntLabel ? createEl("span", { className: "ag-list-cnt", text: cntLabel }) : null,
                  createEl("span", { className: "cs-dot", style: `background:${statusDotColor(a.status)}` })
                )
              ),
              pct > 0
                ? createEl("span", { className: "ag-roster-bar" },
                    createEl("span", { className: "ag-roster-bar-fill", style: `width:${Math.max(5, pct)}%;background:${statusDotColor(a.status)}` })
                  )
                : null
            )
          );
        };

        if (list.length === 0) {
          frag.appendChild(createEl("p", {
            style: "padding:12px;font-size:12.5px;color:var(--cs-text-soft)",
            text: "조건에 일치하는 에이전트가 없습니다."
          }));
        } else if (agState.sort === "activity") {
          const sorted = [...list].sort((x, y) => {
            const cx = agentWorkCount(x) ?? -1;
            const cy = agentWorkCount(y) ?? -1;
            if (cy !== cx) return cy - cx;
            return x.name.localeCompare(y.name);
          });
          sorted.forEach((a) => frag.appendChild(buildRosterBtn(a)));
        } else {
          const groups = [
            { title: "총괄 조정 (1)", items: list.filter((a) => a.branch === "root") },
            { title: "관측 · 판정 · 전문 (6)", items: list.filter((a) => a.branch === "forseti") },
            { title: "승인 · 실행 · 복구 · 대화 (4)", items: list.filter((a) => a.branch === "thor") },
            { title: "규칙 · 기억 · 감사 · 학습 (4)", items: list.filter((a) => a.branch === "staff") }
          ].filter((g) => g.items.length > 0);
          groups.forEach((g) => {
            frag.appendChild(createEl("div", { className: "tree-group-lbl", text: g.title }));
            g.items.forEach((a) => frag.appendChild(buildRosterBtn(a)));
          });
        }
        rosterEl.replaceChildren(frag);
      }

      // Update Constellation SVG nodes, live counts, active flow & highlights
      syncConstellationSvgModeAndDots();
      document.querySelectorAll("#agConstellationSvg [data-ag-node]").forEach((node) => {
        const nm = node.getAttribute("data-ag-node") || "";
        const isSel = nm === agState.selected;
        node.classList.toggle("is-selected", isSel);
        node.setAttribute("aria-selected", String(isSel));
        node.setAttribute("aria-pressed", String(isSel));
        if (isSel) node.setAttribute("aria-current", "true");
        else node.removeAttribute("aria-current");
        node.classList.toggle("is-dimmed", !visibleSet.has(nm));
      });
      document.querySelectorAll("#agConstellationEdges [data-edge]").forEach((edge) => {
        const pair = (edge.getAttribute("data-edge") || "").split(",");
        const isHit = pair.includes(agState.selected);
        edge.classList.toggle("is-highlighted", isHit);
        edge.classList.toggle("is-muted", Boolean(agState.selected) && !isHit && !edge.classList.contains("is-active-flow"));
      });

      renderCanvasSummaryCard(agState.selected);

      renderAgentFigures(countsByStatus, agentsMeasured);
      // Hint on the map, or why nothing could be read
      const leadEl = document.getElementById("agLeadSummary");
      if (leadEl) {
        if (!agentsMeasured) {
          const leadNodes = [document.createTextNode(humanizeErrorReason(panelLastError.agents))];
          leadNodes.push(createEl("button", {
            type: "button", className: "cs-btn cs-btn-sm",
            style: "min-height:28px;padding:2px 8px;margin-left:8px",
            attrs: { "data-retry-panel": "agents" },
            text: "다시 시도",
            onClick: (ev) => {
              probePanelEndpoint("agents", { force: true });
              flashButtonFeedback(ev.currentTarget, "재조회 중...", 1200);
            }
          }));
          leadEl.replaceChildren(...leadNodes);
        } else {
          leadEl.textContent = T("에이전트를 누르면 맡은 일과 최근 작업이 열립니다.", "Select an agent to see what it does and its latest work.");
        }
        leadEl.title = leadEl.textContent || "";
      }

      // Render Roster Table View (lazy-rendered only when table view is active to keep DOM lean)
      const tb = document.getElementById("agTableBody");
      if (tb) {
        if (agState.view !== "table") {
          tb.replaceChildren();
        } else {
          const frag = document.createDocumentFragment();
          if (list.length === 0) {
            frag.appendChild(createEl("tr", null,
              createEl("td", {
                attrs: { colspan: "6" },
                style: "text-align:center;color:var(--cs-text-soft);padding:20px",
                text: "조건에 일치하는 에이전트가 없습니다."
              })
            ));
          } else {
            const statusRank = { stopped: -1, working: 0, watching: 1, idle: 2, unobserved: 3 };
            const tableList = [...list].sort((x, y) => {
              const rx = statusRank[x.status] ?? 3;
              const ry = statusRank[y.status] ?? 3;
              if (rx !== ry) return rx - ry;
              const tx = Number(x.lastSeenEpochMs || 0);
              const ty = Number(y.lastSeenEpochMs || 0);
              if (ty !== tx) return ty - tx;
              const cx = agentWorkCount(x) ?? -1;
              const cy = agentWorkCount(y) ?? -1;
              return cy - cx;
            });
            tableList.forEach((a) => {
              const evCount = agentWorkCount(a);
              const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
              const meterCell = createEl("div", { className: "ag-tbl-meter" },
                createEl("span", {
                  className: "ag-tbl-meter-val",
                  text: evCount != null
                    ? `${evCount.toLocaleString()}건`
                    : ("미측정")
                }),
                createEl("span", { className: "ag-roster-bar" },
                  createEl("span", { className: "ag-roster-bar-fill", style: `width:${pct}%;background:${statusDotColor(a.status)}` })
                )
              );
              const tr = createEl("tr", {
                className: a.name === agState.selected ? "ag-table-row-active is-selected" : "",
                attrs: Object.assign(
                  { "data-ag-row": a.name, "aria-selected": String(a.name === agState.selected) },
                  a.name === agState.selected ? { "aria-current": "true" } : {}
                ),
                style: "cursor:pointer",
                onClick: (ev) => {
                  if (ev.target instanceof Element && ev.target.closest("button")) return;
                  selectAgentAndOpen(a, ev.currentTarget);
                }
              },
                createEl("td", null,
                  createEl("div", { style: "display:flex;align-items:center;gap:9px" },
                    createEl("span", { className: "ag-avatar" }, createIconEl(a.name)),
                    createEl("div", null,
                      createEl("strong", { style: "display:block", text: a.name }),
                      createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: `${a.shortRole} · ${a.branchLabel}` })
                    )
                  )
                ),
                createEl("td", null, createStatusInlineEl(a.tone, a.statusLabel)),
                createEl("td", { text: a.work }),
                createEl("td", null, meterCell),
                createEl("td", { className: "cell-mono", text: a.observed && a.since ? a.since : "-" }),
                createEl("td", null,
                  createEl("div", { style: "display:flex;gap:6px;flex-wrap:wrap" },
                    createEl("button", {
                      type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "sidebar" }, text: "상세",
                      onClick: (ev) => selectAgentAndOpen(a, ev.currentTarget)
                    }),
                    createEl("button", {
                      type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate", "aria-label": `${a.name} 작업 이력 보기` }, text: "이력",
                      onClick: () => {
                        actState.agent = a.name;
                        const sel = document.getElementById("actAgentSelect");
                        if (sel) sel.value = a.name;
                        renderActivityPanel();
                        if (typeof probeActivityWithFilters === "function") {
                          probeActivityWithFilters();
                        }
                        jumpToTab("agent-activity");
                        Sel.set(a.id);
                      }
                    })
                  )
                )
              );
              frag.appendChild(tr);
            });
          }
          tb.replaceChildren(frag);
        }
      }

      // Render Cards View (lazy-rendered only when cards view is active; active-first + collapsible idle)
      const cardsEl = document.getElementById("agPaneCards");
      if (cardsEl && agState.view !== "cards") {
        cardsEl.replaceChildren();
      } else if (cardsEl) {
        const frag = document.createDocumentFragment();
        const buildCard = (a) => {
          const evCount = agentWorkCount(a);
          const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
          return createEl("article", {
            className: `ag-roster-tile is-clickable${!a.observed ? " is-unobserved" : ""}${a.name === agState.selected ? " is-selected" : ""}${a.justPulsed ? " is-pulsing" : ""}`,
            attrs: Object.assign(
              { "data-ag-card": a.name, "aria-selected": String(a.name === agState.selected) },
              a.name === agState.selected ? { "aria-current": "true" } : {}
            ),
            onClick: (ev) => {
              if (ev.target instanceof Element && ev.target.closest("button, a")) return;
              selectAgentAndOpen(a, ev.currentTarget);
            }
          },
            createEl("div", { className: "ag-tile-head" },
              createEl("button", {
                type: "button",
                className: "ag-tile-title-btn",
                attrs: Object.assign(
                  { "aria-label": `${a.name} · ${a.shortRole} 상세 보기`, "aria-pressed": String(a.name === agState.selected) },
                  a.name === agState.selected ? { "aria-current": "true" } : {}
                ),
                onClick: (ev) => {
                  selectAgentAndOpen(a, ev.currentTarget);
                }
              },
                createEl("span", { className: "ag-avatar" }, createIconEl(a.name)),
                createEl("span", { style: "min-width:0" },
                  createEl("strong", { style: "display:block;font-size:14px", text: a.name }),
                  createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: `${a.shortRole} · ${a.branchLabel}` })
                )
              ),
              createBadgeEl(a.tone, `${a.statusLabel}${a.justPulsed ? " · 방금 감지" : ""}`)
            ),
            createEl("p", { className: "ag-tile-work", text: a.work }),
            createEl("div", { className: "ag-card-meter" },
              createEl("strong", { text: evCount != null ? `${evCount.toLocaleString()}건` : ("미측정") }),
              createEl("span", { className: "ag-roster-bar" },
                createEl("span", { className: "ag-roster-bar-fill", style: `width:${pct}%;background:${statusDotColor(a.status)}` })
              ),
              createEl("span", {
                className: "cell-mono",
                attrs: { "data-ag-card-since": a.name },
                text: a.observed && a.since ? a.since : "-"
              })
            ),
            createEl("div", { className: "ag-tile-actions" },
              createEl("button", {
                type: "button", className: "cs-btn cs-btn-sm", text: "작업 이력",
                onClick: () => {
                  actState.agent = a.name;
                  const sel = document.getElementById("actAgentSelect");
                  if (sel) sel.value = a.name;
                  renderActivityPanel();
                  if (typeof probeActivityWithFilters === "function") {
                    probeActivityWithFilters();
                  }
                  jumpToTab("agent-activity");
                  Sel.set(a.id);
                }
              }),
              createEl("button", {
                type: "button", className: "cs-btn cs-btn-sm", text: "역할 구조",
                onClick: () => {
                  orgState.selected = a.name;
                  renderOrgInspector(a.name);
                  highlightOrgNode(a.name);
                  if (typeof fetchPantheonAgentLive === "function") {
                    fetchPantheonAgentLive(a.name);
                  }
                  jumpToTab("pantheon");
                  Sel.set(a.id);
                }
              }),
              createEl("button", {
                type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", text: "질문",
                style: "margin-left:auto",
                onClick: () => askInChat(buildAgentChatPrompt(a))
              })
            )
          );
        };

        if (list.length === 0) {
          frag.appendChild(createEl("div", {
            style: "grid-column:1/-1;text-align:center;color:var(--cs-text-soft);padding:24px",
            text: "조건에 일치하는 에이전트가 없습니다."
          }));
        } else {
          const activeCards = list
            .filter((a) => a.status === "working" || a.status === "watching")
            .sort((x, y) => ((agentWorkCount(y) || 0) - (agentWorkCount(x) || 0)));
          const idleCards = list.filter((a) => a.status !== "working" && a.status !== "watching");

          if (activeCards.length > 0) {
            frag.appendChild(createEl("div", { className: "ag-cards-section-head" },
              createEl("span", { text: `활성 에이전트 · 작업 중 / 감시 중 (${activeCards.length})` }),
              createEl("span", { style: "font-weight:500", text: "활동량 높은 순 정렬" })
            ));
            activeCards.forEach((a) => frag.appendChild(buildCard(a)));
          }
          if (idleCards.length > 0) {
            const toggleBtn = createEl("button", {
              type: "button", className: "cs-btn cs-btn-sm",
              text: agState.idleCardsCollapsed ? `펼치기 (${idleCards.length})` : "접기",
              onClick: () => {
                agState.idleCardsCollapsed = !agState.idleCardsCollapsed;
                writeSessionPref("fdai:agents:idleCollapsed", agState.idleCardsCollapsed ? "1" : "0");
                renderAgentsPanel();
              }
            });
            frag.appendChild(createEl("div", { className: "ag-cards-section-head" },
              createEl("span", { text: `대기 · 미확인 에이전트 (${idleCards.length})` }),
              toggleBtn
            ));
            if (!agState.idleCardsCollapsed) {
              idleCards.forEach((a) => frag.appendChild(buildCard(a)));
            }
          }
        }
        cardsEl.replaceChildren(frag);
      }
      window.fdaiEnforceSvgEdgeBehindNode?.(document.querySelector('[data-panel-id="agents"]'));
    }

    /** The three numbers on top: agents that stopped, work of the week, latest record. */
    function renderAgentFigures(counts, measured) {
      const host = document.getElementById("agFigures");
      const kit = window.FdaiParts;
      if (!host || !kit) return;
      const none = T("확인 전", "Not checked yet");
      const stopped = AGENTS.filter((a) => a.status === "stopped");
      const freshest = [...AGENTS].filter((a) => a.lastSeenEpochMs).sort((x, y) => y.lastSeenEpochMs - x.lastSeenEpochMs)[0];
      const week = liveSummaryCache && liveSummaryCache.audit_7d_total != null ? Number(liveSummaryCache.audit_7d_total) : null;
      const isAlert = measured && stopped.length > 0;
      host.replaceChildren(kit.figures([
        {
          label: T("멈춘 에이전트", "Stopped agents"),
          value: measured ? String(stopped.length) : "-",
          note: !measured ? none : stopped.length ? stopped.slice(0, 4).map((a) => a.name).join(", ") + (stopped.length > 4 ? T(` 외 ${stopped.length - 4}개`, ` and ${stopped.length - 4} more`) : "") : T(`${AGENTS.length}개 에이전트에 멈춤이 없습니다`, `None of the ${AGENTS.length} agents stopped`),
          alert: isAlert,
          onOpen: isAlert ? () => document.querySelector('[data-ag-status="stopped"]')?.click() : undefined
        },
        {
          label: T("최근 7일 작업", "Work in the last 7 days"),
          value: measured && week != null ? week.toLocaleString() : "-",
          note: measured ? T("작업 이력에서 하나씩 볼 수 있습니다", "Each one is in the work history") : none,
          href: Sel.buildUrl("agent-activity", "")
        },
        {
          label: T("마지막 작업", "Latest work"),
          value: measured && freshest ? ageText(freshest.lastSeenEpochMs) : "-",
          note: measured && freshest ? agentTitle(freshest.name) : none,
          onOpen: measured && freshest ? (node) => selectAgentAndOpen(freshest, node) : undefined
        }
      ]));
    }

    function syncAgViewTabs() {
      document.querySelectorAll("[data-ag-view]").forEach((btn) => {
        const on = btn.getAttribute("data-ag-view") === agState.view;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
    }

    function syncAgStatusButtons() {
      document.querySelectorAll("[data-ag-status]").forEach((btn) => {
        const on = btn.getAttribute("data-ag-status") === agState.status;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }

    function syncAgRoleGroupButtons() {
      const sel = document.getElementById("agRoleSelect");
      if (sel) sel.value = agState.roleGroup;
    }
    document.getElementById("agRoleSelect")?.addEventListener("change", (e) => {
      agState.roleGroup = e.target.value || "all";
      syncAgentUrlParams({ role: agState.roleGroup === "all" ? null : agState.roleGroup });
      pushAgentsActivity("agents.filter.role", agState.roleGroup);
      renderAgentsPanel();
    });

    document.getElementById("agExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = filteredAgents().map((a) => ({
        id: a.id, name: a.name, shortRole: a.shortRole, branch: a.branch,
        layer: a.layer, roleGroup: AGENT_ROLE_GROUP_MAP[a.name] || "reason",
        status: a.status, observed: Boolean(a.observed),
        liveEventCount: typeof a.liveEventCount === "number" ? a.liveEventCount : null, eventCount7d: agentWorkCount(a),
        work: a.work || ""
      }));
      exportJsonlSafe("fdai-agents-roster.jsonl", list);
      pushAgentsActivity("agents.export.jsonl", `${list.length}건`);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`에이전트 편대 현황 ${list.length}건을 JSONL로 내보냈습니다.`);
    });
    document.getElementById("agBriefingBtn")?.addEventListener("click", () => {
      const list = filteredAgents();
      const working = list.filter((a) => a.status === "working").map((a) => a.name).join(", ") || "없음";
      const watching = list.filter((a) => a.status === "watching").map((a) => a.name).join(", ") || "없음";
      const prompt = `현재 표시된 에이전트 편대 ${list.length}명(작업 중: ${working} / 감시 중: ${watching})의 운영 현황과 우선 확인이 필요한 항목을 간단히 브리핑해 주세요.`;
      pushAgentsActivity("agents.briefing.open", `${list.length}명`);
      askInChat(prompt);
    });
    // Focus mode also ends from outside this panel (Esc, the exit button), so follow the shell state.
    const focusModeRoot = document.getElementById("fdaiShellRoot");
    if (focusModeRoot && typeof MutationObserver === "function") {
      new MutationObserver(() => {
        const btn = document.getElementById("orgFocusModeBtn");
        const on = focusModeRoot.getAttribute("data-focus-mode") === "1";
        btn?.classList.toggle("is-active", on);
        btn?.setAttribute("aria-pressed", String(on));
      }).observe(focusModeRoot, { attributes: true, attributeFilter: ["data-focus-mode"] });
    }
    document.getElementById("orgFocusModeBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      let nextOn = btn.getAttribute("aria-pressed") !== "true";
      if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
        try {
          const res = window.fdaiFocusMode.toggle();
          if (typeof res === "boolean") nextOn = res;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      } else {
        const appEl = document.querySelector(".console-app");
        if (appEl) {
          if (nextOn) appEl.setAttribute("data-focus-mode", "1");
          else appEl.removeAttribute("data-focus-mode");
        }
      }
      btn.classList.toggle("is-active", nextOn);
      btn.setAttribute("aria-pressed", String(nextOn));
      pushAgentsActivity("pantheon.focus_mode", String(nextOn));
    });

    document.querySelectorAll("[data-ag-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        agState.view = btn.getAttribute("data-ag-view") || "constellation";
        syncAgentUrlParams({ view: agState.view === "constellation" ? null : agState.view }, { push: true });
        syncAgViewTabs();
        renderAgentsPanel();
      });
    });
    document.querySelectorAll("[data-ag-status]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextSt = btn.getAttribute("data-ag-status") || "all";
        agState.status = (nextSt !== "all" && agState.status === nextSt) ? "all" : nextSt;
        syncAgentUrlParams({ status: agState.status });
        pushAgentsActivity("agents.filter.status", agState.status);
        syncAgStatusButtons();
        renderAgentsPanel();
      });
    });
    document.getElementById("agFlowToggleBtn")?.addEventListener("click", (e) => {
      agState.showFlow = !agState.showFlow;
      e.currentTarget.classList.toggle("is-active", agState.showFlow);
      e.currentTarget.setAttribute("aria-pressed", String(agState.showFlow));
      syncConstellationSvgModeAndDots();
    });
    const agSearch = document.getElementById("agSearchInput");
    const agClear = document.getElementById("agSearchClear");
    const debouncedAgSearch = debounce(() => { syncAgentUrlParams({ q: agState.q.trim() }); renderAgentsPanel(); }, 220);
    agSearch?.addEventListener("input", () => {
      agState.q = agSearch.value;
      if (agClear) agClear.hidden = !agState.q;
      debouncedAgSearch();
    });
    /* This box filters the 15 agents, so it suggests agents instead of Azure resources. */
    function mountAgentSearchSuggestions() {
      if (!agSearch || typeof window.fdaiMountResourceAutocomplete !== "function") return;
      window.fdaiMountResourceAutocomplete({
        input: agSearch,
        emptyText: i18nText("일치하는 에이전트가 없습니다."),
        autoSelectFirstOnEnter: false,
        fetchSync: (rawQ) => ({
          items: agentSuggestions(AGENTS, rawQ).map((a) => ({
            id: a.name,
            name: a.name,
            typeLabel: i18nText(a.shortRole),
            subHint: i18nText(a.layerLabel),
            icon: `/agent-icons/${safeAgentSlug(a.name)}.svg`
          })),
          needsRemote: false
        }),
        onSelect: (it) => {
          agSearch.value = it.name;
          agState.q = it.name;
          if (agClear) agClear.hidden = false;
          syncAgentUrlParams({ q: it.name });
          renderAgentsPanel();
        }
      });
    }
    // <agent-suggest>
    function agentSuggestions(agents, rawQ) {
      const q = String(rawQ || "").trim().toLowerCase();
      return agents.filter((a) => !q || `${a.name} ${a.role} ${a.shortRole} ${a.owns.join(" ")}`.toLowerCase().includes(q));
    }
    // </agent-suggest>
    agClear?.addEventListener("click", () => {
      if (agSearch) { agSearch.value = ""; agState.q = ""; agClear.hidden = true; agSearch.focus(); }
      syncAgentUrlParams({ q: null });
      renderAgentsPanel();
    });
    document.getElementById("agLayerSelect")?.addEventListener("change", (e) => {
      agState.layer = e.target.value || "all";
      syncAgentUrlParams({ layer: agState.layer });
      renderAgentsPanel();
    });
    const constSvgEl = document.getElementById("agConstellationSvg");
    const constNodes = constSvgEl ? [...constSvgEl.querySelectorAll("[data-ag-node]")] : [];
    const pickConstNode = (node, open) => {
      if (!node) return;
      const pickedName = node.getAttribute("data-ag-node") || "Odin";
      agState.selected = pickedName;
      agState.userPicked = true;
      const ag = AGENT_MAP[pickedName];
      if (ag && open) { selectAgentAndOpen(ag, node); return; }
      if (ag) Sel.syncIfActive("agents", ag.id);
      renderAgentsPanel();
    };
    constSvgEl?.addEventListener("click", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-ag-node]") : null;
      if (node) pickConstNode(node, true);
    });
    constSvgEl?.addEventListener("keydown", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-ag-node]") : null;
      if (!node) return;
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickConstNode(node, true); return; }
      if (["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp", "Home", "End"].includes(e.key)) {
        e.preventDefault();
        const idx = constNodes.indexOf(node);
        const nextIdx = e.key === "Home" ? 0
          : e.key === "End" ? constNodes.length - 1
          : ((idx < 0 ? 0 : idx) + (e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 1) + constNodes.length) % constNodes.length;
        constNodes[nextIdx].focus();
        pickConstNode(constNodes[nextIdx]);
      }
    });

    /* =======================================================================
       2. PANTHEON PANEL (3-Branch Interactive Tree + 38-Resource Search + 5-Block Rich Inspector)
       ======================================================================= */
    const orgState = { branch: "all", selected: "Var", userPicked: false, q: "" };

    function matchesOrgQuery(a, qRaw) {
      const q = String(qRaw || "").trim().toLowerCase();
      if (!q) return true;
      const ownsKo = a.owns.map((r) => H.objectType(r)).join(" ");
      return `${a.name} ${a.role} ${a.shortRole} ${a.owns.join(" ")} ${ownsKo}`.toLowerCase().includes(q);
    }

    function renderOrgSummaryCard(name) {
      const host = document.getElementById("orgCanvasSummaryCard");
      if (!host) return;
      const a = AGENT_MAP[name] || AGENTS[0];
      const evCount = agentWorkCount(a);
      const summaryLine = `${agentDoes(a)} ${agentLimit(a)}`;
      const topMeta = [
        createEl("strong", { text: `${a.name} · ${a.shortRole}` }),
        createStatusInlineEl(a.tone, a.statusLabel),
        createEl("span", { className: "ag-soft-meta", text: T(`맡은 일 ${a.owns.length}종`, `${a.owns.length} areas`) })
      ];
      if (evCount != null) topMeta.push(createEl("span", { className: "ag-soft-meta", text: T(`최근 7일 ${evCount.toLocaleString()}건`, `${evCount.toLocaleString()} in 7 days`) }));
      const left = createEl("div", { className: "ag-canvas-summary-left" },
        createEl("span", { className: "ag-avatar" }, createIconEl(a.name)),
        createEl("div", { className: "ag-canvas-summary-copy" },
          createEl("div", { className: "ag-canvas-summary-top" }, ...topMeta),
          createEl("span", { className: "ag-canvas-summary-line", attrs: { title: summaryLine }, text: summaryLine })
        )
      );
      const actions = createEl("div", { className: "ag-canvas-summary-actions" },
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate" }, text: "활동 이력",
          onClick: () => {
            actState.agent = a.name;
            const sel = document.getElementById("actAgentSelect");
            if (sel) sel.value = a.name;
            renderActivityPanel();
            if (typeof probeActivityWithFilters === "function") {
              probeActivityWithFilters();
            }
            jumpToTab("agent-activity");
            Sel.set(a.id);
          }
        }),
        window.fdaiIsPanelDisabled?.("handover") ? null : createEl("button", {
          type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate" }, text: "담당자 · 인수인계",
          onClick: () => {
            jumpToTab("handover");
            Sel.set(a.id);
            gcRefresh("handover", false);
          }
        }),
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", attrs: { "data-action-surface": "sidebar" }, text: "상세 보기",
          onClick: (ev) => {
            if (window.fdaiTip && typeof window.fdaiTip.hide === "function") window.fdaiTip.hide();
            openDomainInspector("agOrgInspector", ev.currentTarget);
          }
        })
      );
      host.replaceChildren(left, actions);
      applyDomainI18nSync(host);
    }

    /** On a narrow screen the tree is wider than its frame: start in the middle, where Odin is. */
    function centerOrgTree() {
      const wrap = document.querySelector(".ag-org-svg-wrap");
      if (!wrap || orgState.centered || !wrap.clientWidth) return;
      orgState.centered = true;
      if (wrap.scrollWidth > wrap.clientWidth) wrap.scrollLeft = (wrap.scrollWidth - wrap.clientWidth) / 2;
    }

    function highlightOrgNode(name) {
      centerOrgTree();
      const q = orgState.q.trim().toLowerCase();
      let matchedAgents = [];
      document.querySelectorAll("#agOrgSvg [data-org-node]").forEach((node) => {
        const nm = node.getAttribute("data-org-node") || "";
        const br = node.getAttribute("data-branch") || "";
        const a = AGENT_MAP[nm];
        const inBranch = orgState.branch === "all" || br === "root" || br === orgState.branch;
        const inSearch = !q || (a && matchesOrgQuery(a, q));
        const visible = inBranch && inSearch;
        if (visible && a) matchedAgents.push(a);
        const isSel = nm === name;
        node.classList.toggle("is-selected", isSel);
        node.setAttribute("aria-selected", String(isSel));
        node.setAttribute("aria-pressed", String(isSel));
        if (isSel) node.setAttribute("aria-current", "true");
        else node.removeAttribute("aria-current");
        node.classList.toggle("is-dimmed", !visible);
      });
      document.querySelectorAll("#agOrgEdges [data-org-edge]").forEach((edge) => {
        const pair = (edge.getAttribute("data-org-edge") || "").split(",");
        edge.classList.toggle("is-highlighted", pair.includes(name));
      });
      const hintEl = document.getElementById("orgSearchHint");
      if (hintEl) {
        if (q) {
          if (matchedAgents.length > 0) {
            hintEl.textContent = `검색 일치: ${matchedAgents.map((x) => x.name).join(", ")} (${matchedAgents.length}명)`;
          } else {
            hintEl.replaceChildren(
              document.createTextNode(`"${orgState.q}"와 일치하는 담당 영역·에이전트가 없습니다. `),
              createEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                style: "min-height:28px;padding:2px 8px;margin-left:4px",
                text: "검색 초기화",
                onClick: () => {
                  const inp = document.getElementById("orgResourceSearch");
                  const clr = document.getElementById("orgResourceClear");
                  if (inp) inp.value = "";
                  if (clr) clr.hidden = true;
                  orgState.q = "";
                  highlightOrgNode(orgState.selected);
                }
              })
            );
          }
        } else {
          hintEl.textContent = "";
        }
      }
      renderOrgSummaryCard(name);
      renderOrgOwnsList();
      window.fdaiEnforceSvgEdgeBehindNode?.(document.querySelector('[data-panel-id="pantheon"]'));
    }

    /** Every agent with the areas it owns, for the chosen branch and search. */
    function renderOrgOwnsList() {
      const host = document.getElementById("orgOwnsList");
      if (!host) return;
      const inBranch = (a) => orgState.branch === "all" || a.branch === orgState.branch;
      const list = AGENTS.filter((a) => inBranch(a) && matchesOrgQuery(a, orgState.q));
      const count = document.getElementById("orgOwnsCount");
      if (count) count.textContent = String(list.length);
      if (!list.length) {
        host.replaceChildren(createEmptyStateEl({
          title: T("일치하는 에이전트가 없습니다.", "No agent matches."),
          desc: T("검색어나 묶음을 바꿔 보세요.", "Try another search or group."),
          actionLabel: T("검색 지우기", "Clear search"),
          onAction: () => document.getElementById("orgResourceClear")?.click()
        }));
        return;
      }
      const q = orgState.q.trim().toLowerCase();
      host.replaceChildren(...list.map((a) => bindOpen(createEl("div", {
        className: "fp-row ag-owns-row", attrs: { "data-org-owner": a.name, role: "button" }
      },
        createEl("span", { className: "ag-avatar" }, createIconEl(a.name)),
        createEl("span", { className: "ag-owns-main" },
          createEl("strong", { text: agentTitle(a.name) }),
          createEl("span", { className: "ag-owns-does", text: agentDoes(a) })),
        createEl("span", { className: "ag-owns-areas" }, ...a.owns.map((o) => {
          const label = objectTypeText(o);
          return createEl("span", { className: `ag-tag-chip${q && `${label} ${o}`.toLowerCase().includes(q) ? " is-hit" : ""}`, text: label });
        }))), (node) => selectAgentAndOpen(a, node))));
    }

    function renderOrgInspector(name) {
      renderOrgSummaryCard((AGENT_MAP[name] || AGENTS[0]).name);
    }

    document.querySelectorAll("[data-org-branch]").forEach((btn) => {
      btn.addEventListener("click", () => {
        orgState.branch = btn.getAttribute("data-org-branch") || "all";
        syncAgentUrlParams({ branch: orgState.branch });
        document.querySelectorAll("[data-org-branch]").forEach((b) => {
          const on = b.getAttribute("data-org-branch") === orgState.branch;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const curAgent = AGENT_MAP[orgState.selected];
        if (orgState.branch !== "all" && curAgent && ((orgState.branch === "root" && curAgent.branch !== "root") || (orgState.branch !== "root" && curAgent.branch !== "root" && curAgent.branch !== orgState.branch))) {
          const branchLead = { root: "Odin", forseti: "Forseti", thor: "Thor", staff: "Mimir" }[orgState.branch];
          if (branchLead && AGENT_MAP[branchLead]) {
            orgState.selected = branchLead;
            renderOrgInspector(orgState.selected);
            if (typeof fetchPantheonAgentLive === "function") {
              fetchPantheonAgentLive(orgState.selected);
            }
          }
        }
        highlightOrgNode(orgState.selected);
      });
    });
    const orgSearchInput = document.getElementById("orgResourceSearch");
    const orgSearchClear = document.getElementById("orgResourceClear");
    const debouncedOrgSearch = debounce(() => {
      syncAgentUrlParams({ q: orgState.q.trim() });
      const q = orgState.q.trim().toLowerCase();
      if (q) {
        const hit = AGENTS.find((a) => matchesOrgQuery(a, q));
        if (hit) {
          const changed = orgState.selected !== hit.name;
          orgState.selected = hit.name;
          renderOrgInspector(hit.name);
          if (changed && typeof fetchPantheonAgentLive === "function") {
            fetchPantheonAgentLive(hit.name);
          }
        }
      }
      highlightOrgNode(orgState.selected);
    }, 220);
    orgSearchInput?.addEventListener("input", () => {
      orgState.q = orgSearchInput.value;
      if (orgSearchClear) orgSearchClear.hidden = !orgState.q;
      debouncedOrgSearch();
    });
    orgSearchClear?.addEventListener("click", () => {
      if (orgSearchInput) { orgSearchInput.value = ""; orgState.q = ""; orgSearchClear.hidden = true; orgSearchInput.focus(); }
      syncAgentUrlParams({ q: null });
      highlightOrgNode(orgState.selected);
    });

    const orgSvgEl = document.getElementById("agOrgSvg");
    const orgNodes = orgSvgEl ? [...orgSvgEl.querySelectorAll("[data-org-node]")] : [];
    const pickOrgNode = (node, open) => {
      if (!node) return;
      if (window.fdaiTip && typeof window.fdaiTip.hide === "function") {
        window.fdaiTip.hide();
      }
      const pickedName = node.getAttribute("data-org-node") || "Odin";
      orgState.selected = pickedName;
      orgState.userPicked = true;
      const ag = AGENT_MAP[pickedName];
      if (ag && !open) Sel.syncIfActive("pantheon", ag.id);
      highlightOrgNode(orgState.selected);
      if (ag && open) openSafeAgentDrawer(ag, { triggerEl: node });
    };
    orgSvgEl?.addEventListener("click", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-org-node]") : null;
      if (node) pickOrgNode(node, true);
    });
    orgSvgEl?.addEventListener("keydown", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-org-node]") : null;
      if (!node) return;
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickOrgNode(node, true); return; }
      if (["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp", "Home", "End"].includes(e.key)) {
        e.preventDefault();
        const idx = orgNodes.indexOf(node);
        const nextIdx = e.key === "Home" ? 0
          : e.key === "End" ? orgNodes.length - 1
          : ((idx < 0 ? 0 : idx) + (e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 1) + orgNodes.length) % orgNodes.length;
        orgNodes[nextIdx].focus();
        pickOrgNode(orgNodes[nextIdx]);
      }
    });

    /** Whether the owners of the agents were read. The screen about them is in records/01-owners.js. */
    const hoState = { measured: false };

    function isPrimaryUnassignedAgent(a) {
      if (!a || a.isAutonomousOnly || !a.stewardMeasured) return false;
      return !a.primary || Boolean(a.isPlaceholderSteward);
    }

