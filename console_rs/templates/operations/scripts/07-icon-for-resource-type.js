    function iconForResourceType(rtype, rname) {
      if (typeof window.fdaiResolveAzureIcon === "function") {
        const resolved = window.fdaiResolveAzureIcon(rtype || "", rname || "");
        if (resolved) return resolved;
      }
      const s = `${String(rtype || "")} ${String(rname || "")}`.toLowerCase();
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
      return parts.length >= 2 ? parts.slice(-2).join("/") : (s || "-");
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
        control: `정책·대응 (${counts.control})`,
        source: `리소스 변경 (${counts.source})`,
        hil: `승인 요청 (${counts.hil})`,
        deny: `정책 차단 (${counts.deny})`,
      };
      document.querySelectorAll("[data-live-filter]").forEach((btn) => {
        const k = btn.getAttribute("data-live-filter") || "all";
        if (labels[k]) btn.textContent = labels[k];
        // Lite has no approval flow: do not offer an approval filter it can never fill.
        if (k === "hil") btn.style.display = isLiteOpsMode() && !counts.hil ? "none" : "";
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
                `관측 시각 ${ev.time || "-"} · ${ev.badge || "관측"}`,
                [
                  ["이벤트 분류", ev.badge || "관측"],
                  ev.detail && ev.detail !== "-" ? ["상세 요약", ev.detail] : null,
                  ["관측 시각", ev.humanTime || ev.time || "-"],
                ].filter(Boolean),
                ev.description || `${ev.title || "운영 대상"}에서 '${ev.badge || "관측"}' 이벤트가 기록되었습니다. ${ev.detail || ""}`,
                {
                  itemId,
                  badgeText: ev.badge || "실측",
                  badgeTone: ev.tone || "live",
                  techFacts: Array.isArray(ev.techFacts)
                    ? ev.techFacts.slice(0, 2)
                    : (ev.auditSeq ? [["감사 시퀀스", `#${ev.auditSeq}`]] : []),
                  footerLinks: Array.isArray(ev.footerLinks) && ev.footerLinks.length
                    ? ev.footerLinks
                    : [buildSafeAuditLink(ev.rawId || itemId, ev.rawTitle || ev.title || itemId)],
                }
              );
            },
          },
        },
        domEl("span", { className: "ops-mono ops-muted", text: ev.time || "-" }),
        mkBadge(ev.tone || "live", ev.badge || "관측", true),
        domEl("strong", { text: ev.title || "-" }),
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

    let liveActiveIncidentCount = null;
    let liveLastSeenEventAtMs = 0;
    let liveLastSeenAuditSeq = 0;
    let liveSseFirstFrameApplied = false;

    function getLiveSourceAgeSeconds(s) {
      if (typeof s?.age_seconds === "number" && Number.isFinite(s.age_seconds) && s.age_seconds >= 0) {
        return Math.floor(s.age_seconds);
      }
      const ts = s?.observed_at || s?.updated_at || "";
      const parsed = ts ? Date.parse(ts) : NaN;
      if (!Number.isFinite(parsed)) return null;
      return Math.max(0, Math.floor((Date.now() - parsed) / 1000));
    }

    function isLiveSourceHealthy(s) {
      const freshSt = String(s?.freshness_state || "").toLowerCase();
      if (freshSt === "expired" || freshSt === "stale" || freshSt === "unavailable") return false;
      const ageSec = getLiveSourceAgeSeconds(s);
      if (!freshSt && typeof ageSec === "number" && ageSec >= 21600) return false;
      const stLower = String(s?.status || "").toLowerCase();
      const covLower = String(s?.coverage || "").toLowerCase();
      return (
        stLower === "healthy" ||
        stLower === "ready" ||
        ((stLower === "completed" || stLower === "complete") && (!covLower || covLower === "ready"))
      );
    }
    function formatLatencyKo(ms) {
      if (typeof ms !== "number" || !Number.isFinite(ms) || ms < 0) return "";
      if (ms >= 1000) return `${(ms / 1000).toFixed(1)}초`;
      return `${Math.round(ms)}ms`;
    }
    let liveSourceHealthSig = new Map();
    function renderLiveSourceHealth(srcArr, opts = {}) {
      const arr = Array.isArray(srcArr) ? srcArr.slice() : [];
      const guestLogs = arr.find((source) => source?.source_id === "guest-logs");
      updateGuestLogReview(guestLogs, opts.effectiveScope);
      /* Sort degraded/unmeasured collectors first so operators spot gaps immediately */
      arr.sort((a, b) => {
        const ha = isLiveSourceHealthy(a) ? 1 : 0;
        const hb = isLiveSourceHealthy(b) ? 1 : 0;
        if (ha !== hb) return ha - hb;
        const ta = Date.parse(a?.observed_at || a?.updated_at || "") || 0;
        const tb = Date.parse(b?.observed_at || b?.updated_at || "") || 0;
        if (tb !== ta) return tb - ta;
        return String(a?.source_id || a?.domain || "").localeCompare(String(b?.source_id || b?.domain || ""));
      });
      const unmEl = document.getElementById("liveUnmeasuredNotice");
      if (unmEl) {
        if (arr.length) {
          const expiredCnt = arr.filter((s) => {
            const fs = String(s?.freshness_state || "").toLowerCase();
            if (fs === "expired") return true;
            const ageSec = getLiveSourceAgeSeconds(s);
            return typeof ageSec === "number" && ageSec >= 86400;
          }).length;
          const degraded = arr.filter((s) => !isLiveSourceHealthy(s)).length;
          unmEl.className = `cs-badge tone-${degraded > 0 ? "sre" : "live"}`;
          const noticeTxt = expiredCnt > 0
            ? `만료 수집기 ${degraded}/${arr.length}개`
            : degraded > 0
              ? `점검 필요 수집기 ${degraded}/${arr.length}개`
              : `수집기 ${arr.length}개 정상`;
          unmEl.replaceChildren(
            domEl("span", { className: "cs-dot" }),
            document.createTextNode(noticeTxt)
          );
        } else {
          unmEl.className = "cs-badge tone-neutral";
          unmEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("수집기 상태 미수집"));
        }
      }
      const srcList = document.getElementById("liveSourceHealthList");
      if (!srcList) return;
      if (!arr.length) {
        srcList.replaceChildren(mkEmptyBox("수집기 상태 없음 (미수집)", "수집기 점검 기록이 아직 수집되지 않았습니다."));
        liveSourceHealthSig.clear();
        return;
      }
      const srcNameMap = {
        "activity-log": "활동 로그",
        "cost": "비용 데이터",
        "guest-logs": "게스트 로그",
        "guest_logs": "게스트 로그",
        "guest logs": "게스트 로그",
        "inventory": "리소스 목록",
        "logs": "진단 로그",
        "metrics": "성능 지표",
        "rules": "운영 정책 규칙",
        "network-config": "네트워크 구성",
        "pg-direct-access": "운영 데이터 저장소",
        "pg_direct_access": "운영 데이터 저장소",
        "recovery": "복구 검증",
        "resource-health": "리소스 상태",
        "service-health": "서비스 상태",
      };
      const covMap = { ready: "정상", stale: "지연", partial: "부분 수집", unreachable: "연결 불가", unavailable: "미수집", unmeasured: "미수집" };
      const reasonMap = {
        activity_log_error: "활동 로그 조회 오류 (권한 점검 필요)",
        metrics_query_error: "성능 지표 조회 오류 (권한 점검 필요)",
        log_query_error: "진단 로그 일부 조회 실패",
        collector_degraded: "수집기 점검 필요",
        source_throttled: "호출 제한으로 일시 지연",
      };
      const visible = arr;
      const nextSig = new Map();
      const changedKeys = [];
      visible.forEach((s) => {
        const k = String(s.source_id || s.domain || s.key || "");
        const ageSec = getLiveSourceAgeSeconds(s);
        const ageBucket = typeof ageSec === "number" ? (ageSec >= 86400 ? `d${Math.floor(ageSec / 86400)}` : ageSec >= 3600 ? `h${Math.floor(ageSec / 3600)}` : `m${Math.floor(ageSec / 60)}`) : "na";
        const sig = `${s.status || ""}|${s.coverage || ""}|${s.freshness_state || ""}|${s.duration_ms ?? ""}|${s.observed_at || s.updated_at || ""}|${ageBucket}`;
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
        const freshSt = String(s.freshness_state || "").toLowerCase();
        const ageSec = getLiveSourceAgeSeconds(s);
        const isExpired = freshSt === "expired" || (!freshSt && typeof ageSec === "number" && ageSec >= 86400);
        const isStale = !isExpired && (freshSt === "stale" || (!freshSt && typeof ageSec === "number" && ageSec >= 21600));
        const isUnavailable = freshSt === "unavailable" || stLower === "unmeasured" || covLower === "unmeasured" || covLower === "unavailable";
        const ok = isLiveSourceHealthy(s);
        const tone = ok ? "live" : (covLower === "unreachable" || isUnavailable ? "neutral" : (isExpired ? "human" : "sre"));
        const srcKey = String(s.source_id || s.domain || "").toLowerCase();
        const srcLabel = srcNameMap[srcKey] || hRes(s.source_id || s.domain || "데이터 수집기");
        const covLabel = covMap[covLower] || hMode(s.coverage || "미수집");
        const dur = formatLatencyKo(s.duration_ms);
        const obsTs = s.observed_at || s.updated_at || "";
        const ageTxt = obsTs ? formatEventFreshnessKo(obsTs) : "";
        const statusWord = (() => {
          if (isUnavailable) return "미수집";
          if (isExpired) return "만료";
          if (isStale) return "지연";
          if (ok) return "정상";
          if (stLower === "partial" || covLower === "partial") return "부분 수집";
          if (stLower === "degraded") return covLabel === "지연" ? "지연" : `${covLabel} · 지연`;
          return covLabel || "점검 필요";
        })();
        const rightMetaParts = [];
        if (ageTxt && !isUnavailable) rightMetaParts.push(ageTxt);
        if (dur) rightMetaParts.push(dur);
        const rightDisplay = rightMetaParts.length ? `${statusWord} · ${rightMetaParts.join(" · ")}` : statusWord;
        const reasons = Array.isArray(s.reason_codes) ? s.reason_codes.filter(Boolean) : [];
        const reasonTxt = reasons.map((r) => reasonMap[r] || r).join(", ");
        const updTxt = obsTs ? formatEventClockWithDate(obsTs) : "기록 없음";
        const metaParts = [];
        if (reasonTxt) metaParts.push(reasonTxt);
        metaParts.push(`상태 ${statusWord}`);
        if (dur) metaParts.push(`응답 ${dur}`);
        metaParts.push(`마지막 확인 ${updTxt}`);
        const rowAttrs = {
          "data-src-key": String(s.source_id || s.domain || s.key || ""),
          "data-ut-title": `${srcLabel} (${s.owner_agent || "Heimdall"})`,
          "data-ut-meta": metaParts.join(" · "),
          "data-ut-tone": tone,
        };
        const rowEl = domEl(
          "div",
          { className: "insp-kv", attrs: rowAttrs },
          domEl("span", { className: "ops-inline-flex" }, mkIcon(iconForResourceType(s.domain)), `${srcLabel} (${s.owner_agent || "Heimdall"})`),
          mkStatusInline(tone, rightDisplay, true)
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
      const rawDelta = Number(opts.deltaCount) || 0;
      const ev1h = typeof opts.events1h === "number" ? opts.events1h : liveLastDataFreshness.events1h;
      const ev24h = typeof opts.events24h === "number" ? opts.events24h : liveLastDataFreshness.events24h;
      const isIdle = ev1h === 0 && ev24h === 0;
      const deltaCount = isIdle ? 0 : rawDelta;
      const latestAt = opts.latestEventAt || liveLastDataFreshness.latestEventAt || "";
      const parsedMs = latestAt ? Date.parse(latestAt) : NaN;
      const ageMin = Number.isFinite(parsedMs) ? Math.max(0, Math.floor((Date.now() - parsedMs) / 60000)) : 99999;

      el.hidden = false;
      if (deltaCount > 0) {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: `실시간 변동 감지 (+${deltaCount}건)` }), document.createTextNode(" · 변경된 카드가 상단에 강조 반영되었습니다.")),
          domEl("span", { className: "ops-muted", text: `갱신 ${shortClock(Date.now())}` })
        );
        shimmerPulse(el, 1200);
      } else if (ageMin <= 5) {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: "실시간 수신 중" }), document.createTextNode(" · 새로운 정책 점검이나 리소스 변경이 감지되면 목록이 자동으로 갱신됩니다.")),
          domEl("span", { className: "ops-muted", text: `최근 기록 ${formatEventClockWithDate(parsedMs)}` })
        );
      } else if (latestAt) {
        el.replaceChildren(
          domEl(
            "span",
            null,
            domEl("strong", { text: "최근 활동 기준 표시 중" }),
            document.createTextNode(` (${formatEventClockWithDate(parsedMs)} · ${formatEventFreshnessKo(parsedMs)} 이후 신규 활동 없음 · 새 활동 감지 시 자동 반영)`)
          ),
          domEl("span", { className: "ops-muted", text: "실시간 연결 정상" })
        );
      } else {
        el.replaceChildren(
          domEl("span", null, domEl("strong", { text: "수집된 운영 활동 없음" }), document.createTextNode(" · 데이터 수집기가 활동을 기록하면 목록이 자동으로 채워집니다."))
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
        const incTitle = humanizeIncidentText(inc.title || "");
        const tileTitle = incTitle ? `${incId} · ${incTitle}` : `${incId} · ${vertKo} 장애`;
        const incResource = String(inc.resource || "").replace(/^resource:/i, "");
        const targetName = incResource ? formatScopeLabelKo(leafResourceName(incResource)) : "대상 기록 없음";
        tiles.push({
          id: `inc:${incId}`,
          rawId: inc.correlation_id || incId,
          rawAction: "incident.open",
          rawTarget: inc.correlation_id || "-",
          kind: "control",
          filter: "control",
          sub: defaultSub,
          tier: "장애 대응",
          mode: vertKo,
          tone: isResolved ? "live" : ((inc.severity === "critical" || inc.severity === "high") ? "sec" : "sre"),
          status: opsIncidentStateKo(incState),
          title: tileTitle,
          humanTitle: tileTitle,
          target: incResource || inc.correlation_id || "-",
          targetHuman: targetName,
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
          rawTarget: ev.target || ev.resource_type || "-",
          kind: "control",
          filter: isDenyEv ? "deny" : (isHilEv ? "hil" : "control"),
          sub: defaultSub,
          tier: isHilEv ? "승인 요청" : (isDenyEv ? "정책 차단" : "자동 점검"),
          mode: String(ev.mode || "").toLowerCase() === "shadow" ? "관찰 모드" : hMode(ev.mode || "관찰 모드"),
          tone: parsed.tone,
          status: parsed.badge,
          title: parsed.title,
          humanTitle: parsed.title,
          target: parsed.isPolicyBundle ? "정기 정책 점검" : (ev.resource_name || hRes(ev.resource_type || "정기 자동 점검")),
          targetHuman: parsed.isPolicyBundle ? "정기 정책 점검" : (ev.resource_name || hRes(ev.resource_type || "정기 자동 점검")),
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
      hilSrc.slice(0, 8).forEach((h) => {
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
          rawTarget: h.target || h.rule_id || "-",
          kind: "control",
          filter: "hil",
          sub: defaultSub,
          tier: "승인 대기",
          mode: "담당자 확인 필요",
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

      const humanizeLiveResourceType = (rawType) => {
        const s = String(rawType || "").trim().toLowerCase();
        const seg = s.includes("/") ? s.split("/").pop() : (s.includes(".") ? s.split(".").pop() : s);
        const exact = {
          "interface": "네트워크 인터페이스 (NIC)",
          "network.interface": "네트워크 인터페이스 (NIC)",
          "networkinterfaces": "네트워크 인터페이스 (NIC)",
          "disk": "관리 디스크",
          "disks": "관리 디스크",
          "compute.disk": "관리 디스크",
          "managed-disk": "관리 디스크",
          "subnet": "서브넷 (Subnet)",
          "subnets": "서브넷 (Subnet)",
          "network.subnet": "서브넷 (Subnet)",
          "compute.vm": "가상 머신 (VM)",
          "virtualmachines": "가상 머신 (VM)",
          "vm": "가상 머신 (VM)",
          "compute.vm-scale-set": "가상 머신 확장 집합 (VMSS)",
          "vm-scale-set": "가상 머신 확장 집합 (VMSS)",
          "virtualmachinescalesets": "가상 머신 확장 집합 (VMSS)",
          "compute.container-app-job": "컨테이너 앱 작업",
          "container-app-job": "컨테이너 앱 작업",
          "compute.container-app": "컨테이너 앱",
          "container-app": "컨테이너 앱",
          "containerapps": "컨테이너 앱",
          "network.load-balancer": "로드 밸런서",
          "load-balancer": "로드 밸런서",
          "loadbalancers": "로드 밸런서",
          "network.public-ip": "공용 IP 주소",
          "public-ip": "공용 IP 주소",
          "publicipaddresses": "공용 IP 주소",
          "network.nsg": "네트워크 보안 그룹 (NSG)",
          "nsg": "네트워크 보안 그룹 (NSG)",
          "networksecuritygroups": "네트워크 보안 그룹 (NSG)",
          "network.vnet": "가상 네트워크 (VNet)",
          "vnet": "가상 네트워크 (VNet)",
          "virtualnetworks": "가상 네트워크 (VNet)",
          "storage.account": "스토리지 계정",
          "storageaccounts": "스토리지 계정",
          "object-storage": "스토리지 계정",
          "secret-store": "Key Vault (비밀 저장소)",
          "keyvault": "Key Vault (비밀 저장소)",
          "vaults": "Key Vault (비밀 저장소)",
          "postgresql-server": "PostgreSQL 데이터베이스",
          "postgresql": "PostgreSQL 데이터베이스",
          "kubernetes-cluster": "AKS 클러스터",
          "managedclusters": "AKS 클러스터",
          "container-registry": "컨테이너 레지스트리 (ACR)",
          "registries": "컨테이너 레지스트리 (ACR)",
          "resource": "클라우드 리소스",
        };
        if (exact[s]) return exact[s];
        if (exact[seg]) return exact[seg];
        return hRes(rawType || "resource");
      };

      (payload.realtime_resources || []).slice(0, 6).forEach((r) => {
        const rTypeLow = String(r.resource_type || "resource").toLowerCase();
        const chgLow = String(r.change_kind || "upsert").toLowerCase();
        const isObsSrc = rTypeLow === "metrics" || rTypeLow === "logs" || rTypeLow === "activity-log" || rTypeLow === "guest-logs" || rTypeLow === "cost" || String(r.resource_id || "").toLowerCase().includes("azure-monitor-metrics");
        const isDeleted = chgLow.includes("delete") || chgLow.includes("remove");
        const realtimeTileEntityKind = isObsSrc ? "observer_source" : (isDeleted ? "deleted_resource" : "azure_resource");
        const rTypeKo = humanizeLiveResourceType(r.resource_type || "resource");
        const chgKo = hAct(r.change_kind || "upsert");
        const leaf = leafResourceName(r.resource_id) || shortRef(r.resource_id);
        const stableKey = r.resource_id || leaf;
        const ts = r.observed_at || "";
        tiles.push({
          id: `rt:${stableKey}`,
          rawId: r.resource_id || stableKey,
          entityKind: realtimeTileEntityKind,
          rawAction: r.change_kind || "upsert",
          rawTarget: r.resource_id || "-",
          kind: "source",
          filter: "source",
          sub: defaultSub,
          tier: "리소스 변경",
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
          reason: `확인 ${hTime(ts)} · 리소스 상태 자동 수집`,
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
        : (snap && snap.snapshot_id ? "인벤토리 스냅샷" : "-");
      const srcHealth = normalizeLiveSourceHealth(d);
      const liveIncidents = normalizeLiveIncidents(d.incidents);
      liveActiveIncidentCount = liveIncidents.filter((inc) => {
        const st = String(inc?.state || inc?.projected_state || inc?.lifecycle_state || inc?.status || "").toLowerCase();
        return st !== "resolved" && st !== "closed";
      }).length;
      const derivedLatestAt = d.latest_event_at
        || srcHealth.map((s) => s.updated_at).filter(Boolean).sort().pop()
        || liveIncidents.map((i) => i.last_updated_at || i.opened_at).filter(Boolean).sort().pop()
        || d.agents_activity?.snapshot_at
        || "";
      const initAtMs = derivedLatestAt ? (Date.parse(derivedLatestAt) || 0) : 0;
      if (initAtMs > liveLastSeenEventAtMs) liveLastSeenEventAtMs = initAtMs;
      const firstSeq = Array.isArray(d.latest_audit_events) && typeof d.latest_audit_events[0]?.seq === "number"
        ? d.latest_audit_events[0].seq
        : 0;
      if (firstSeq > liveLastSeenAuditSeq) liveLastSeenAuditSeq = firstSeq;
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
          obsEl.textContent = `${snap.resource_count.toLocaleString()}개 (연결 관계 ${(snap.link_count || 0).toLocaleString()}건)`;
        } else {
          obsEl.textContent = "미수집";
        }
      }
      const rLbl = document.getElementById("liveActiveRulesLabel");
      if (rLbl) rLbl.textContent = "승인 대기";
      const rulesEl = document.getElementById("liveActiveRulesCount");
      const hilPending = typeof d.hil_pending_count === "number"
        ? d.hil_pending_count
        : (typeof d.hil_queue?.total === "number" ? d.hil_queue.total : null);
      const approvalItem = rulesEl?.closest(".ops-coverage-item");
      if (approvalItem) approvalItem.style.display = isLiteOpsMode() && !hilPending ? "none" : "";
      if (rulesEl) {
        rulesEl.textContent = typeof hilPending === "number"
          ? `${hilPending.toLocaleString()}건`
          : "미수집";
      }
      const dropEl = document.getElementById("liveDroppedFrames");
      if (dropEl && !liveSseTickCount) dropEl.textContent = "연결 준비 중";

      renderLiveSourceHealth(srcHealth, { detectDelta: false, effectiveScope: d.effective_scope ?? null });

      const tiles = buildLiveTilesFromPayload(d, defaultSub);
      replaceArray(LIVE_TILES, tiles);
      syncLiveTileFilterLabels();
      renderLiveTiles();
      updateLiveTileSyncNotice({
        deltaCount: 0,
        latestEventAt: derivedLatestAt,
        events1h: d.events_last_1h,
        events24h: d.events_last_24h,
      });
    }

    function hydrateGpuPanel(d) {
      const nodes = Array.isArray(d?.nodes) ? d.nodes : [];
      if (!nodes.length) {
        clearPanelForLive("gpu", "수집된 GPU 관측 노드가 없습니다 (미측정)");
        return;
      }
      const defaultSub = liveKnownSubs[0] || "미지정";
      const nvCveSummary = d && d.nvidia_driver_cve_summary && typeof d.nvidia_driver_cve_summary === "object"
        ? d.nvidia_driver_cve_summary
        : null;
      window.__opsNvidiaCveSummary = nvCveSummary;
      const nvAssessById = new Map();
      if (nvCveSummary && Array.isArray(nvCveSummary.node_assessments)) {
        nvCveSummary.node_assessments.forEach((a) => {
          if (a && a.gpu_id) nvAssessById.set(String(a.gpu_id), a);
        });
      }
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
          gpuVendor: n.gpu_vendor || (String(n.model || "").toLowerCase().includes("nvidia") ? "NVIDIA" : ""),
          osType: n.os_type || "",
          driverVersion: n.driver_version || "",
          cudaVersion: n.cuda_version || "",
          driverProvenance: n.driver_provenance || null,
          cveAssessment: nvAssessById.get(String(rawGpuId)) || null,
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
        const epCounts = nvCveSummary && nvCveSummary.epistemic_counts ? nvCveSummary.epistemic_counts : null;
        const conflictCnt = epCounts ? Number(epCounts.conflicting_evidence || 0) : 0;
        gpuCovEl.replaceChildren(
          mkBadge(conn.length > 0 ? "live" : "neutral", `수집 정상 ${conn.length} / ${mapped.length} 노드`, true),
          mkBadge(conflictCnt > 0 ? "sre" : "live", conflictCnt > 0 ? `드라이버 출처 불일치 ${conflictCnt}건 (수동 확인)` : "Zero-Touch 읽기 전용 · 자동 변경 없음", true),
          domEl("span", { className: "ops-coverage-item" }, mkIcon("/azure-icons/vm-scale-sets.svg"), "평균 VRAM 점유 ", domEl("strong", { text: avgVram === null ? "미수집" : `${avgVram}%` })),
          domEl("span", { className: "ops-coverage-item" }, "이상 징후 ", domEl("strong", { text: conn.length === 0 ? "미수집" : `${findingCnt}건` }), ` (${avgTemp === null ? "온도 미수집" : `평균 ${avgTemp}°C`})`),
          mkBadge("neutral", unconn > 0 ? `미연결 ${unconn}노드 (미수집)` : `모든 노드 연결됨 · 표본 ${d.sample_count || mapped.length}건`, true)
        );
      }
      renderGpu();
    }

    function isLiteOperationsMode() {
      const st = window.__FDAI_V1_STENCIL__;
      if (!st || !st.active) return false;
      const sid = String(st.stencilId || "").trim().toLowerCase();
      if (sid === "lite" || sid === "lite-observe-alert") return true;
      const dis = Array.isArray(st.disabledPanels) ? st.disabledPanels : [];
      return dis.includes("hil-queue");
    }
    window._fdaiIsLiteOpsMode = isLiteOperationsMode;

    function hydrateIncidentsPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const items = Array.isArray(d?.items) ? d.items : [];
      if (!items.length) {
        replaceArray(INCIDENTS, []);
        selectedIncId = "";
        renderIncidents();
        return;
      }
      const liteMode = isLiteOperationsMode();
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
            chips: [`운영 모드: ${String(h.mode || "shadow").toLowerCase() === "shadow" ? "관찰 모드" : hCleanParens(hMode(h.mode))}`, `상태: ${opsIncidentStateKo(e.state || st)}`],
            artifact: `correlation_id=${it.correlation_id || id} | canonical=${it.canonical_incident_id || id}${h.seq ? ` | seq=${h.seq}` : ""}`,
          };
        });
        (it.interventions || []).forEach((iv) => {
          const ivAct = String(iv.action || "guidance");
          const ivTitleMap = {
            guidance: "운영 가이드 메모 기록",
            dev_exception: "개발 예외 생성 요청",
            close: "운영자 종결 요청",
            triage_status: `상태 전환 (${iv.target_status === "resolved" ? "해결됨" : iv.target_status === "verifying" ? "효과 확인 중" : iv.target_status === "responding" ? "대응 진행 중" : iv.target_status === "review" ? "조치 검토" : "조사 중"})`,
            assign_owner: `담당자 지정 (${iv.owner || "미지정"})`,
            exempt_ttl: `기한부 예외 적용 (${iv.ttl_days || 30}일)`,
            escalate: `채널 에스컬레이션 (${iv.channel || "ops-channel"})`,
            hil_request: `승인 요청 상정 (${iv.linked_hil_id || "HIL"})`,
          };
          timeline.push({
            time: formatEventClockWithDate(iv.recorded_at),
            delta: ivAct === "hil_request" ? "승인 상정" : "개입",
            actor: iv.actor || "운영자",
            actorIcon: "",
            category: ivAct === "triage_status" && iv.target_status === "resolved" ? "verify" : "approval",
            catLabel: ivAct === "hil_request" ? "승인 요청" : hAct(ivAct),
            tone: ivAct === "triage_status" && iv.target_status === "resolved" ? "live" : "human",
            title: ivTitleMap[ivAct] || `운영자 개입 (${hAct(ivAct)})`,
            detail: iv.reason || "",
            chips: [
              iv.linked_hil_id ? `연결 승인: ${iv.linked_hil_id}` : `조치: ${ivTitleMap[ivAct] || hAct(ivAct)}`,
              "운영 이력 저장",
            ],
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
            chips: [`상태: ${opsIncidentStateKo(st)}`, `영역: ${hRes(it.vertical || "sre")}`],
            artifact: `correlation_id=${it.correlation_id || id}`,
          });
        }
        const vertKo = humanizeIncidentText(hRes(it.vertical || "resilience"));
        const resRaw = it.resource || it.target_ref || historyArr[0]?.entry?.resource_id || historyArr[0]?.entry?.target_ref || it.correlation_id || id;
        const resLeafRaw = leafResourceName(String(resRaw || "").replace(/^resource:/i, ""));
        const resLeaf = formatScopeLabelKo(resLeafRaw);
        const resKindKo = hCleanParens(hRes(resRaw));
        const resKo = /^scope-/i.test(String(resLeafRaw || ""))
          ? resLeaf
          : (resLeaf && resKindKo && !resKindKo.toLowerCase().includes(resLeaf.toLowerCase())
            ? `${resLeaf} (${resKindKo})`
            : (resKindKo || resLeaf || "대상 미지정"));
        const rawTitle = it.title || "";
        const resCntMatch = String(rawTitle || it.summary || "").match(/\((\d+)\s+resources?\)/i);
        const resourceCount = Number(it.affected_resource_count || (resCntMatch ? resCntMatch[1] : 1)) || 1;
        const titleKo = hCleanParens(humanizeIncidentText(rawTitle, it.policy_definition_id) || `${vertKo} · ${resKo} 장애`);
        const parsedSum = parseIncidentSummaryParts(it.summary || "", titleKo, resKo, resourceCount);
        const summaryKo = hCleanParens(parsedSum.summaryKo);
        const rawRuleId = String(parsedSum.ruleId || it.rule_id || "").trim();
        const isRuleConfirmed = !isResolved && (
          /^azure-policy\./i.test(rawRuleId)
          || /^defender\.assessment\./i.test(rawRuleId)
          || /^(?:postgresql-server|secret-store|object-storage|key-vault|storage-account)\./i.test(rawRuleId)
          || /^Azure Policy NonCompliant:/i.test(rawTitle)
          || /^Microsoft Defender for /i.test(rawTitle)
        );
        const rawHyp = String(it.hypothesis || it.root_cause || "").trim();
        const ruleConfirmedCause = `${parsedSum.ruleLabelKo || "정책·보안 기준 점검"}에서 기준 미준수가 확인되었습니다 (${parsedSum.affectedText || `${resourceCount.toLocaleString()}개 대상`}). 이 상태가 된 원인은 분석되지 않았습니다.`;
        const causeAnalyzed = Boolean(rawHyp && rawHyp !== it.summary);
        const hypothesisKo = causeAnalyzed
          ? hCleanParens(humanizeIncidentText(rawHyp))
          : (isResolved
            ? (summaryKo || "정상 상태로 복구되어 종결되었습니다.")
            : (isRuleConfirmed ? ruleConfirmedCause : "원인을 분석한 기록이 없습니다."));
        const openedMs = it.opened_at ? Date.parse(String(it.opened_at)) : NaN;
        const elapsedText = Number.isFinite(openedMs)
          ? (isResolved ? "종결됨" : `발생 ${formatEventFreshnessKo(openedMs)}`)
          : (isResolved ? "종결됨" : "경과 미확인");
        const shortTimeText = Number.isFinite(openedMs)
          ? (() => {
              const dt = new Date(openedMs);
              const mm = String(dt.getMonth() + 1).padStart(2, "0");
              const dd = String(dt.getDate()).padStart(2, "0");
              const hh = String(dt.getHours()).padStart(2, "0");
              const mi = String(dt.getMinutes()).padStart(2, "0");
              return `${mm}/${dd} ${hh}:${mi}`;
            })()
          : formatEventClockWithDate(it.opened_at);
        const slaText = `확인 이력 ${it.history_count || timeline.length}건`;
        const rawSub = String(it.subscription || "").trim();
        const realAgents = Array.isArray(it.involved_agents) && it.involved_agents.length
          ? Array.from(new Set(it.involved_agents.filter(Boolean)))
          : [it.lead_agent || "Heimdall"];
        // Prioritize explicit/triage-updated `st` (`it.state`) before upstream `lifecycle_state`/`status`
        const lifecycleLow = String(st || it.lifecycle_state || it.status || "").toLowerCase();
        const linkedHilRef = it.linked_hil || it.approval_id || null;
        const needsApproval = !isResolved && !liteMode && (Boolean(linkedHilRef) || /approv|hil|waiting/.test(lifecycleLow));
        const isMitigating = !isResolved && !needsApproval && /mitigat|respond|execut|remediat/.test(lifecycleLow);
        const isVerifying = !isResolved && !needsApproval && /verify|validat/.test(lifecycleLow);
        const isExplicitInvestigating = !isResolved && !needsApproval && !isMitigating && !isVerifying && lifecycleLow === "investigating";
        const isActionReview = !isResolved && !needsApproval && !isMitigating && !isVerifying && !isExplicitInvestigating && (isRuleConfirmed || lifecycleLow === "review");
        const leadActorKo = hActor(realAgents[0] || "Heimdall");
        const phases = liteMode
          ? (isResolved
              ? [
                  { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadActorKo },
                  { n: "2. 조치 가이드", st: "done", badge: "확인 완료", tone: "live", who: "운영자 · CLI/Terraform" },
                  { n: "3. 해소 재검증", st: "done", badge: "검증됨", tone: "live", who: "상태 재검증 · 자동 수집" },
                ]
              : isVerifying
                ? [
                    { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadActorKo },
                    { n: "2. 조치 가이드", st: "done", badge: "적용 완료", tone: "live", who: "운영자 · CLI/Terraform" },
                    { n: "3. 해소 재검증", st: "current", badge: "효과 확인 중", tone: "sre", who: "상태 재검증 · 자동 수집" },
                  ]
                : isMitigating
                  ? [
                      { n: "1. 탐지·관측", st: "done", badge: "완료", tone: "live", who: leadActorKo },
                      { n: "2. 조치 가이드", st: "current", badge: "대응 진행 중", tone: "sre", who: "운영자 · CLI/Terraform" },
                      { n: "3. 해소 재검증", st: "wait", badge: "예정", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                    ]
                  : isActionReview
                    ? [
                        { n: "1. 탐지·관측", st: "done", badge: "규칙 확인", tone: "live", who: leadActorKo },
                        { n: "2. 조치 가이드", st: "current", badge: "조치 검토", tone: sevMeta.tone, who: "CLI · Terraform 준비됨" },
                        { n: "3. 해소 재검증", st: "wait", badge: "대기", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                      ]
                    : [
                        { n: "1. 탐지·관측", st: "current", badge: "조사 중", tone: sevMeta.tone, who: leadActorKo },
                        { n: "2. 조치 가이드", st: "wait", badge: "준비 시", tone: "neutral", who: "운영자 · CLI/Terraform" },
                        { n: "3. 해소 재검증", st: "wait", badge: "예정", tone: "neutral", who: "상태 재검증 · 자동 수집" },
                      ])
          : (isResolved
              ? [
                  { n: "1. 조사", st: "done", badge: "완료", tone: "live", who: leadActorKo },
                  { n: "2. 승인", st: "done", badge: "해당 완료", tone: "live", who: hActor("Var") },
                  { n: "3. 대응", st: "done", badge: "완료", tone: "live", who: hActor("Thor") },
                  { n: "4. 검증", st: "done", badge: "검증됨", tone: "live", who: "효과 검증기 · 운영 이력" },
                ]
              : needsApproval
                ? [
                    { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: leadActorKo },
                    { n: "2. 승인", st: "current", badge: "승인 대기", tone: "human", who: hActor("Var") },
                    { n: "3. 대응", st: "wait", badge: "대기", tone: "neutral", who: hActor("Thor") },
                    { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
                  ]
                : isMitigating
                  ? [
                      { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: leadActorKo },
                      { n: "2. 승인", st: "done", badge: "확인됨", tone: "live", who: hActor("Var") },
                      { n: "3. 대응", st: "current", badge: "조치 중", tone: "sre", who: hActor("Thor") },
                      { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
                    ]
                  : isVerifying
                    ? [
                        { n: "1. 조사", st: "done", badge: "수집됨", tone: "live", who: leadActorKo },
                        { n: "2. 승인", st: "done", badge: "확인됨", tone: "live", who: hActor("Var") },
                        { n: "3. 대응", st: "done", badge: "완료", tone: "live", who: hActor("Thor") },
                        { n: "4. 검증", st: "current", badge: "효과 확인 중", tone: "sre", who: "효과 검증기 · 운영 이력" },
                      ]
                    : isActionReview
                      ? [
                          { n: "1. 조사", st: "done", badge: "규칙 확인", tone: "live", who: leadActorKo },
                          { n: "2. 조치·승인", st: "current", badge: "조치 검토", tone: sevMeta.tone, who: `권장안 준비 · ${hActor("Var")}` },
                          { n: "3. 대응", st: "wait", badge: "대기", tone: "neutral", who: hActor("Thor") },
                          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
                        ]
                      : [
                          { n: "1. 조사", st: "current", badge: "조사 중", tone: sevMeta.tone, who: leadActorKo },
                          { n: "2. 승인", st: "wait", badge: "필요 시", tone: "neutral", who: hActor("Var") },
                          { n: "3. 대응", st: "wait", badge: "대기", tone: "neutral", who: hActor("Thor") },
                          { n: "4. 검증", st: "wait", badge: "예정", tone: "neutral", who: "효과 검증기 · 운영 이력" },
                        ]);
        const sevRank = sev === "critical" ? 1 : (sev === "high" ? 2 : (sev === "medium" ? 3 : 4));
        const cleanTimeline = timeline.map((ev, tIdx) => ({
          ...ev,
          title: tIdx === 0 && !isResolved
            ? (ev.catLabel && ev.catLabel !== "기록" ? `${ev.catLabel} · 장애 탐지 및 등록` : "보안·정책 기준 이탈 최초 탐지")
            : hCleanParens(humanizeIncidentText(ev.title)),
          detail: parseIncidentSummaryParts(ev.detail, titleKo, resKo, resourceCount).summaryKo,
        }));
        const statusLabel = isResolved
          ? "해결됨"
          : (needsApproval
            ? "승인 대기"
            : (isMitigating
              ? "대응 진행 중"
              : (isVerifying
                ? "효과 확인 중"
                : (isActionReview ? "조치 검토" : "조사 중"))));
        const checklistItems = isRuleConfirmed
          ? [
              { done: true, label: "장애 탐지 및 규칙 미준수 확인", owner: leadActorKo },
              { done: true, label: "권장 조치안(Dry-Run · az CLI · Terraform) 준비", owner: "조치 가이드" },
              { done: isResolved, label: liteMode ? "조치 적용 및 상태 재검증" : "조치 적용 및 독립 효과 검증", owner: liteMode ? "운영자 · 상태 재검증" : "효과 검증기 · 운영 이력" },
            ]
          : [
              { done: true, label: "장애 목록 반영 확인", owner: leadActorKo },
              { done: isResolved, label: liteMode ? "조치 적용 및 상태 재검증" : "독립 효과 확인 및 종결", owner: liteMode ? "운영자 · 상태 재검증" : "효과 검증기 · 운영 이력" },
            ];
        return {
          id,
          rawTitle,
          rawSub,
          openedMs: Number.isFinite(openedMs) ? openedMs : 0,
          resourceCount,
          sevRank,
          isRuleConfirmed,
          liteMode,
          ruleId: rawRuleId,
          policyDefinitionId: it.policy_definition_id || "",
          ruleLabelKo: parsedSum.ruleLabelKo,
          affectedText: parsedSum.affectedText,
          owner: it.owner || "",
          exemption: it.exemption || null,
          filterFacts: { severity: it.severity, status: st, scope: rawSub },
          canonicalId: it.canonical_incident_id || "",
          correlationId: it.correlation_id || "",
          lastSeq: it.last_seq ?? null,
          rawResource: resRaw,
          title: titleKo,
          sub: rawSub,
          resource: resKo,
          origin: it.origin === "human-manual" ? "운영자 수동 등록" : "자동 감지",
          icon: iconForResourceType(it.vertical),
          tone: isResolved ? "live" : (needsApproval ? "human" : sevMeta.tone),
          status: statusLabel,
          severity: sevMeta.label,
          sevCode: sevMeta.code,
          time: formatEventClockWithDate(it.opened_at),
          shortTime: shortTimeText,
          elapsed: elapsedText,
          sla: slaText,
          blastRadius: `${vertKo} · ${resKo}`,
          confidence: isRuleConfirmed ? "규칙 검증 (실제 운영 데이터)" : "실제 운영 데이터",
          authorityMode: liteMode
            ? "Lite 관찰·조치 가이드 · CLI/Terraform 직접 적용 후 재검증"
            : "조회 전용 · 변경 시 담당자 승인 필수",
          vertical: vertKo,
          agents: realAgents,
          linkedHil: linkedHilRef,
          headline: titleKo,
          summary: summaryKo,
          hypothesis: hypothesisKo,
          causeAnalyzed,
          recommendedAction: isResolved
            ? "사후 효과 확인 및 기준선 유지 확인 완료"
            : (liteMode
              ? "아래 권장 조치안(az CLI · Terraform)을 검토·적용한 뒤 '상태 재검증'으로 해소를 확인하세요."
              : (isRuleConfirmed
                ? "아래 권장 조치안(Dry-Run · az CLI · Terraform)을 검토한 뒤 승인 요청을 상정하거나 직접 조치하세요."
                : "대응 타임라인 확인 후 필요 시 운영 개입 또는 승인 요청 진행")),
          limitation: liteMode
            ? "Lite 관찰 전용 모드입니다. 자동 변경 대신 Dry-Run·az CLI·Terraform 가이드를 제공하며, 조치 후 재검증으로 해소를 확인합니다."
            : "조회 전용 화면이며 실제 클라우드 변경은 승인된 실행 경로만 허용됩니다.",
          hops: [resKo],
          metrics: Array.isArray(it.metrics) && it.metrics.length ? it.metrics : [],
          checklist: checklistItems,
          aiSummary: `${vertKo} 영역의 ${resKo}에서 ${sevMeta.label}(${sevMeta.code}) 등급 장애가 확인되었습니다. ${summaryKo}`,
          phases,
          timeline: cleanTimeline,
        };
      });
      replaceArray(INCIDENTS, mapped);
      if (!mapped.some((it) => it.id === selectedIncId)) selectedIncId = mapped[0].id;
      renderIncidents();
    }

    function hydrateHilPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      hilTotalCountFromDb = typeof d?.pending_count === "number"
        ? d.pending_count
        : (typeof d?.total_count === "number" ? Math.max(d.total_count, items.length) : items.length);
      if (!items.length) {
        replaceArray(HIL_ITEMS, []);
        selectedHilId = "";
        renderHilQueue();
        return;
      }
      const defaultSub = liveKnownSubs[0] || "미지정";
      const nowEpochMs = Date.now();
      const mapped = items.map((it) => {
        const id = it.approval_id || it.key || "hil-unknown";
        const st = String(it.status || "pending").toLowerCase();
        const isApproved = st === "approve" || st === "approved" || st === "approved_ready_to_execute";
        const isRejected = st === "reject" || st === "rejected" || st === "cancelled";
        const expiresAtRaw = String(it.approval_context?.expires_at || "").trim();
        const parsedExpMs = expiresAtRaw ? Date.parse(expiresAtRaw) : NaN;
        const parkedMs = Date.parse(String(it.parked_at || it.updated_at || ""));
        const rawTtlSec = typeof it.approval_context?.ttl_seconds === "number" ? it.approval_context.ttl_seconds : null;
        const effectiveExpMs = Number.isFinite(parsedExpMs)
          ? parsedExpMs
          : (Number.isFinite(parkedMs) && rawTtlSec !== null ? (parkedMs + rawTtlSec * 1000) : NaN);
        const isExpired = !isApproved && !isRejected && (
          st === "expired" || Boolean(it.expired) || (Number.isFinite(effectiveExpMs) && effectiveExpMs <= nowEpochMs)
        );
        const isPending = st === "pending" && !isExpired;
        const ttlMin = isPending && Number.isFinite(effectiveExpMs)
          ? Math.max(1, Math.ceil((effectiveExpMs - nowEpochMs) / 60000))
          : null;
        const sev = String(it.severity || "low").toLowerCase();
        const sevKo = hSev(sev);
        const tone = isExpired
          ? "neutral"
          : (!isPending ? (isApproved ? "live" : "sec") : (sev === "critical" || sev === "high" ? "sre" : "human"));
        const reasons = (it.approval_context && Array.isArray(it.approval_context.reasons)) ? it.approval_context.reasons.join("; ") : "";
        const actKo = hAct(it.action_type || "remediate.action");
        const ruleKo = hRule(it.rule_id);
        const catKo = hRes(it.category || "policy");
        const leafName = hShortRes(leafResourceName(it.target_resource_ref) || shortRef(it.target_resource_ref || it.rule_id));
        const tgtKo = hCleanParens(hRes(it.target_resource_ref || it.rule_id));
        const rawModeLow = String(it.mode || "shadow").toLowerCase();
        const modeClean = rawModeLow === "shadow" ? "관찰 모드" : hCleanParens(hMode(it.mode || "shadow"));
        const rawRollback = String(it.rollback_ref || "").trim();
        const shortRollback = rawRollback.length > 36 ? `${rawRollback.slice(0, 28)}…${rawRollback.slice(-6)}` : (rawRollback || "미확인");
        const sevRank = sev === "critical" ? 0 : sev === "high" ? 1 : sev === "medium" ? 2 : 3;
        const blastScopeKo = (() => {
          const br = it.blast_radius;
          if (!br || typeof br !== "object") return "미확인";
          if (br.cluster) {
            const sup = typeof br.supporting_resource_count === "number" ? ` · 보조 리소스 ${br.supporting_resource_count}개` : "";
            return `클러스터 ${br.cluster}${sup}`;
          }
          const sc = String(br.scope || "").toLowerCase();
          const scKo = sc === "resource" ? "단일 리소스" : (sc === "resource_group" ? "리소스 그룹" : (sc === "subscription" ? "구독 범위" : hRes(br.scope || "단일 리소스")));
          return `${scKo} · ${br.count ?? 1}개 제한`;
        })();
        const submitterRaw = String(it.submitter_oid || "system:control-loop");
        const submitterKo = submitterRaw === "system:control-loop" ? "자동 정책 점검" : hActor(submitterRaw);
        const statusKo = isExpired
          ? "기한 만료 (자동 거부)"
          : (isPending ? "승인 대기" : (isApproved ? (st === "approved_ready_to_execute" ? "승인 완료 · 실행 대기" : "승인 기록됨") : "거절됨"));
        const corrId = String(it.correlation_id || "").trim();
        const hasRealIncident = Boolean(corrId) && (
          /^inc[-_]|^corr-local-incident-/i.test(corrId)
          || (Array.isArray(INCIDENTS) && INCIDENTS.some((x) => x.correlationId === corrId || x.id === corrId))
        );
        const aiSummaryText = isExpired
          ? `${leafName}에 대한 '${actKo}' 승인 요청은 유효 기한(${Number.isFinite(effectiveExpMs) ? formatEventClockWithDate(effectiveExpMs) : "만료"})이 지나 자동 거부(실행 차단)되었습니다.`
          : (isApproved
            ? `${leafName}에 대한 '${actKo}' 승인 요청이 승인 기록되었습니다. 승인 범위 외 자동 변경은 차단됩니다.`
            : `${leafName}에서 '${ruleKo}' 위반(심각도 ${sevKo})이 감지되어 '${actKo}' 조치에 대한 담당자 승인이 대기 중입니다. 명시적 승인 전까지 변경은 실행되지 않으며 기한 만료 시 자동 거부됩니다.`);
        return {
          id,
          auditSeq: typeof it.audit_seq === "number" ? it.audit_seq : null,
          rawAction: it.action_type || "",
          rawRuleId: it.rule_id || "",
          rawTarget: it.target_resource_ref || "",
          rawRollbackRef: rawRollback,
          rawSub: defaultSub,
          rawKey: it.key || "",
          rawCorrelationId: corrId,
          filterFacts: { severity: it.severity, status: isExpired ? "expired" : st, scope: it.subscription || defaultSub },
          rawIdempotencyKey: it.idempotency_key || "",
          expiresAt: Number.isFinite(effectiveExpMs) ? new Date(effectiveExpMs).toISOString() : "",
          expired: isExpired,
          localDecision: it.local_decision && typeof it.local_decision === "object" ? it.local_decision : null,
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
          status: statusKo,
          urgent: isPending && ttlMin !== null && ttlMin <= 15,
          pending: isPending,
          sevRank,
          ttlMin,
          mode: `${modeClean} · 정족수 ${it.quorum_required || "1"}`,
          risk: `심각도 ${sevKo} · 승인 필수`,
          riskShort: `심각도 ${sevKo}`,
          time: shortClock(it.parked_at || it.updated_at),
          humanTime: hTime(it.parked_at || it.updated_at),
          linkedInc: hasRealIncident ? corrId : null,
          what: hCleanParens(`${tgtKo}(${leafName})에 '${actKo}' 조치를 적용합니다.`),
          why: hCleanParens(reasons || `'${ruleKo}' 위반이 감지되어 담당자 검토가 필요합니다 (요청: ${submitterKo}).`),
          before: [`- 위반 기준: ${ruleKo}`, `- 대상 리소스: ${leafName}`],
          after: [hCleanParens(`+ 제안 조치: ${actKo} · ${modeClean}`), `+ 롤백 기준: ${shortRollback}`],
          safeguards: [
            ["중지 조건", it.stop_condition ? "정의됨" : "미정의"],
            ["롤백 검증", rawRollback ? "롤백 기준 확보" : "미확인"],
            ["영향 반경", blastScopeKo],
            ["사전 모의 검증", it.dry_run_status ? hCleanParens(hMode(it.dry_run_status)) : "미확인"],
            ["대상 잠금", it.target_resource_ref ? `${leafName} 논리 잠금` : "미확인"],
            ["중복 실행 방지", it.idempotency_key ? "멱등키 고정됨" : "미확인"],
            ["2단계 감사", typeof it.audit_seq === "number" ? `이력 #${it.audit_seq} 연결됨` : "운영 이력 기록 준비"],
          ],
          aiSummary: hCleanParens(aiSummaryText),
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
        const rawPkgSpec = String(it.package || it.package_name || "").trim();
        const pkgSplit = rawPkgSpec.match(/^([A-Za-z0-9_.@-]+?)(?:==|>=|~=|!=|<=|>|<)(.+)$/);
        const pkgName = pkgSplit ? pkgSplit[1].trim() : rawPkgSpec;
        const pkgSpecVer = pkgSplit ? pkgSplit[2].trim() : "";
        const pkgDisplay = pkgSpecVer ? `${pkgName} (${pkgSpecVer})` : pkgName;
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
          humanTitle = pkgDisplay
            ? `${advPrimary} · ${pkgDisplay} 취약 패키지`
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
        setSelectOptions(repoSel, repos.map((r) => ({ value: r, label: r })), "등록된 저장소 없음 (미측정)");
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

      function describeVrPredictiveFinding(f) {
        const sig = String(f.signal || "").toLowerCase();
        const resShort = shortRef(f.resource_ref);
        const resName = String(resShort).split("/").pop() || resShort || "대상 리소스";
        const obs = String(f.observation || "");
        if (sig.includes("private-endpoint")) {
          return {
            tier: "latent",
            tierLabel: "노출 · 공용망",
            tone: "sre",
            exposure: "exposed",
            expLabel: "외부 노출",
            humanTitle: `스토리지 공용망 노출 (Private Endpoint 미적용 · ${resName})`,
            listHint: "외부 인터넷에서 스토리지 엔드포인트로 직접 접근 시도가 가능한 상태입니다.",
            evidence: `${resName} 스토리지 계정에 Private Endpoint가 연결되지 않아 공용 네트워크 경로가 열려 있습니다. SAS 토큰 유출이나 인증 오설정 시 외부에서 바로 데이터 접근이 가능해집니다.`,
            hops: [
              "외부 공용 인터넷 경로 노출 (Private Endpoint 미적용)",
              `${resName} 스토리지 공용 엔드포인트 인증·권한 경계`,
              "저장된 운영 데이터 무단 열람·유출 또는 랜섬웨어 암호화 위험",
            ],
            recommendedSteps: [
              `${resName} 스토리지에 VNet Private Endpoint를 생성하고 Private DNS 영역을 연결하세요.`,
              "애플리케이션 접근 경로를 사설 IP로 전환한 뒤 공용 네트워크 액세스를 차단(Disabled)하세요.",
              "설정 기준선 화면에서 기준선 준수 전환을 재확인하세요.",
            ],
            limitation: "공용망 노출 구성 위반 실측이며 실제 무단 접근이 확정된 상태는 아닙니다. 사설망 전환 전 연결 서비스 영향 범위를 사전 점검하세요.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 노출 기준 확인 →",
          };
        }
        if (sig.includes("private-cluster")) {
          return {
            tier: "latent",
            tierLabel: "노출 · 공용망",
            tone: "sre",
            exposure: "exposed",
            expLabel: "외부 노출",
            humanTitle: `AKS API 서버 공용망 노출 (Private Cluster 미적용 · ${resName})`,
            listHint: "Kubernetes 제어 평면 API가 공용 IP로 열려 있어 외부 정찰·무차별 대입 표적이 됩니다.",
            evidence: `${resName} AKS 클러스터가 Private Cluster로 구성되지 않아 Kubernetes API 서버가 공용 네트워크에 노출되어 있습니다. Kubeconfig·토큰 탈취 시 외부에서 직접 클러스터 제어 명령을 실행할 위험이 있습니다.`,
            hops: [
              "공용 인터넷에서 AKS 제어 평면 API 엔드포인트 도달 가능",
              `${resName} 클러스터 RBAC·인증 토큰 경계`,
              "파드 권한 탈취·컨테이너 침투 및 클러스터 전체 장악 위험",
            ],
            recommendedSteps: [
              "Private Cluster 전환 또는 API Server Authorized IP Ranges를 운영 관리망으로 제한하세요.",
              "Entra ID 기반 Kubernetes RBAC 및 로컬 계정 비활성화 여부를 함께 점검하세요.",
              "클러스터 접근 감사 로그가 정상 수집되는지 탐지 커버리지에서 확인하세요.",
            ],
            limitation: "클러스터 공용망 노출 구성 실측입니다. 즉시 Private Cluster 재생성 시 배포 파이프라인 접근 경로를 함께 점검해야 합니다.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 AKS 보안 기준 확인 →",
          };
        }
        if (sig.includes("purge-protection")) {
          return {
            tier: "latent",
            tierLabel: "노출 · 비밀 보호",
            tone: "sre",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `Key Vault 영구 삭제 보호 미적용 (${resName})`,
            listHint: "권한 탈취 시 암호화 키·비밀이 영구 파기되어 서비스 복구가 불가능해질 수 있습니다.",
            evidence: `${resName} Key Vault에 영구 삭제 보호(Purge Protection)가 비활성화되어 있습니다. 공격자나 실수로 키·인증서가 영구 삭제(Purge)될 경우 복구 유예 기간 없이 즉시 소실됩니다.`,
            hops: [
              "Key Vault 관리 권한 탈취 또는 운영 오조작 발생",
              `${resName}의 Purge Protection 비활성 상태 악용`,
              "암호화 키·비밀 영구 소실 및 데이터 복구 불가(랜섬웨어 파기 위험)",
            ],
            recommendedSteps: [
              `${resName} Key Vault에서 Soft Delete(90일)와 Purge Protection 활성화를 검토하세요.`,
              "활성화 후에는 되돌릴 수 없으므로 임시 테스트용 Vault 여부를 먼저 확인하세요.",
              "Key Vault RBAC 삭제 권한 보유자 범위를 최소 권한으로 축소하세요.",
            ],
            limitation: "비밀 보호 장치 미설정 구성 실측입니다. Purge Protection은 한 번 켜면 해제가 불가하므로 승인 절차 후 적용합니다.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 Key Vault 기준 확인 →",
          };
        }
        if (sig.includes("diagnostic-settings-required")) {
          const targetKind = sig.includes("secret-store")
            ? "Key Vault"
            : sig.includes("postgresql")
            ? "PostgreSQL"
            : sig.includes("object-storage")
            ? "스토리지"
            : "리소스";
          return {
            tier: "predictive",
            tierLabel: "점검 · 감사 공백",
            tone: "human",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `${targetKind} 감사·진단 로그 미수집 (${resName})`,
            listHint: "비정상 접근·비밀 조회·데이터 반출이 발생해도 사후 추적과 침해 탐지가 어렵습니다.",
            evidence: `${resName} (${targetKind})에 진단 설정이 연결되지 않아 접근·감사 로그가 Log Analytics로 수집되지 않고 있습니다. 이상 행위가 발생해도 발생 시점과 영향 범위를 추적하기 어려운 상태입니다.`,
            hops: [
              `${resName} (${targetKind}) 대상 비정상 조회·권한 남용 시도`,
              "진단·감사 로그 미수집으로 실시간 탐지 규칙 미작동",
              "이상 징후 인지 지연 및 사후 조사 기록 누락 위험",
            ],
            recommendedSteps: [
              `${resName}에 진단 설정을 구성해 접근·감사 로그를 중앙 Log Analytics Workspace로 전송하세요.`,
              "탐지 준비도 화면에서 해당 리소스의 진단 설정 상태가 '정상'으로 전환되는지 확인하세요.",
              "민감 작업(비밀 열람, 대량 조회) 경보 규칙 연결 여부를 점검하세요.",
            ],
            limitation: "직접 침해가 아닌 로그 미수집 사전 점검 신호입니다 (진단 로그 미수집).",
            nextAction: "detection-readiness",
            nextLabel: "탐지 커버리지에서 로그 수집 상태 확인 →",
          };
        }
        if (sig.includes("managed-identity")) {
          return {
            tier: "latent",
            tierLabel: "노출 · 자격증명",
            tone: "sre",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `VM Managed Identity 미할당 (${resName})`,
            listHint: "관리형 ID가 없어 정적 비밀번호·액세스 키를 코드나 환경변수에 저장할 위험이 높습니다.",
            evidence: `${resName} 가상 머신에 Azure Managed Identity가 할당되지 않았습니다. 관리형 ID 없이 외부 Azure 리소스에 접근할 경우 만료되지 않는 정적 자격 증명(키·비밀번호)이 VM 내부에 남아 유출 경로가 될 수 있습니다.`,
            hops: [
              `${resName} VM 내부 설정·환경변수에 정적 자격 증명 보관 가능성`,
              "VM 침투 또는 디스크 스냅샷 노출 시 정적 키 탈취",
              "연결된 스토리지·Key Vault·DB로의 측면 이동(Lateral Movement)",
            ],
            recommendedSteps: [
              `${resName}에 System-assigned 또는 User-assigned Managed Identity를 할당하세요.`,
              "VM 내부 워크로드가 정적 키 대신 Managed Identity 토큰으로 Key Vault·스토리지에 접근하도록 전환하세요.",
              "기존 정적 액세스 키·서비스 주체 시크릿을 폐기하고 설정 기준선에서 재검증하세요.",
            ],
            limitation: "권한·자격증명 구성 위험 실측이며 VM 내 실제 정적 키 존재 여부는 별도 코드·호스트 점검이 필요합니다.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 ID 기준 확인 →",
          };
        }
        if (sig.includes("high-availability")) {
          return {
            tier: "predictive",
            tierLabel: "점검 · 가용성",
            tone: "neutral",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `PostgreSQL 고가용성(HA) 미구성 (${resName})`,
            listHint: "단일 영역 장애나 유지보수 시 데이터베이스 중단 및 서비스 장애로 직결될 수 있습니다.",
            evidence: `${resName} PostgreSQL 서버에 영역 중복 고가용성(Zone-Redundant HA)이 구성되어 있지 않습니다. 가용 영역 장애 또는 노드 패치 시 자동 장애 조치가 작동하지 않아 운영 서비스가 중단될 수 있습니다.`,
            hops: [
              "단일 가용 영역 장애 또는 계획되지 않은 노드 재시작 발생",
              `${resName} 대기 복제본 부재로 자동 장애 조치(Failover) 불가`,
              "연결된 운영 API 트랜잭션 실패 및 서비스 가용성 저하",
            ],
            recommendedSteps: [
              `${resName}의 운영 중요도(프로덕션 vs 개발)를 확인하고 Zone-Redundant HA 활성화를 검토하세요.`,
              "자동 백업 보존 기간과 PITR(시점 복구) 검증 이력을 점검하세요.",
              "개발·임시 DB라면 환경 태그를 명시해 예외 정책으로 관리하세요.",
            ],
            limitation: "가용성·복원력 사전 점검 신호이며 보안 침해 CVE와는 구분됩니다.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 DB 구성 확인 →",
          };
        }
        if (sig.includes("environment-tag")) {
          return {
            tier: "predictive",
            tierLabel: "점검 · 자산 분류",
            tone: "neutral",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `VM 환경(environment) 태그 누락 (${resName})`,
            listHint: "운영/개발 경계가 미분류되어 프로덕션 보안 정책과 변경 잠금이 누락될 수 있습니다.",
            evidence: `${resName} 가상 머신에 필수 'environment' 태그가 비어 있습니다. 자산이 운영(prod)인지 개발(dev)인지 자동 판별할 수 없어, 프로덕션 전용 보안 가드·백업·변경 승인 정책 적용 대상에서 누락될 위험이 있습니다.`,
            hops: [
              `${resName} 자산의 environment 태그 누락 (자산 분류 공백)`,
              "프로덕션 전용 보안·감사·변경 잠금 정책 자동 매칭 누락",
              "미관리 서버(Shadow IT)화 및 비승인 변경·노출 위험 증가",
            ],
            recommendedSteps: [
              `${resName} 리소스에 정확한 environment 태그(예: prod, staging, dev)를 부여하세요.`,
              "리소스 생성 템플릿(Terraform/IaC)에 필수 태그 정책을 추가해 재발을 방지하세요.",
              "태그 반영 후 설정 기준선 화면에서 준수 전환을 확인하세요.",
            ],
            limitation: "직접적인 코드 취약점(CVE)이 아닌 자산 거버넌스·보안 경계 분류 공백 신호입니다.",
            nextAction: "configuration-baselines",
            nextLabel: "설정 기준선에서 태그 정책 확인 →",
          };
        }
        if (sig.includes("restart") || sig.includes("anomaly") || sig.includes("spike")) {
          const sigKo = hRes(f.signal || "런타임 이상 신호");
          return {
            tier: "predictive",
            tierLabel: "점검 · 런타임 이상",
            tone: "human",
            exposure: "internal",
            expLabel: "내부망",
            humanTitle: `${sigKo} (${resName})`,
            listHint: "반복 재시작·이상 징후가 감지되어 원인 점검이 필요합니다.",
            evidence: `${resName} 대상에서 '${sigKo}' 런타임 이상 신호가 포착되었습니다. 확인된 취약점(CVE)이 아니므로 장애·리소스 한계·보안 이상 여부를 읽기 전용으로 확인해야 합니다.`,
            hops: [
              `런타임 이상 감지 (${sigKo})`,
              `${resName} 워크로드 상태·로그·최근 변경 확인 필요`,
              "원인 미조치 시 서비스 불안정 또는 비정상 행위 확산 가능성",
            ],
            recommendedSteps: [
              `장애 대응 및 운영 이력에서 ${resName}의 최근 재시작·변경 내역을 확인하세요.`,
              "OOM·설정 오류·외부 요청 급증 여부를 구분한 뒤 안전하게 완화 조치를 검토하세요.",
            ],
            limitation: "런타임 상관 이상 신호이며 확인된 취약점(CVE)이 아닙니다. 자동 변경 없이 감시 전용 조사와 검토만 지원합니다.",
            nextAction: "incidents",
            nextLabel: "장애 대응 워크벤치 확인 →",
          };
        }
        const sigKo = hRes(f.signal || "이상 감지 신호");
        return {
          tier: "predictive",
          tierLabel: "점검 · 사전 신호",
          tone: f.severity === "high" || f.severity === "critical" ? "sre" : "human",
          exposure: "internal",
          expLabel: "내부망",
          humanTitle: `${sigKo} (${resName})`,
          listHint: obs ? `${sigKo} 관련 구성·행위 이상 신호가 감지되어 사전 점검이 필요합니다.` : "실시간 분석기에서 사전 점검 신호가 포착되었습니다.",
          evidence: `${resName} 대상에서 '${sigKo}' 사전 점검 신호가 관측되었습니다. 확인된 취약점(CVE)으로 단정하기 전에 실제 노출 여부와 영향 범위를 읽기 전용으로 확인해야 합니다.`,
          hops: [
            `관측 신호 포착 (${sigKo})`,
            `${resName} 구성·권한·접근 경계 검증 필요`,
            "미조치 시 보안 경계 약화 또는 운영 이상 확대 가능성",
          ],
          recommendedSteps: [
            `${resName}의 현재 구성과 최근 변경 이력을 읽기 전용으로 점검하세요.`,
            "실제 외부 노출 또는 민감 자산 연결 여부를 확인한 뒤 필요한 완화 조치를 승인 절차로 진행하세요.",
          ],
          limitation: "상관 신호 기반 사전 점검 항목이며 확인된 취약점(CVE)이 아닙니다. 자동 변경 없이 감시 전용 조사와 검토만 지원합니다.",
          nextAction: "incidents",
          nextLabel: "장애 대응 워크벤치 확인 →",
        };
      }

      const vrBackend = d?.vulnerability_risk && typeof d.vulnerability_risk === "object" ? d.vulnerability_risk : null;
      VR_BACKEND_SUMMARY = vrBackend;
      const issueTierMap = vrBackend?.code_issue_tiers && typeof vrBackend.code_issue_tiers === "object" ? vrBackend.code_issue_tiers : {};
      const classifyFallbackCodeTier = (it) => {
        const hasCve = Array.isArray(it.advisory_ids) && it.advisory_ids.some((a) => /^(?:CVE|GHSA)-/i.test(String(a || "").trim()));
        if (hasCve || it.known_exploited) return "confirmed";
        return "latent";
      };
      const humanConfidenceLabel = (confKey) => {
        if (confKey === "proven") return "실행 입증";
        if (confKey === "verified") return "규칙 검증";
        if (confKey === "corroborated") return "교차 확인";
        if (confKey === "hypothesis") return "상관 신호 (검토 필요)";
        return "스캐너 보고";
      };

      const vrMapped = [];
      const seenVrIds = new Set();
      const allocVrId = (rawId, fallbackPrefix, idx) => {
        const base = String(rawId || `${fallbackPrefix}-${idx + 1}`).trim() || `${fallbackPrefix}-${idx + 1}`;
        if (!seenVrIds.has(base)) {
          seenVrIds.add(base);
          return base;
        }
        let n = 2;
        while (seenVrIds.has(`${base}#${n}`)) n += 1;
        const uniq = `${base}#${n}`;
        seenVrIds.add(uniq);
        return uniq;
      };
      const cloudSourceList = vrBackend && Array.isArray(vrBackend.cloud_findings)
        ? vrBackend.cloud_findings
        : findings;
      const cloudLatentItems = [];
      const cloudPredictiveItems = [];
      cloudSourceList.forEach((f, idx) => {
        const desc = describeVrPredictiveFinding(f);
        const tier = f.tier || desc.tier || "predictive";
        const conf = ["proven", "verified", "corroborated", "reported", "hypothesis"].includes(String(f.confidence || "").toLowerCase())
          ? String(f.confidence).toLowerCase()
          : (tier === "latent" ? "verified" : "hypothesis");
        const confLabel = humanConfidenceLabel(conf);
        const exposure = f.public_network_exposed ? "exposed" : desc.exposure;
        const expLabel = f.public_network_exposed ? "외부 노출 (공용망)" : desc.expLabel;
        const topoHops = Array.isArray(f.topology_hops) && f.topology_hops.length
          ? f.topology_hops.map((h) => `연결 리소스: ${h}`)
          : [];
        const combinedHops = [...desc.hops, ...topoHops].slice(0, 6);
        const entry = {
          id: allocVrId(String(f.finding_id || "").slice(0, 14), "FIND", idx),
          rawTargetId: f.resource_ref || f.finding_id || "",
          rawSignal: f.signal || "",
          rawObservation: f.observation || "",
          filterFacts: { severity: f.severity, status: f.status || f.state, scope: f.subscription || f.scope_ref },
          tier,
          tierLabel: desc.tierLabel,
          tone: desc.tone,
          title: desc.humanTitle,
          humanTitle: desc.humanTitle,
          listHint: desc.listHint,
          resource: shortRef(f.resource_ref),
          icon: iconForResourceType(f.resource_ref || "", f.signal || ""),
          exposure,
          expLabel,
          conf,
          confLabel,
          time: shortClock(f.occurred_at || f.updated_at),
          timeMs: Date.parse(String(f.occurred_at || f.updated_at || "")) || 0,
          hops: combinedHops,
          evidence: desc.evidence,
          recommendedSteps: desc.recommendedSteps,
          verificationChecks: [
            ["탐지 출처", `${hActor(f.assessed_by || "Forseti")} 실시간 구성·연결 분석`],
            ["노출 · 경계", `${expLabel} (${shortRef(f.resource_ref)})`],
            ["확인 수준", tier === "latent" ? "확정 규칙 실측 (노출·권한 구성 위반)" : (conf === "verified" ? "확정 규칙 실측 (관측·가용성 사전 점검)" : "상관 신호 (확인된 CVE 통계와 분리 관리)")],
          ],
          limitation: desc.limitation,
          agents: [f.assessed_by || "Forseti", "Mimir"],
          nextAction: desc.nextAction,
          nextLabel: desc.nextLabel,
        };
        if (tier === "latent") cloudLatentItems.push(entry);
        else cloudPredictiveItems.push(entry);
      });

      const codeConfirmedItems = [];
      const codeLatentItems = [];
      issues.forEach((it, idx) => {
        const sev = String(it.severity || "undetermined").toLowerCase();
        const meta = normalizeCsPriority(sev);
        const mappedMeta = it.issue_id && issueTierMap[it.issue_id] ? issueTierMap[it.issue_id] : null;
        const tier = mappedMeta?.tier || classifyFallbackCodeTier(it);
        const isConfirmed = tier === "confirmed";
        const adv = Array.isArray(it.advisory_ids) && it.advisory_ids.length ? it.advisory_ids[0] : (it.issue_id || `SEC-${idx + 1}`);
        const repoLabel = it.repo || "미확인 저장소";
        const prods = Array.isArray(it.producers) && it.producers.length ? it.producers.join(", ") : "스캐너 미기재";
        const cat = csCategoryInfo(it.rule_id, it.weakness_class, it.producers || prods);
        const weakKo = typeof window.fdaiCodeSecurityUI?.localizeWeakness === "function"
          ? window.fdaiCodeSecurityUI.localizeWeakness(it.weakness_class, it.rule_id)
          : hRes(it.weakness_class || it.rule_id || "vulnerable_dependency");
        const cleanFp = typeof normalizeCodeSecDisplayPath === "function" ? normalizeCodeSecDisplayPath(it.file_path || "") : String(it.file_path || "");
        const loc = cleanFp ? (it.start_line ? `${cleanFp}:${it.start_line}` : cleanFp) : (it.package || adv);
        const fileBase = cleanFp ? cleanFp.split("/").pop() : (it.package || adv);
        const rawVrPkg = String(it.package || it.package_name || "").trim();
        const vrPkgSplit = rawVrPkg.match(/^([A-Za-z0-9_.@-]+?)(?:==|>=|~=|!=|<=|>|<)(.+)$/);
        const pkgName = vrPkgSplit ? vrPkgSplit[1].trim() : rawVrPkg;
        const vrPkgVer = (it.installed_version ? String(it.installed_version) : "") || (vrPkgSplit ? vrPkgSplit[2].trim() : "");
        const expRaw = String(it.reachability?.exposure_label || "");
        const exposure = expRaw === "deployed_internet_exposed" || expRaw === "deployed_internet_waf_mitigated"
          ? "exposed"
          : expRaw === "deployed_internal_only"
          ? "internal"
          : "not_deployed";
        const expLabel = expRaw === "deployed_internet_exposed"
          ? "외부 노출 (인터넷)"
          : expRaw === "deployed_internet_waf_mitigated"
          ? "외부 노출 (WAF)"
          : expRaw === "deployed_internal_only"
          ? (cleanFp ? "내부망 (배포)" : "내부망")
          : (cleanFp ? "미배포 (코드)" : "미배포");
        const rawConf = String(mappedMeta?.confidence || it.confidence || "reported").toLowerCase();
        const conf = ["proven", "verified", "corroborated", "reported", "hypothesis"].includes(rawConf) ? rawConf : "reported";
        const confLabel = humanConfidenceLabel(conf);
        const cvssTxt = typeof it.cvss_score === "number" ? `CVSS ${it.cvss_score.toFixed(1)}` : "";
        const fixTxt = it.fixed_version ? `권장 패치 버전: ${it.fixed_version}` : "";
        const humanTitle = cat.kind === "dependency" && pkgName
          ? `${pkgName}${vrPkgVer ? ` (${vrPkgVer})` : ""} 취약 패키지 (${adv})`
          : cat.kind === "secret"
          ? `민감 자격 증명 노출 의심 (${fileBase})`
          : cat.kind === "config"
          ? `보안 설정 기준 위반 (${fileBase})`
          : `${weakKo} (${fileBase})`;
        const listHint = cat.kind === "dependency" && pkgName
          ? `${pkgName}${vrPkgVer ? ` ${vrPkgVer}` : ""}에서 ${weakKo} 탐지${cvssTxt ? ` · ${cvssTxt}` : ""}${fixTxt ? ` · ${fixTxt}` : ""}`
          : cat.kind === "secret"
          ? `${repoLabel}의 ${loc}에서 시크릿 패턴 탐지 · 키 폐기 및 회전 점검 필요`
          : `${repoLabel}의 ${loc}에서 ${weakKo} 탐지 · 우선순위 ${meta.prio} (${meta.label})`;
        const impactDesc = cat.kind === "secret"
          ? "유출된 키·토큰을 통한 외부 무단 인증 및 클라우드 리소스 권한 탈취 위험"
          : cat.kind === "config"
          ? "보안 기준선 위반 설정을 통한 접근 통제 우회 또는 민감 데이터 노출 위험"
          : cat.kind === "dependency"
          ? `취약 패키지(${pkgName || adv})의 알려진 결함 악용 시 원격 코드 실행·권한 상승 또는 서비스 마비 위험`
          : `${weakKo} 코드 결함 악용 시 데이터 유출·인가 우회 또는 시스템 침투 위험`;
        const recommendedSteps = cat.kind === "dependency"
          ? [
              pkgName && it.fixed_version
                ? `'${pkgName}' 패키지를 ${it.fixed_version} 이상으로 상향하는 패치 PR을 준비하세요.`
                : `'${pkgName || adv}' 의존성의 최신 보안 패치 버전을 확인하고 업그레이드 PR을 준비하세요.`,
              `코드 보안 화면에서 ${loc}의 실제 코드 호출 여부를 확인하세요.`,
              "패치 반영 후 재스캔을 실행해 취약점 해소 및 SBOM 갱신을 검증하세요.",
            ]
          : cat.kind === "secret"
          ? [
              "노출이 의심되는 자격 증명·API 키를 즉시 폐기하고 새 키로 회전하세요.",
              "하드코딩된 비밀 값을 제거하고 Key Vault 등 안전 저장소 참조로 교체하세요.",
              "Git 커밋 이력 노출 범위를 점검한 뒤 재스캔으로 잔존 여부를 확인하세요.",
            ]
          : [
              `코드 보안 화면에서 '${loc}' 위치의 보안 설정·코드와 권장 수정안을 검토하세요.`,
              "최소 권한·입력 검증 또는 보안 기준선 설정을 적용한 패치 PR을 생성하세요.",
              "사전 검증 테스트 및 재스캔 통과 후 승인 절차를 거쳐 배포하세요.",
            ];
        const codeEntry = {
          id: allocVrId(adv, "SEC", idx),
          rawTargetId: it.issue_id || adv,
          rawSignal: it.rule_id || it.weakness_class || adv,
          rawObservation: `${prods} · ${repoLabel}/${loc}${cvssTxt ? ` · ${cvssTxt}` : ""}`,
          filterFacts: { severity: it.severity, status: it.status || it.state, scope: it.subscription || it.scope_ref },
          tier,
          tierLabel: it.known_exploited ? "확인됨 · KEV" : (isConfirmed ? `확인됨 · ${meta.prio}` : `노출 · ${cat.label || "구성 결함"}`),
          tone: meta.tone,
          knownExploited: Boolean(it.known_exploited),
          title: humanTitle,
          humanTitle,
          listHint,
          resource: `${repoLabel} · ${loc}`,
          icon: iconForResourceType(it.lang || it.weakness_class || repoLabel, loc),
          exposure,
          expLabel,
          conf,
          confLabel,
          time: shortClock(it.observed_at),
          timeMs: Date.parse(String(it.observed_at || "")) || 0,
          hops: [
            `${expLabel} 경로 (${repoLabel})`,
            `${loc} · ${cat.kind === "dependency" && pkgName ? `${pkgName}${it.installed_version ? "@" + it.installed_version : ""}` : weakKo}`,
            impactDesc,
          ],
          evidence: `${repoLabel} 저장소 '${loc}'에서 ${prods} 스캐너가 '${weakKo}' 항목을 실측 탐지했습니다${cvssTxt ? ` (${cvssTxt})` : ""}. 우선순위 ${meta.prio} (${meta.label}) · ${it.known_exploited ? "CISA KEV 실제 악용 확인 항목" : "권장 조치 기한 " + (it.due_days != null ? "D-" + it.due_days : "미지정")}${fixTxt ? ` · ${fixTxt}` : ""}.`,
          recommendedSteps,
          verificationChecks: [
            ["탐지 출처", `${prods} 스캔 (${adv})`],
            ["노출 · 도달성", `${expLabel}${it.code_reachability ? ` · 코드 호출: ${it.code_reachability}` : ""}`],
            ["확인 수준", it.known_exploited ? "실제 악용 확인(KEV) · 즉시 패치 권고" : `${confLabel} (자동 변경 없음)`],
          ],
          limitation: "콘솔에서 코드·패키지를 자동 수정하지 않으며, 코드 보안 검토 및 승인 후 패치 PR로 안전하게 반영합니다.",
          agents: ["Forseti", "Var"],
          nextAction: "code-security",
          nextLabel: "코드 보안에서 상세·수정안 보기 →",
        };
        if (isConfirmed) codeConfirmedItems.push(codeEntry);
        else codeLatentItems.push(codeEntry);
      });

      vrMapped.push(...codeConfirmedItems, ...cloudLatentItems, ...codeLatentItems, ...cloudPredictiveItems);
      replaceArray(VR_ITEMS, vrMapped);
      if (!vrMapped.some((v) => v.id === selectedVrId)) selectedVrId = vrMapped[0]?.id || "";
      renderVulnRisk();
      const vrUnEl = document.getElementById("vrUnscannedBox");
      if (vrUnEl) {
        const cb = vrBackend?.coverage_boundaries || null;
        const abstained = d?.baseline_coverage?.abstained_count;
        const covParts = [];
        if (typeof abstained === "number") {
          covParts.push(`기준선 미확인 ${abstained.toLocaleString()}건`);
        } else if (cb && cb.baseline_coverage_measured === false) {
          covParts.push("기준선 요약 미수집");
        }
        // Without the code security menu nothing scans repositories, so a zero would read as "clean".
        const noCodeScan = !issues.length && window.fdaiIsPanelDisabled?.("code-security");
        covParts.push(noCodeScan ? "코드 점검 미수집 (이 에디션에 코드 보안 없음)" : `코드 점검 ${issues.length.toLocaleString()}건`);
        covParts.push(`클라우드 점검 ${cloudSourceList.length.toLocaleString()}건`);
        if (cb && typeof cb.ontology_public_network_resources === "number") {
          covParts.push(`공용망 리소스 ${cb.ontology_public_network_resources.toLocaleString()}개 (연결 ${(cb.ontology_topology_edges_loaded || 0).toLocaleString()}건)`);
        }
        if (cb && Number(cb.ontology_tag_drift_grouped_count) > 0) {
          covParts.push(`태그 기준선 ${Number(cb.ontology_tag_drift_grouped_count).toLocaleString()}건 별도 집계`);
        }
        const easmProj = vrBackend?.easm_outside_in_projection && typeof vrBackend.easm_outside_in_projection === "object"
          ? vrBackend.easm_outside_in_projection
          : null;
        if (easmProj) {
          const et = Number(easmProj?.tier_counts?.total || 0);
          const sh = Number(easmProj?.reconciliation_counts?.unmanaged_shadow_it || 0);
          const dr = Number(easmProj?.reconciliation_counts?.managed_drift || 0);
          const _easmCovEn = String(document.documentElement.lang || "").toLowerCase().startsWith("en");
          covParts.push(
            et > 0
              ? (_easmCovEn
                  ? `External Exposure (EASM) ${et.toLocaleString()} · Shadow IT ${sh.toLocaleString()} · Drift ${dr.toLocaleString()}`
                  : `외부 노출(EASM) ${et.toLocaleString()}건 · Shadow IT ${sh.toLocaleString()} · Drift ${dr.toLocaleString()}`)
              : (_easmCovEn ? "External Exposure (EASM) not collected" : "외부 노출(EASM) 관측 미수집")
          );
        }
        vrUnEl.replaceChildren(
          domEl("strong", { text: "점검 범위 요약" }),
          domEl("span", { className: "ops-muted", text: covParts.join(" · ") })
        );
      }
    }

    function hydrateBaselinesPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const cov = d?.coverage || null;
      baselineCoverageFromDb = cov;
      const kpiChips = document.getElementById("blKpiChips");
      if (kpiChips) {
        if (cov) {
          const vioRes = typeof cov.violated_resources_count === "number" ? ` (${cov.violated_resources_count.toLocaleString()}개 리소스)` : "";
          kpiChips.replaceChildren(
            mkBadge("live", baselineCompliantText(cov), true),
            mkBadge((cov.violated_count ?? 0) > 0 ? "sec" : "neutral", `이탈 ${(cov.violated_count ?? 0).toLocaleString()}건${vioRes}`, true),
            mkBadge("neutral", `보류 ${(cov.abstained_count ?? 0).toLocaleString()}건`, false)
          );
        } else {
          kpiChips.replaceChildren();
        }
      }
      const metaCard = document.getElementById("blMetaCard");
      if (metaCard) {
        const gen = baselineVersionText(cov?.generation_id || d?.active_snapshot?.snapshot_id);
        const compTxt = cov ? `${baselineCompliantText(cov)} · 이탈 ${(cov.violated_count ?? 0).toLocaleString()}건` : "미수집";
        const updTxt = d?.coverage_updated_at ? shortClock(d.coverage_updated_at) : "미수집";
        metaCard.replaceChildren(
          domEl("div", { className: "insp-title", text: "기준선 요약" }),
          mkKv("기준 버전", gen, { mono: true }),
          mkKv("평가 요약", compTxt),
          mkKv("최근 확인", updTxt, { mono: true })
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
        const isSecRule = isSecurityBaselineRule(it.rule_ref);
        const tone = out === "violated" ? (isSecRule ? "sec" : "sre") : (out === "compliant" ? "live" : "neutral");
        const label = out === "violated" ? (isSecRule ? "보안 기준 이탈" : "운영 기준 이탈") : (out === "compliant" ? "기준 일치" : "보류 (미확인)");
        const ruleKo = hRule(it.rule_ref);
        const leafName = leafResourceName(it.resource_ref) || shortRef(it.resource_ref);
        // This code only says that a check failed, not why.
        const reasonCode = it.reason_code === "ontology_posture_drift" ? "" : String(it.reason_code || "");
        const reasonKo = reasonCode ? (opsReasonKo(reasonCode) || hRes(reasonCode)) : "기록 없음";
        const evaluatedAt = it.evaluated_at || it.updated_at;
        return {
          id: `${leafName} · ${String(it.rule_ref || "").replace(/^rule:/, "") || `rule-${idx + 1}`}`,
          humanTitle: `${leafName} · ${ruleKo}`,
          ruleLabel: ruleKo,
          resourceLeaf: leafName,
          rawRuleRef: it.rule_ref || "",
          rawResourceRef: it.resource_ref || "",
          rawReasonCode: it.reason_code || "",
          filterFacts: { severity: it.severity, status: out, scope: it.subscription || it.scope_ref },
          icon: iconForResourceType(it.rule_ref || it.resource_ref),
          ver: baselineVersionText(it.generation_id),
          outcome: out,
          valuesCollected: false,
          countNum: out === "violated" ? 1 : 0,
          timeMs: Date.parse(String(evaluatedAt || "")) || 0,
          tone,
          label,
          count: out === "violated" ? "이탈 1건" : (out === "compliant" ? "0건" : "미확인"),
          time: shortClock(evaluatedAt),
          before: `기준 규칙: ${ruleKo}\n기준 버전: ${baselineVersionText(it.generation_id)}`,
          after: `평가 판정: ${label}\n사유: ${reasonKo}\n대상 리소스: ${leafName}`,
          note: `${leafName}(${hRes(it.resource_ref)})의 '${ruleKo}' 설정 기준 평가 결과는 '${label}'입니다 (사유: ${reasonKo}). 조회 전용이며 자동 덮어쓰기를 수행하지 않습니다.`,
        };
      });
      replaceArray(BASELINES, mapped);
      if (!mapped.some((b) => b.id === selectedBlId)) selectedBlId = mapped[0].id;
      syncOpsFilterControls("configuration-baselines");
      renderBaselines();
    }

    let lastAqChartSig = "";
