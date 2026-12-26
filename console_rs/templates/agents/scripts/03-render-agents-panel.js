    function renderAgentsPanel() {
      const liveMode = isLiveModeNow();
      const agentsMeasured = !liveMode || panelMeasurementState.agents === "measured";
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
          const evCount = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
          const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
          const cntLabel = evCount != null ? (evCount > 0 ? String(evCount) : "0") : (liveMode ? "-" : "");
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
            onClick: () => {
              agState.selected = a.name;
              agState.userPicked = true;
              Sel.syncIfActive("agents", a.id);
              renderAgentsPanel();
            }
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
            const cx = typeof x.liveEventCount === "number" ? x.liveEventCount : -1;
            const cy = typeof y.liveEventCount === "number" ? y.liveEventCount : -1;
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
      renderAgentsInspector(agState.selected);

      // 3-second plain-Korean operational lead on Constellation stage
      const leadEl = document.getElementById("agLeadSummary");
      if (leadEl) {
        const activeTotal = countsByStatus.working + countsByStatus.watching;
        const observedTotal = AGENTS.length - countsByStatus.unobserved;
        const partialNote = (liveMode && countsByStatus.unobserved > 0 && observedTotal > 0)
          ? ` · 부분 관측(${observedTotal}/${AGENTS.length}명 확인)`
          : "";
        const topActive = [...AGENTS]
          .filter((a) => typeof a.liveEventCount === "number" && a.liveEventCount > 0)
          .sort((x, y) => (y.liveEventCount || 0) - (x.liveEventCount || 0))[0];
        if (!agentsMeasured) {
          const leadNodes = [document.createTextNode(humanizeErrorReason(panelLastError.agents))];
          if (liveMode) {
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
          }
          leadEl.replaceChildren(...leadNodes);
        } else if (activeTotal > 0 && topActive) {
          const leadNodes = [
            document.createTextNode("지금 활성 "),
            createEl("strong", { text: `${activeTotal}명` }),
            document.createTextNode(`(작업 ${countsByStatus.working} · 감시 ${countsByStatus.watching}) · 최다 활동 `),
            createEl("strong", { text: `${topActive.name} (${Number(topActive.liveEventCount).toLocaleString()}건)` })
          ];
          if (partialNote) leadNodes.push(document.createTextNode(partialNote));
          leadEl.replaceChildren(...leadNodes);
        } else if (activeTotal > 0) {
          leadEl.replaceChildren(
            document.createTextNode("지금 활성 "),
            createEl("strong", { text: `${activeTotal}명` }),
            document.createTextNode(`(작업 ${countsByStatus.working} · 감시 ${countsByStatus.watching})${partialNote} · 노드를 클릭해 상세 확인`)
          );
        } else {
          leadEl.textContent = `최근 활성 에이전트 없음(전체 대기${partialNote}) · 노드를 클릭해 역할과 최근 기록을 확인하세요.`;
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
              const cx = typeof x.liveEventCount === "number" ? x.liveEventCount : -1;
              const cy = typeof y.liveEventCount === "number" ? y.liveEventCount : -1;
              return cy - cx;
            });
            tableList.forEach((a) => {
              const evCount = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
              const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
              const meterCell = createEl("div", { className: "ag-tbl-meter" },
                createEl("span", {
                  className: "ag-tbl-meter-val",
                  text: evCount != null
                    ? (typeof a.liveEventCount7d === "number" && a.liveEventCount7d !== evCount
                        ? `누적 ${evCount.toLocaleString()}건 (7일 ${a.liveEventCount7d.toLocaleString()})`
                        : `누적 ${evCount.toLocaleString()}건`)
                    : (liveMode ? "미측정" : "표본")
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
                  agState.selected = a.name;
                  agState.userPicked = true;
                  Sel.syncIfActive("agents", a.id);
                  renderAgentsPanel();
                  openSafeAgentDrawer(a);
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
                      onClick: () => {
                        agState.selected = a.name;
                        agState.userPicked = true;
                        Sel.syncIfActive("agents", a.id);
                        renderAgentsPanel();
                        openSafeAgentDrawer(a);
                      }
                    }),
                    createEl("button", {
                      type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate", "aria-label": `${a.name} 작업 이력 보기` }, text: "이력",
                      onClick: () => {
                        actState.agent = a.name;
                        const sel = document.getElementById("actAgentSelect");
                        if (sel) sel.value = a.name;
                        renderActivityPanel();
                        if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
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
          const evCount = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
          const pct = (evCount != null && maxEv > 0) ? Math.round((evCount / maxEv) * 100) : 0;
          return createEl("article", {
            className: `ag-roster-tile is-clickable${!a.observed ? " is-unobserved" : ""}${a.name === agState.selected ? " is-selected" : ""}${a.justPulsed ? " is-pulsing" : ""}`,
            attrs: Object.assign(
              { "data-ag-card": a.name, "aria-selected": String(a.name === agState.selected) },
              a.name === agState.selected ? { "aria-current": "true" } : {}
            ),
            onClick: (ev) => {
              if (ev.target instanceof Element && ev.target.closest("button, a")) return;
              agState.selected = a.name;
              agState.userPicked = true;
              Sel.syncIfActive("agents", a.id);
              renderAgentsPanel();
              openSafeAgentDrawer(a, { triggerEl: ev.currentTarget.querySelector(".ag-tile-title-btn") });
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
                  agState.selected = a.name;
                  agState.userPicked = true;
                  Sel.syncIfActive("agents", a.id);
                  renderAgentsPanel();
                  openSafeAgentDrawer(a, { triggerEl: ev.currentTarget });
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
              createEl("strong", { text: evCount != null ? `${evCount.toLocaleString()}건` : (liveMode ? "미측정" : "표본") }),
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
                  if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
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
                  if (isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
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
            .sort((x, y) => (Number(y.liveEventCount || 0) - Number(x.liveEventCount || 0)));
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
      document.querySelectorAll("[data-ag-role-group]").forEach((btn) => {
        const on = btn.getAttribute("data-ag-role-group") === agState.roleGroup;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }

    document.querySelectorAll("[data-ag-role-group]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextRole = btn.getAttribute("data-ag-role-group") || "all";
        agState.roleGroup = (nextRole !== "all" && agState.roleGroup === nextRole) ? "all" : nextRole;
        syncAgentUrlParams({ role: agState.roleGroup === "all" ? null : agState.roleGroup });
        pushAgentsActivity("agents.filter.role", agState.roleGroup);
        syncAgRoleGroupButtons();
        renderAgentsPanel();
      });
    });

    document.getElementById("agExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = filteredAgents().map((a) => ({
        id: a.id, name: a.name, shortRole: a.shortRole, branch: a.branch,
        layer: a.layer, roleGroup: AGENT_ROLE_GROUP_MAP[a.name] || "reason",
        status: a.status, observed: Boolean(a.observed),
        liveEventCount: typeof a.liveEventCount === "number" ? a.liveEventCount : null,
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
    const pickConstNode = (node) => {
      if (!node) return;
      const pickedName = node.getAttribute("data-ag-node") || "Odin";
      agState.selected = pickedName;
      agState.userPicked = true;
      const ag = AGENT_MAP[pickedName];
      if (ag) Sel.syncIfActive("agents", ag.id);
      renderAgentsPanel();
    };
    constSvgEl?.addEventListener("click", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-ag-node]") : null;
      if (node) pickConstNode(node);
    });
    constSvgEl?.addEventListener("keydown", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-ag-node]") : null;
      if (!node) return;
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickConstNode(node); return; }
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
      const liveMode = isLiveModeNow();
      const evCount = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
      const humanOwns = a.owns.slice(0, 3).map((r) => H.objectType(r)).join(", ") + (a.owns.length > 3 ? ` 외 ${a.owns.length - 3}종` : "");
      const relAge = liveMode && a.lastSeenEpochMs ? formatRelativeAgeKo(a.lastSeenEpochMs) : "";
      const sinceBadge = liveMode && a.observed && a.since && a.since !== "기록 없음"
        ? `최근 ${relAge ? `${relAge} · ` : ""}${a.since}`
        : `전담 영역 ${a.owns.length}종`;
      const summaryLine = liveMode && evCount != null && evCount > 0 && a.work
        ? cleanParens(`${a.work} · 전담: ${humanOwns}`)
        : cleanParens(`${a.shortRole} · ${humanOwns} · ${a.separation}`);
      const topMeta = [
        createEl("strong", { text: `${a.name} · ${a.shortRole}` }),
        createStatusInlineEl(a.tone, liveMode ? a.statusLabel : a.branchLabel),
        createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: `${a.branchLabel} · 전담 ${a.owns.length}종` })
      ];
      if (liveMode && evCount != null) {
        topMeta.push(createEl("span", {
          style: "font-size:12px;color:var(--cs-text-soft);font-variant-numeric:tabular-nums",
          text: `${evCount.toLocaleString()}건 · ${sinceBadge}`
        }));
      }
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
            if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
              probeActivityWithFilters();
            }
            jumpToTab("agent-activity");
            Sel.set(a.id);
          }
        }),
        window.fdaiIsPanelDisabled?.("handover") ? null : createEl("button", {
          type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate" }, text: "담당자 · 인수인계",
          onClick: () => {
            hoState.target = a.name;
            renderHandoverTable();
            renderHandoverChecklist();
            jumpToTab("handover");
            Sel.set(a.id);
          }
        }),
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", attrs: { "data-action-surface": "sidebar" }, text: "역할 상세",
          onClick: (ev) => {
            if (window.fdaiTip && typeof window.fdaiTip.hide === "function") window.fdaiTip.hide();
            openDomainInspector("agOrgInspector", ev.currentTarget);
          }
        })
      );
      host.replaceChildren(left, actions);
      applyDomainI18nSync(host);
    }

    function highlightOrgNode(name) {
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
          hintEl.textContent = "노드를 클릭하거나 담당 영역 이름으로 검색해 담당 에이전트를 찾으세요.";
        }
      }
      renderOrgSummaryCard(name);
      window.fdaiEnforceSvgEdgeBehindNode?.(document.querySelector('[data-panel-id="pantheon"]'));
    }

    function renderOrgInspector(name, opts) {
      const a = AGENT_MAP[name] || AGENTS[0];
      const cardHead = createEl("div", { className: "insp-card" },
        createEl("div", { className: "ag-insp-head" },
          createEl("span", { className: "ag-avatar ag-avatar-lg" }, createIconEl(a.name, "ag-icon ag-icon-lg")),
          createEl("div", null,
            createEl("h4", { text: `${a.name} · ${a.shortRole}` }),
            createEl("p", { text: `${a.branchLabel} · ${a.layerLabel}` })
          )
        ),
        createEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap" },
          createBadgeEl(a.tone, a.statusLabel),
          a.name === "Loki"
            ? createBadgeEl("human", "카오스 자율 예외 · 담당자 승인 필수")
            : createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: a.llm })
        )
      );

      const richBlocks = buildRichAgentBlocks(a, opts);

      const skillsMeasured = !isLiveModeNow() || (typeof skillState !== "undefined" && Boolean(skillState.measured));
      if (!skillsMeasured && typeof probePanelEndpoint === "function") {
        probePanelEndpoint("skills");
      }
      const boundActionSkills = (skillsMeasured && typeof SKILLS !== "undefined" && Array.isArray(SKILLS))
        ? SKILLS.filter((sk) => Array.isArray(sk.allowedAgents) && sk.allowedAgents.includes(a.name))
        : [];
      const scopeChips = createEl("div", { style: "display:flex;flex-wrap:wrap;gap:5px" });
      a.owns.forEach((objKey) => {
        const koName = H.objectType(objKey);
        const label = koName && koName !== objKey ? koName : objKey;
        scopeChips.appendChild(createEl("span", {
          className: "ag-tag-chip",
          attrs: { title: `${koName} (${objKey})` },
          text: label
        }));
      });
      const actionChips = createEl("div", { style: "display:flex;flex-wrap:wrap;gap:5px;margin-top:6px" });
      if (boundActionSkills.length > 0) {
        boundActionSkills.slice(0, 5).forEach((sk) => {
          actionChips.appendChild(createEl("span", {
            className: "ag-tag-chip",
            attrs: { title: `${sk.id} · ${sk.summary || ""}` },
            text: sk.displayTitle || sk.id
          }));
        });
        if (boundActionSkills.length > 5) {
          actionChips.appendChild(createEl("span", { style: "font-size:12px;color:var(--cs-text-soft);font-variant-numeric:tabular-nums", text: `외 ${boundActionSkills.length - 5}건` }));
        }
      }
      const skillsCountTxt = skillsMeasured
        ? ` · 허용 도구 (${boundActionSkills.length}건)`
        : (window.fdaiIsPanelDisabled?.("skills") ? "" : " · 허용 도구 (집계 전)");
      const domainScopeCard = createEl("div", { className: "ag-dr-section cs-dr-section" },
        createEl("div", { className: "ag-dr-sec-head" },
          createEl("span", { className: "cs-dr-section-title", text: `전담 영역 (${a.owns.length}종)${skillsCountTxt}` })
        ),
        scopeChips,
        boundActionSkills.length > 0 ? actionChips : null
      );

      const primaryActBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-action-surface": "navigate" },
        text: `${a.name} 작업 이력 보기`,
        onClick: () => {
          actState.agent = a.name;
          const sel = document.getElementById("actAgentSelect");
          if (sel) sel.value = a.name;
          renderActivityPanel();
          if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
            probeActivityWithFilters();
          }
          jumpToTab("agent-activity");
          Sel.set(a.id);
        }
      });

      const secHoBtn = window.fdaiIsPanelDisabled?.("handover") ? null : createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "navigate" },
        text: "담당자 · 인수인계",
        onClick: () => {
          hoState.target = a.name;
          renderHandoverTable();
          renderHandoverChecklist();
          jumpToTab("handover");
          Sel.set(a.id);
        }
      });

      const secChatBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "chat" },
        text: "권한 · 역할 질문",
        onClick: () => askInChat(buildAgentChatPrompt(a))
      });

      const cardFooter = createEl("div", { className: "ag-dr-section cs-dr-section" },
        createEl("div", { className: "cs-dr-section-title", text: "바로 이동" }),
        createEl("div", { className: "ag-insp-action-bar" }, primaryActBtn, secHoBtn, secChatBtn)
      );

      nameInspector(document.getElementById("agOrgInspector"), `${a.name} · ${a.shortRole}`);
      setInspectorContent(document.getElementById("agOrgInspector"), [cardHead, ...richBlocks, domainScopeCard, cardFooter]);
      renderOrgSummaryCard(a.name);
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
            if (isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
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
          if (changed && isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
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
    const pickOrgNode = (node) => {
      if (!node) return;
      if (window.fdaiTip && typeof window.fdaiTip.hide === "function") {
        window.fdaiTip.hide();
      }
      const pickedName = node.getAttribute("data-org-node") || "Odin";
      orgState.selected = pickedName;
      orgState.userPicked = true;
      const ag = AGENT_MAP[pickedName];
      if (ag) Sel.syncIfActive("pantheon", ag.id);
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      Shimmer.border(document.getElementById("agOrgInspector"), 850);
      if (typeof fetchPantheonAgentLive === "function") {
        fetchPantheonAgentLive(orgState.selected);
      }
    };
    orgSvgEl?.addEventListener("click", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-org-node]") : null;
      if (node) pickOrgNode(node);
    });
    orgSvgEl?.addEventListener("keydown", (e) => {
      const node = e.target instanceof Element ? e.target.closest("[data-org-node]") : null;
      if (!node) return;
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickOrgNode(node); return; }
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

    /* =======================================================================
       3. HANDOVER PANEL (15-Agent Steward Mapping + Per-Agent Checklist + Persistence)
       ======================================================================= */
    const SAMPLE_HO_MEMOS = {
      Heimdall: "prod-aks-02 CPU 추세(+5m)와 구독 수집 지연 3건은 SRE B팀 교대 후 20분 이내 재점검 요청."
    };
    const liveHoMemos = {};
    const hoState = {
      q: "",
      filter: "all",
      agent: "all",
      editing: null,
      target: "Heimdall",
      measured: false,
      revision: 4,
      revisionLabel: "리비전 #4",
      lastSaved: "19:30:00",
      memos: JSON.parse(JSON.stringify(SAMPLE_HO_MEMOS)),
      checksByAgent: {},
      findingsByAgent: {},
      overrides: {},
      baseStewards: {},
      checks: [
        { id: "c1", title: "1. 운영 이력 해시 무결성 확인", desc: "Saga 변경 불가 운영 이력 #86641 연속성 검증 완료", done: true },
        { id: "c2", title: "2. 독립 효과 검증 완료 여부 확인", desc: "Vidar 기준 kr-central-redis 자동 회복 관측 확인", done: true },
        { id: "c3", title: "3. HIL-8841 담당자 승인 만료 전 인계", desc: "pg-orders-kr 연결 풀 증설 승인 요청 (만료 12분 전)", done: false },
        { id: "c4", title: "4. kv-prod-kr 임시 예외 만료 검토", desc: "보안 운영팀 백업 담당자 확인 및 정책 회수 여부 점검", done: false },
        { id: "c5", title: "5. 단독 담당 위험(Bus-Factor) 백업 보완", desc: "Loki 에이전트 백업 담당자 Draft PR 제안 등록 확인", done: false }
      ]
    };

    function hoStorageKey() {
      return isLiveModeNow() ? "fdai:agents:handover:live:v1" : "fdai:agents:handover:sample:v1";
    }

    function loadHoPersistedState() {
      try {
        const raw = window.localStorage.getItem(hoStorageKey());
        if (!raw) return null;
        const parsed = JSON.parse(raw);
        return parsed && typeof parsed === "object" ? parsed : null;
      } catch (_e) {
        return null;
      }
    }

    function saveHoPersistedState() {
      try {
        window.localStorage.setItem(hoStorageKey(), JSON.stringify({
          memos: hoState.memos,
          checksByAgent: hoState.checksByAgent,
          overrides: hoState.overrides,
          lastSaved: hoState.lastSaved,
          revisionLabel: hoState.revisionLabel
        }));
        return true;
      } catch (_error) {
        console.warn("FDAI agents handover browser storage failed.");
        showLocalToast("브라우저 저장에 실패했습니다. 현재 화면의 내용은 유지되지만 새로고침하면 사라질 수 있습니다.");
        return false;
      }
    }

    function isPrimaryUnassignedAgent(a) {
      if (!a) return false;
      if (a.name === "Loki" || a.isAutonomousOnly) return false;
      if (isLiveModeNow() && !a.stewardMeasured) return false;
      return !a.primary || Boolean(a.isPlaceholderSteward) || String(a.primary).startsWith("미지정") || a.primary === "미측정";
    }

    function buildDefaultChecksForAgent(agentName) {
      const a = AGENT_MAP[agentName];
      const liveMode = isLiveModeNow();
      if (!liveMode) {
        return JSON.parse(JSON.stringify(SAMPLE_HO_CHECKS_SNAPSHOT));
      }
      const findings = hoState.findingsByAgent[agentName] || [];
      const warnFindings = findings.filter((f) => f && f.severity !== "info" && f.code !== "duty_derived");
      const isLoki = agentName === "Loki" || (a && a.isAutonomousOnly);
      const primMissing = isPrimaryUnassignedAgent(a);
      const hasOverride = Boolean(hoState.overrides && hoState.overrides[agentName]);
      const hasBackupGap = !isLoki && (primMissing || !a?.backup || (!hasOverride && warnFindings.some((f) => f.code === "backup_missing" || f.code === "bus_factor_one")));
      const primDisp = primMissing ? "미배정" : ((a && a.primary) || "미측정");
      const bkpDisp = (a && a.backup) || "미배정";
      return [
        {
          id: "c1",
          title: `1. ${agentName} 주 · 백업 담당자 배정 확인`,
          desc: isLoki ? "Loki 자율 운영 예외(실행 시 담당자 승인 필수) 확인" : `주 담당: ${primDisp} · 백업: ${bkpDisp}`,
          done: isLoki || (Boolean(a && a.stewardMeasured) && !primMissing)
        },
        {
          id: "c2",
          title: "2. 단독 담당 위험(1인 집중) 보완 점검",
          desc: isLoki
            ? "자율 운영 예외 대상(상시 백업 배정 제외)"
            : primMissing
              ? "주 담당자 및 백업 담당자 지정 필요"
              : (hasBackupGap ? `보완 필요 항목 ${Math.max(1, warnFindings.length)}건 확인 · 백업 지정 필요` : "주·백업 2인 체계 확보 확인"),
          done: isLoki || (!primMissing && !hasBackupGap)
        },
        {
          id: "c3",
          title: "3. 최근 활동 · 미해결 작업 인계 확인",
          desc: a && typeof a.liveEventCount === "number" ? `누적 기록 ${a.liveEventCount.toLocaleString()}건 · ${a.incidentLabel || "대기"}` : "최근 활동 이력 확인",
          done: false
        },
        {
          id: "c4",
          title: "4. 미응답 시 비상 연락 기준 확인",
          desc: `${(a && a.sla) || "15분 내 2차 호출"} · 권한 분리(실행 권한 미부여) 유지`,
          done: false
        }
      ];
    }

    function getChecksForAgent(agentName) {
      if (!hoState.checksByAgent[agentName] || !Array.isArray(hoState.checksByAgent[agentName])) {
        hoState.checksByAgent[agentName] = buildDefaultChecksForAgent(agentName);
      }
      return hoState.checksByAgent[agentName];
    }

    function renderHoDirtyBar() {
      const bar = document.getElementById("hoDirtyBar");
      const lbl = document.getElementById("hoDirtyCountLabel");
      const pre = document.getElementById("hoYamlPreview");
      const entries = Object.entries(hoState.overrides || {});
      if (!bar) return;
      bar.hidden = entries.length === 0;
      if (lbl) lbl.textContent = `수정 미리보기 ${entries.length}건`;
      if (pre) {
        const lines = ["agents:"];
        entries.forEach(([nm, ov]) => {
          lines.push(`  - name: ${nm}`);
          lines.push(`    primary: ${JSON.stringify(ov.primary || "")}`);
          if (ov.backup) lines.push(`    backup: ${JSON.stringify(ov.backup)}`);
          lines.push(`    escalation: ${JSON.stringify(ov.sla || "")}`);
        });
        const rawYaml = lines.join("\n");
        pre.dataset.rawYaml = entries.length > 0 ? rawYaml : "";
        pre.replaceChildren(createAgentCodeBlock(rawYaml, "yaml", "담당자 변경안 미리보기"));
      }
    }

    function applyHoOverridesFromStorage() {
      const saved = loadHoPersistedState();
      if (!saved) {
        hoState.overrides = {};
        renderHoDirtyBar();
        return;
      }
      if (saved.memos && typeof saved.memos === "object") {
        Object.assign(hoState.memos, saved.memos);
      }
      if (saved.checksByAgent && typeof saved.checksByAgent === "object") {
        Object.entries(saved.checksByAgent).forEach(([nm, savedItems]) => {
          if (!AGENT_MAP[nm] || !Array.isArray(savedItems)) return;
          const doneById = new Map(savedItems.map((it) => [String(it?.id || ""), Boolean(it?.done)]));
          const fresh = buildDefaultChecksForAgent(nm);
          fresh.forEach((it) => {
            if (doneById.has(String(it.id || ""))) {
              it.done = doneById.get(String(it.id || ""));
            }
          });
          hoState.checksByAgent[nm] = fresh;
        });
      }
      if (saved.overrides && typeof saved.overrides === "object") {
        hoState.overrides = JSON.parse(JSON.stringify(saved.overrides));
        Object.entries(hoState.overrides).forEach(([nm, ov]) => {
          const a = AGENT_MAP[nm];
          if (!a || !ov) return;
          a.stewardMeasured = true;
          a.isPlaceholderSteward = false;
          a.primary = ov.primary || a.primary;
          a.backup = ov.backup != null ? ov.backup : a.backup;
          a.sla = ov.sla || a.sla;
          a.proposal = true;
        });
      }
      if (saved.lastSaved) hoState.lastSaved = saved.lastSaved;
      renderHoDirtyBar();
    }

    function isBusFactorRiskAgent(a) {
      if (!a) return false;
      if (a.name === "Loki" || a.isAutonomousOnly) return false;
      if (isLiveModeNow() && !a.stewardMeasured) return false;
      if (isPrimaryUnassignedAgent(a)) return false;
      return !a.backup;
    }

    function openHandoverEditFor(nm) {
      const a = AGENT_MAP[nm];
      if (!a) return;
      const box = document.getElementById("hoEditBox");
      if (hoState.editing === nm && box && !box.hidden) {
        hoState.editing = null;
        box.hidden = true;
        box.removeAttribute("data-editing-agent");
        renderHandoverTable();
        showLocalToast(`${a.name} 담당자 편집 폼을 닫았습니다.`);
        return;
      }
      hoState.editing = nm;
      hoState.target = nm;
      Sel.syncIfActive("handover", a.id);
      const title = document.getElementById("hoEditTitle");
      const note = document.getElementById("hoEditInvariantNote");
      const pInp = document.getElementById("hoEditPrimary");
      const bInp = document.getElementById("hoEditBackup");
      const sSel = document.getElementById("hoEditSla");
      if (title) title.textContent = `${a.name} (${a.shortRole}) 담당자 변경안 미리보기`;
      if (note) {
        note.textContent = a.name === "Loki"
          ? "Loki 자율 예외 규칙: 카오스 검증 제안은 항상 담당자 승인을 거쳐야 하며 상시 도메인 소유자를 강제하지 않습니다. 변경 사항은 미리보기로만 기록되며 실행 권한을 부여하지 않습니다."
          : `${a.name} 책임 연결 전용 · 담당자 변경은 실행 권한을 부여하지 않으며 거버넌스 변경 제안 미리보기로 기록됩니다.`;
      }
      if (pInp) {
        const isPlaceholderPrimary = !a.primary || a.isPlaceholderSteward || String(a.primary).startsWith("미지정") || a.primary === "미측정";
        pInp.value = ((isLiveModeNow() && !a.stewardMeasured) || isPlaceholderPrimary) ? "" : a.primary;
      }
      if (bInp) bInp.value = a.backup || "";
      if (sSel) {
        const hasOpt = Array.from(sSel.options).some((o) => o.value === a.sla);
        if (hasOpt) sSel.value = a.sla;
        else if (sSel.options.length > 0) sSel.selectedIndex = 0;
      }
      if (box) {
        box.hidden = false;
        box.setAttribute("data-editing-agent", a.name);
        box.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
      }
      renderHandoverTable();
      renderHandoverChecklist();
      pInp?.focus();
      showLocalToast(`${a.name} 담당자 편집 폼을 열었습니다 (권한 변경 없음).`);
    }

    function renderHandoverTable() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || hoState.measured;
      const q = hoState.q.trim().toLowerCase();
      const isPrimaryUnassigned = (a) => isPrimaryUnassignedAgent(a);
      const assignableTotal = AGENTS.filter((a) => a.name !== "Loki" && !a.isAutonomousOnly).length;
      const assignedTotal = AGENTS.filter((a) => Boolean(!isPrimaryUnassigned(a) && !a.isAutonomousOnly && a.name !== "Loki")).length;
      const unassignedAgents = measured
        ? AGENTS.filter((a) => a.name !== "Loki" && !a.isAutonomousOnly && isPrimaryUnassigned(a))
        : [];
      if (measured && unassignedAgents.length > 0 && window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
        const sig = unassignedAgents.map((a) => a.name).join(",");
        if (hoState.lastNotifiedUnassignedSig !== sig) {
          hoState.lastNotifiedUnassignedSig = sig;
          try {
            window.fdaiNotifications.push({
              id: `agents-unassigned-${sig}`,
              level: "warning",
              title: `미배정 에이전트 담당자 ${unassignedAgents.length}건 감지`,
              body: `주 담당자 미배정: ${unassignedAgents.map((a) => a.name).join(", ")}`,
              href: "/agents/handover?filter=unassigned"
            });
          } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        }
      }
      const assignedEl = document.getElementById("hoStatAssigned");
      if (assignedEl) assignedEl.textContent = measured ? `${assignedTotal} / ${assignableTotal}` : "미측정";
      const unassignedEl = document.getElementById("hoStatUnassigned");
      if (unassignedEl) unassignedEl.textContent = measured ? `${unassignedAgents.length}명` : "미측정";
      const riskTotal = AGENTS.filter((a) => isBusFactorRiskAgent(a)).length;
      const riskEl = document.getElementById("hoStatRisk");
      if (riskEl) riskEl.textContent = measured ? `${riskTotal}명` : "미측정";

      const quickUnBtn = document.getElementById("hoQuickUnassigned");
      const isUnassignedFilter = hoState.filter === "unassigned";
      if (quickUnBtn) {
        quickUnBtn.classList.toggle("is-active", isUnassignedFilter);
        quickUnBtn.setAttribute("aria-pressed", String(isUnassignedFilter));
      }
      const quickBtn = document.getElementById("hoQuickBusFactor");
      const isRiskFilter = hoState.filter === "risk";
      if (quickBtn) {
        quickBtn.classList.toggle("is-active", isRiskFilter);
        quickBtn.setAttribute("aria-pressed", String(isRiskFilter));
      }

      const setupNoticeEl = document.getElementById("hoSetupNoticeBar");
      if (setupNoticeEl) {
        const showNotice = liveMode && measured && (unassignedAgents.length > 0 || hoState.identityHealthStatus === "not_configured" || hoState.maintainersUnassigned);
        setupNoticeEl.hidden = !showNotice;
        if (showNotice) {
          const parts = [];
          if (hoState.identityHealthStatus === "not_configured") parts.push("신원 디렉터리 미연동");
          if (hoState.maintainersUnassigned) parts.push("플랫폼 관리자 미지정");
          if (unassignedAgents.length > 0) parts.push(`담당자 미배정 ${unassignedAgents.length}/${assignableTotal}명`);
          setupNoticeEl.replaceChildren(
            createEl("span", null,
              createEl("strong", { text: "초기 기본 상태 안내: " }),
              document.createTextNode(`${parts.join(" · ")}. 행의 '담당자 지정'을 눌러 변경안을 작성·복사한 뒤 운영 설정에 반영하세요.`)
            )
          );
        }
      }

      const rows = AGENTS.filter((a) => {
        if (hoState.agent !== "all" && a.name !== hoState.agent) return false;
        if (!["all", "risk", "unassigned", "safe", "proposal"].includes(hoState.filter) && a.status !== hoState.filter) return false;
        const isRisk = isBusFactorRiskAgent(a);
        const isUnassigned = a.name !== "Loki" && !a.isAutonomousOnly && isPrimaryUnassigned(a);
        if (hoState.filter === "risk" && !isRisk) return false;
        if (hoState.filter === "unassigned" && (!measured || !isUnassigned)) return false;
        if (hoState.filter === "safe" && (!measured || isRisk || isUnassigned || a.name === "Loki" || a.isAutonomousOnly)) return false;
        if (hoState.filter === "proposal" && !a.proposal) return false;
        if (!q) return true;
        return `${a.name} ${a.shortRole} ${a.primary} ${a.backup} ${a.sla}`.toLowerCase().includes(q);
      });
      // Click-column sorting (R043)
      if (hoState.sortKey) {
        const dir = hoState.sortDir === "desc" ? -1 : 1;
        rows.sort((x, y) => {
          const val = (a) => {
            if (hoState.sortKey === "agent") return a.name;
            if (hoState.sortKey === "primary") return a.primary || "";
            if (hoState.sortKey === "backup") return a.backup || "";
            if (hoState.sortKey === "risk") return isPrimaryUnassignedAgent(a) ? "0" : isBusFactorRiskAgent(a) ? "1" : ((a.name === "Loki" || a.isAutonomousOnly) ? "2" : "3");
            if (hoState.sortKey === "sla") return a.sla || "";
            return a.name;
          };
          return String(val(x)).localeCompare(String(val(y)), "ko") * dir;
        });
      }
      hoState.lastRenderedRows = rows;
      setAgentButtonAvailable("hoExportCsvBtn", measured && rows.length > 0, measured ? "현재 필터에 해당하는 담당자 매핑이 없습니다." : "담당자 매핑의 실측 데이터가 없어 내보낼 수 없습니다.");
      const hoResetBtn = document.getElementById("hoFilterResetBtn");
      if (hoResetBtn) {
        const activeCnt = (hoState.filter !== "all" ? 1 : 0) + (hoState.q.trim() ? 1 : 0) + (hoState.agent !== "all" ? 1 : 0);
        hoResetBtn.hidden = activeCnt === 0;
        if (activeCnt > 0) hoResetBtn.textContent = `필터 ${activeCnt}개 해제 ×`;
      }

      const summaryEl = document.getElementById("hoFilterSummary");
      if (summaryEl) {
        if (!measured) {
          setBadgeTextSafe(summaryEl, "neutral", "실측 대기 · 담당자 현황 수집 전");
        } else {
          const filterLabel = hoState.filter === "unassigned"
            ? `미배정 필터: ${rows.length} / ${assignableTotal}명`
            : hoState.filter === "risk"
              ? `단독 담당(1인) 필터: ${rows.length} / ${assignableTotal}명`
              : hoState.filter === "safe"
                ? `2인 완비: ${rows.length} / ${assignableTotal}명`
                : hoState.filter === "proposal"
                  ? `변경 제안 대기: ${rows.length} / ${AGENTS.length}명`
                  : `표시 ${rows.length} / ${AGENTS.length}명 · 미배정 ${unassignedAgents.length}명 · 단독 ${riskTotal}명 · 예외 1명`;
          setBadgeTextSafe(summaryEl, (isRiskFilter || isUnassignedFilter) ? "sre" : "neutral", filterLabel);
        }
      }

      const tb = document.getElementById("hoTableBody");
      if (!tb) return;
      const frag = document.createDocumentFragment();
      if (rows.length === 0) {
        frag.appendChild(createEl("tr", null,
          createEl("td", { attrs: { colspan: "6" }, style: "padding:14px" },
            createEmptyStateEl({
              title: measured ? "조건에 일치하는 담당자 매핑이 없습니다." : "수집된 담당자 매핑 데이터가 없습니다 (미측정)",
              desc: measured ? "검색어 또는 필터를 초기화해 15개 에이전트 전체를 확인하세요." : humanizeErrorReason(panelLastError.handover),
              actionLabel: measured ? "필터 초기화" : "",
              onAction: measured ? () => document.getElementById("hoFilterResetBtn")?.click() : null,
              retryPanelId: !measured ? "handover" : ""
            })
          )
        ));
      } else {
        rows.forEach((a) => {
          const isRisk = isBusFactorRiskAgent(a);
          const isEditing = hoState.editing === a.name;
          const rowMeasured = !liveMode || a.stewardMeasured;

          // Badge diet: calm muted text in Backup column; semantic badge localized strictly in status column
          const isLokiRow = a.name === "Loki" || a.isAutonomousOnly;
          const backupCell = !rowMeasured
            ? createEl("span", { style: "color:var(--cs-text-soft)", text: isLokiRow ? "플랫폼 관리자" : "미측정" })
            : a.backup
              ? document.createTextNode(a.backup)
              : createEl("span", {
                  style: "color:var(--cs-text-soft)",
                  text: isLokiRow ? "플랫폼 관리자 (비상 연락)" : "미배정"
                });

          const isUnassignedPrimary = rowMeasured && isPrimaryUnassignedAgent(a);
          const isExpiringSoon = rowMeasured && Boolean(a.reviewDueSoon || a.expiringSoon || (typeof a.reviewDaysLeft === "number" && a.reviewDaysLeft <= 7));
          const riskCell = isLokiRow
            ? createBadgeEl("human", "자율 예외")
            : !rowMeasured
              ? createStatusInlineEl("neutral", "미측정")
              : isUnassignedPrimary
                ? createBadgeEl("sre", "담당자 미배정")
                : isExpiringSoon
                  ? createBadgeEl("human", "만료 임박")
                  : isRisk
                    ? createBadgeEl("sre", "단독 담당(1인)")
                    : createStatusInlineEl("live", "2인 완비");

          const hasOverride = Boolean(hoState.overrides && hoState.overrides[a.name]);
          const isSelectedRow = hoState.editing === a.name || hoState.target === a.name;
          const tr = createEl("tr", {
            className: isSelectedRow ? "ag-table-row-active is-selected" : "",
            attrs: { "data-ho-row": a.name, "data-item-id": a.id, "aria-selected": String(isSelectedRow), tabindex: "0" },
            style: "cursor:pointer",
            onClick: (ev) => {
              if (ev.target instanceof Element && ev.target.closest("button")) return;
              hoState.target = a.name;
              Sel.syncIfActive("handover", a.id);
              renderHandoverTable();
              renderHandoverChecklist();
            }
          },
            createEl("td", null,
              createEl("div", { style: "display:flex;align-items:center;gap:8px" },
                createIconEl(a.name),
                createEl("div", null,
                  createEl("strong", { style: "display:block", text: a.name }),
                  createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: a.shortRole })
                )
              )
            ),
            createEl("td", null,
              !rowMeasured
                ? createEl("span", { style: "color:var(--cs-text-soft)", text: "미측정" })
                : isLokiRow
                  ? createEl("span", { style: "color:var(--cs-text-soft)", text: "자율 운영 (예외)" })
                  : isUnassignedPrimary
                    ? createEl("span", { style: "color:var(--cs-text-soft)", text: "미배정" })
                    : createEl("strong", { text: a.primary })
            ),
            createEl("td", null, backupCell),
            createEl("td", null, riskCell),
            createEl("td", null,
              createEl("span", { style: "display:block;font-size:12.5px", text: rowMeasured ? a.sla : "-" }),
              !rowMeasured
                ? createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "미측정" })
                : hasOverride
                  ? createEl("span", { style: "font-size:12px;color:var(--sig-live-text);font-weight:600", text: "임시 변경안 저장됨" })
                  : isLokiRow
                    ? createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "실행 시 담당자 승인 필수" })
                    : isUnassignedPrimary
                      ? createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "주·백업 담당자 지정 필요" })
                      : isRisk
                        ? createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "백업 담당자 보완 권장" })
                        : createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "정상 배정" })
            ),
            createEl("td", null,
              createEl("button", {
                type: "button",
                className: `cs-btn cs-btn-sm${isEditing ? " is-active" : ""}`,
                text: isEditing ? "편집 닫기" : (isUnassignedPrimary ? "담당자 지정" : "담당자 수정"),
                attrs: { "data-ho-edit": a.name, "aria-expanded": isEditing ? "true" : "false", "aria-label": `${a.name} ${isEditing ? "담당자 편집 닫기" : (isUnassignedPrimary ? "담당자 지정" : "담당자 수정")}` }
              })
            )
          );
          frag.appendChild(tr);
        });
      }
      tb.replaceChildren(frag);
      renderHoDirtyBar();
      applyDomainI18nSync(document.querySelector('[data-panel-id="handover"]'));
    }

    document.getElementById("hoTableBody")?.addEventListener("click", (e) => {
      const btn = e.target instanceof Element ? e.target.closest("[data-ho-edit]") : null;
      if (!btn) return;
      const nm = btn.getAttribute("data-ho-edit") || "Odin";
      openHandoverEditFor(nm);
    });

