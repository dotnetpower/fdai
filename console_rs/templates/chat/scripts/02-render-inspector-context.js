    function renderInspectorContext(ctxData) {
      if (!ctxData) return;
      state.lastContext = ctxData;
      const measured = ctxData.measurement_state === "measured";
      const ctxModeBadge = document.getElementById("inspCtxModeBadge");
      const ctxTime = document.getElementById("inspCtxTime");
      const readySummary = document.getElementById("inspReadySummary");
      const techMetaPre = document.getElementById("inspTechMetaPre");
      const inspBodyEl = document.querySelector(".cd-insp-body");
      const prevInspScrollTop = inspBodyEl ? inspBodyEl.scrollTop : 0;

      const normalizedSummary = ctxData.summary || (ctxData.counts && typeof ctxData.counts === "object"
        ? {
            ontology_resources_total: ctxData.counts.ontology_resources,
            ontology_links_total: ctxData.counts.ontology_links,
            open_incidents: ctxData.counts.active_incidents,
            hil_pending: ctxData.counts.hil_pending,
            audits_total: ctxData.counts.audit_log,
          }
        : null);
      if (normalizedSummary) {
        applyMetricsToWelcome(normalizedSummary, { silent: Boolean(welcomeHeroEl?.hidden || isUserInteractingInChat()) });
      }

      const isSourceHealthy = (s) => {
        if (!s || typeof s !== "object") return false;
        if (s.healthy === true) return true;
        const st = String(s.status || s.state || "").toLowerCase();
        return st === "ready" || st === "measured" || st === "connected" || st === "ok" || st === "healthy";
      };

      const sources = Array.isArray(ctxData.sources) ? ctxData.sources : [];
      const lineageNodes = Array.isArray(ctxData.lineage_preview?.nodes) && ctxData.lineage_preview.nodes.length
        ? ctxData.lineage_preview.nodes
        : Array.isArray(ctxData.grounded_resources)
        ? ctxData.grounded_resources.slice(0, 8).map((r) => ({
            id: r.id,
            name: r.short_name || r.name || r.id,
            label: r.short_name || r.name || r.id,
            kind: r.object_type || r.kind || r.type || "Resource",
            relation: r.location || "",
          }))
        : [];
      const audits = Array.isArray(ctxData.recent_audits) ? ctxData.recent_audits : [];
      const nextCtxSig = JSON.stringify([
        chatIsEn(),
        isLiveMode(),
        measured,
        state.selectedNode,
        ctxData.source || "",
        sources.map((s) => [s.label || s.name || "", s.status || s.state || "", Boolean(s.healthy)]),
        lineageNodes.map((n) => n.id || n.name || ""),
        audits.slice(0, 6).map((a) => a.seq || a.id || a.created_at || ""),
      ]);
      const rawObsIso = ctxData.observed_at || ctxData.server_time || ctxData.latest_audit_at || "";
      const nextTimeText = formatKstTime(rawObsIso);
      if (ctxTime) {
        if (rawObsIso) {
          ctxTime.setAttribute("data-ts-iso", String(rawObsIso));
          ctxTime.setAttribute("datetime", String(rawObsIso));
          ctxTime.setAttribute("data-fdai-reltime", String(rawObsIso));
        }
        if (ctxTime.textContent !== nextTimeText) ctxTime.textContent = nextTimeText;
        window.fdaiRefreshReltime?.();
      }
      if (nextCtxSig === state.contextSignature) return;
      state.contextSignature = nextCtxSig;

      if (ctxModeBadge) {
        const nextModeText = isLiveMode() ? (measured ? "Live · 실측" : "Live · 미측정") : "Sample";
        if (ctxModeBadge.textContent !== nextModeText) ctxModeBadge.textContent = nextModeText;
      }
      if (inspCtxSourceEl) {
        const nextSrcText = formatSourceScopeKo(ctxData.source, measured);
        if (inspCtxSourceEl.textContent !== nextSrcText) inspCtxSourceEl.textContent = nextSrcText;
      }
      const counts = ctxData.counts && typeof ctxData.counts === "object" ? ctxData.counts : null;
      const setKpi = (id, val, suffix) => {
        const node = document.getElementById(id);
        if (!node) return;
        if (val != null && Number.isFinite(Number(val))) {
          node.textContent = formatChatNum(Number(val)) + (suffix || "");
        } else {
          node.textContent = chatT("미측정", "Not measured");
        }
      };
      setKpi("inspKpiRes", counts ? (counts.resource_instances ?? counts.ontology_resources) : null, chatIsEn() ? "" : "개");
      setKpi("inspKpiInc", counts ? counts.active_incidents : null, chatIsEn() ? "" : "건");
      setKpi("inspKpiHil", counts ? counts.hil_pending : null, chatIsEn() ? "" : "건");
      const connNode = document.getElementById("inspKpiConn");
      if (connNode) {
        connNode.textContent = counts && counts.connectivity_pct != null && Number.isFinite(Number(counts.connectivity_pct))
          ? Number(counts.connectivity_pct).toFixed(1) + "%"
          : chatT("미측정", "Not measured");
      }

      const subListEl = document.getElementById("inspSubList");
      if (subListEl) {
        const subs = Array.isArray(ctxData.subscriptions) ? ctxData.subscriptions : [];
        const subFrag = document.createDocumentFragment();
        subs.forEach((sub) => {
          const chip = el("a", "cd-insp-sub-chip", String(sub.label || sub.masked || sub.id || ""));
          chip.href = sub.id ? "/overview/resources?sub=" + encodeURIComponent(String(sub.id)) : "/overview/resources";
          chip.setAttribute("data-action-surface", "navigate");
          chip.setAttribute("data-ut-tip", String(sub.label || sub.masked || ""));
          subFrag.appendChild(chip);
        });
        subListEl.replaceChildren(subFrag);
      }
      syncInspectorFocusResource();

      if (techMetaPre) {
        const summaryLines = [
          "scope: " + (scopeLabelEl?.textContent || state.selectedNode || "active-scope"),
          "connection: " + formatSourceScopeKo(ctxData.source, measured),
          "subscriptions: " + (Array.isArray(ctxData.subscriptions) ? ctxData.subscriptions.length : 0),
          "latest_audit_seq: " + (ctxData.latest_audit_seq != null ? "#" + ctxData.latest_audit_seq : "not_measured"),
        ].join("\n");
        techMetaPre.replaceChildren(createChatCodeBlock(summaryLines, "yaml", chatT("연결 요약", "Connection summary")));
      }

      const okCount = sources.filter(isSourceHealthy).length;
      if (readySummary) {
        readySummary.textContent = sources.length > 0 ? okCount + " / " + sources.length + " 정상" : "미측정";
      }

      if (readinessGridEl) {
        const frag = document.createDocumentFragment();
        if (!sources.length) {
          frag.appendChild(el("div", "cs-empty-state cd-empty-compact is-left", "데이터 소스 상태가 아직 측정되지 않았습니다."));
        } else {
          sources.forEach((src) => {
            const btn = el("button", "cd-insp-item-btn");
            btn.type = "button";
            btn.setAttribute("data-action-surface", "sidebar");
            const srcLabel = String(src.label || src.name || "소스");
            const srcDetail = String(
              (chatIsEn() ? src.detail || src.detail_ko : src.detail_ko || src.detail) ||
                src.note ||
                "",
            );
            btn.setAttribute("data-ut-tip", srcDetail ? srcLabel + " · " + srcDetail : srcLabel);
            const top = el("div", "cd-insp-item-top");
            const srcTitleEl = el("span", "", srcLabel);
            srcTitleEl.setAttribute("data-ut-tip", srcLabel);
            top.appendChild(srcTitleEl);
            const isOk = isSourceHealthy(src);
            const statusWrap = el("span", "cd-status-inline");
            statusWrap.appendChild(el("span", "cd-dot-inline" + (isOk ? " is-ok" : "")));
            statusWrap.appendChild(el("span", "", isOk ? "정상" : "대기"));
            top.appendChild(statusWrap);
            btn.appendChild(top);
            if (srcDetail) {
              const subEl = el("div", "cd-insp-item-sub", srcDetail);
              subEl.setAttribute("data-ut-tip", srcDetail);
              btn.appendChild(subEl);
            }
            btn.addEventListener("click", () => {
              openDetailDrawer({
                title: (src.label || src.name || "데이터 소스") + " 준비 상태",
                meta: isOk ? "실측 연결됨" : "미연결 · 대기",
                summary: sanitizeRawVerificationText(srcDetail || "채팅 자료 조회에 사용되는 운영 데이터 소스입니다."),
                kv: [
                  ["상태", isOk ? "정상 응답 중" : "미연결 · 대기"],
                  ["담당 에이전트", String(src.agent || "시스템")],
                  ["측정 방식", measured ? "실측 원장 조회" : "미측정"],
                ],
              });
            });
            frag.appendChild(btn);
          });
        }
        readinessGridEl.replaceChildren(frag);
        if (sources.length && !prefersReducedMotion() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.border === "function") {
          window.fdaiV1Shimmer.border(readinessGridEl);
        }
      }

      const linCountEl = document.getElementById("inspLineageCount");
      const linListEl = document.getElementById("inspLineageList");
      if (linCountEl) linCountEl.textContent = lineageNodes.length > 0 ? lineageNodes.length + "개" : measured ? "0개" : "미측정";
      if (linListEl) {
        const frag = document.createDocumentFragment();
        if (!lineageNodes.length) {
          frag.appendChild(el("div", "cs-empty-state cd-empty-compact is-left", "표시할 계통 노드가 아직 없습니다. 리소스 이름으로 질문해 보세요."));
        } else {
          const humanizeLineageType = (node) => {
            const idLow = String(node.id || "").toLowerCase();
            const rawKind = String(node.kind || node.type || "").trim();
            const kindLow = rawKind.toLowerCase();
            if (idLow.includes("/virtualmachinescalesets/")) return chatT("VM 확장 집합", "VM Scale Set");
            if (idLow.includes("/virtualmachines/")) return chatT("가상 머신", "Virtual Machine");
            if (idLow.includes("/disks/")) return chatT("디스크", "Managed Disk");
            if (idLow.includes("/networkinterfaces/")) return chatT("네트워크 인터페이스", "Network Interface");
            if (idLow.includes("/dbforpostgresql/") || idLow.includes("/flexibleservers/")) return chatT("데이터베이스", "PostgreSQL DB");
            if (idLow.includes("/microsoft.sql/") || idLow.includes("/documentdb/")) return chatT("데이터베이스", "Database");
            if (idLow.includes("/containerapps/") || idLow.includes("/microsoft.app/jobs/")) return chatT("컨테이너 앱", "Container App");
            if (idLow.includes("/managedclusters/")) return chatT("AKS 클러스터", "AKS Cluster");
            if (idLow.includes("/containerregistry/")) return chatT("컨테이너 레지스트리", "Container Registry");
            if (idLow.includes("/keyvault/vaults/")) return chatT("키 볼트", "Key Vault");
            if (idLow.includes("/storageaccounts/")) return chatT("스토리지 계정", "Storage Account");
            if (idLow.includes("/virtualnetworks/")) return chatT("가상 네트워크", "Virtual Network");
            if (idLow.includes("/networksecuritygroups/")) return chatT("네트워크 보안 그룹", "NSG");
            if (idLow.includes("/privateendpoints/")) return chatT("프라이빗 엔드포인트", "Private Endpoint");
            if (idLow.includes("/publicipaddresses/")) return chatT("공용 IP", "Public IP");
            if (idLow.includes("/loadbalancers/")) return chatT("부하 분산기", "Load Balancer");
            if (idLow.includes("/azurefirewalls/")) return chatT("방화벽", "Firewall");
            if (idLow.includes("/routetables/")) return chatT("라우팅 테이블", "Route Table");
            if (idLow.includes("/natgateways/")) return chatT("NAT 게이트웨이", "NAT Gateway");
            if (idLow.includes("/bastionhosts/")) return chatT("배스천 호스트", "Bastion Host");
            if (idLow.includes("/userassignedidentities/")) return chatT("관리 ID", "Managed Identity");
            if (idLow.includes("/eventhub/")) return chatT("이벤트 허브", "Event Hubs");
            if (idLow.includes("/serverfarms/")) return chatT("앱 서비스 플랜", "App Service Plan");
            if (idLow.includes("/staticsites/")) return chatT("정적 웹 앱", "Static Web App");
            if (kindLow === "policyartifact") return chatT("정책 규칙", "Policy Artifact");
            if (kindLow === "rule") return chatT("운영 규칙", "Rule");
            if (kindLow === "actiontype") return chatT("조치 유형", "Action Type");
            if (kindLow === "resourcetype") return chatT("리소스 유형", "Resource Type");
            if (kindLow === "frameworkcontrol") return chatT("통제 항목", "Framework Control");
            if (!rawKind || kindLow === "resource") return chatT("리소스", "Resource");
            const humanized =
              window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function"
                ? window.fdaiV1Humanize.resourceType(rawKind)
                : rawKind;
            return !humanized || humanized.toLowerCase() === "resource" ? chatT("리소스", "Resource") : humanized;
          };
          lineageNodes.forEach((node) => {
            const btn = el("button", "cd-insp-item-btn");
            btn.type = "button";
            btn.setAttribute("data-action-surface", "sidebar");
            const rawNodeLabel = String(node.label || node.name || node.id || "리소스");
            const nodeRel = String(node.relation || node.role || "");
            btn.setAttribute("data-ut-tip", nodeRel ? rawNodeLabel + " · " + nodeRel : rawNodeLabel);
            const top = el("div", "cd-insp-item-top");
            const nodeTitleEl = el("span", "", compactCitationTitle(rawNodeLabel));
            nodeTitleEl.setAttribute("data-ut-tip", rawNodeLabel);
            top.appendChild(nodeTitleEl);
            const typeTxt = humanizeLineageType(node);
            top.appendChild(el("span", "cd-insp-meta-txt", typeTxt));
            btn.appendChild(top);
            if (nodeRel) {
              const subEl = el("div", "cd-insp-item-sub", nodeRel);
              subEl.setAttribute("data-ut-tip", nodeRel);
              btn.appendChild(subEl);
            }
            btn.addEventListener("click", () => {
              const nodeId = String(node.id || node.name || "");
              const nodeTitle = String(node.label || node.name || "계통 리소스");
              openDetailDrawer({
                title: nodeTitle,
                meta: typeTxt,
                summary: "온톨로지 관계 그래프에서 관측된 리소스입니다.",
                kv: [
                  ["유형", typeTxt],
                  ["위치 · 역할", node.relation || node.role || "연결 리소스"],
                ],
                secondaryActions: [
                  {
                    label: chatT("리소스 현황", "Resources"),
                    href: nodeId ? "/overview/resources?item=" + encodeURIComponent(nodeId) : "/overview/resources",
                  },
                  {
                    label: chatT("이 항목으로 질문", "Ask about this item"),
                    onClick: () => prefillChatQuestion(compactCitationTitle(nodeTitle) + " 리소스의 현재 상태와 연결 관계를 점검해 줘"),
                  },
                ],
                actionHref: buildCrossUrl("ontology", nodeId, "/governance/ontology"),
                actionLabel: "구성도 열기",
              });
            });
            frag.appendChild(btn);
          });
        }
        linListEl.replaceChildren(frag);
      }

      const auditListEl = document.getElementById("inspAuditList");
      if (auditListEl) {
        const frag = document.createDocumentFragment();
        if (!audits.length) {
          frag.appendChild(
            el(
              "div",
              "cs-empty-state cd-empty-compact is-left",
              measured ? "최근 감사 활동이 없습니다." : "실측 운영 이력이 아직 연결되지 않았습니다.",
            ),
          );
        } else {
          audits.slice(0, 6).forEach((a) => {
            const btn = el("button", "cd-insp-item-btn");
            btn.type = "button";
            btn.setAttribute("data-action-surface", "sidebar");
            const top = el("div", "cd-insp-item-top");
            const rawAction = a.action || a.action_kind || "";
            const rawTitle =
              a.event_sentence ||
              a.summary ||
              a.display_title ||
              (window.fdaiV1Humanize?.action ? window.fdaiV1Humanize.action(rawAction) : rawAction) ||
              "운영 이력";
            const title = sanitizeRawVerificationText(rawTitle);
            const auditTitleEl = el("span", "", title);
            auditTitleEl.setAttribute("data-ut-tip", title);
            top.appendChild(auditTitleEl);
            top.appendChild(el("span", "cd-insp-meta-txt", formatKstTime(a.created_at || a.timestamp)));
            btn.appendChild(top);
            btn.setAttribute("data-ut-tip", a.target_resource ? title + " · " + a.target_resource : title);
            if (a.target_resource) {
              const subEl = el("div", "cd-insp-item-sub", "대상: " + compactCitationTitle(a.target_resource));
              subEl.setAttribute("data-ut-tip", "대상: " + a.target_resource);
              btn.appendChild(subEl);
            }
            btn.addEventListener("click", () => {
              const auditSummary = sanitizeRawVerificationText(a.detail || a.event_sentence || a.summary || "운영 이력에 기록된 활동입니다.");
              const auditKv = [
                ["기록 시각 (KST)", formatKstTime(a.created_at || a.timestamp)],
                ["대상 리소스", compactCitationTitle(a.target_resource || "활성 범위")],
              ];
              if (a.seq != null) auditKv.push(["이력 번호", "#" + String(a.seq)]);
              openDetailDrawer({
                title: title,
                meta: formatKstTime(a.created_at || a.timestamp),
                summary: auditSummary,
                kv: auditKv,
                secondaryActions: [
                  {
                    label: chatT("이 항목으로 질문", "Ask about this item"),
                    onClick: () => prefillChatQuestion((a.seq != null ? "운영 이력 #" + a.seq : title) + "의 원인 배경과 영향 리소스를 설명해 줘"),
                  },
                ],
                actionHref: buildCrossUrl("audit", a.id || a.seq || "", "/evidence/audit"),
                actionLabel: "운영 이력에서 보기",
              });
            });
            frag.appendChild(btn);
          });
        }
        auditListEl.replaceChildren(frag);
      }
      if (inspBodyEl && prevInspScrollTop > 0) {
        inspBodyEl.scrollTop = prevInspScrollTop;
      }
    }

    function renderInspectorMemory(memData) {
      const countEl = document.getElementById("inspMemoryCount");
      const listEl = document.getElementById("inspMemoryList");
      if (!listEl) return;
      if (!isLiveMode()) {
        if (countEl) countEl.textContent = "Sample 격리";
        listEl.replaceChildren(
          el("div", "cs-empty-state cd-empty-compact is-left", "Sample 시뮬레이션 모드 (실측 DB 격리됨)"),
        );
        return;
      }
      state.lastMemory = memData || null;
      const entries = Array.isArray(memData?.memory?.entries) ? memData.memory.entries : [];
      const nextSig = JSON.stringify([chatIsEn(), entries.map((e) => [e.topic || "", e.version || 0, e.content || ""])]);
      if (nextSig === state.memorySignature && listEl.childElementCount > 0) return;
      state.memorySignature = nextSig;

      const measured = memData && memData.measurement_status === "measured";
      if (countEl) {
        countEl.textContent = entries.length > 0
          ? entries.length + (chatIsEn() ? "" : "건") + (memData?.memory?.version ? " · v" + memData.memory.version : "")
          : measured ? (chatIsEn() ? "0" : "0건") : chatT("미측정", "Not measured");
      }
      const frag = document.createDocumentFragment();
      if (!entries.length) {
        frag.appendChild(
          el(
            "div",
            "cs-empty-state cd-empty-compact is-left",
            measured ? "저장된 활성 운영 메모리가 없습니다." : "운영 메모리가 아직 측정되지 않았습니다.",
          ),
        );
      } else {
        entries.forEach((entry) => {
          const btn = el("button", "cd-insp-item-btn");
          btn.type = "button";
          btn.setAttribute("data-action-surface", "sidebar");
          const topic = String(entry.topic || "운영 메모리");
          const content = sanitizeRawVerificationText(String(entry.content || ""));
          const verTxt = entry.version != null ? "v" + entry.version : "";
          btn.setAttribute("data-ut-tip", topic + (content ? " · " + content : ""));
          const top = el("div", "cd-insp-item-top");
          top.appendChild(el("span", "", topic));
          if (verTxt) top.appendChild(el("span", "cd-insp-meta-txt", verTxt));
          btn.appendChild(top);
          if (content) {
            btn.appendChild(el("div", "cd-insp-item-sub", content));
          }
          btn.addEventListener("click", () => {
            const srcSid = sanitizeSessionPathId(entry.source_session || "");
            const kv = [
              ["주제", topic],
              ["버전", verTxt || "v1"],
            ];
            if (Array.isArray(entry.prior_revisions) && entry.prior_revisions.length) {
              kv.push(["이전 이력", entry.prior_revisions.length + "건"]);
            }
            openDetailDrawer({
              title: topic,
              meta: verTxt ? "활성 운영 메모리 · " + verTxt : "활성 운영 메모리",
              summary: content || "운영 대화에서 축적된 검증 메모리입니다.",
              kv,
              secondaryActions: [
                {
                  label: chatT("이 항목으로 질문", "Ask about this item"),
                  onClick: () => prefillChatQuestion(topic + " 운영 메모리 기준으로 최신 변동 사항을 점검해 줘"),
                },
              ],
              actionHref: srcSid ? "/chat/sessions/" + encodeURIComponent(srcSid) : "",
              actionLabel: "출처 대화 열기",
            });
          });
          frag.appendChild(btn);
        });
      }
      listEl.replaceChildren(frag);
    }

    function showMicroToast(message) {
      if (!microToastEl || !message) return;
      clearTimeout(state.microToastTimer);
      const msgText = String(message);
      microToastEl.textContent = msgText;
      microToastEl.hidden = false;
      window.fdaiAnnounce?.(msgText);
      state.microToastTimer = setTimeout(() => {
        if (microToastEl) microToastEl.hidden = true;
      }, 2200);
    }

    function saveChatPrefs() {
      try {
        const payload = {
          mode: modeSelectEl ? modeSelectEl.value : "operator",
          tier: tierSelectEl ? tierSelectEl.value : "auto",
          busyMode: busyModeEl ? busyModeEl.value : "queue",
          leftCollapsed: Boolean(workspaceEl?.classList.contains("left-collapsed")),
          rightCollapsed: Boolean(workspaceEl?.classList.contains("right-collapsed")),
          activeInspTab: state.activeInspTab || "evidence",
          pinnedIds: Array.isArray(state.pinnedIds) ? state.pinnedIds.slice(0, 32) : [],
        };
        window.localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(payload));
        return true;
      } catch (err) {
        console.warn("Chat preferences could not be saved:", err);
        showMicroToast("브라우저 설정을 저장하지 못했습니다");
        return false;
      }
    }

    function restoreChatPrefs() {
      try {
        const raw = window.localStorage.getItem(PREFS_STORAGE_KEY);
        if (!raw) return;
        const prefs = JSON.parse(raw);
        if (!prefs || typeof prefs !== "object") return;
        if (modeSelectEl && (prefs.mode === "operator" || prefs.mode === "discussion")) {
          modeSelectEl.value = prefs.mode;
        }
        if (tierSelectEl && (prefs.tier === "auto" || prefs.tier === "t1" || prefs.tier === "t2")) {
          tierSelectEl.value = prefs.tier;
        }
        if (busyModeEl && (prefs.busyMode === "queue" || prefs.busyMode === "steer")) {
          busyModeEl.value = prefs.busyMode;
        }
        if (Array.isArray(prefs.pinnedIds)) {
          state.pinnedIds = prefs.pinnedIds.map((x) => String(x)).filter(Boolean);
        }
        if (window.innerWidth > 820 && prefs.leftCollapsed && workspaceEl) {
          workspaceEl.classList.add("left-collapsed");
          document.getElementById("cdToggleLeftBtn")?.setAttribute("aria-pressed", "false");
        }
        if (window.innerWidth > 1280 && prefs.rightCollapsed && workspaceEl) {
          workspaceEl.classList.add("right-collapsed");
          document.getElementById("cdToggleRightBtn")?.setAttribute("aria-pressed", "false");
        }
        if (prefs.activeInspTab === "evidence" || prefs.activeInspTab === "context" || prefs.activeInspTab === "lineage") {
          activateInspectorTab(prefs.activeInspTab, true);
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    }

    function isSessionPinned(id) {
      return state.pinnedIds.includes(String(id || ""));
    }

    function togglePinSession(id) {
      const key = String(id || "");
      if (!key) return;
      const previousPins = state.pinnedIds.slice();
      const idx = state.pinnedIds.indexOf(key);
      if (idx >= 0) {
        state.pinnedIds.splice(idx, 1);
      } else {
        state.pinnedIds.unshift(key);
      }
      if (saveChatPrefs()) {
        showMicroToast(idx >= 0 ? "대화 고정을 해제했습니다" : "대화를 상단에 고정했습니다");
      } else {
        state.pinnedIds = previousPins;
        showMicroToast("대화 고정 변경을 저장하지 못했습니다");
      }
      state.sessionsSignature = "";
      renderSessionList(isLiveMode() ? state.sessions : getFilteredSampleScenarios(), isLiveMode());
    }

    function sortSessionsConsistent(items) {
      return items.slice().sort((a, b) => {
        const aPin = isSessionPinned(a.id) ? 1 : 0;
        const bPin = isSessionPinned(b.id) ? 1 : 0;
        if (aPin !== bPin) return bPin - aPin;
        const aTs = Date.parse(a.updated_at || a.created_at || "") || 0;
        const bTs = Date.parse(b.updated_at || b.created_at || "") || 0;
        if (aTs !== bTs) return bTs - aTs;
        return String(a.id || "").localeCompare(String(b.id || ""));
      });
    }

    function syncActiveFilterBar() {
      if (!activeFilterBarEl || !activeFilterTextEl) return;
      const filterNames = chatIsEn()
        ? { all: "All", user: "My chats", starred: "Starred", recent24h: "Last 24h", incidents: "Incidents", governance: "Governance" }
        : { all: "전체", user: "내 대화", starred: "즐겨찾기", recent24h: "최근 24시간", incidents: "인시던트", governance: "거버넌스" };
      const parts = [];
      if (state.activeFilter && state.activeFilter !== "all") {
        parts.push(chatT("분류: ", "Category: ") + (filterNames[state.activeFilter] || state.activeFilter));
      }
      if (state.searchQuery) {
        const qShort = state.searchQuery.length > 14 ? state.searchQuery.slice(0, 14) + "…" : state.searchQuery;
        parts.push(chatT("검색: \"", "Search: \"") + qShort + "\"");
      }
      if (!parts.length) {
        activeFilterBarEl.hidden = true;
        return;
      }
      activeFilterTextEl.textContent = parts.join(" · ");
      activeFilterBarEl.hidden = false;
    }

    function resetSessionFilters() {
      state.searchQuery = "";
      state.activeFilter = "all";
      if (sessionSearchEl) sessionSearchEl.value = "";
      document.querySelectorAll("#cdFilterPills .cd-filter-pill").forEach((p) => {
        p.classList.toggle("is-active", p.getAttribute("data-filter") === "all");
      });
      syncChatUrlState({ filter: null, search: null }, { push: true });
      syncActiveFilterBar();
      loadSessions(true);
      showMicroToast("검색 · 필터를 초기화했습니다");
      sessionSearchEl?.focus();
    }

    async function flushPendingDelete(useKeepalive) {
      if (!state.pendingDelete) return;
      const pending = state.pendingDelete;
      state.pendingDelete = null;
      clearTimeout(pending.timer);
      untrackChatInterval(pending.interval);
      if (undoBarEl) undoBarEl.hidden = true;
      try {
        const resp = await fetch(CHAT_API.sessions + "/" + encodeURIComponent(pending.id), {
          method: "DELETE",
          keepalive: Boolean(useKeepalive),
        });
        if (!resp.ok) throw new Error("HTTP " + resp.status);
        const result = await resp.json();
        if (result?.deleted !== true) throw new Error("Session deletion was not acknowledged");
        if (!useKeepalive && isLiveMode()) {
          await loadSessions(true);
          showMicroToast(state.sessionsError ? "대화는 삭제되었지만 목록을 갱신하지 못했습니다" : "대화 삭제가 완료되었습니다");
        }
      } catch (err) {
        console.error("Chat session deletion failed:", err);
        if (!useKeepalive && isLiveMode()) {
          if (!state.sessions.some((s) => String(s.id) === pending.id)) {
            state.sessions.splice(Math.min(pending.index, state.sessions.length), 0, pending.item);
          }
          state.sessionsSignature = "";
          renderSessionList(state.sessions, true);
          if (sessionCountEl) sessionCountEl.textContent = state.sessions.length + "건";
          showMicroToast("삭제하지 못했습니다. 대화를 목록에 복원했습니다");
        }
      }
    }

    function scheduleSessionDelete(sessionObj) {
      const id = String(sessionObj?.id || "");
      if (!id) return;
      if (state.pendingDelete) flushPendingDelete();
      const idx = state.sessions.findIndex((x) => String(x.id) === id);
      if (idx < 0) return;
      const wasActive = state.activeSessionId === id;
      const removed = state.sessions.splice(idx, 1)[0];
      if (wasActive) startNewConversation(true);
      state.sessionsSignature = "";
      renderSessionList(state.sessions, true);
      if (sessionCountEl) sessionCountEl.textContent = state.sessions.length + "건";
      const titleShort = String(removed.display_title || removed.title || "대화").slice(0, 16);
      let remainingSec = 5;
      if (undoTextEl) undoTextEl.textContent = "'" + titleShort + "' 삭제 예약 (" + remainingSec + "초 내 취소 가능)";
      if (undoBarEl) undoBarEl.hidden = false;
      const interval = trackChatInterval(setInterval(() => {
        remainingSec = Math.max(1, remainingSec - 1);
        if (undoTextEl && state.pendingDelete && state.pendingDelete.id === id) {
          undoTextEl.textContent = "'" + titleShort + "' 삭제 예약 (" + remainingSec + "초 내 취소 가능)";
        }
      }, 1000));
      const timer = setTimeout(() => {
        flushPendingDelete();
      }, 5000);
      state.pendingDelete = { id, item: removed, index: idx, wasActive, timer, interval };
      showMicroToast("삭제를 예약했습니다. 5초 안에 실행 취소할 수 있습니다");
    }

    undoBtnEl?.addEventListener("click", () => {
      if (!state.pendingDelete) return;
      const pending = state.pendingDelete;
      state.pendingDelete = null;
      clearTimeout(pending.timer);
      untrackChatInterval(pending.interval);
      if (undoBarEl) undoBarEl.hidden = true;
      const insertAt = Math.min(pending.index, state.sessions.length);
      state.sessions.splice(insertAt, 0, pending.item);
      state.sessionsSignature = "";
      renderSessionList(state.sessions, true);
      if (sessionCountEl) sessionCountEl.textContent = state.sessions.length + "건";
      if (pending.wasActive) selectLiveSession(pending.item);
      showMicroToast("대화 삭제를 취소했습니다");
    });

    activeFilterResetEl?.addEventListener("click", resetSessionFilters);

    async function loadSessions(force) {
      syncActiveFilterBar();
      if (!isLiveMode()) {
        renderSampleSessions();
        return;
      }
      if (state.sessionsListAbort) {
        try { state.sessionsListAbort.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.sessionsListAbort = null;
      }
      const ctrl = new AbortController();
      state.sessionsListAbort = ctrl;
      if (sessionListEl) {
        sessionListEl.setAttribute("aria-busy", "true");
        if (!state.sessions.length && !state.sessionsError) {
          sessionListEl.replaceChildren(buildSkeletonStack(4));
        }
      }
      try {
        const params = new URLSearchParams();
        if (state.activeFilter && state.activeFilter !== "all" && state.activeFilter !== "user" && state.activeFilter !== "starred" && state.activeFilter !== "recent24h") {
          params.set("filter", state.activeFilter);
        }
        if (state.searchQuery) params.set("q", state.searchQuery);
        const url = CHAT_API.sessions + (params.toString() ? "?" + params.toString() : "");
        const resp = await fetch(url, { headers: { Accept: "application/json" }, signal: ctrl.signal });
        if (!resp.ok) throw new Error("HTTP " + resp.status);
        const data = await resp.json();
        if (ctrl.signal.aborted) return;
        const rawItems = Array.isArray(data?.sessions) ? data.sessions : [];
        const pendingId = state.pendingDelete ? state.pendingDelete.id : "";
        const qLower = state.searchQuery.toLowerCase();
        const filtered = sortSessionsConsistent(
          rawItems.filter((item) => {
            if (pendingId && String(item.id) === pendingId) return false;
            if (state.activeFilter === "user") {
              if (item.record_kind !== "user_session" && item.record_kind !== "user_chat") return false;
            }
            if (state.activeFilter === "starred") {
              if (!isSessionPinned(item.id)) return false;
            }
            if (state.activeFilter === "recent24h") {
              const ts = Date.parse(item.updated_at || item.created_at || "");
              if (!Number.isFinite(ts) || Date.now() - ts > 86400000) return false;
            }
            if (qLower) {
              const hay = [item.display_title, item.title, item.subtitle, item.display_subtitle, item.id]
                .filter(Boolean)
                .join(" ")
                .toLowerCase();
              if (!hay.includes(qLower)) return false;
            }
            return true;
          }),
        );
        const sig = JSON.stringify(
          filtered.map((s) => [s.id, s.display_title || s.title, s.updated_at, s.turn_count, s.id === state.activeSessionId, isSessionPinned(s.id)]),
        );
        state.sessions = filtered;
        state.sessionsError = false;
        if (sessionCountEl) sessionCountEl.textContent = chatIsEn() ? formatChatNum(filtered.length) : formatChatNum(filtered.length) + "건";
        if (sessionFootStatusEl) {
          sessionFootStatusEl.textContent =
            data.measurement_state === "measured" ? "로컬 DB 실측 연결됨" : "로컬 대화 세션 저장소";
        }
        if (!force && sig === state.sessionsSignature) return;
        state.sessionsSignature = sig;
        renderSessionList(filtered, true);
        await restoreInboundSession();
      } catch (err) {
        if (err && err.name === "AbortError") return;
        state.sessionsError = true;
        if (sessionFootStatusEl) sessionFootStatusEl.textContent = "세션 목록 조회 실패";
        if (sessionListEl) {
          const frag = document.createDocumentFragment();
          const wrap = el("div", "cs-empty-state cd-empty-compact");
          wrap.appendChild(el("span", "", "대화 목록을 잠시 불러오지 못했습니다. 서버 연결을 확인한 뒤 다시 시도해 주세요."));
          const retryBtn = el("button", "cs-btn cs-btn-sm", "다시 시도");
          retryBtn.type = "button";
          retryBtn.setAttribute("data-action-surface", "none");
          retryBtn.setAttribute("data-session-action", "retry");
          wrap.appendChild(retryBtn);
          frag.appendChild(wrap);
          sessionListEl.replaceChildren(frag);
        }
      } finally {
        sessionListEl?.removeAttribute("aria-busy");
        if (state.sessionsListAbort === ctrl) state.sessionsListAbort = null;
      }
    }

    function buildSessionRowNode(s, live) {
      const id = String(s.id || "");
      const isActive = id === state.activeSessionId;
      const pinned = isSessionPinned(id);
      const row = el("div", "cd-session-row" + (isActive ? " is-active" : ""));
      row.setAttribute("role", "listitem");

      const btn = el("button", "cd-session-btn");
      btn.type = "button";
      btn.setAttribute("data-action-surface", "none");
      btn.setAttribute("data-session-action", "select");
      btn.setAttribute("data-session-id", id);
      const rawFullTitle = String(s.display_title || s.title || "운영 대화").trim();
      const titleText = shortResourceId(rawFullTitle);
      btn.title = rawFullTitle;
      btn.setAttribute("data-ut-tip", rawFullTitle);
      const titleSpan = el("span", "cd-session-title");
      titleSpan.setAttribute("data-i18n-skip", "");
      titleSpan.title = rawFullTitle;
      titleSpan.setAttribute("data-ut-tip", rawFullTitle);
      if (state.searchQuery) applySafeHighlightToNode(titleSpan, titleText, state.searchQuery);
      else titleSpan.textContent = titleText;
      btn.appendChild(titleSpan);

      const meta = el("span", "cd-session-meta");
      const rawTs = s.updated_at || s.created_at;
      const timeLabel = live
        ? (rawTs ? formatKstTime(rawTs) : (s.subtitle || s.display_subtitle || "실측 기록"))
        : (s.sub || "Sample");
      const turnText = s.turn_count
        ? (chatIsEn() ? " · " + s.turn_count + (s.turn_count === 1 ? " turn" : " turns") : " · " + s.turn_count + "턴")
        : "";
      const fullMetaTip = (pinned ? chatT("고정 · ", "Pinned · ") : "") + timeLabel + turnText;
      meta.setAttribute("data-ut-tip", fullMetaTip);
      if (pinned) meta.appendChild(document.createTextNode(chatT("고정 · ", "Pinned · ")));
      const timeSpan = el("span", "cd-session-time", timeLabel);
      if (live && rawTs && typeof rawTs === "string") {
        timeSpan.setAttribute("data-live-reltime", rawTs);
        timeSpan.setAttribute("data-ts-iso", rawTs);
        timeSpan.title = timeLabel;
        timeSpan.setAttribute("data-ut-tip", timeLabel);
      }
      meta.appendChild(timeSpan);
      if (turnText) meta.appendChild(document.createTextNode(turnText));
      btn.appendChild(meta);
      row.appendChild(btn);

      if (live) {
        const pinBtn = el("button", "cd-session-pin" + (pinned ? " is-pinned" : ""), pinned ? "★" : "☆");
        pinBtn.type = "button";
        pinBtn.setAttribute("data-action-surface", "none");
        pinBtn.setAttribute("data-session-action", "pin");
        pinBtn.setAttribute("data-session-id", id);
        pinBtn.setAttribute("aria-pressed", String(pinned));
        pinBtn.title = pinned ? chatT("상단 고정 해제", "Unpin from top") : chatT("상단에 고정", "Pin to top");
        pinBtn.setAttribute("aria-label", pinned ? chatT(titleText + " 고정 해제", "Unpin " + titleText) : chatT(titleText + " 상단 고정", "Pin " + titleText + " to top"));
        row.appendChild(pinBtn);
      }

      if (live && (s.record_kind === "user_session" || s.record_kind === "user_chat")) {
        const renameBtn = el("button", "cd-session-rename", "✎");
        renameBtn.type = "button";
        renameBtn.setAttribute("data-action-surface", "none");
        renameBtn.setAttribute("data-session-action", "rename");
        renameBtn.setAttribute("data-session-id", id);
        renameBtn.title = chatT("대화 이름 변경", "Rename chat");
        renameBtn.setAttribute("aria-label", chatT(titleText + " 이름 변경", "Rename " + titleText));
        row.appendChild(renameBtn);

        const delBtn = el("button", "cd-session-del", "×");
        delBtn.type = "button";
        delBtn.setAttribute("data-action-surface", "modal");
        delBtn.setAttribute("data-action-risk", "write");
        delBtn.setAttribute("data-session-action", "delete");
        delBtn.setAttribute("data-session-id", id);
        delBtn.title = chatT("대화 삭제 (5초 내 실행 취소 가능)", "Delete chat (undo within 5s)");
        delBtn.setAttribute("aria-label", chatT(titleText + " 대화 삭제", "Delete chat " + titleText));
        row.appendChild(delBtn);
      }

      return row;
    }

    function syncStarredFilterCount() {
      const starredBtn = document.querySelector('#cdFilterPills .cd-filter-pill[data-filter="starred"]');
      if (!starredBtn) return;
      const cnt = Array.isArray(state.pinnedIds) ? state.pinnedIds.length : 0;
      const base = chatT("즐겨찾기", "Starred");
      starredBtn.textContent = cnt > 0 ? base + " (" + formatChatNum(cnt) + ")" : base;
    }

    function renderSessionList(items, live) {
      syncStarredFilterCount();
      if (!sessionListEl) return;
      const prevListScrollTop = sessionListEl.scrollTop || 0;
      const ordered = sortSessionsConsistent(items);
      const frag = document.createDocumentFragment();
      if (!ordered.length) {
        const wrap = el("div", "cs-empty-state cd-empty-compact");
        const hasFilter = Boolean(state.searchQuery || (state.activeFilter && state.activeFilter !== "all"));
        const msg = !live
          ? state.searchQuery
            ? "‘" + state.searchQuery + "’ 조건에 맞는 예시 시나리오가 없습니다."
            : "조건에 맞는 예시 시나리오가 없습니다."
          : hasFilter
          ? state.searchQuery
            ? "‘" + state.searchQuery + "’ 검색어와 선택한 분류에 맞는 대화가 없습니다."
            : "선택한 분류 조건에 맞는 대화가 없습니다."
          : "아직 저장된 대화가 없습니다. 질문을 보내면 자동으로 기록됩니다.";
        wrap.appendChild(el("span", "", msg));
        if (hasFilter) {
          const resetLabel = state.searchQuery
            ? chatT("검색 초기화", "Reset search")
            : chatT("검색 · 필터 초기화", "Reset filters");
          const resetBtn = el("button", "cs-btn cs-btn-sm", resetLabel);
          resetBtn.type = "button";
          resetBtn.setAttribute("data-session-action", "reset-filter");
          wrap.appendChild(resetBtn);
        }
        frag.appendChild(wrap);
        sessionListEl.replaceChildren(frag);
        return;
      }

      // W2-080: Date bucket grouping (오늘 / 이번 주 / 이전)
      const classifyDateBucket = (s) => {
        const raw = s.updated_at || s.created_at;
        const ts = raw ? Date.parse(raw) : NaN;
        if (!Number.isFinite(ts)) return "older";
        const now = new Date();
        const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
        const weekAgo = startOfToday - 6 * 86400000;
        if (ts >= startOfToday) return "today";
        if (ts >= weekAgo) return "week";
        return "older";
      };
      const appendDateGrouped = (list, isLive) => {
        const buckets = { today: [], week: [], older: [] };
        list.forEach((s) => buckets[classifyDateBucket(s)].push(s));
        const defs = [
          ["today", chatT("오늘", "Today")],
          ["week", chatT("이번 주", "This week")],
          ["older", chatT("이전", "Earlier")],
        ];
        defs.forEach(([key, label]) => {
          if (!buckets[key].length) return;
          frag.appendChild(el("div", "cd-session-date-label", label));
          buckets[key].forEach((s) => frag.appendChild(buildSessionRowNode(s, isLive)));
        });
      };

      if (live && state.activeFilter === "all") {
        const pinnedItems = ordered.filter((s) => isSessionPinned(s.id));
        const unpinned = ordered.filter((s) => !isSessionPinned(s.id));
        const userItems = unpinned.filter((s) => s.record_kind === "user_session" || s.record_kind === "user_chat");
        const refItems = unpinned.filter((s) => s.record_kind !== "user_session" && s.record_kind !== "user_chat");
        if (pinnedItems.length) {
          frag.appendChild(el("div", "cd-session-group-label", "고정된 대화"));
          pinnedItems.forEach((s) => frag.appendChild(buildSessionRowNode(s, true)));
        }
        if (userItems.length) {
          frag.appendChild(el("div", "cd-session-group-label", "내 대화"));
          appendDateGrouped(userItems, true);
        }
        if (refItems.length) {
          frag.appendChild(el("div", "cd-session-group-label", "최근 인시던트 · 운영 참조"));
          const maxVisible = state.showAllRefSessions ? refItems.length : 5;
          refItems.slice(0, maxVisible).forEach((s) => frag.appendChild(buildSessionRowNode(s, true)));
          if (refItems.length > 5) {
            const moreBtn = el(
              "button",
              "cd-session-more-btn",
              state.showAllRefSessions ? "참조 목록 접기" : "더 보기 (+" + (refItems.length - 5) + "건)",
            );
            moreBtn.type = "button";
            moreBtn.setAttribute("data-session-action", "toggle-more");
            frag.appendChild(moreBtn);
          }
        }
        sessionListEl.replaceChildren(frag);
        if (prevListScrollTop > 0) sessionListEl.scrollTop = prevListScrollTop;
        return;
      }

      if (live) appendDateGrouped(ordered, true);
      else ordered.forEach((s) => frag.appendChild(buildSessionRowNode(s, live)));
      sessionListEl.replaceChildren(frag);
      if (prevListScrollTop > 0) sessionListEl.scrollTop = prevListScrollTop;
    }

    // Event delegation for entire left session list (zero per-row listeners)
    sessionListEl?.addEventListener("click", (ev) => {
      const target = ev.target instanceof Element ? ev.target.closest("[data-session-action]") : null;
      if (!target) return;
      const action = target.getAttribute("data-session-action");
      const id = target.getAttribute("data-session-id") || "";
      if (action === "retry") {
        loadSessions(true);
        return;
      }
      if (action === "reset-filter") {
        resetSessionFilters();
        return;
      }
      if (action === "toggle-more") {
        state.showAllRefSessions = !state.showAllRefSessions;
        renderSessionList(state.sessions, true);
        return;
      }
      if (action === "pin") {
        ev.stopPropagation();
        togglePinSession(id);
        return;
      }
      if (action === "rename") {
        ev.stopPropagation();
        const found = state.sessions.find((x) => String(x.id) === id);
        if (!found) return;
        const currentTitle = String(found.display_title || found.title || "").trim();
        let titleInput = null;
        openDetailDrawer({
          title: chatT("대화 이름 변경 확인", "Rename conversation"),
          summary: chatT(
            "선택한 대화의 표시 제목만 변경합니다. 대화 이력은 그대로 유지됩니다.",
            "Updates only the display title for this conversation. Message history is preserved.",
          ),
          confirmActionLabel: chatT("이름 변경 적용", "Save new title"),
          onConfirmAction: async () => {
            if (state.renamingSessionId === id) return;
            const nextTitle = String(titleInput?.value || "").trim().slice(0, 80);
            if (!nextTitle) {
              showMicroToast(chatT("대화 제목을 입력해 주세요", "Please enter a chat title"));
              return;
            }
            state.renamingSessionId = id;
            try {
              const resp = await fetch(CHAT_API.sessions + "/" + encodeURIComponent(id), {
                method: "PATCH",
                headers: { "Content-Type": "application/json", Accept: "application/json" },
                body: JSON.stringify({ title: nextTitle }),
              });
              if (!resp.ok) throw new Error("HTTP " + resp.status);
              const result = await resp.json();
              if (result?.renamed !== true) throw new Error("Rename not acknowledged");
              const savedTitle = String(result.title || nextTitle);
              found.title = savedTitle;
              found.display_title = savedTitle;
              if (state.activeSessionId === id) {
                if (stageTitleEl) { stageTitleEl.textContent = shortResourceId(savedTitle); stageTitleEl.title = String(savedTitle || ""); }
                syncInspectorSessionSummary(savedTitle);
              }
              state.sessionsSignature = "";
              renderSessionList(state.sessions, true);
              showMicroToast(chatT("대화 이름을 변경했습니다", "Renamed conversation"));
            } catch (err) {
              console.warn("Chat session rename failed:", err);
              showMicroToast(chatT("대화 이름을 변경하지 못했습니다", "Could not rename conversation"));
            } finally {
              if (state.renamingSessionId === id) state.renamingSessionId = null;
            }
          },
        });
        if (drawerBodyEl) {
          const lbl = el("label", "drawer-kv-k", chatT("새 대화 제목", "New chat title"));
          lbl.htmlFor = "cdRenameSessionInput";
          titleInput = el("input", "cs-input");
          titleInput.id = "cdRenameSessionInput";
          titleInput.type = "text";
          titleInput.maxLength = 80;
          titleInput.value = currentTitle;
          titleInput.addEventListener("keydown", (kev) => {
            if (kev.key === "Enter") {
              kev.preventDefault();
              document.getElementById("cdConfirmAction")?.click();
            }
          });
          const confirmBtn = document.getElementById("cdConfirmAction");
          if (confirmBtn && confirmBtn.parentNode === drawerBodyEl) {
            drawerBodyEl.insertBefore(lbl, confirmBtn);
            drawerBodyEl.insertBefore(titleInput, confirmBtn);
          } else {
            drawerBodyEl.append(lbl, titleInput);
          }
          titleInput.focus();
          titleInput.select();
        }
        return;
      }
      if (action === "delete") {
        ev.stopPropagation();
        const found = state.sessions.find((x) => String(x.id) === id);
        if (found) {
          openDetailDrawer({
            title: "대화 삭제 확인",
            summary: "'" + (found.display_title || found.title || "선택한 대화") + "'의 저장된 이력을 삭제합니다. 확인 후 5초 동안 실행 취소할 수 있습니다.",
            confirmActionLabel: "이 대화 삭제 예약",
            onConfirmAction: () => {
              if (!isLiveMode() || !state.sessions.some((s) => String(s.id) === id)) {
                showMicroToast("선택한 대화 상태가 변경되었습니다. 다시 확인해 주세요");
                return;
              }
              scheduleSessionDelete(found);
            },
          });
        }
        return;
      }
      if (action === "select") {
        if (isLiveMode()) {
          const found = state.sessions.find((x) => String(x.id) === id);
          if (found) selectLiveSession(found);
        } else {
          const sc = getSampleScenarios().find((x) => String(x.id) === id);
          if (sc) selectSampleScenario(sc);
        }
      }
    });

    function purgeLiveWaitCards() {
      turnsContainerEl?.querySelectorAll(".cd-live-wait-card").forEach((node) => node.remove());
    }

    async function selectLiveSession(sessionObj, opts) {
      const id = decodeSessionDeepId(sessionObj?.id || "");
      if (!id) return;
      const fromHistory = Boolean(opts && opts.fromHistory);
      // R050: Cancel any active stream or previous session turn fetch before switching sessions
      state.streamSeq += 1;
      purgeLiveWaitCards();
      if (state.streaming || state.abortController) {
        state.steerNext = null;
        state.stopRequested = false;
        const prevCtrl = state.abortController;
        state.abortController = null;
        state.streaming = false;
        if (prevCtrl) {
          try { prevCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        }
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
          window.fdaiV1Shimmer.markStreaming(stageStatusBadgeEl, false);
          if (inspTrajTimelineEl) window.fdaiV1Shimmer.markStreaming(inspTrajTimelineEl, false);
        }
        if (state.prevStageStatus) {
          setStageStatus(state.prevStageStatus.label, state.prevStageStatus.tone, true);
        }
      }
      if (state.promptQueue.length) {
        state.promptQueue = [];
        state.queuePaused = false;
        renderQueueBar();
      }
      if (stopBtnEl) stopBtnEl.hidden = true;
      if (busyModeEl) busyModeEl.hidden = true;
      if (state.sessionTurnsAbort) {
        try { state.sessionTurnsAbort.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.sessionTurnsAbort = null;
      }
      const myLoadSeq = ++state.sessionLoadSeq;
      const ctrl = new AbortController();
      state.sessionTurnsAbort = ctrl;

      state.activeSessionId = id;
      const displayTitle = shortResourceId(sessionObj.display_title || sessionObj.title || "운영 대화");
      if (stageTitleEl) { stageTitleEl.textContent = displayTitle; stageTitleEl.title = displayTitle; }
      syncInspectorSessionSummary(
        displayTitle,
        sessionObj.turn_count ? sessionObj.turn_count + "턴 · 실측 저장" : "실측 대화",
      );
      if (!fromHistory) {
        syncChatSessionPath(id, { push: true });
      }
      closeMobileOverlays(false);
      renderSessionList(state.sessions, true);
      if (turnsContainerEl) {
        turnsContainerEl.setAttribute("aria-busy", "true");
        turnsContainerEl.replaceChildren(buildSkeletonStack(3));
      }
      if (welcomeHeroEl) welcomeHeroEl.hidden = true;

      try {
        const resp = await fetch(CHAT_API.sessions + "/" + encodeURIComponent(id) + "/turns", {
          headers: { Accept: "application/json" },
          signal: ctrl.signal,
        });
        if (ctrl.signal.aborted || myLoadSeq !== state.sessionLoadSeq) return;
        if (!resp.ok) throw new Error("HTTP " + resp.status);
        const data = await resp.json();
        if (ctrl.signal.aborted || myLoadSeq !== state.sessionLoadSeq) return;
        const turns = Array.isArray(data?.turns) ? data.turns : [];
        if (!turns.length) {
          if (turnsContainerEl) turnsContainerEl.textContent = "";
          syncThreadNotice(0);
          if (welcomeHeroEl) welcomeHeroEl.hidden = false;
          if (sessionObj.record_kind && sessionObj.record_kind !== "user_session" && sessionObj.record_kind !== "user_chat") {
            const titleLabel = sessionObj.display_title || sessionObj.title || (chatIsEn() ? "the selected item" : "선택 항목");
            const prompt = chatIsEn()
              ? "Summarize the current status, impact scope, and related audit & ontology evidence for " + titleLabel + "."
              : (sessionObj.prompt || titleLabel + "의 상세 현황과 관련 감사·온톨로지 자료를 요약해 줘");
            submitPrompt(prompt);
          }
          return;
        }
        if (welcomeHeroEl) welcomeHeroEl.hidden = true;
        if (turnsContainerEl) {
          const frag = document.createDocumentFragment();
          turns.forEach((turn) => {
            if (window.fdaiChatEngine && typeof window.fdaiChatEngine.renderStoredTurn === "function") {
              window.fdaiChatEngine.renderStoredTurn(frag, turn, {
                sessionId: id,
                onQuickAsk: (q) => submitPrompt(q),
                onCitationClick: (num) => focusInspectorCitation(num),
              });
              const isoTs = turn.recorded_at || turn.recorded_at_iso || "";
              if (isoTs) {
                const userTurns = frag.querySelectorAll(".chat-turn-user .ed-time");
                const lastTimeEl = userTurns.length ? userTurns[userTurns.length - 1] : null;
                if (lastTimeEl) {
                  lastTimeEl.setAttribute("data-ts-iso", String(isoTs));
                  lastTimeEl.textContent = formatKstTime(isoTs);
                }
              }
            }
          });
          turnsContainerEl.replaceChildren(frag);
          annotateTurnButtons();
        }
        syncThreadNotice(turns.length);
        const lastTurn = turns[turns.length - 1];
        if (lastTurn) {
          state.citesSignature = "";
          // The saved answer is now the current one: the trace receipt and links read it from here.
          state.lastEvidence = {
            citations: lastTurn.citations || [],
            proposal_draft: lastTurn.proposal_draft || null,
            elapsed_ms: lastTurn.elapsed_ms,
          };
          state.lastTrajectory = lastTurn.trajectory || [];
          renderInspectorEvidence(state.lastEvidence, state.lastTrajectory);
        }
        const focusedTurn = scrollToTurnHashIfPresent();
        if (!focusedTurn) {
          restoreThreadScrollPosition(id);
        }
      } catch (err) {
        if (err && err.name === "AbortError") return;
        if (myLoadSeq !== state.sessionLoadSeq) return;
        if (turnsContainerEl) {
          turnsContainerEl.textContent = "";
          renderInlineRecoveryCard(turnsContainerEl, {
            title: "대화 이력을 불러오지 못했습니다",
            detail: "일시적인 네트워크 지연 또는 서버 응답 오류(" + String(err?.message || "연결 실패") + ")가 발생했습니다.",
            retryLabel: "다시 시도",
            onRetry: () => selectLiveSession(sessionObj, { fromHistory: true }),
            secondaryLabel: "새 대화 시작",
            onSecondary: () => handleNewChat(),
          });
        }
      } finally {
        if (myLoadSeq === state.sessionLoadSeq) {
          turnsContainerEl?.removeAttribute("aria-busy");
        }
        if (state.sessionTurnsAbort === ctrl) state.sessionTurnsAbort = null;
      }
    }

    function resetInspectorEvidence() {
      state.lastEvidence = null;
      state.lastTrajectory = null;
      state.citesSignature = "";
      state.contextSignature = "";
      const badgeEl = document.getElementById("inspTrajBadge");
      const summaryEl = document.getElementById("inspTrajSummary");
      const citeCountEl = document.getElementById("inspCiteCount");
      const citeListEl = document.getElementById("inspCiteList");
      if (badgeEl) {
        badgeEl.textContent = "대기 중";
      }
      if (summaryEl) {
        summaryEl.textContent = "질문을 보내면 조회 단계와 소요 시간이 표시됩니다.";
      }
      if (citeCountEl) citeCountEl.textContent = "0건";
      if (citeListEl) {
        citeListEl.replaceChildren(
          el("div", "cs-empty-state cd-empty-compact is-left", "아직 인용된 출처가 없습니다."),
        );
      }
      if (inspProposalSlotEl) inspProposalSlotEl.hidden = true;
      renderInspectorTrajTimeline([]);
      syncCitedChipHighlight("");
      syncThreadNotice(0);
      syncQuickCrossLinks([]);
      syncInspectorFocusResource([]);
    }

    function startNewConversation(silent, opts) {
      const fromHistory = Boolean(opts && opts.fromHistory);
      state.sessionLoadSeq += 1;
      state.streamSeq += 1;
      purgeLiveWaitCards();
      if (state.sessionTurnsAbort) {
        try { state.sessionTurnsAbort.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.sessionTurnsAbort = null;
      }
      if (state.streaming || state.abortController) {
        state.steerNext = null;
        state.stopRequested = false;
        const prevCtrl = state.abortController;
        state.abortController = null;
        state.streaming = false;
        if (prevCtrl) {
          try { prevCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        }
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
          window.fdaiV1Shimmer.markStreaming(stageStatusBadgeEl, false);
          if (inspTrajTimelineEl) window.fdaiV1Shimmer.markStreaming(inspTrajTimelineEl, false);
        }
        if (state.prevStageStatus) {
          setStageStatus(state.prevStageStatus.label, state.prevStageStatus.tone, true);
        }
      }
      if (stopBtnEl) stopBtnEl.hidden = true;
      if (busyModeEl) busyModeEl.hidden = true;
      state.activeSessionId = "conv-" + Date.now();
      const newTitle = isLiveMode() ? "새 운영 대화" : "Sample 시나리오";
      if (stageTitleEl) stageTitleEl.textContent = newTitle;
      syncInspectorSessionSummary(newTitle, isLiveMode() ? "새 대화" : "예시 시나리오");
      if (turnsContainerEl) {
        turnsContainerEl.removeAttribute("aria-busy");
        turnsContainerEl.textContent = "";
      }
      if (welcomeHeroEl) welcomeHeroEl.hidden = !isLiveMode();
      if (isLiveMode() && state.lastWelcomeSummary) {
        state.welcomeMetricsSig = "";
        applyMetricsToWelcome(state.lastWelcomeSummary, { silent: true });
      }
      resetInspectorEvidence();
      syncSendButtonEmptyState();
      if (!fromHistory) {
        syncChatSessionPath("", { push: !silent, clearHash: true });
      }
      workspaceEl?.classList.remove("left-open-mobile");
      syncMobileScrim();
      renderSessionList(isLiveMode() ? state.sessions : getFilteredSampleScenarios(), isLiveMode());
      if (!silent) showMicroToast("새 대화를 시작했습니다");
      inputEl?.focus();
    }

    function getFilteredSampleScenarios() {
      const qLower = (state.searchQuery || "").toLowerCase();
      return getSampleScenarios().filter((sc) => {
        if (state.activeFilter === "user") return false;
        if (state.activeFilter === "incidents" && sc.id !== "sample-rca") return false;
        if (state.activeFilter === "governance" && sc.id !== "sample-gov") return false;
        if (qLower) {
          const hay = [sc.title, sc.sub, sc.user].join(" ").toLowerCase();
          if (!hay.includes(qLower)) return false;
        }
        return true;
      });
    }

    function renderSampleSessions() {
      const scenarios = getFilteredSampleScenarios();
      if (sessionCountEl) sessionCountEl.textContent = chatIsEn() ? formatChatNum(scenarios.length) : formatChatNum(scenarios.length) + "건";
      if (sessionFootStatusEl) sessionFootStatusEl.textContent = "Sample 시뮬레이션 모드";
      renderSessionList(scenarios, false);
      if (sampleScenarioBtnsEl) {
        const frag = document.createDocumentFragment();
        getSampleScenarios().forEach((sc) => {
          const b = el("button", "cs-btn cs-btn-sm", sc.title);
          b.setAttribute("data-action-surface", "none");
          b.setAttribute("data-ut-title", sc.title);
          b.setAttribute("data-ut-body", "선택한 Sample 시나리오를 표시합니다. Live 요청은 전송하지 않습니다.");
          b.type = "button";
          b.addEventListener("click", () => selectSampleScenario(sc));
          frag.appendChild(b);
        });
        sampleScenarioBtnsEl.replaceChildren(frag);
      }
    }

    function renderQueueBar() {
      if (!queueBarEl || !queueTextEl) return;
      const n = state.promptQueue.length;
      if (n <= 0) {
        state.queuePaused = false;
        queueBarEl.hidden = true;
        if (queueItemsEl) queueItemsEl.replaceChildren();
        return;
      }
      queueTextEl.textContent = state.queuePaused
        ? "응답 중지됨 · 예약된 질문 " + n + "건 보관 중"
        : "예약된 질문 " + n + "건 · 현재 답변 완료 후 순서대로 실행됩니다";
      if (queueResumeBtnEl) queueResumeBtnEl.hidden = !state.queuePaused || state.streaming;
      if (queueItemsEl) {
        const frag = document.createDocumentFragment();
        state.promptQueue.forEach((item, idx) => {
          const chip = el("span", "cd-queue-item-chip");
          const preview = String(item.text || "");
          const label = (idx + 1) + ". " + (preview.length > 30 ? preview.slice(0, 30) + "…" : preview);
          chip.appendChild(el("span", "cd-queue-item-label", label));
          const rm = el("button", "cd-queue-item-remove", "×");
          rm.type = "button";
          rm.setAttribute("data-action-surface", "none");
          rm.setAttribute("data-queue-remove", String(item.qid));
          rm.setAttribute("aria-label", (idx + 1) + "번 예약 질문 취소");
          rm.title = "이 예약만 취소";
          chip.appendChild(rm);
          frag.appendChild(chip);
        });
        queueItemsEl.replaceChildren(frag);
      }
      queueBarEl.hidden = false;
    }

    const CHAT_DRAFT_STORAGE_KEY = "fdai-chat-draft-v1";
    const MAX_DRAFT_STORAGE_CHARS = 8000;

    function saveDraftToSessionStorage(raw) {
      try {
        const val = String(raw || "");
        if (val.trim().length > 0) {
          const capped = val.length > MAX_DRAFT_STORAGE_CHARS ? val.slice(0, MAX_DRAFT_STORAGE_CHARS) : val;
          if (val.length > MAX_DRAFT_STORAGE_CHARS) {
            window.__fdaiReportDiag?.("chat", new Error("draft_capped_8000"));
          }
          window.sessionStorage.setItem(CHAT_DRAFT_STORAGE_KEY, capped);
          state.draftStorageBytes = capped.length * 2;
        } else {
          window.sessionStorage.removeItem(CHAT_DRAFT_STORAGE_KEY);
          state.draftStorageBytes = 0;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    }

    function clearDraftFromSessionStorage() {
      try {
        window.sessionStorage.removeItem(CHAT_DRAFT_STORAGE_KEY);
        state.draftStorageBytes = 0;
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
      try {
        window.fdaiUnsavedGuard?.clear?.("chat-draft");
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    }

    function restoreDraftFromSessionStorage() {
      if (!inputEl || String(inputEl.value || "").trim()) return;
      try {
        const saved = window.sessionStorage.getItem(CHAT_DRAFT_STORAGE_KEY);
        if (saved && saved.trim()) {
          const safeVal = saved.slice(0, Math.min(MAX_PROMPT_CHARS, MAX_DRAFT_STORAGE_CHARS));
          inputEl.value = safeVal;
          state.draftStorageBytes = safeVal.length * 2;
          autoGrowTextarea();
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    }

    function syncSendButtonEmptyState() {
      if (!sendBtnEl) return;
      const raw = inputEl?.value || "";
      const trimmedLen = raw.trim().length;
      const totalLen = raw.length;
      const overLimit = totalLen > MAX_PROMPT_CHARS;
      const isOffline = typeof navigator !== "undefined" && navigator.onLine === false;
      sendBtnEl.classList.toggle("is-empty", trimmedLen === 0 || overLimit || isOffline);
      sendBtnEl.disabled = trimmedLen === 0 || overLimit || isOffline;
      sendBtnEl.title = isOffline
        ? chatT("네트워크 오프라인 · 연결 복구 후 전송할 수 있습니다", "Offline · reconnect to send")
        : chatT("질문 전송 (Enter · 줄바꿈 Shift+Enter)", "Send question (Enter · Shift+Enter newline)");
      const offlineBannerEl = document.getElementById("cdOfflineBanner");
      if (offlineBannerEl) offlineBannerEl.hidden = !isOffline;
      saveDraftToSessionStorage(raw);
      try {
        if (trimmedLen >= 20) window.fdaiUnsavedGuard?.markDirty?.("chat-draft");
        else window.fdaiUnsavedGuard?.clear?.("chat-draft");
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
      if (charCounterEl) {
        if (totalLen > 0) {
          const loc = chatNumberLocale();
          charCounterEl.textContent = totalLen.toLocaleString(loc) + " / " + MAX_PROMPT_CHARS.toLocaleString(loc) + (chatIsEn() ? " chars" : "자");
          charCounterEl.classList.toggle("is-warn", totalLen >= 3600 && !overLimit);
          charCounterEl.classList.toggle("is-over", overLimit);
          charCounterEl.hidden = false;
        } else {
          charCounterEl.hidden = true;
          charCounterEl.classList.remove("is-warn", "is-over");
        }
      }
    }

    queueItemsEl?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-queue-remove]") : null;
      if (!btn) return;
      const qid = btn.getAttribute("data-queue-remove");
      const queued = state.promptQueue.find((item) => String(item.qid) === String(qid));
      if (!queued) return;
      openDetailDrawer({
        title: "예약 질문 취소 확인",
        summary: queued.text,
        confirmActionLabel: "이 예약 질문 취소",
        onConfirmAction: () => {
          const before = state.promptQueue.length;
          state.promptQueue = state.promptQueue.filter((item) => String(item.qid) !== String(qid));
          renderQueueBar();
          showMicroToast(state.promptQueue.length !== before ? "예약 질문을 취소했습니다" : "예약 상태가 이미 변경되었습니다");
        },
      });
    });

    queueResumeBtnEl?.addEventListener("click", () => {
      if (state.streaming || !state.promptQueue.length) {
        showMicroToast(state.streaming ? "현재 답변이 끝난 뒤 실행할 수 있습니다" : "실행할 예약 질문이 없습니다");
        return;
      }
      state.queuePaused = false;
      const nextQueued = state.promptQueue.shift();
      renderQueueBar();
      if (nextQueued) {
        showMicroToast("다음 예약 질문을 전송합니다");
        submitPrompt(nextQueued.text, { bypassQueue: true, attachments: nextQueued.attachments });
      }
    });

    queueClearBtnEl?.addEventListener("click", () => {
      const queuedIds = JSON.stringify(state.promptQueue.map((item) => item.qid));
      openDetailDrawer({
        title: "예약 질문 전체 취소 확인",
        summary: "아직 전송하지 않은 예약 질문 " + state.promptQueue.length + "건을 제거합니다. 현재 답변과 저장된 대화는 유지합니다.",
        confirmActionLabel: "예약 질문 전체 취소",
        onConfirmAction: () => {
          if (queuedIds !== JSON.stringify(state.promptQueue.map((item) => item.qid))) {
            showMicroToast("예약 목록이 변경되었습니다. 다시 확인해 주세요");
            return;
          }
          state.promptQueue = [];
          state.queuePaused = false;
          renderQueueBar();
          showMicroToast("예약된 질문을 모두 취소했습니다");
        },
      });
    });

    function selectSampleScenario(sc, opts) {
      if (!sc || !turnsContainerEl) return;
      const fromHistory = Boolean(opts && opts.fromHistory);
      state.activeSessionId = sc.id;
      if (!fromHistory) {
        syncChatUrlState({ sample: sc.id }, { push: true });
      }
      if (stageTitleEl) stageTitleEl.textContent = sc.title + " (Sample)";
      if (welcomeHeroEl) welcomeHeroEl.hidden = true;
      turnsContainerEl.textContent = "";
      if (window.fdaiChatEngine && typeof window.fdaiChatEngine.renderStoredTurn === "function") {
        window.fdaiChatEngine.renderStoredTurn(
          turnsContainerEl,
          {
            user_message: sc.user,
            assistant_answer: sc.answer,
            recorded_at: new Date().toISOString(),
            trajectory: sc.trajectory,
            citations: sc.citations,
            proposal_draft: sc.proposal_draft,
            followups: sc.followups,
            measurement_status: "sample",
            source: "sample",
          },
          {
            onQuickAsk: (q) => submitPrompt(q),
            onCitationClick: (num) => focusInspectorCitation(num),
          },
        );
        renderInspectorEvidence(
          { citations: sc.citations, proposal_draft: sc.proposal_draft || null },
          sc.trajectory,
        );
        syncInspectorSessionSummary(sc.title, "예시 시나리오");
        annotateTurnButtons();
      }
    }

    async function submitPrompt(rawText, submitOpts) {
      const text = String(rawText || "").trim();
      const opts = submitOpts || {};
      if (!text) return;
      if (text.length > MAX_PROMPT_CHARS) {
        const maxStr = MAX_PROMPT_CHARS.toLocaleString(chatNumberLocale());
        showMicroToast(chatT("질문은 최대 " + maxStr + "자까지 입력할 수 있습니다", "Questions can be up to " + maxStr + " characters."));
        return;
      }
      const nowMs = Date.now();
      if (!opts.bypassQueue && text === state.lastSubmittedText && nowMs - state.lastSubmittedAt < 450) {
        return;
      }
      state.lastSubmittedText = text;
      state.lastSubmittedAt = nowMs;

      if (!isLiveMode()) {
        const sc = getSampleScenarios()[0];
        if (welcomeHeroEl) welcomeHeroEl.hidden = true;
        if (turnsContainerEl && window.fdaiChatEngine) {
          window.fdaiChatEngine.renderStoredTurn(
            turnsContainerEl,
            {
              user_message: text,
              assistant_answer: sc.answer,
              recorded_at: new Date().toISOString(),
              trajectory: sc.trajectory,
              citations: sc.citations,
              proposal_draft: sc.proposal_draft,
              followups: sc.followups,
              measurement_status: "sample",
              source: "sample",
            },
            {
              onQuickAsk: (q) => submitPrompt(q),
              onCitationClick: (num) => focusInspectorCitation(num),
            },
          );
          renderInspectorEvidence({ citations: sc.citations }, sc.trajectory);
          annotateTurnButtons();
          if (transcriptEl) transcriptEl.scrollTop = transcriptEl.scrollHeight;
        }
        return;
      }

      const attachments = Array.isArray(opts.attachments)
        ? opts.attachments
        : state.stagedFile
        ? [state.stagedFile]
        : [];
      const stagedFileObj = !Array.isArray(opts.attachments) ? state.stagedFileObj || null : opts.attachmentFile || null;
      if (!Array.isArray(opts.attachments)) {
        state.stagedFile = null;
        state.stagedFileObj = null;
        if (attachmentChipEl) attachmentChipEl.hidden = true;
      }

      // True Queue / Steer handling while streaming is active
      if (state.streaming && !opts.bypassQueue) {
        const busyMode = busyModeEl ? busyModeEl.value : "queue";
        if (busyMode === "steer") {
          state.steerNext = { text, attachments, attachmentFile: stagedFileObj };
          state.stopRequested = false;
          if (state.abortController) {
            try { state.abortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
          }
          showMicroToast("현재 답변을 중단하고 새 질문으로 전환합니다");
        } else {
          if (state.promptQueue.length >= MAX_PROMPT_QUEUE) {
            showMicroToast(chatT("예약 대기열이 가득 찼습니다 (최대 8건)", "Question queue is full (up to 8 pending)"));
            return;
          }
          state.queueSeq += 1;
          state.queuePaused = false;
          state.promptQueue.push({ qid: "q-" + state.queueSeq, text, attachments, attachmentFile: stagedFileObj });
          renderQueueBar();
          showMicroToast("예약 대기열에 추가했습니다 (" + state.promptQueue.length + "건)");
        }
        return;
      }

      if (typeof navigator !== "undefined" && navigator.onLine === false) {
        const offlineBannerEl = document.getElementById("cdOfflineBanner");
        if (offlineBannerEl) offlineBannerEl.hidden = false;
        showMicroToast(chatT("네트워크가 오프라인입니다. 연결 복구 후 다시 전송해 주세요", "You are offline. Reconnect to send"));
        syncSendButtonEmptyState();
        return;
      }
      state.lastSubmittedPrompt = text;
      state.lastSubmittedAttachments = attachments.slice();
      // W5-084: Prompt history capped at 30 entries with consecutive duplicate suppression
      const normalizedHist = text.trim();
      if (normalizedHist && state.promptHistory[state.promptHistory.length - 1] !== normalizedHist) {
        state.promptHistory.push(normalizedHist);
        if (state.promptHistory.length > 30) state.promptHistory.shift();
      }
      state.promptHistoryIdx = -1;
      state.promptHistoryDraft = "";
      recordChatActivity("send_prompt", text.slice(0, 80));
      const lastRetryBarEl = document.getElementById("cdLastRetryBar");
      if (lastRetryBarEl) lastRetryBarEl.hidden = true;
      const myStreamSeq = ++state.streamSeq;
      const ctrl = new AbortController();
      state.abortController = ctrl;
      state.streaming = true;
      state.stopRequested = false;
      state.queuePaused = false;
      renderQueueBar();
      if (stopBtnEl) stopBtnEl.hidden = false;
      if (busyModeEl) busyModeEl.hidden = false;
      if (welcomeHeroEl) welcomeHeroEl.hidden = true;
      if (stageTitleEl && (stageTitleEl.textContent === "새 운영 대화" || stageTitleEl.textContent === "New operations chat" || !stageTitleEl.textContent)) {
        stageTitleEl.textContent = text.length > 34 ? text.slice(0, 34) + "…" : text;
      }

      state.autoScrollPinned = true;
      state.userScrolledUp = false;
      if (scrollBottomBtnEl) scrollBottomBtnEl.hidden = true;
      const smartScrollerProxy = transcriptEl
        ? {
            element: transcriptEl,
            // Not autoScrollPinned: a tall block alone also clears that one.
            isPinned: () => !state.userScrolledUp && myStreamSeq === state.streamSeq,
            get scrollHeight() { return transcriptEl.scrollHeight; },
            get clientHeight() { return transcriptEl.clientHeight; },
            get scrollTop() { return transcriptEl.scrollTop; },
            set scrollTop(_v) {
              if (state.autoScrollPinned && myStreamSeq === state.streamSeq) scheduleScrollToBottom(false);
            },
          }
        : null;

      if (turnsContainerEl) turnsContainerEl.setAttribute("aria-busy", "true");
      setStageStatus("실시간 응답 생성 중", "tone-live", true);
      if (!prefersReducedMotion() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
        window.fdaiV1Shimmer.markStreaming(stageStatusBadgeEl, true);
        if (inspTrajTimelineEl) window.fdaiV1Shimmer.markStreaming(inspTrajTimelineEl, true);
      }
      let streamFailed = false;
      let liveStatusPhase = "lookup";
      let liveTimer = null;
      let liveWaitCard = null;
      let liveWaitLabelEl = null;
      let liveWaitElapsedEl = null;
      let liveWaitStep1El = null;
      let liveWaitStep2El = null;
      let liveWaitStep3El = null;
      let liveWaitFactsEl = null;
      let liveWaitNoteEl = null;
      let liveDbMs = null;
      const turnStartedAt = window.performance && typeof window.performance.now === "function"
        ? window.performance.now()
        : Date.now();
      const removeLiveWaitCard = () => {
        if (liveWaitCard && liveWaitCard.parentNode) {
          liveWaitCard.remove();
        }
        liveWaitCard = null;
      };
      const mountLiveWaitCard = () => {
        if (!turnsContainerEl || liveWaitCard) return;
        const turns = turnsContainerEl.querySelectorAll(".chat-turn-agent");
        const activeTurn = turns.length ? turns[turns.length - 1] : null;
        const prose = activeTurn?.querySelector(".ed-prose");
        if (!prose) return;
        const card = el("div", "cd-live-wait-card");
        card.setAttribute("role", "status");
        card.setAttribute("aria-live", "polite");
        const head = el("div", "cd-live-wait-head");
        liveWaitLabelEl = el("span", "cd-live-wait-label", chatT("실측 운영 원장을 조회하는 중…", "Querying live operational ledger…"));
        liveWaitElapsedEl = el("span", "cd-live-wait-elapsed", chatIsEn() ? "0.0s" : "0.0초");
        head.append(liveWaitLabelEl, liveWaitElapsedEl);
        const stepsRow = el("div", "cd-live-wait-steps");
        liveWaitStep1El = el("span", "cd-live-wait-step is-done", chatT("✓ 의도 확인", "✓ Intent"));
        liveWaitStep2El = el("span", "cd-live-wait-step", chatT("◌ 실측 원장 조회", "◌ Live ledger"));
        liveWaitStep3El = el("span", "cd-live-wait-step", chatT("◌ Bragi 답변 작성", "◌ Drafting reply"));
        stepsRow.append(liveWaitStep1El, liveWaitStep2El, liveWaitStep3El);
        liveWaitFactsEl = el("div", "cd-live-wait-facts");
        liveWaitFactsEl.hidden = true;
        liveWaitNoteEl = el("div", "cd-live-wait-note");
        liveWaitNoteEl.hidden = true;
        card.append(head, stepsRow, liveWaitFactsEl, liveWaitNoteEl);
        prose.insertBefore(card, prose.firstChild);
        liveWaitCard = card;
      };
      const renderLiveWaitPreview = (preview) => {
        if (!preview || typeof preview !== "object") return;
        if (!liveWaitCard) mountLiveWaitCard();
        if (!liveWaitFactsEl) return;
        const loc = chatNumberLocale();
        if (preview.db_ms != null && Number.isFinite(Number(preview.db_ms))) {
          liveDbMs = Number(preview.db_ms);
        }
        if (liveWaitStep2El) {
          liveWaitStep2El.className = "cd-live-wait-step is-done";
          liveWaitStep2El.textContent = liveDbMs != null
            ? chatT("✓ 실측 원장 (" + liveDbMs + "ms)", "✓ Live ledger (" + liveDbMs + "ms)")
            : chatT("✓ 실측 원장 확보", "✓ Live ledger ready");
        }
        const frag = document.createDocumentFragment();
        const metrics = [
          [chatT("리소스", "Resources"), preview.resources],
          [chatT("연결", "Links"), preview.links],
          [chatT("인시던트", "Incidents"), preview.incidents],
          [chatT("감사", "Audits"), preview.audits],
        ];
        metrics.forEach(([lbl, val]) => {
          if (val == null || !Number.isFinite(Number(val))) return;
          frag.appendChild(el("span", "cd-live-wait-fact", lbl + " " + Number(val).toLocaleString(loc)));
        });
        if (frag.childElementCount > 0) {
          liveWaitFactsEl.replaceChildren(frag);
          liveWaitFactsEl.hidden = false;
        }
        if (liveWaitNoteEl && preview.active_incident) {
          liveWaitNoteEl.textContent = chatT(
            "우선 확인 인시던트: " + preview.active_incident,
            "Priority incident: " + preview.active_incident,
          );
          liveWaitNoteEl.hidden = false;
        }
      };
      const updateLiveStatusBadge = () => {
        if (myStreamSeq !== state.streamSeq || !state.streaming) return;
        const nowTs = window.performance && typeof window.performance.now === "function"
          ? window.performance.now()
          : Date.now();
        const elapsedRaw = Math.max(0, (nowTs - turnStartedAt) / 1000);
        const elapsedSec = elapsedRaw.toFixed(1);
        const unit = chatIsEn() ? "s" : "초";
        const longWait = elapsedRaw >= 5.0 && liveStatusPhase !== "streaming";
        const phaseLabel = liveStatusPhase === "streaming"
          ? chatT("답변 출력 중", "Streaming reply")
          : longWait
          ? chatT("운영 원장과 온톨로지를 교차 검증 중입니다...", "Cross-verifying operational ledger and ontology...")
          : liveStatusPhase === "generating"
          ? chatT("실측 확보 · 답변 작성 중", "Evidence ready · Writing reply")
          : chatT("실측 자료 조회 중", "Querying live ledger");
        setStageStatus(phaseLabel + " · " + elapsedSec + unit, "tone-live", true);
        if (liveWaitElapsedEl) liveWaitElapsedEl.textContent = elapsedSec + unit;
        if (liveWaitLabelEl) {
          if (longWait) {
            liveWaitLabelEl.textContent = chatT(
              "운영 원장과 온톨로지를 교차 검증 중입니다...",
              "Cross-verifying operational ledger and ontology...",
            );
          } else if (liveStatusPhase === "generating") {
            liveWaitLabelEl.textContent = chatT(
              "실측 자료를 바탕으로 Bragi가 답변을 정리하고 있습니다…",
              "Bragi is drafting a grounded response from live evidence…",
            );
          }
        }
      };
      updateLiveStatusBadge();
      liveTimer = trackChatInterval(window.setInterval(updateLiveStatusBadge, 250));
      state.activeLiveTimer = liveTimer;
      try {
        if (!window.fdaiChatEngine || typeof window.fdaiChatEngine.streamTurn !== "function") {
          throw new Error("채팅 스트리밍 엔진이 로드되지 않았습니다.");
        }
        const liveSteps = [];
        const streamingTurn = window.fdaiChatEngine.streamTurn({
          message: text,
          sessionId: state.activeSessionId,
          mode: modeSelectEl ? modeSelectEl.value : "operator",
          tier: tierSelectEl ? tierSelectEl.value : "auto",
          context: state.contextLabel,
          selectedNode: state.selectedNode,
          focusContext: state.focusContext || undefined,
          busyMode: busyModeEl ? busyModeEl.value : "queue",
          attachments: attachments,
          attachmentFile: stagedFileObj,
          transcriptEl: turnsContainerEl,
          scrollerEl: smartScrollerProxy,
          signal: ctrl.signal,
          onCitationClick: (num) => focusInspectorCitation(num),
          onEvent: (evName, payload) => {
            if (myStreamSeq !== state.streamSeq) return;
            if (["trajectory", "evidence", "done"].includes(evName)) queueMicrotask(annotateTurnButtons);
            if (evName === "delta" || evName === "done") {
              removeLiveWaitCard();
              if (!state.autoScrollPinned) {
                notifyNewReplyWhileScrolledUp();
              }
              if (evName === "delta" && liveStatusPhase !== "streaming") {
                liveStatusPhase = "streaming";
                updateLiveStatusBadge();
              }
              if (evName === "done") {
                window.fdaiAnnounce?.(chatT("새 AI 운영 답변이 도착했습니다.", "New AI operations reply arrived."));
              }
            } else if (evName === "status" && payload) {
              if (payload.preview) {
                liveStatusPhase = "generating";
                renderLiveWaitPreview(payload.preview);
                updateLiveStatusBadge();
              } else if (payload.label && liveWaitLabelEl && liveStatusPhase === "lookup") {
                liveWaitLabelEl.textContent = chatT(payload.label);
              }
            } else if (evName === "trajectory" && payload) {
              if (payload.phase === "prompt_assembly" || (payload.phase === "generation" && payload.status === "running")) {
                if (liveStatusPhase === "lookup") {
                  liveStatusPhase = "generating";
                  updateLiveStatusBadge();
                }
              }
              const idx = liveSteps.findIndex((s) => s.phase === payload.phase);
              if (idx >= 0) liveSteps[idx] = payload;
              else liveSteps.push(payload);
              state.lastTrajectory = liveSteps.slice();
              scheduleInspectorEvidenceRender(state.lastEvidence || {}, state.lastTrajectory);
            } else if (evName === "evidence" && payload) {
              state.lastEvidence = payload;
              if (Array.isArray(payload.trajectory) && payload.trajectory.length) {
                state.lastTrajectory = payload.trajectory;
              }
              scheduleInspectorEvidenceRender(payload, state.lastTrajectory || liveSteps);
            }
          },
          onQuickAsk: (q) => submitPrompt(q),
        });
        mountLiveWaitCard();
        annotateTurnButtons();
        const res = await streamingTurn;
        if (myStreamSeq !== state.streamSeq) return;
        if (res && res.ok === false) {
          if (res.aborted) {
            const abortErr = new Error("Aborted");
            abortErr.name = "AbortError";
            throw abortErr;
          }
          throw new Error(res.error || res.reason || "연결 실패");
        }
        if (res && !String(res.answer || "").trim()) {
          throw new Error(chatT("응답 내용이 비어 있습니다", "Response body was empty"));
        }
        const turnFinishedAt = window.performance && typeof window.performance.now === "function"
          ? window.performance.now()
          : Date.now();
        const clientElapsedMs = Math.max(0, Math.round(turnFinishedAt - turnStartedAt));
        if (res && res.sessionId) {
          state.activeSessionId = res.sessionId;
          syncInspectorSessionSummary(stageTitleEl?.textContent || "운영 대화", "실측 저장됨");
          syncChatSessionPath(res.sessionId, { push: false });
        }
        const finalTrajectory = res && Array.isArray(res.trajectory) && res.trajectory.length
          ? res.trajectory
          : state.lastTrajectory;
        if (Array.isArray(finalTrajectory) && finalTrajectory.length) {
          state.lastTrajectory = finalTrajectory;
          const prevEv = state.lastEvidence && typeof state.lastEvidence === "object" ? state.lastEvidence : {};
          const serverElapsed = Number.isFinite(Number(prevEv.elapsed_ms)) ? Number(prevEv.elapsed_ms) : 0;
          state.lastEvidence = Object.assign({}, prevEv, { elapsed_ms: Math.max(serverElapsed, clientElapsedMs) });
          scheduleInspectorEvidenceRender(state.lastEvidence, finalTrajectory);
        }
        loadSessions(true);
        if (document.visibilityState === "hidden") {
          try {
            window.fdaiNotifications?.push?.({
              domain: "chat",
              severity: "info",
              title: chatT("Bragi 응답 완료", "Bragi reply ready"),
              body: text.length > 72 ? text.slice(0, 72) + "…" : text,
              href: "/chat/sessions/" + encodeURIComponent(state.activeSessionId || "active"),
            });
          } catch (_e) {
            window.__fdaiReportDiag?.("chat", _e);
          }
        }
      } catch (err) {
        if (myStreamSeq !== state.streamSeq) return;
        const isAbort = Boolean((err && err.name === "AbortError") || ctrl.signal.aborted);
        const lastRetryBarEl = document.getElementById("cdLastRetryBar");
        const lastRetryTextEl = document.getElementById("cdLastRetryText");
        if (isAbort) {
          if (state.stopRequested && !state.steerNext) {
            if (lastRetryBarEl && lastRetryTextEl) {
              const preview = text.length > 38 ? text.slice(0, 38) + "…" : text;
              lastRetryTextEl.textContent = chatT(
                "응답을 중지했습니다: “" + preview + "”",
                "Response stopped: \"" + preview + "\"",
              );
              lastRetryBarEl.hidden = false;
            }
            renderInlineRecoveryCard(turnsContainerEl, {
              title: "응답 생성을 중지했습니다",
              detail: "필요하면 같은 질문을 다시 보내거나 새 질문을 입력할 수 있습니다.",
              retryLabel: "같은 질문 다시 보내기",
              onRetry: () => submitPrompt(text, { bypassQueue: true, attachments }),
            });
          }
        } else {
          streamFailed = true;
          if (document.visibilityState === "hidden") {
            try {
              window.fdaiNotifications?.push?.({
                domain: "chat",
                severity: "warning",
                title: chatT("채팅 응답 오류", "Chat response error"),
                body: String(err?.message || chatT("스트림 연결에 실패했습니다", "Stream connection failed")).slice(0, 120),
                href: window.location.pathname + window.location.search,
              });
            } catch (_e) {
              window.__fdaiReportDiag?.("chat", _e);
            }
          }
          if (lastRetryBarEl && lastRetryTextEl) {
            const preview = text.length > 38 ? text.slice(0, 38) + "…" : text;
            lastRetryTextEl.textContent = chatT(
              "전송 오류가 발생했습니다: “" + preview + "”",
              "Request failed: \"" + preview + "\"",
            );
            lastRetryBarEl.hidden = false;
          }
          setStageStatus("오프라인 · 연결 확인 필요", "tone-neutral");
          renderInlineRecoveryCard(turnsContainerEl, {
            title: "실시간 답변 스트림에 연결하지 못했습니다",
            detail: "백엔드 응답 지연 또는 네트워크 오류(" + String(err?.message || "연결 실패") + ")가 발생했습니다. 연결 상태를 확인한 뒤 다시 시도해 주세요.",
            retryLabel: "다시 시도",
            onRetry: () => submitPrompt(text, { bypassQueue: true, attachments }),
            secondaryLabel: "새 대화",
            onSecondary: () => handleNewChat(),
          });
        }
      } finally {
        removeLiveWaitCard();
        if (liveTimer !== null) {
          untrackChatInterval(liveTimer);
          if (state.activeLiveTimer === liveTimer) state.activeLiveTimer = null;
          liveTimer = null;
        }
        if (myStreamSeq !== state.streamSeq) {
          return;
        }
        annotateTurnButtons();
        turnsContainerEl?.setAttribute("aria-busy", "false");
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
          window.fdaiV1Shimmer.markStreaming(stageStatusBadgeEl, false);
          if (inspTrajTimelineEl) window.fdaiV1Shimmer.markStreaming(inspTrajTimelineEl, false);
        }
        if (!streamFailed && state.prevStageStatus && state.abortController === ctrl) {
          setStageStatus(state.prevStageStatus.label, state.prevStageStatus.tone, true);
        }
        if (state.abortController === ctrl) {
          state.abortController = null;
          state.streaming = false;
          const stoppedByUser = state.stopRequested;
          state.stopRequested = false;
          if (state.steerNext) {
            const nextSteer = state.steerNext;
            state.steerNext = null;
            submitPrompt(nextSteer.text, { bypassQueue: true, attachments: nextSteer.attachments, attachmentFile: nextSteer.attachmentFile || null });
          } else if (!stoppedByUser && !streamFailed && state.promptQueue.length > 0) {
            const nextQueued = state.promptQueue.shift();
            renderQueueBar();
            submitPrompt(nextQueued.text, { bypassQueue: true, attachments: nextQueued.attachments, attachmentFile: nextQueued.attachmentFile || null });
          } else {
            if ((stoppedByUser || streamFailed) && state.promptQueue.length > 0) {
              state.queuePaused = true;
              renderQueueBar();
            }
            if (stopBtnEl) stopBtnEl.hidden = true;
            if (busyModeEl) busyModeEl.hidden = true;
            syncSendButtonEmptyState();
          }
        }
      }
    }

