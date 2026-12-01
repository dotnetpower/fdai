    function iconForResourceType(rtype) {
      const s = String(rtype || "").toLowerCase();
      if (s.includes("kubernetes") || s.includes("aks") || s.includes("container")) return "/azure-icons/kubernetes-services.svg";
      if (s.includes("postgres") || s.includes("sql") || s.includes("database")) return "/azure-icons/postgresql.svg";
      if (s.includes("key-vault") || s.includes("keyvault") || s.includes("secret")) return "/azure-icons/key-vault.svg";
      if (s.includes("network") || s.includes("load-balancer") || s.includes("vnet") || s.includes("nsg")) return "/azure-icons/network-security-group.svg";
      if (s.includes("vm") || s.includes("compute")) return "/azure-icons/vm-scale-sets.svg";
      return "/azure-icons/monitor.svg";
    }

    function shortRef(raw) {
      const s = String(raw || "");
      const parts = s.split("/").filter(Boolean);
      return parts.length >= 2 ? parts.slice(-2).join("/") : (s || "—");
    }

    function syncLiveTileFilterLabels() {
      const counts = {
        all: LIVE_TILES.length,
        control: LIVE_TILES.filter((x) => x.kind === "control").length,
        source: LIVE_TILES.filter((x) => x.kind === "source").length,
        hil: LIVE_TILES.filter((x) => x.filter === "hil").length,
        deny: LIVE_TILES.filter((x) => x.filter === "deny").length,
      };
      const labels = {
        all: `전체 (${counts.all})`,
        control: `제어 루프 (${counts.control})`,
        source: `원천 관측 (${counts.source})`,
        hil: `승인 요청 (${counts.hil})`,
        deny: `정책 차단 (${counts.deny})`,
      };
      document.querySelectorAll("[data-live-filter]").forEach((btn) => {
        const k = btn.getAttribute("data-live-filter") || "all";
        if (labels[k]) btn.textContent = labels[k];
      });
    }

    function buildLiveTickerLi(ev) {
      const itemId = ev.id || `ticker-${Date.now()}`;
      return domEl(
        "li",
        {
          style: "cursor:pointer",
          attrs: {
            "data-ticker-id": itemId,
            "data-audit-seq": ev.auditSeq ? String(ev.auditSeq) : "",
          },
          on: {
            click: () => {
              clearDeepLinkNotFound("live");
              openDetailDrawer(
                ev.title || "실시간 운영 이벤트",
                `관측 시각 ${ev.time || "—"} · ${ev.badge || "관측"}`,
                [
                  ["이벤트 분류", ev.badge || "관측"],
                  ["대상", ev.title || "—"],
                  ["요약", ev.detail || "—"],
                  ["관측 시각", ev.humanTime || ev.time || "—"],
                ],
                ev.description || `${ev.title || "운영 대상"}에서 '${ev.badge || "관측"}' 이벤트가 기록되었습니다. ${ev.detail || ""}`,
                {
                  itemId,
                  badgeText: ev.badge || "실측",
                  badgeTone: ev.tone || "live",
                  techFacts: ev.techFacts || [
                    ["항목 ID", itemId],
                    ["원본 작업 키", ev.rawBadge || ev.badge || "—"],
                    ["원본 대상", ev.rawTitle || ev.title || "—"],
                  ],
                  footerLinks: Array.isArray(ev.footerLinks) && ev.footerLinks.length
                    ? ev.footerLinks
                    : [{ label: "운영 이력에서 보기 →", href: buildPanelItemUrl("audit", ev.rawId || itemId) }],
                }
              );
            },
          },
        },
        domEl("span", { className: "ops-mono ops-muted", text: ev.time || "—" }),
        mkBadge(ev.tone || "live", ev.badge || "관측", true),
        domEl("strong", { text: ev.title || "—" }),
        domEl("span", { className: "ops-muted", text: ev.detail || "" })
      );
    }

    function upsertLiveTickerEntries(entries, opts = {}) {
      const list = document.getElementById("liveTickerList");
      const cntLbl = document.getElementById("liveTickerCountLabel");
      if (!list) return;
      const incoming = Array.isArray(entries) ? entries.filter((e) => e && e.id) : [];

      if (opts.reset) {
        LIVE_TICKER_ENTRIES.splice(0, LIVE_TICKER_ENTRIES.length);
        list.replaceChildren();
      }

      if (!incoming.length && !LIVE_TICKER_ENTRIES.length) {
        if (cntLbl) cntLbl.textContent = "수집된 이벤트 없음";
        if (!list.querySelector("[data-empty-ticker]")) {
          list.replaceChildren(
            domEl("li", { attrs: { "data-empty-ticker": "1" } }, domEl("span", { className: "ops-muted", text: opts.emptyMessage || "수집된 실시간 확정 이벤트가 없습니다." }))
          );
        }
        return;
      }

      const emptyRow = list.querySelector("[data-empty-ticker]");
      if (emptyRow && incoming.length) emptyRow.remove();

      const addedNodes = [];
      if (opts.prependNew) {
        for (let i = incoming.length - 1; i >= 0; i -= 1) {
          const ev = incoming[i];
          const existingIdx = LIVE_TICKER_ENTRIES.findIndex((x) => x.id === ev.id);
          if (existingIdx >= 0) {
            LIVE_TICKER_ENTRIES[existingIdx] = Object.assign({}, LIVE_TICKER_ENTRIES[existingIdx], ev);
            continue;
          }
          LIVE_TICKER_ENTRIES.unshift(ev);
          const li = buildLiveTickerLi(ev);
          list.insertBefore(li, list.firstChild);
          addedNodes.push(li);
        }
      } else {
        incoming.forEach((ev) => {
          const existingIdx = LIVE_TICKER_ENTRIES.findIndex((x) => x.id === ev.id);
          if (existingIdx >= 0) {
            LIVE_TICKER_ENTRIES[existingIdx] = Object.assign({}, LIVE_TICKER_ENTRIES[existingIdx], ev);
            return;
          }
          LIVE_TICKER_ENTRIES.push(ev);
          const li = buildLiveTickerLi(ev);
          list.appendChild(li);
          addedNodes.push(li);
        });
      }

      const MAX_TICKER = 10;
      LIVE_TICKER_ENTRIES.sort((a, b) => {
        const diff = (Number(b.eventMs) || 0) - (Number(a.eventMs) || 0);
        if (diff !== 0) return diff;
        return (Number(b.auditSeq) || 0) - (Number(a.auditSeq) || 0);
      });
      if (LIVE_TICKER_ENTRIES.length > MAX_TICKER) LIVE_TICKER_ENTRIES.length = MAX_TICKER;
      const byIdNode = new Map();
      Array.from(list.children).forEach((li) => {
        const tid = li.getAttribute("data-ticker-id");
        if (tid) byIdNode.set(tid, li);
      });
      const keepIds = new Set(LIVE_TICKER_ENTRIES.map((e) => e.id));
      Array.from(list.children).forEach((li) => {
        const tid = li.getAttribute("data-ticker-id");
        if (tid && !keepIds.has(tid)) li.remove();
      });
      LIVE_TICKER_ENTRIES.forEach((ev, idx) => {
        const node = byIdNode.get(ev.id) || buildLiveTickerLi(ev);
        const curAtIdx = list.children[idx];
        if (curAtIdx !== node) {
          list.insertBefore(node, curAtIdx || null);
        }
      });

      const ageSuffix = lastLiveSseRxAt ? ` · ${formatRelativeSecKo(lastLiveSseRxAt)}` : "";
      if (cntLbl) cntLbl.textContent = `최근 실측 ${LIVE_TICKER_ENTRIES.length}건${ageSuffix}`;

      if (opts.shimmerNew) {
        if (addedNodes.length) {
          addedNodes.slice(0, 3).forEach((li) => shimmerPulse(li, 1250));
        } else if (opts.pulseTop && list.firstElementChild && !list.firstElementChild.hasAttribute("data-empty-ticker")) {
          shimmerBg(list.firstElementChild, 1100);
        }
      }
    }

    function renderLiveTickerFromItems(entries, emptyMessage) {
      upsertLiveTickerEntries(entries, {
        reset: !entries || !entries.length,
        prependNew: true,
        shimmerNew: false,
        emptyMessage,
      });
    }

    function isLiveSourceHealthy(s) {
      const stLower = String(s?.status || "").toLowerCase();
      const covLower = String(s?.coverage || "").toLowerCase();
      return (
        stLower === "healthy" ||
        stLower === "ready" ||
        ((stLower === "completed" || stLower === "complete") && (!covLower || covLower === "ready"))
      );
    }
    let liveSourceHealthSig = new Map();
    function renderLiveSourceHealth(srcArr, opts = {}) {
      const arr = Array.isArray(srcArr) ? srcArr.slice() : [];
      arr.sort((a, b) => {
        const ta = Date.parse(a?.updated_at || "") || 0;
        const tb = Date.parse(b?.updated_at || "") || 0;
        if (tb !== ta) return tb - ta;
        return String(a?.source_id || a?.domain || "").localeCompare(String(b?.source_id || b?.domain || ""));
      });
      const unmEl = document.getElementById("liveUnmeasuredNotice");
      if (unmEl) {
        if (arr.length) {
          const degraded = arr.filter((s) => !isLiveSourceHealthy(s)).length;
          unmEl.className = `cs-badge tone-${degraded > 0 ? "sre" : "live"}`;
          unmEl.replaceChildren(
            domEl("span", { className: "cs-dot" }),
            document.createTextNode(degraded > 0 ? `지연/부분 소스 ${degraded}개 (0 대체 금지)` : `관측 소스 ${arr.length}개 정상 연결`)
          );
        } else {
          unmEl.className = "cs-badge tone-neutral";
          unmEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("관측 소스 상태 미측정"));
        }
      }
      const srcList = document.getElementById("liveSourceHealthList");
      if (!srcList) return;
      if (!arr.length) {
        srcList.replaceChildren(mkEmptyBox("관측 소스 상태 없음 (미측정)", "observation-campaign 소스 헬스 기록이 아직 수집되지 않았습니다."));
        liveSourceHealthSig.clear();
        return;
      }
      const srcNameMap = {
        "activity-log": "활동 로그",
        "cost": "비용 거버넌스",
        "guest-logs": "게스트 로그",
        "guest_logs": "게스트 로그",
        "guest logs": "게스트 로그",
        "inventory": "인벤토리",
        "logs": "진단 로그",
        "metrics": "메트릭",
        "rules": "운영 정책 규칙",
        "network-config": "네트워크 구성",
        "recovery": "복구 검증",
        "resource-health": "리소스 헬스",
        "service-health": "서비스 헬스",
      };
      const covMap = { ready: "정상", stale: "지연", partial: "부분", unreachable: "연결 불가", unavailable: "미수집" };
      const reasonMap = {
        activity_log_error: "활동 로그 조회 오류 (토큰/권한 점검)",
        metrics_query_error: "메트릭 조회 오류 (토큰/권한 점검)",
        source_throttled: "원천 API 호출 제한 (Throttled)",
      };
      const visible = arr.slice(0, 8);
      const nextSig = new Map();
      const changedKeys = [];
      visible.forEach((s) => {
        const k = String(s.source_id || s.domain || s.key || "");
        const sig = `${s.status || ""}|${s.coverage || ""}|${s.duration_ms ?? ""}|${s.updated_at || ""}`;
        nextSig.set(k, sig);
        if (opts.detectDelta && liveSourceHealthSig.size > 0 && liveSourceHealthSig.get(k) !== sig) {
          changedKeys.push(k);
        }
      });
      if (opts.detectDelta && liveSourceHealthSig.size > 0 && changedKeys.length === 0 && nextSig.size === liveSourceHealthSig.size) {
        return;
      }
      liveSourceHealthSig = nextSig;
      const frag = document.createDocumentFragment();
      visible.forEach((s) => {
        const stLower = String(s.status || "").toLowerCase();
        const covLower = String(s.coverage || "").toLowerCase();
        const ok = isLiveSourceHealthy(s);
        const tone = ok ? "live" : (covLower === "unreachable" ? "neutral" : "sre");
        const srcKey = String(s.source_id || s.domain || "").toLowerCase();
        const srcLabel = srcNameMap[srcKey] || hRes(s.source_id || s.domain || "관측 소스");
        const covLabel = covMap[covLower] || hMode(s.coverage || "미측정");
        const label = (() => {
          if (ok) return "정상";
          if (stLower === "degraded") {
            return covLabel === "지연" ? "지연" : `${covLabel} · 지연`;
          }
          const stWord = hMode(s.status || "지연");
          if (stWord === covLabel || (stWord === "완료" && covLabel === "정상")) return covLabel;
          return `${stWord} · ${covLabel}`;
        })();
        const dur = typeof s.duration_ms === "number" ? `${Math.round(s.duration_ms)}ms` : formatEventClockWithDate(s.updated_at);
        const reasons = Array.isArray(s.reason_codes) ? s.reason_codes.filter(Boolean) : [];
        const reasonTxt = reasons.map((r) => reasonMap[r] || r).join(", ");
        const updTxt = s.updated_at ? formatEventClockWithDate(s.updated_at) : "—";
        const rowAttrs = {
          "data-src-key": String(s.source_id || s.domain || s.key || ""),
          "data-ut-title": `${srcLabel} (${s.owner_agent || "Heimdall"})`,
          "data-ut-meta": reasonTxt ? `${reasonTxt} · 갱신 ${updTxt}` : `상태 ${label} · 갱신 ${updTxt}`,
          "data-ut-tone": tone,
        };
        const rowEl = domEl(
          "div",
          { className: "insp-kv", attrs: rowAttrs },
          domEl("span", { className: "ops-inline-flex" }, mkIcon(iconForResourceType(s.domain)), `${srcLabel} (${s.owner_agent || "Heimdall"})`),
          mkStatusInline(tone, `${label} · ${dur}`, true)
        );
        frag.appendChild(rowEl);
      });
      srcList.replaceChildren(frag);
      changedKeys.forEach((k) => {
        const el = srcList.querySelector(`[data-src-key="${CSS.escape(k)}"]`);
        if (el) shimmerPulse(el, 1200);
      });
    }

    function updateLiveTileSyncNotice(opts = {}) {
      const el = document.getElementById("liveTileSyncNotice");
      if (!el) return;
      if (!isLiveDataMode()) {
        el.hidden = true;
        return;
      }
      const deltaCount = Number(opts.deltaCount) || 0;
      const latestAt = opts.latestEventAt || liveLastDataFreshness.latestEventAt || "";
      const parsedMs = latestAt ? Date.parse(latestAt) : NaN;
      const ageMin = Number.isFinite(parsedMs) ? Math.max(0, Math.floor((Date.now() - parsedMs) / 60000)) : 99999;

      el.hidden = false;
      if (deltaCount > 0) {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: `실시간 변동 감지 (+${deltaCount}건)` }), document.createTextNode(" · 변경된 카드가 상단에 강조 반영되었습니다.")),
          domEl("span", { className: "ops-mono", text: `갱신 ${shortClock(Date.now())}` })
        );
        shimmerPulse(el, 1200);
      } else if (ageMin <= 5) {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: "실시간 유입 활성" }), document.createTextNode(" · 새 제어 루프·인벤토리 변동이 감지되면 카드가 즉시 갱신됩니다.")),
          domEl("span", { className: "ops-mono", text: `최근 기록 ${formatEventClockWithDate(parsedMs)}` })
        );
      } else if (latestAt) {
        el.replaceChildren(
          domEl(
            "span",
            null,
            domEl("strong", { text: "수집기 유휴 · 마지막 기록 스냅샷 표시 중" }),
            document.createTextNode(` (${formatEventClockWithDate(parsedMs)} · ${formatEventFreshnessKo(parsedMs)} 이후 DB 신규 유입 없음 · 새 이벤트 발생 시 자동 갱신)`)
          ),
          domEl("span", { className: "ops-mono", text: `SSE 연결 정상 (#${liveSseTickCount || 1})` })
        );
      } else {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: "수집된 운영 이벤트 없음" }), document.createTextNode(" · Core/관측 수집기가 이벤트를 기록하면 실시간 카드가 자동으로 채워집니다."))
        );
      }
    }

    function normalizeLiveIncidents(raw) {
      if (Array.isArray(raw)) return raw;
      if (raw && typeof raw === "object" && Array.isArray(raw.items)) return raw.items;
      return [];
    }

    function normalizeLiveSourceHealth(payload) {
      if (Array.isArray(payload?.source_health) && payload.source_health.length) {
        return payload.source_health;
      }
      const ds = payload?.data_sources?.sources;
      if (!Array.isArray(ds) || !ds.length) return [];
      const ownerByKey = {
        audit: "Saga",
        incidents: "Heimdall",
        activity: "Huginn",
        governance: "Forseti",
      };
      return ds.map((s) => {
        const avail = String(s?.availability || "").toLowerCase();
        const reachable = s?.reachable !== false && (avail === "available" || avail === "ready" || avail === "healthy");
        const key = String(s?.key || s?.source || "source");
        return {
          key,
          source_id: key,
          domain: key,
          status: reachable ? "healthy" : "degraded",
          coverage: reachable ? "ready" : (avail || "unreachable"),
          owner_agent: ownerByKey[key.toLowerCase()] || "Heimdall",
          updated_at: s?.last_observed_at || "",
        };
      });
    }

    function buildLiveTilesFromPayload(payload, defaultSub) {
      const tiles = [];
      const hVerticalKo = (v) => {
        const k = String(v || "").trim().toLowerCase().replace(/[\s-]+/g, "_");
        if (k === "change_safety") return "변경 안전";
        if (k === "resilience" || k === "sre") return "복원력 (SRE)";
        if (k === "cost" || k === "cost_governance") return "비용 거버넌스";
        if (k === "security") return "보안";
        return hRes(v || "sre");
      };

      normalizeLiveIncidents(payload?.incidents).slice(0, 4).forEach((inc) => {
        const incState = String(inc.state || inc.lifecycle_state || inc.status || inc.disposition || "in_progress");
        const isResolved = incState === "resolved" || incState === "closed";
        const vertKo = hVerticalKo(inc.vertical || "sre");
        const sevKo = hSev(inc.severity || "medium");
        const incId = inc.incident_number || inc.correlation_id || inc.incident_id || "INC";
        const ts = inc.opened_at || inc.last_updated_at || "";
        const leadAgent = (Array.isArray(inc.involved_agents) && inc.involved_agents[0]) || "Heimdall";
        const tileTitle = inc.title ? `${incId} · ${inc.title}` : `${incId} · ${vertKo} 장애`;
        tiles.push({
          id: `inc:${incId}`,
          rawId: inc.correlation_id || incId,
          rawAction: "incident.open",
          rawTarget: inc.correlation_id || "—",
          kind: "control",
          filter: "control",
          sub: defaultSub,
          tier: "T1",
          mode: isResolved ? "검증 완료" : "조사 중",
          tone: isResolved ? "live" : (inc.severity === "critical" ? "sec" : "sre"),
          status: hMode(incState),
          title: tileTitle,
          humanTitle: tileTitle,
          target: inc.correlation_id || "—",
          targetHuman: vertKo,
          icon: iconForResourceType(inc.vertical),
          agent: hActor(leadAgent),
          agentIcon: `/agent-icons/${String(leadAgent).toLowerCase()}.svg`,
          stage: isResolved ? 5 : 2,
          reason: `심각도 ${sevKo} · 실시간 운영 장애 추적`,
          eventAt: ts,
          eventMs: Date.parse(ts) || 0,
        });
      });

      /* Include real latest control-loop audit decisions (deduped by action+subject) */
      const seenAuditSig = new Set();
      (payload.latest_audit_events || []).forEach((ev) => {
        if (seenAuditSig.size >= 5) return;
        const parsed = humanizeAuditEventForTicker(ev);
        const sig = `${parsed.badge}|${parsed.title}`;
        if (seenAuditSig.has(sig)) return;
        seenAuditSig.add(sig);
        const ak = String(ev.action_kind || "");
        const isHilEv = ak.includes("hil") || Boolean(ev.approval_id);
        const isDenyEv = ak.includes("deny") || ak.includes("block");
        const isT0Ev = ak.includes("t0_evaluate") || ak.includes("compliant");
        const actorName = hActor(ev.actor || (isT0Ev ? "Forseti" : "Odin"));
        const actorSlug = String(ev.actor || "").toLowerCase().includes("forseti")
          ? "forseti"
          : (String(ev.actor || "").toLowerCase().includes("saga")
            ? "saga"
            : (String(ev.actor || "").toLowerCase().includes("heimdall") ? "heimdall" : "odin"));
        const isDeletedEv = ak.toLowerCase().includes("delete") || String(parsed.badge || "").includes("삭제");
        const entityKind = parsed.isPolicyBundle
          ? "policy_evaluation"
          : (isDeletedEv
            ? "deleted_resource"
            : (isHilEv ? "hil_approval" : "audit_event"));
        tiles.push({
          id: `audit:${ev.seq != null ? ev.seq : parsed.id}`,
          rawId: parsed.rawId,
          auditSeq: ev.seq != null ? Number(ev.seq) : null,
          rawReason: parsed.rawReason || "",
          eventType: parsed.eventType || ak,
          entityKind,
          rawAction: ev.action_kind || "control_loop",
          rawTarget: ev.target || ev.resource_type || "—",
          kind: "control",
          filter: isDenyEv ? "deny" : (isHilEv ? "hil" : "control"),
          sub: defaultSub,
          tier: isT0Ev || parsed.isPolicyBundle ? "T0" : (String(ev.mode || "").toLowerCase() === "shadow" ? "관찰" : "T1"),
          mode: hMode(ev.mode || "shadow"),
          tone: parsed.tone,
          status: parsed.badge,
          title: parsed.title,
          humanTitle: parsed.title,
          target: parsed.isPolicyBundle ? "정책 규칙 번들 (OPA/Rego)" : (ev.resource_name || hRes(ev.resource_type || "제어 루프")),
          targetHuman: parsed.isPolicyBundle ? "정책 규칙 번들 (OPA/Rego)" : (ev.resource_name || hRes(ev.resource_type || "제어 루프")),
          icon: iconForResourceType(ev.resource_type || ev.rule_id),
          agent: actorName,
          agentIcon: `/agent-icons/${actorSlug}.svg`,
          stage: isDenyEv ? 4 : (isHilEv ? 3 : 5),
          reason: parsed.description || parsed.detail,
          eventAt: ev.created_at || "",
          eventMs: parsed.eventMs || 0,
        });
      });

      const hilSrc = Array.isArray(payload?.hil_queue)
        ? payload.hil_queue
        : (Array.isArray(payload?.hil_queue?.items)
          ? payload.hil_queue.items
          : (Array.isArray(payload?.hil_preview) ? payload.hil_preview : []));
      hilSrc.slice(0, 3).forEach((h) => {
        const actKo = hAct(h.action_type || h.rule_id || "hil.approval");
        const ruleKo = hRule(h.rule_id);
        const leaf = leafResourceName(h.target) || hRes(h.target || h.rule_id);
        const sevKo = hSev(h.severity || "low");
        const approvalId = String(h.approval_id || "");
        const ts = h.updated_at || "";
        const rawHilStatus = String(h.status || "pending").trim().toLowerCase();
        const hilStatusKo = rawHilStatus === "approved_ready_to_execute"
          ? "승인 완료 · 실행 대기"
          : (rawHilStatus === "pending_approval" ? "승인 대기 중" : hMode(h.status || "pending"));
        tiles.push({
          id: `hil:${approvalId || String(h.rule_id || "req").slice(0, 8)}`,
          rawId: approvalId,
          entityKind: "hil_approval",
          rawAction: h.action_type || h.rule_id || "hil.approval",
          rawTarget: h.target || h.rule_id || "—",
          kind: "control",
          filter: "hil",
          sub: defaultSub,
          tier: "T1",
          mode: "승인 필수",
          tone: "human",
          status: hilStatusKo,
          title: `${leaf} · ${ruleKo}`,
          humanTitle: `${leaf} · ${ruleKo}`,
          target: leaf,
          targetHuman: leaf,
          icon: iconForResourceType(h.rule_id || h.target),
          agent: "Var",
          agentIcon: "/agent-icons/var.svg",
          stage: 3,
          reason: `제안 조치: ${actKo} · 심각도 ${sevKo}`,
          eventAt: ts,
          eventMs: Date.parse(ts) || 0,
        });
      });

      (payload.realtime_resources || []).slice(0, 6).forEach((r) => {
        const rTypeLow = String(r.resource_type || "resource").toLowerCase();
        const chgLow = String(r.change_kind || "upsert").toLowerCase();
        const isObsSrc = rTypeLow === "metrics" || rTypeLow === "logs" || rTypeLow === "activity-log" || rTypeLow === "guest-logs" || rTypeLow === "cost" || String(r.resource_id || "").toLowerCase().includes("azure-monitor-metrics");
        const isDeleted = chgLow.includes("delete") || chgLow.includes("remove");
        const realtimeTileEntityKind = isObsSrc ? "observer_source" : (isDeleted ? "deleted_resource" : "azure_resource");
        const rTypeKo = hRes(r.resource_type || "resource");
        const chgKo = hAct(r.change_kind || "upsert");
        const leaf = leafResourceName(r.resource_id) || shortRef(r.resource_id);
        const stableKey = r.resource_id || leaf;
        const ts = r.observed_at || "";
        tiles.push({
          id: `rt:${stableKey}`,
          rawId: r.resource_id || stableKey,
          entityKind: realtimeTileEntityKind,
          rawAction: r.change_kind || "upsert",
          rawTarget: r.resource_id || "—",
          kind: "source",
          filter: "source",
          sub: defaultSub,
          tier: "관측",
          mode: "조회 전용",
          tone: "live",
          status: chgKo,
          title: `${leaf} · ${rTypeKo}`,
          humanTitle: `${leaf} · ${rTypeKo}`,
          target: leaf,
          targetHuman: rTypeKo,
          icon: iconForResourceType(r.resource_type),
          agent: "Huginn",
          agentIcon: "/agent-icons/huginn.svg",
          stage: 5,
          reason: `관측 ${hTime(ts)} · 인벤토리 수집`,
          eventAt: ts,
          eventMs: Date.parse(ts) || 0,
        });
      });

      const nowAnchorMs = Date.now();
      const RECENT_PIN_WINDOW_MS = 24 * 60 * 60 * 1000;
      tiles.sort((a, b) => {
        const isFreshPin = (t) => {
          const age = nowAnchorMs - (t.eventMs || 0);
          if (age > RECENT_PIN_WINDOW_MS) return false;
          if (String(t.id || "").startsWith("inc:") && t.tone !== "live") return true;
          if (t.filter === "hil" && t.tone === "sec") return true;
          return false;
        };
        const pDiff = Number(isFreshPin(b)) - Number(isFreshPin(a));
        if (pDiff !== 0) return pDiff;
        return (b.eventMs || 0) - (a.eventMs || 0);
      });
      return tiles;
    }

    function hydrateLivePanel(d) {
      if (!d || typeof d !== "object") {
        clearPanelForLive("live", "실시간 관측 데이터 없음 (미측정)");
        return;
      }
      syncLiveScopeSelects(d.effective_scope);
      const defaultSub = liveKnownSubs[0] || "미지정";
      const snap = d.active_snapshot;
      const topTarget = (Array.isArray(d.realtime_resources) && d.realtime_resources.length)
        ? (leafResourceName(d.realtime_resources[0].resource_id) || shortRef(d.realtime_resources[0].resource_id))
        : (snap && snap.snapshot_id ? "인벤토리 스냅샷" : "—");
      const srcHealth = normalizeLiveSourceHealth(d);
      const liveIncidents = normalizeLiveIncidents(d.incidents);
      const derivedLatestAt = d.latest_event_at
        || srcHealth.map((s) => s.updated_at).filter(Boolean).sort().pop()
        || liveIncidents.map((i) => i.last_updated_at || i.opened_at).filter(Boolean).sort().pop()
        || d.agents_activity?.snapshot_at
        || "";
      renderLiveHeatmap(Array.isArray(d.heatmap_buckets) ? d.heatmap_buckets : [], topTarget, {
        dayBuckets: Array.isArray(d.heatmap_day_buckets) ? d.heatmap_day_buckets : [],
        anchorAt: d.server_now_utc || d.heatmap_anchor_at || "",
        latestEventAt: derivedLatestAt,
        emptyMessage: "수집된 운영 이력 활동 이력이 없습니다 (미측정)",
      });
      updateLiveDataFreshnessBadge(derivedLatestAt, d.events_last_1h, d.events_last_24h, d.events_last_7d);

      const obsEl = document.getElementById("liveObservedCount");
      if (obsEl) {
        if (snap && typeof snap.resource_count === "number") {
          const ontoSuffix = typeof d.ontology_resource_count === "number" && d.ontology_resource_count > 0
            ? ` · 온톨로지 ${d.ontology_resource_count.toLocaleString()}`
            : "";
          obsEl.textContent = `${snap.resource_count.toLocaleString()}개 (링크 ${(snap.link_count || 0).toLocaleString()}${ontoSuffix})`;
        } else {
          obsEl.textContent = "미측정";
        }
      }
      const rLbl = document.getElementById("liveActiveRulesLabel");
      if (rLbl) rLbl.textContent = "승인 대기";
      const rulesEl = document.getElementById("liveActiveRulesCount");
      const hilPending = typeof d.hil_pending_count === "number"
        ? d.hil_pending_count
        : (typeof d.hil_queue?.total === "number" ? d.hil_queue.total : null);
      if (rulesEl) {
        rulesEl.textContent = typeof hilPending === "number"
          ? `${hilPending.toLocaleString()}건`
          : "미측정";
      }
      const dropEl = document.getElementById("liveDroppedFrames");
      if (dropEl && !liveSseTickCount) dropEl.textContent = "스트림 대기";

      renderLiveSourceHealth(srcHealth, { detectDelta: false });

      const tiles = buildLiveTilesFromPayload(d, defaultSub);
      replaceArray(LIVE_TILES, tiles);
      syncLiveTileFilterLabels();
      renderLiveTiles();
      updateLiveTileSyncNotice({ deltaCount: 0, latestEventAt: derivedLatestAt });
    }

    function hydrateGpuPanel(d) {
      const nodes = Array.isArray(d?.nodes) ? d.nodes : [];
      if (!nodes.length) {
        clearPanelForLive("gpu", "수집된 GPU 관측 노드가 없습니다 (미측정 · 0 대체 금지)");
        return;
      }
      const defaultSub = liveKnownSubs[0] || "미지정";
      const mapped = nodes.map((n, idx) => {
        const collectorSt = String(n.collector_status || "").toLowerCase();
        const powerSt = String(n.power_state || "").toLowerCase();
        const isStopped = collectorSt === "stopped" || powerSt.includes("deallocated") || powerSt.includes("stopped");
        const isStale = collectorSt === "stale" || Boolean(n.stale);
        const connected = !isStopped && !isStale && (collectorSt === "ready" || n.utilization_pct != null || n.vram_pct != null);
        const vramPct = typeof n.vram_pct === "number" ? n.vram_pct : null;
        const utilPct = typeof n.utilization_pct === "number" ? Math.round(n.utilization_pct) : null;
        const tempC = typeof n.temperature_c === "number" ? Math.round(n.temperature_c) : null;
        const powerW = typeof n.power_w === "number" ? Math.round(n.power_w) : null;
        const powerMaxW = typeof n.power_limit_w === "number" && n.power_limit_w > 0 ? Math.round(n.power_limit_w) : null;
        const queueDepth = typeof n.queue_depth === "number" ? Math.round(n.queue_depth) : null;
        const usedGiB = typeof n.memory_used_mib === "number" ? (n.memory_used_mib / 1024).toFixed(1) : null;
        const totGiB = typeof n.memory_total_mib === "number" ? (n.memory_total_mib / 1024).toFixed(1) : null;
        const hasFinding = n.finding && typeof n.finding === "object";
        const tone = !connected ? "neutral" : (hasFinding || (vramPct != null && vramPct >= 75) || (utilPct != null && utilPct >= 80) ? "sre" : "live");
        const gpuFindingKindKo = (k) => {
          const low = String(k || "").trim().toLowerCase().replace(/[_-]+/g, " ");
          const map = {
            "memory pressure": "메모리 압박",
            "vram pressure": "VRAM 압박",
            "thermal throttling": "발열 스로틀링",
            "power throttling": "전력 제한",
            "high utilization": "고부하 사용률",
          };
          return map[low] || hRes(k || "이상 징후");
        };
        const status = isStopped
          ? "중지됨 (할당 해제)"
          : isStale
            ? "관측 만료 (미수집)"
            : !connected
              ? "미연결 (미측정)"
              : (hasFinding ? `주의 · ${gpuFindingKindKo(n.finding.kind)}` : "정상 · 실측");
        const rawRef = String(n.resource_ref || "");
        const isLocalHost = rawRef.toLowerCase().includes("host/local") || rawRef.toLowerCase().includes("localhost");
        const isScopeHash = /^scope[-:\s][0-9a-f]{8,}$/i.test(rawRef.trim());
        const locSuffix = n.location ? ` · ${n.location}` : "";
        const rgPrefix = n.resource_group ? `${n.resource_group}${locSuffix}` : "";
        const hostLabel = isLocalHost
          ? "로컬 컴퓨트 호스트"
          : rgPrefix || (isScopeHash ? "운영 모니터링 범위" : (rawRef ? hRes(rawRef) : hSub(defaultSub)));
        const rawGpuId = n.gpu_id || n.key || `gpu-${idx}`;
        const isUuidGpu = /^GPU-[0-9a-f-]{16,}$/i.test(rawGpuId);
        const displayName = isUuidGpu
          ? `${isLocalHost ? "로컬" : "클러스터"} GPU 노드 #${idx + 1}`
          : rawGpuId;
        const disconnectedNotice = isStopped
          ? `VM이 중지(할당 해제) 상태입니다 (${n.power_state || "PowerState/deallocated"}). 가동 시 실시간 GPU 지표가 수집되며 미수집 값은 0으로 대체하지 않습니다.`
          : isStale
            ? `마지막 관측(${hTime(n.observed_at)}) 이후 24시간 이상 신규 데이터가 없어 미측정 상태로 표시합니다.`
            : "dcgm-exporter 연결 대기 중입니다. 우측에서 수집기 연결 가이드를 확인하세요.";
        return {
          id: rawGpuId,
          displayName,
          hostLabel,
          rawKey: n.key || "",
          rawSource: n.source || "",
          rawResourceRef: rawRef,
          vmSize: n.vm_size || "",
          powerState: n.power_state || "",
          isStopped,
          isStale,
          disconnectedNotice,
          model: n.model || "GPU 가속기",
          sub: rawRef || defaultSub,
          connected,
          tone,
          status,
          vram: vramPct,
          vramGiB: usedGiB && totGiB ? `${usedGiB} / ${totGiB} GiB` : "데이터 없음 (미수집)",
          util: utilPct,
          temp: tempC,
          power: powerW,
          powerMax: powerMaxW,
          queue: queueDepth,
          finding: isStopped
            ? `VM 중지(할당 해제) 상태 · 마지막 인벤토리 확인 ${hTime(n.observed_at)}`
            : isStale
              ? `관측 만료(24시간 초과) · 마지막 기록 ${hTime(n.observed_at)}`
              : hasFinding
                ? `${hRes(n.finding.kind || "이상 징후")} (심각도 ${hMode(n.finding.severity || "medium")} · 상태 ${hMode(n.finding.status || "open")})`
                : `이상 징후 없음 · 관측 ${hTime(n.observed_at)} (표본 ${d.sample_count || 1}건)`,
          pipeline: Array.isArray(n.agent_path) && n.agent_path.length ? `${n.agent_path.map(hActor).join(" → ")} → 실측 완료` : "인벤토리 수집기(Huginn) → 관측 수집기(Heimdall) → 실측",
          action: n.action ? JSON.stringify(n.action) : "조회 전용 관측 유지 · 자동 변경 없음",
        };
      });
      replaceArray(GPU_NODES, mapped);
      if (!mapped.some((n) => n.id === selectedGpuId)) selectedGpuId = mapped[0].id;
      const gpuCovEl = document.getElementById("gpuCoverageItems");
      if (gpuCovEl) {
        const conn = mapped.filter((n) => n.connected);
        const unconn = mapped.length - conn.length;
        const vramNodes = conn.filter((n) => typeof n.vram === "number");
        const tempNodes = conn.filter((n) => typeof n.temp === "number");
        const avgVram = vramNodes.length
          ? (vramNodes.reduce((s, n) => s + n.vram, 0) / vramNodes.length).toFixed(1)
          : null;
        const avgTemp = tempNodes.length
          ? Math.round(tempNodes.reduce((s, n) => s + n.temp, 0) / tempNodes.length)
          : null;
        const findingCnt = conn.filter((n) => n.tone === "sre" || n.tone === "sec").length;
        gpuCovEl.replaceChildren(
          mkBadge(conn.length > 0 ? "live" : "neutral", `수집 정상 ${conn.length} / ${mapped.length} 노드 (PostgreSQL 실측)`, true),
          domEl("span", { className: "ops-coverage-item" }, mkIcon("/azure-icons/vm-scale-sets.svg"), "평균 VRAM 점유 ", domEl("strong", { text: avgVram === null ? "미측정" : `${avgVram}%` })),
          domEl("span", { className: "ops-coverage-item" }, "이상 징후 ", domEl("strong", { text: `${findingCnt}건` }), ` (${avgTemp === null ? "온도 미측정" : `평균 ${avgTemp}°C`})`),
          mkBadge("neutral", unconn > 0 ? `미연결 ${unconn}노드 (0 대체 금지)` : `미연결 노드 없음 · 표본 ${d.sample_count || mapped.length}건`, true)
        );
      }
      renderGpu();
    }

    function hydrateIncidentsPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const items = Array.isArray(d?.items) ? d.items : [];
      if (!items.length) {
        replaceArray(INCIDENTS, []);
        selectedIncId = "";
        renderIncidents();
        return;
      }
      const defaultSub = liveKnownSubs[0] || "미지정";
      const mapped = items.map((it) => {
        const id = it.canonical_incident_number || it.canonical_incident_id || it.correlation_id || "INC-DB";
        const st = String(it.state || "in_progress").toLowerCase();
        const isResolved = st === "resolved" || st === "closed";
        const sev = String(it.severity || "medium").toLowerCase();
        const sevMeta = sev === "critical"
          ? { label: "치명", code: "SEV-1", tone: "sec" }
          : sev === "high"
            ? { label: "높음", code: "SEV-2", tone: "sre" }
            : sev === "low"
              ? { label: "낮음", code: "SEV-4", tone: "neutral" }
              : { label: "보통", code: "SEV-3", tone: "sre" };
        const historyArr = Array.isArray(it.history) ? it.history : [];
        const timeline = historyArr.map((h, idx) => {
          const e = h.entry || {};
          const rawTlTitle = e.title || it.title || `${hRes(it.vertical || "sre")} 운영 장애`;
          const rawTlDetail = e.summary || it.summary || "운영 장애 프로젝션에 기록된 관측 단계입니다.";
          return {
            seq: h.seq || null,
            time: formatEventClockWithDate(h.created_at || it.opened_at),
            delta: `단계 ${idx + 1}`,
            actor: hActor(h.actor || it.lead_agent || "Heimdall"),
            actorIcon: `/agent-icons/${String(h.actor || "heimdall").toLowerCase()}.svg`,
            category: e.outcome === "resolved" ? "verify" : "observe",
            catLabel: hAct(e.kind || h.mode || "관측"),
            tone: e.outcome === "resolved" ? "live" : sevMeta.tone,
            title: hCleanParens(humanizeIncidentText(rawTlTitle)),
            detail: hCleanParens(humanizeIncidentText(rawTlDetail)),
            chips: [`모드: ${hCleanParens(hMode(h.mode || "shadow"))}`, `상태: ${hMode(e.state || st)}`],
            artifact: `correlation_id=${it.correlation_id || id} | canonical=${it.canonical_incident_id || id}${h.seq ? ` | seq=${h.seq}` : ""}`,
          };
        });
        (it.interventions || []).forEach((iv) => {
          timeline.push({
            time: formatEventClockWithDate(iv.recorded_at),
            delta: "개입",
            actor: iv.actor || "운영자",
            actorIcon: "",
            category: "approval",
            catLabel: hAct(iv.action || "운영 개입"),
            tone: "human",
            title: `운영자 개입 (${hAct(iv.action || "지침 기록")})`,
            detail: iv.reason || "",
            chips: [`조치: ${hAct(iv.action || "지침")}`, "실측 원장 기록"],
            artifact: `key=${iv.key || ""}`,
          });
        });
        if (!timeline.length) {
          timeline.push({
            time: formatEventClockWithDate(it.opened_at),
            delta: "시작",
            actor: hActor(it.lead_agent || "Heimdall"),
            actorIcon: "/agent-icons/heimdall.svg",
            category: "observe",
            catLabel: "원장 기록",
            tone: isResolved ? "live" : sevMeta.tone,
            title: hCleanParens(humanizeIncidentText(it.title || `${hRes(it.vertical || "sre")} 운영 장애`)),
            detail: hCleanParens(humanizeIncidentText(it.summary || "실시간 장애 프로젝션에서 확인된 항목입니다.")),
            chips: [`상태: ${hMode(st)}`, `영역: ${hRes(it.vertical || "sre")}`],
            artifact: `correlation_id=${it.correlation_id || id}`,
          });
        }
        const vertKo = humanizeIncidentText(hRes(it.vertical || "resilience"));
        const resRaw = it.resource || historyArr[0]?.entry?.resource_id || it.correlation_id || id;
        const resKo = hCleanParens(hRes(resRaw));
        const rawTitle = it.title || "";
        const titleKo = hCleanParens(humanizeIncidentText(rawTitle) || `${vertKo} · ${resKo} 장애`);
        const summaryKo = hCleanParens(humanizeIncidentText(it.summary || "실시간 운영 이력에서 확인된 운영 장애입니다."));
        const rawHyp = String(it.hypothesis || it.root_cause || "").trim();
        const hypothesisKo = rawHyp && rawHyp !== it.summary
          ? hCleanParens(humanizeIncidentText(rawHyp))
          : (isResolved ? "인벤토리 동기화 및 설정 기준선 대사가 완료되어 정상 상태로 복구되었습니다." : "추가 근본원인 가설 수집 대기 중 (1차 관측 징후 기준 추적)");
        const openedMs = it.opened_at ? Date.parse(String(it.opened_at)) : NaN;
        const elapsedText = Number.isFinite(openedMs)
          ? (isResolved ? "종결됨" : `개시 ${formatEventFreshnessKo(openedMs)}`)
          : (isResolved ? "종결됨" : "경과 미측정");
        const slaText = isResolved
          ? `관측 이력 ${it.history_count || timeline.length}건`
          : `관측 이력 ${it.history_count || timeline.length}건`;
        const rawSub = it.subscription || defaultSub;
        return {
          id,
          rawTitle,
          rawSub,
          filterFacts: { severity: it.severity, status: st, scope: rawSub },
          canonicalId: it.canonical_incident_id || "",
          correlationId: it.correlation_id || "",
          lastSeq: it.last_seq ?? null,
          rawResource: resRaw,
          title: titleKo,
          sub: rawSub,
          resource: resKo,
          origin: it.origin === "human-manual" ? "운영자 수동 등록" : "자동 관측 탐지",
          icon: iconForResourceType(it.vertical),
          tone: isResolved ? "live" : sevMeta.tone,
          status: isResolved ? "해결됨" : "조사·대응 중",
          severity: sevMeta.label,
          sevCode: sevMeta.code,
          time: formatEventClockWithDate(it.opened_at),
          elapsed: elapsedText,
          sla: slaText,
          blastRadius: `${vertKo} · ${resKo}`,
          confidence: "실제 운영 데이터",
          authorityMode: "조회 전용 · 변경 시 담당자 승인 필수",
          vertical: vertKo,
          agents: [it.lead_agent || "Heimdall", "Mimir", "Saga"],
          linkedHil: null,
          headline: titleKo,
          summary: summaryKo,
          hypothesis: hypothesisKo,
          recommendedAction: isResolved ? "사후 효과 검증 및 기준선 유지 확인 완료" : "대응 타임라인 확인 후 필요 시 운영 개입 또는 승인 요청 진행",
          limitation: "조회 전용 관측 화면이며 실제 클라우드 변경은 승인된 실행 경로만 허용됩니다.",
          hops: ["운영 이력", vertKo, resKo],
          focusHops: [2],
          metrics: Array.isArray(it.metrics) && it.metrics.length ? it.metrics : [],
          checklist: [
            { done: true, label: "운영 장애 목록 반영 확인", owner: hActor(it.lead_agent || "Heimdall") },
            { done: isResolved, label: "독립 관측 효과 검증 및 종결 확인", owner: "효과 검증기 · 운영 이력" },
          ],
          aiSummary: `${vertKo} 영역의 ${resKo}에서 ${sevMeta.label}(${sevMeta.code}) 등급 장애가 확인되었습니다. ${summaryKo}`,
          phases: [
            { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: hActor(it.lead_agent || "Heimdall") },
            { n: "2. 승인", st: isResolved ? "done" : "current", badge: isResolved ? "완료" : "검토", tone: isResolved ? "live" : "human", who: hActor("Var") },
            { n: "3. 대응", st: isResolved ? "done" : "wait", badge: isResolved ? "완료" : "대기", tone: isResolved ? "live" : "neutral", who: hActor("Thor") },
            { n: "4. 검증", st: isResolved ? "done" : "wait", badge: isResolved ? "검증됨" : "예정", tone: isResolved ? "live" : "neutral", who: "효과 검증기 · 운영 이력" },
          ],
          timeline,
        };
      });
      replaceArray(INCIDENTS, mapped);
      if (!mapped.some((it) => it.id === selectedIncId)) selectedIncId = mapped[0].id;
      renderIncidents();
    }

    function hydrateHilPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      hilTotalCountFromDb = typeof d?.total_count === "number" ? Math.max(d.total_count, items.length) : items.length;
      if (!items.length) {
        replaceArray(HIL_ITEMS, []);
        selectedHilId = "";
        renderHilQueue();
        return;
      }
      const defaultSub = liveKnownSubs[0] || "미지정";
      const mapped = items.map((it) => {
        const id = it.approval_id || it.key || "hil-unknown";
        const st = String(it.status || "pending").toLowerCase();
        const isPending = st === "pending";
        const sev = String(it.severity || "low").toLowerCase();
        const sevKo = hSev(sev);
        const tone = !isPending ? (st === "approve" || st === "approved" ? "live" : "sec") : (sev === "critical" || sev === "high" ? "sre" : "human");
        const hasTtl = it.approval_context && typeof it.approval_context.ttl_seconds === "number";
        const ttlMin = hasTtl ? Math.max(1, Math.round(it.approval_context.ttl_seconds / 60)) : null;
        const reasons = (it.approval_context && Array.isArray(it.approval_context.reasons)) ? it.approval_context.reasons.join("; ") : "";
        const actKo = hAct(it.action_type || "remediate.action");
        const ruleKo = hRule(it.rule_id);
        const catKo = hRes(it.category || "policy");
        const leafName = hShortRes(leafResourceName(it.target_resource_ref) || shortRef(it.target_resource_ref || it.rule_id));
        const tgtKo = hCleanParens(hRes(it.target_resource_ref || it.rule_id));
        const modeClean = hCleanParens(hMode(it.mode || "shadow"));
        const rawRollback = String(it.rollback_ref || "").trim();
        const shortRollback = rawRollback.length > 36 ? `${rawRollback.slice(0, 28)}…${rawRollback.slice(-6)}` : (rawRollback || "미확인");
        const sevRank = sev === "critical" ? 0 : sev === "high" ? 1 : sev === "medium" ? 2 : 3;
        return {
          id,
          auditSeq: typeof it.audit_seq === "number" ? it.audit_seq : null,
          rawAction: it.action_type || "",
          rawRuleId: it.rule_id || "",
          rawTarget: it.target_resource_ref || "",
          rawRollbackRef: rawRollback,
          rawSub: defaultSub,
          rawKey: it.key || "",
          filterFacts: { severity: it.severity, status: st, scope: it.subscription || defaultSub },
          rawIdempotencyKey: it.idempotency_key || "",
          title: `${actKo} · ${leafName}`,
          humanTitle: `${actKo} · ${leafName}`,
          listTitle: actKo,
          listSub: `${leafName} · ${catKo}`,
          humanSubtitle: `${leafName} · ${catKo}`,
          targetHuman: leafName,
          ruleName: ruleKo,
          modeClean,
          rollbackSummary: shortRollback,
          action: actKo,
          sub: defaultSub,
          icon: iconForResourceType(it.rule_id || it.target_resource_ref),
          tone,
          status: isPending ? "승인 대기" : (st === "approve" || st === "approved" ? "승인 기록됨" : "거절/종결"),
          urgent: sev === "critical" || sev === "high" || (ttlMin !== null && ttlMin <= 30),
          pending: isPending,
          sevRank,
          ttlMin,
          mode: `${modeClean} · 정족수 ${it.quorum_required || "1"}`,
          risk: `심각도 ${sevKo} · 승인 필수`,
          riskShort: `심각도 ${sevKo}`,
          time: shortClock(it.parked_at || it.updated_at),
          humanTime: hTime(it.parked_at || it.updated_at),
          linkedInc: it.correlation_id || null,
          what: hCleanParens(`${tgtKo}(${leafName})에 '${actKo}' 조치를 적용합니다.`),
          why: hCleanParens(reasons || `'${ruleKo}' 위반이 감지되어 담당자 검토가 필요합니다 (요청: ${hActor(it.submitter_oid || "system:control-loop")}).`),
          before: [`- 위반 기준: ${ruleKo}`, `- 대상 리소스: ${leafName}`],
          after: [hCleanParens(`+ 제안 조치: ${actKo} · ${modeClean}`), `+ 롤백 기준: ${shortRollback}`],
          safeguards: [
            ["중지 조건", it.stop_condition ? "정의됨" : "미정의"],
            ["롤백 검증", rawRollback ? "롤백 기준 확보" : "미확인"],
            ["영향 반경", it.blast_radius ? `${hRes(it.blast_radius.scope || "단일 대상")} · ${it.blast_radius.count ?? 1}개 제한` : "미확인"],
            ["사전 모의 검증", it.dry_run_status ? hCleanParens(hMode(it.dry_run_status)) : "운영 이력 확인됨"],
            ["대상 잠금", it.target_resource_ref ? `${leafName} 논리 잠금` : "미확인"],
            ["중복 실행 방지", it.idempotency_key ? "멱등키 고정됨" : "미확인"],
            ["2단계 감사", "운영 이력 해시 체인 준비"],
          ],
          aiSummary: hCleanParens(`${leafName}에서 '${ruleKo}' 위반(심각도 ${sevKo})이 감지되어 '${actKo}' 조치에 대한 담당자 승인이 대기 중입니다. 명시적 승인 전까지 변경은 실행되지 않으며 침묵 시 자동 거부됩니다.`),
        };
      });
      mapped.sort((a, b) => {
        if (a.pending !== b.pending) return a.pending ? -1 : 1;
        if (a.urgent !== b.urgent) return a.urgent ? -1 : 1;
        if (a.sevRank !== b.sevRank) return a.sevRank - b.sevRank;
        const ta = typeof a.ttlMin === "number" ? a.ttlMin : 99999;
        const tb = typeof b.ttlMin === "number" ? b.ttlMin : 99999;
        return ta - tb;
      });
      replaceArray(HIL_ITEMS, mapped);
      if (!mapped.some((it) => it.id === selectedHilId)) selectedHilId = mapped[0].id;
      renderHilQueue();
    }

    function hydrateSecurityPanels(d) {
      const issues = Array.isArray(d?.code_security_issues) ? d.code_security_issues : [];
      const findings = Array.isArray(d?.analyzer_findings) ? d.analyzer_findings : [];
      const csMapped = issues.map((it, idx) => {
        const sevRaw = String(it.severity || "undetermined").toLowerCase();
        const meta = normalizeCsPriority(sevRaw);
        const advList = Array.isArray(it.advisory_ids) ? it.advisory_ids.filter(Boolean) : [];
        const advPrimary = advList[0] || "";
        const prodList = Array.isArray(it.producers) && it.producers.length ? it.producers : ["스캐너 미기재"];
        const prodStr = prodList.join(", ");
        const filePath = String(it.file_path || "").trim();
        const startLine = Number.isFinite(Number(it.start_line)) && Number(it.start_line) > 0 ? Number(it.start_line) : null;
        const lang = it.language || it.ecosystem || "Container/Deps";
        const ruleId = String(it.rule_id || it.weakness_class || "vulnerable_dependency");
        const cat = csCategoryInfo(ruleId, it.weakness_class, prodList);
        const pkgName = String(it.package || it.package_name || "").trim();
        const cvss = typeof it.cvss_score === "number" && Number.isFinite(it.cvss_score) ? it.cvss_score : null;
        const cleanFp = typeof normalizeCodeSecDisplayPath === "function" ? normalizeCodeSecDisplayPath(filePath) : filePath;
        const locShort = cleanFp ? (startLine ? `${cleanFp}:${startLine}` : cleanFp) : (pkgName || advPrimary || it.issue_id || `SEC-${idx + 1}`);
        const fileBase = cleanFp ? cleanFp.split("/").pop() : locShort;

        const explicitTitle = typeof it.title === "string"
          ? (typeof sanitizeCodeSecTitle === "function" ? sanitizeCodeSecTitle(it.title) : it.title.trim())
          : "";
        let humanTitle;
        if (cat.kind === "secret") {
          const ruleLeaf = ruleId.includes(":") ? ruleId.split(":").pop() : "민감 자격 증명";
          humanTitle = explicitTitle || `시크릿 노출 의심 · ${fileBase} (${ruleLeaf})`;
        } else if (cat.kind === "config") {
          humanTitle = explicitTitle || `${fileBase} 보안 설정 기준 위반`;
        } else if (advPrimary) {
          humanTitle = pkgName
            ? `${advPrimary} · ${pkgName} 취약한 패키지 의존성`
            : `${advPrimary} · ${cat.heading}`;
        } else {
          humanTitle = explicitTitle || `${cat.heading} · ${fileBase}`;
        }

        let reasonText;
        if (cat.kind === "secret") {
          reasonText = `${prodStr} 스캐너가 ${it.repo || "저장소"}의 '${locShort}'에서 민감 자격 증명 패턴을 탐지했습니다. 실제 비밀 값은 자동 마스킹되었으며, 키 폐기·회전 및 안전 저장소 이관 여부를 확인해야 합니다.`;
        } else if (cat.kind === "config") {
          reasonText = `${prodStr} 스캐너가 ${it.repo || "저장소"}의 '${locShort}'에서 보안 기준선에 어긋나는 구성 설정을 탐지했습니다. 추가 영향·접근 경로 사실이 확정되지 않아 현재 '${meta.label}' 상태입니다.`;
        } else {
          const cvssNote = cvss != null ? ` (CVSS ${cvss.toFixed(1)})` : "";
          const pkgNote = pkgName ? `'${pkgName}${it.installed_version ? "@" + it.installed_version : ""}' 패키지에서 ` : "";
          const fixNote = it.fixed_version ? ` · 패치 권고: ${it.fixed_version}` : "";
          const reachKo = it.code_reachability === "reachable"
            ? " · 코드 도달성: 직접 도달 (Reachable)"
            : it.code_reachability === "direct_unused"
            ? " · 코드 도달성: 직접 의존성(미호출)"
            : it.code_reachability === "transitive_only"
            ? " · 코드 도달성: 전이 의존성 전용"
            : "";
          reasonText = `${prodStr} 스캐너가 ${it.repo || "저장소"}의 '${locShort}' ${pkgNote}'${cat.heading}' 취약점${cvssNote}을 실측 탐지했습니다${fixNote}${reachKo}. 조치 기한 ${it.due_days != null ? "D-" + it.due_days : "미지정"} · 악용 확인(KEV): ${it.known_exploited ? "예" : "아니오"}.`;
        }

        return {
          id: it.issue_id || advPrimary || `SEC-${idx + 1}`,
          rawAdv: advList.join(", ") || it.issue_id || `SEC-${idx + 1}`,
          advisoryIds: advList,
          cweIds: Array.isArray(it.cwe_ids) ? it.cwe_ids : [],
          prio: meta.prio,
          prioCls: meta.cls,
          rawPriority: it.raw_priority || it.priority || "",
          sev: meta.bucket,
          rawSeverity: sevRaw,
          filterFacts: { severity: sevRaw, status: it.status || it.state, scope: it.subscription || it.scope_ref },
          tone: meta.tone,
          sevLabel: meta.label,
          repo: it.repo || "미확인 저장소",
          commitSha: it.commit_sha || "",
          filePath,
          startLine,
          path: locShort,
          packageName: pkgName,
          installedVersion: it.installed_version ? String(it.installed_version) : "",
          fixedVersion: it.fixed_version ? String(it.fixed_version) : "",
          codeReachability: it.code_reachability ? String(it.code_reachability) : "",
          packageInferred: Boolean(it.package_inferred_from_context),
          lang,
          tool: prodStr,
          producers: prodList,
          confidence: it.confidence || "reported",
          cvssScore: cvss,
          severityRationale: it.severity_rationale || "",
          severityFloor: it.severity_floor || "",
          severityCeiling: it.severity_ceiling || "",
          decidingFacts: Array.isArray(it.deciding_facts) ? it.deciding_facts : [],
          knownExploited: Boolean(it.known_exploited),
          dueDays: it.due_days != null ? Number(it.due_days) : null,
          ruleId,
          weaknessClass: it.weakness_class || ruleId,
          codeContext: it.code_context && typeof it.code_context === "object" ? it.code_context : null,
          flowSteps: Array.isArray(it.flow_steps) ? it.flow_steps : [],
          time: shortClock(it.observed_at),
          title: humanTitle,
          humanTitle,
          reason: reasonText,
          del: "",
          add: "",
          pack: `기한 ${it.due_days != null ? "D-" + it.due_days : "미정"} · ${hMode(it.confidence || "보고됨")}`,
          reachability: it.reachability && typeof it.reachability === "object" ? it.reachability : null,
          enterprisePriority: it.enterprise_priority || meta.prio,
          slaDueDays: it.sla_due_days != null ? Number(it.sla_due_days) : null,
          riskScore100: it.risk_score_100 != null ? Number(it.risk_score_100) : null,
          priorityRationale: it.priority_rationale || "",
          triageState: it.triage_state || "open",
          adjudication: it.adjudication && typeof it.adjudication === "object" ? it.adjudication : null,
          fixGroupId: it.fix_group_id || "",
        };
      });
      replaceArray(CS_ISSUES, csMapped);
      if (!csMapped.some((c) => c.id === selectedCsId)) selectedCsId = csMapped[0]?.id || "";
      window.fdaiRenderCodeSecurityEnterprise?.(d?.enterprise || null);

      const repos = Array.from(new Set(csMapped.map((c) => c.repo).filter((r) => r && r !== "미확인 저장소")));
      const repoSel = document.getElementById("codeSecRepoSelect");
      if (repoSel) {
        setSelectOptions(repoSel, repos.map((r) => ({ value: r, label: `${r} (PostgreSQL 실측)` })), "등록된 저장소 없음 (미수집)");
      }
      const workerBadge = document.getElementById("codeSecWorkerBadge");
      if (workerBadge) {
        const obsAt = d?.latest_observed_at ? shortClock(d.latest_observed_at) : (csMapped[0]?.time || null);
        workerBadge.className = `cs-badge tone-${csMapped.length ? "live" : "neutral"}`;
        workerBadge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(obsAt ? `실측 스캔 ${csMapped.length}건 · 최근 관측 ${obsAt}` : "스캔 이력 없음 (미측정)")
        );
      }
      const langGrp = document.getElementById("csLangFacetGroup");
      if (langGrp) {
        const langCounts = new Map();
        csMapped.forEach((c) => {
          if (!c.lang) return;
          langCounts.set(c.lang, (langCounts.get(c.lang) || 0) + 1);
        });
        const langs = Array.from(langCounts.entries()).sort((a, b) => b[1] - a[1]);
        csLang = "all";
        langGrp.replaceChildren(
          domEl("button", { type: "button", className: "tree-node-btn is-active", attrs: { "data-cs-lang": "all", "data-no-float-open": "1" } }, domEl("span", { text: "모든 언어·도구" }), domEl("span", { className: "tab-count", text: String(csMapped.length) })),
          ...langs.map(([l, cnt]) =>
            domEl("button", { type: "button", className: "tree-node-btn", attrs: { "data-cs-lang": l, "data-no-float-open": "1" } }, domEl("span", { text: l }), domEl("span", { className: "tab-count", text: String(cnt) }))
          )
        );
        bindCsLangButtons();
      }
      renderCodeSecurity();

      const vrMapped = [];
      issues.slice(0, 24).forEach((it, idx) => {
        const sev = String(it.severity || "undetermined").toLowerCase();
        const meta = normalizeCsPriority(sev);
        const isConfirmed = sev === "critical" || sev === "high" || Boolean(it.known_exploited);
        const adv = Array.isArray(it.advisory_ids) && it.advisory_ids.length ? it.advisory_ids[0] : (it.issue_id || `SEC-${idx + 1}`);
        const repoLabel = it.repo || "미확인 저장소";
        const prods = Array.isArray(it.producers) && it.producers.length ? it.producers.join(",") : "스캐너 미기재";
        const weakKo = hRes(it.weakness_class || it.rule_id || "vulnerable_dependency");
        const loc = it.file_path ? (it.start_line ? `${it.file_path}:${it.start_line}` : it.file_path) : (it.package || adv);
        vrMapped.push({
          id: adv,
          rawTargetId: it.issue_id || adv,
          filterFacts: { severity: it.severity, status: it.status || it.state, scope: it.subscription || it.scope_ref },
          tier: isConfirmed ? "confirmed" : "latent",
          tierLabel: isConfirmed ? "확정 · CVE" : "잠재 · 의존성",
          tone: meta.tone,
          title: `${weakKo} (${meta.prio})`,
          humanTitle: `${weakKo} · ${repoLabel}`,
          resource: `${repoLabel} / ${loc}`,
          icon: "/azure-icons/kubernetes-services.svg",
          exposure: isConfirmed ? "exposed" : "internal",
          expLabel: isConfirmed ? "외부 노출" : "내부망",
          conf: isConfirmed ? "verified" : "corroborated",
          confLabel: `${hMode(it.confidence || "보고됨")} (실측)`,
          time: shortClock(it.observed_at),
          hops: [`보안 스캐너(${prods})`, `저장소(${repoLabel} · ${loc})`, `취약 권고(${adv})`],
          evidence: `${repoLabel} 저장소 '${loc}'에서 '${weakKo}' 취약점이 실측 탐지되었습니다. 우선순위 ${meta.prio} (${meta.label}) · 권장 조치 기한은 ${it.due_days != null ? it.due_days + "일" : "미정"}입니다.`,
          limitation: "패키지 자동 업그레이드는 수행하지 않으며 패치 PR·검증 후 승인 반영합니다.",
          agents: ["Forseti", "Var"],
          nextAction: "code-security",
          nextLabel: "코드 보안 상세 확인 →",
        });
      });
      findings.forEach((f, idx) => {
        const sigKo = hRes(f.signal || "이상 감지 신호");
        vrMapped.push({
          id: String(f.finding_id || `FIND-${idx + 1}`).slice(0, 14),
          rawTargetId: f.resource_ref || f.finding_id || "",
          filterFacts: { severity: f.severity, status: f.status || f.state, scope: f.subscription || f.scope_ref },
          tier: "predictive",
          tierLabel: "실시간 분석 · 신호",
          tone: f.severity === "high" || f.severity === "critical" ? "sre" : "neutral",
          title: `${sigKo} · ${hRes(f.resource_ref)}`,
          humanTitle: `${sigKo} 감지`,
          resource: shortRef(f.resource_ref),
          icon: "/azure-icons/monitor.svg",
          exposure: "internal",
          expLabel: "내부망",
          conf: "corroborated",
          confLabel: hMode(f.status || "active"),
          time: shortClock(f.occurred_at || f.updated_at),
          hops: [hActor(f.assessed_by || "Heimdall"), sigKo, `${hRes(f.resource_ref)} (${shortRef(f.resource_ref)})`],
          evidence: f.observation || "실시간 분석기에서 관측된 이상 상관 신호입니다.",
          limitation: "상관 신호 ≠ 확정 취약점 · 자동 변경 없이 조사 및 모의 실행만 지원합니다.",
          agents: [f.assessed_by || "Heimdall", "Mimir"],
          nextAction: "incidents",
          nextLabel: "장애 대응 워크벤치 확인 →",
        });
      });
      replaceArray(VR_ITEMS, vrMapped);
      if (!vrMapped.some((v) => v.id === selectedVrId)) selectedVrId = vrMapped[0]?.id || "";
      renderVulnRisk();
      const vrUnEl = document.getElementById("vrUnscannedBox");
      if (vrUnEl) {
        const abstained = d?.baseline_coverage?.abstained_count;
        const abstTxt = typeof abstained === "number"
          ? `기준선 미관측 보류 ${abstained.toLocaleString()}건 · 코드 스캔 ${issues.length}건 · 실시간 분석 ${findings.length}건 (미스캔 항목은 0건 안전으로 대체하지 않음)`
          : `코드 스캔 ${issues.length}건 · 실시간 분석 ${findings.length}건 실측 완료 (미스캔 항목은 0건 안전으로 대체하지 않음)`;
        vrUnEl.replaceChildren(
          domEl("strong", { text: "PostgreSQL 실측 커버리지 경계" }),
          domEl("span", { className: "ops-muted", text: abstTxt })
        );
      }
    }

    function hydrateBaselinesPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const cov = d?.coverage || null;
      baselineCoverageFromDb = cov;
      const heading = document.getElementById("blViewHeading");
      const kpiChips = document.getElementById("blKpiChips");
      if (heading) {
        const winTag = cov?.window_days ? ` (최근 ${cov.window_days}일)` : "";
        heading.textContent = cov ? `설정 기준 평가${winTag}` : "설정 기준 평가 (커버리지 미측정)";
      }
      if (kpiChips) {
        if (cov) {
          kpiChips.replaceChildren(
            mkBadge("live", `준수 ${(cov.compliant_count ?? 0).toLocaleString()}건`, true),
            mkBadge((cov.violated_count ?? 0) > 0 ? "sec" : "neutral", `이탈 ${(cov.violated_count ?? 0).toLocaleString()}건`, true),
            mkBadge("neutral", `보류 ${(cov.abstained_count ?? 0).toLocaleString()}건`, false)
          );
        } else {
          kpiChips.replaceChildren();
        }
      }
      const metaCard = document.getElementById("blMetaCard");
      if (metaCard) {
        const gen = cov?.generation_id ? String(cov.generation_id).slice(0, 12) : (d?.active_snapshot?.snapshot_id ? String(d.active_snapshot.snapshot_id).slice(0, 12) : "미측정");
        const compTxt = cov ? `준수 ${cov.compliant_count ?? 0} · 이탈 ${cov.violated_count ?? 0}` : "미측정";
        const updTxt = d?.coverage_updated_at ? shortClock(d.coverage_updated_at) : "미측정";
        metaCard.replaceChildren(
          domEl("div", { className: "insp-title", text: "기준선 메타 (실측)" }),
          mkKv("활성 세대", gen, { mono: true }),
          mkKv("평가 요약", compTxt),
          mkKv("최근 평가", updTxt, { mono: true })
        );
      }
      if (!items.length) {
        replaceArray(BASELINES, []);
        selectedBlId = "";
        renderBaselines();
        return;
      }
      const mapped = items.map((it, idx) => {
        const out = String(it.outcome || "abstained").toLowerCase();
        const tone = out === "violated" ? "sec" : (out === "compliant" ? "live" : "sre");
        const label = out === "violated" ? "기준 이탈" : (out === "compliant" ? "기준 일치" : "보류 (미관측)");
        const ruleKo = hRule(it.rule_ref);
        const leafName = leafResourceName(it.resource_ref) || shortRef(it.resource_ref);
        const reasonKo = hRes(it.reason_code || "없음");
        return {
          id: `${leafName} · ${String(it.rule_ref || "").replace(/^rule:/, "") || `rule-${idx + 1}`}`,
          humanTitle: `${leafName} · ${ruleKo}`,
          rawRuleRef: it.rule_ref || "",
          rawResourceRef: it.resource_ref || "",
          rawReasonCode: it.reason_code || "",
          filterFacts: { severity: it.severity, status: out, scope: it.subscription || it.scope_ref },
          icon: iconForResourceType(it.rule_ref || it.resource_ref),
          ver: String(it.generation_id || "미측정").slice(0, 12),
          tone,
          label,
          count: out === "violated" ? "이탈 1건" : (out === "compliant" ? "0건" : "미관측"),
          time: shortClock(it.evaluated_at || it.updated_at),
          before: `기준 규칙: ${ruleKo}\n기준 세대: ${it.generation_id || "—"}`,
          after: `평가 판정: ${label}\n사유: ${reasonKo}\n대상 리소스: ${leafName}`,
          note: `${leafName}(${hRes(it.resource_ref)})의 '${ruleKo}' 기준선 평가 결과는 '${label}'입니다 (사유: ${reasonKo}). 조회 전용이며 자동 덮어쓰기를 수행하지 않습니다.`,
        };
      });
      replaceArray(BASELINES, mapped);
      if (!mapped.some((b) => b.id === selectedBlId)) selectedBlId = mapped[0].id;
      renderBaselines();
    }

    let lastAqChartSig = "";
