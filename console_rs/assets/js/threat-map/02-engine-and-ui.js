  function mountThreatMap(rootEl, opts) {
    if (!rootEl || rootEl.dataset.tmMounted === "1") return null;
    rootEl.dataset.tmMounted = "1";

    var cfg = Object.assign({
      specimen: false,
      stageSelector: "[data-tm-stage]",
      webglSelector: "[data-tm-webgl]",
      hudSelector: "[data-tm-hud]",
      tooltipSelector: "[data-tm-tooltip]"
    }, opts || {});

    var stageEl = rootEl.querySelector(cfg.stageSelector);
    var glCanvas = rootEl.querySelector(cfg.webglSelector);
    var hudCanvas = rootEl.querySelector(cfg.hudSelector);
    var tooltipEl = rootEl.querySelector(cfg.tooltipSelector);
    if (!stageEl || !glCanvas || !hudCanvas) return null;

    var hudCtx = hudCanvas.getContext("2d");
    var prefersReducedMotion = Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    var renderer = createWebGLRenderer(glCanvas);
    var fallback2d = renderer ? null : glCanvas.getContext("2d");

    var st = {
      specimen: Boolean(cfg.specimen),
      simulationOn: Boolean(cfg.specimen) || !isConsoleLiveMode(),
      liveMeasured: false,
      liveStatusNote: "",
      liveEvents: [],
      observedHubs: [],
      highRiskCount: 0,
      hilPendingCount: 0,
      tierSource: "ontology_finding",
      liveExposureCount: 0,
      liveTrajectoryCount: 0,
      lastPulseRefreshMs: 0,
      paused: false,
      burstMode: false,
      projMode: "flat",
      morph: 0,
      targetMorph: 0,
      autoRotate: true,
      zoom: 1.0,
      panX: 0,
      panY: 0,
      rotLon: -108,
      rotLat: 18,
      subFilter: "all",
      filters: { exploit: true, malware: true, phishing: true, ddos: true },
      rankTab: "targets",
      auditRecords: [],
      eventCache: new Map(),
      feedHovering: false,
      lastFeedSig: "",
      lastRankSig: "",
      lastAuditSig: "",
      totalAttacks: 0,
      tierCounts: { T0: 0, T1: 0, T2: 0 },
      catCounts: { exploit: 0, malware: 0, phishing: 0, ddos: 0 },
      originCounts: new Map(),
      targetCounts: new Map(),
      vectorCounts: new Map(),
      activeArcs: [],
      impacts: [],
      recentFeed: [],
      auditHistory: [],
      selectedEventId: null,
      eventSeq: 1,
      fps: 60,
      evPerSec: 0,
      engine: renderer ? "WebGL2" : "2D Canvas",
      stageW: 640,
      stageH: 400,
      dpr: 1,
      isDragging: false,
      dragMoved: false,
      dragX: 0,
      dragY: 0,
      sparkTotal: [12, 14, 13, 16, 15, 18, 17, 19]
    };

    var engineBadgeEl = rootEl.querySelector("[data-tm-engine-badge]");
    if (engineBadgeEl) {
      engineBadgeEl.textContent = renderer ? tUi("WebGL2 가속", "WebGL2") : tUi("2D Canvas 폴백", "2D Fallback");
    }

    function projectGeo(lon, lat, alt) {
      var w = st.stageW, h = st.stageH;
      var aspect = w / Math.max(h, 1);
      var flatX = (lon / 180) * 0.93 * st.zoom + st.panX;
      var flatY = ((lat - 10) / 72) * 0.88 * st.zoom + st.panY + alt * 0.26 * st.zoom;
      var phi = lat * DEG;
      var lam = (lon + st.rotLon) * DEG;
      var r = 1.0 + alt * 0.28;
      var gx = r * Math.cos(phi) * Math.sin(lam);
      var gy = r * Math.sin(phi);
      var gz = r * Math.cos(phi) * Math.cos(lam);
      var tilt = st.rotLat * DEG;
      var cosT = Math.cos(tilt), sinT = Math.sin(tilt);
      var ry = gy * cosT - gz * sinT;
      var rz = gy * sinT + gz * cosT;
      var sc = 0.78 * st.zoom;
      var m = st.morph;
      var ndcX = flatX * (1 - m) + ((gx * sc) / aspect) * m;
      var ndcY = flatY * (1 - m) + (ry * sc) * m;
      var depth = (1 - m) + m * rz;
      return {
        ndcX: ndcX,
        ndcY: ndcY,
        px: (ndcX * 0.5 + 0.5) * w,
        py: (0.5 - ndcY * 0.5) * h,
        depth: depth
      };
    }

    function sampleArc(ev, t) {
      var lon = ev.srcLon + (ev.dstLon - ev.srcLon) * t;
      var lat = ev.srcLat + (ev.dstLat - ev.srcLat) * t;
      var alt = Math.sin(Math.PI * t) * ev.peakAlt;
      return projectGeo(lon, lat, alt);
    }

    function resizeCanvases() {
      var rect = stageEl.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;
      st.stageW = Math.max(280, Math.floor(rect.width));
      st.stageH = Math.max(240, Math.floor(rect.height));
      st.dpr = Math.min(window.devicePixelRatio || 1, 2);
      glCanvas.width = Math.floor(st.stageW * st.dpr);
      glCanvas.height = Math.floor(st.stageH * st.dpr);
      hudCanvas.width = Math.floor(st.stageW * st.dpr);
      hudCanvas.height = Math.floor(st.stageH * st.dpr);
      if (renderer) renderer.gl.viewport(0, 0, glCanvas.width, glCanvas.height);
    }

    function getDisplayHubs() {
      if (!st.simulationOn && !st.specimen && st.observedHubs.length > 0) {
        return st.observedHubs;
      }
      return st.subFilter === "all"
        ? AZURE_HUBS
        : AZURE_HUBS.filter(function (h) { return h.sub === st.subFilter; });
    }

    function getDisplayOriginNodes() {
      var byCode = new Map();
      if (!st.simulationOn) {
        (st.observedOrigins || []).forEach(function (o) {
          if (typeof o.lon !== "number" || typeof o.lat !== "number") return;
          byCode.set(o.code, {
            code: o.code,
            country: o.country || o.code,
            lon: o.lon,
            lat: o.lat,
            count: Number(o.count || 0),
            isRef: false
          });
        });
      } else {
        st.activeArcs.forEach(function (ev) {
          if (!ev.originCode || typeof ev.srcLon !== "number" || typeof ev.srcLat !== "number") return;
          var prev = byCode.get(ev.originCode);
          if (prev) {
            prev.count += 1;
          } else {
            byCode.set(ev.originCode, {
              code: ev.originCode,
              country: ev.originCountry || ev.originCode,
              lon: ev.srcLon,
              lat: ev.srcLat,
              count: 1,
              isRef: false
            });
          }
        });
      }
      if (st.showGlobalRefCountries) {
        GLOBAL_REF_COUNTRIES.forEach(function (ref) {
          if (!byCode.has(ref.code)) byCode.set(ref.code, ref);
        });
      }
      return Array.from(byCode.values());
    }

    function resetCounters() {
      st.totalAttacks = 0;
      st.highRiskCount = 0;
      st.hilPendingCount = 0;
      st.liveExposureCount = 0;
      st.liveTrajectoryCount = 0;
      st.tierCounts = { T0: 0, T1: 0, T2: 0 };
      st.catCounts = { exploit: 0, malware: 0, phishing: 0, ddos: 0 };
      st.originCounts = new Map();
      st.targetCounts = new Map();
      st.vectorCounts = new Map();
      st.activeArcs = [];
      st.impacts = [];
      st.recentFeed = [];
      st.auditHistory = [];
      st.selectedEventId = null;
      st.lastFeedSig = "";
      st.lastRankSig = "";
      st.lastAuditSig = "";
      st.lastCovSig = "";
      st.lastHubsSig = "";
      st.lastSparkLive = false;
    }

    function cacheEvent(ev) {
      if (!ev || !ev.id) return;
      st.eventCache.set(ev.id, ev);
      if (st.eventCache.size > 256) {
        var oldest = st.eventCache.keys().next().value;
        if (oldest) st.eventCache.delete(oldest);
      }
    }

    function recordEvent(ev, now) {
      ev.createdAt = now;
      ev.impacted = false;
      cacheEvent(ev);
      st.activeArcs.push(ev);
      if (st.activeArcs.length > 64) st.activeArcs.shift();
      st.totalAttacks += ev.weight || 1;
      st.catCounts[ev.cat] = (st.catCounts[ev.cat] || 0) + 1;
      st.tierCounts[ev.tier] = (st.tierCounts[ev.tier] || 0) + 1;
      st.originCounts.set(ev.originCode, (st.originCounts.get(ev.originCode) || 0) + 1);
      st.targetCounts.set(ev.hubName, (st.targetCounts.get(ev.hubName) || 0) + 1);
      st.vectorCounts.set(ev.vector, (st.vectorCounts.get(ev.vector) || 0) + 1);
      st.recentFeed.unshift(ev);
      if (st.recentFeed.length > 18) st.recentFeed.pop();
      st.auditHistory.unshift(ev);
      if (st.auditHistory.length > 12) st.auditHistory.pop();
    }

    function spawnSyntheticAttack(now) {
      var weights = [
        { k: "exploit", w: 34 },
        { k: "ddos", w: 28 },
        { k: "malware", w: 23 },
        { k: "phishing", w: 15 }
      ].filter(function (x) { return st.filters[x.k]; });
      if (!weights.length) return;

      var hubs = st.subFilter === "all"
        ? AZURE_HUBS
        : AZURE_HUBS.filter(function (h) { return h.sub === st.subFilter; });
      if (!hubs.length) return;

      var sumW = weights.reduce(function (a, b) { return a + b.w; }, 0);
      var r = Math.random() * sumW;
      var cat = weights[0].k;
      for (var i = 0; i < weights.length; i++) {
        r -= weights[i].w;
        if (r <= 0) { cat = weights[i].k; break; }
      }
      var origin = ORIGIN_NODES[Math.floor(Math.random() * ORIGIN_NODES.length)];
      var hub = hubs[Math.floor(Math.random() * hubs.length)];
      var pool = SYNTHETIC_CATALOG[cat];
      var tpl = pool[Math.floor(Math.random() * pool.length)];
      var resource = hub.resources[Math.floor(Math.random() * hub.resources.length)];
      var dist = Math.hypot(hub.lon - origin.lon, hub.lat - origin.lat);

      recordEvent({
        id: "SIM-" + String(st.eventSeq++).padStart(5, "0"),
        ts: formatUtcTime(new Date()),
        duration: prefersReducedMotion ? 2600 : (1650 + Math.floor(Math.random() * 1200)),
        cat: cat,
        tone: CAT_TONE[cat],
        vector: tpl.name,
        mitre: tpl.mitre,
        agent: tpl.agent,
        tier: tpl.tier,
        actionKo: tpl.actionKo,
        actionEn: tpl.actionEn,
        originCode: origin.code,
        originCountry: origin.country,
        srcLon: origin.lon + (Math.random() - 0.5) * 4,
        srcLat: origin.lat + (Math.random() - 0.5) * 3,
        srcIp: origin.ipPrefix + (10 + Math.floor(Math.random() * 230)),
        hubId: hub.id,
        hubCode: hub.code,
        hubName: hub.name,
        subscription: hub.sub,
        resource: resource,
        dstLon: hub.lon,
        dstLat: hub.lat,
        peakAlt: Math.min(0.95, 0.24 + dist / 240),
        telemetryKind: "live_trajectory",
        synthetic: true,
        weight: 1 + Math.floor(Math.random() * (st.burstMode ? 8 : 3))
      }, now);
    }

    function openDetailInspector(title, meta, facts, body, focusCoords, extraOpts) {
      if (st.specimen) {
        var readout = rootEl.querySelector("[data-tm-readout]");
        if (readout) {
          readout.innerHTML = "<span>" + tUi("선택 항목", "Selected") + ": <strong>" + escHtml(title) + "</strong> · " + escHtml(meta) + "</span><span>" + escHtml(body) + "</span>";
        }
        return;
      }
      var opts2 = extraOpts || {};
      var bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd) {
        var tEl = document.getElementById("fdaiDrawerTitle");
        var mEl = document.getElementById("fdaiDrawerMeta");
        var fEl = document.getElementById("fdaiDrawerFacts");
        var bEl = document.getElementById("fdaiDrawerBody");
        if (tEl) tEl.textContent = title;
        if (mEl) {
          var badges = Array.isArray(opts2.badges) ? opts2.badges : [];
          if (badges.length) {
            mEl.innerHTML = badges.map(function (b) {
              return '<span class="cs-badge tone-' + escHtml(b.tone || "neutral") + '"><span class="cs-dot"></span>' + escHtml(b.label) + "</span>";
            }).join("") + (meta ? ('<span class="ops-muted" style="margin-left:4px">' + escHtml(meta) + "</span>") : "");
          } else {
            mEl.textContent = meta || "";
          }
        }
        if (fEl) {
          var kvHtml = '<div class="drawer-kv-grid">' + (facts || []).map(function (kv) {
            return '<div class="drawer-kv-cell"><dt>' + escHtml(kv[0]) + "</dt><dd>" + escHtml(kv[1]) + "</dd></div>";
          }).join("") + "</div>";
          var listHtml = "";
          if (Array.isArray(opts2.items)) {
            listHtml += '<div class="tm-drawer-section-title">' + escHtml(opts2.itemsTitle || tUi("관련 실측 항목", "Matching items")) + "</div>";
            if (opts2.items.length === 0) {
              listHtml += '<div class="tm-drawer-empty">' + escHtml(opts2.emptyText || tUi("현재 표시할 항목이 없습니다.", "No items recorded yet.")) + "</div>";
            } else {
              listHtml += '<div class="tm-drawer-list">' + opts2.items.slice(0, 8).map(function (it) {
                return '<div class="tm-drawer-item"><div class="tm-drawer-item-head"><span class="tm-drawer-item-title">' + escHtml(it.title) + '</span><span class="cs-badge tone-' + escHtml(it.tone || "neutral") + '"><span class="cs-dot"></span>' + escHtml(it.badge || "") + '</span></div><div class="tm-drawer-item-sub"><span>' + escHtml(it.sub || "") + '</span><span class="ops-mono">' + escHtml(it.meta || "") + "</span></div></div>";
              }).join("") + "</div>";
            }
          }
          if (opts2.techRows && opts2.techRows.length) {
            listHtml += '<details class="drawer-tech-details"><summary><span>' + escHtml(tUi("상세 내역 · 출처 메타데이터", "Details & provenance")) + '</span><span class="drawer-tech-hint">' + escHtml(tUi("펼치기", "Expand")) + '</span></summary><div class="drawer-tech-list">' +
              opts2.techRows.map(function (tr) {
                return '<div class="drawer-tech-row"><span>' + escHtml(tr[0]) + '</span><span class="ops-mono">' + escHtml(tr[1]) + "</span></div>";
              }).join("") + "</div></details>";
          }
          fEl.innerHTML = kvHtml + listHtml;
        }
        if (bEl) bEl.textContent = body || "";
        var foot = bd.querySelector(".drawer-foot");
        if (foot) {
          var prevLink = foot.querySelector("[data-tm-drawer-jump]");
          if (prevLink) prevLink.remove();
          if (opts2.href && opts2.hrefLabel) {
            var a = document.createElement("a");
            a.className = "cs-btn cs-btn-sm";
            a.href = opts2.href;
            a.setAttribute("data-tm-drawer-jump", "1");
            a.setAttribute("data-action-surface", "navigate");
            a.textContent = opts2.hrefLabel;
            foot.insertBefore(a, foot.firstChild);
          }
        }
        bd.hidden = false;
        var closeBtn = document.getElementById("fdaiDrawerClose");
        if (closeBtn) closeBtn.focus();
      }
      if (focusCoords) {
        if (st.projMode === "globe") {
          st.rotLon = -focusCoords.lon;
          st.rotLat = Math.max(-45, Math.min(45, focusCoords.lat * 0.6));
          st.autoRotate = false;
          var rotBtn = rootEl.querySelector("[data-tm-rotate]");
          if (rotBtn) rotBtn.setAttribute("aria-pressed", "false");
        } else {
          st.zoom = 1.35;
          st.panX = Math.max(-0.55, Math.min(0.55, -(focusCoords.lon / 180) * 0.65));
          st.panY = Math.max(-0.42, Math.min(0.42, -((focusCoords.lat - 10) / 72) * 0.55));
        }
      }
    }

    function openKpiSidebar(kind) {
      var modeLabel = st.simulationOn ? tUi("시뮬레이션 예시", "Simulation Example") : tUi("실측 Live", "Live Measured");
      var modeTone = st.simulationOn ? "human" : "live";
      var totalTier = st.tierCounts.T0 + st.tierCounts.T1 + st.tierCounts.T2;
      var t0Pct = totalTier > 0 ? ((st.tierCounts.T0 / totalTier) * 100).toFixed(1) + "%" : "-";
      var srcList = st.simulationOn ? st.recentFeed : st.liveEvents;

      if (kind === "total") {
        openDetailInspector(
          tUi("실시간 보안 탐지 현황", "Live Security Detections"),
          formatUtcTime(new Date()) + " UTC",
          [
            [tUi("전체 탐지 건수", "Total detections"), st.totalAttacks.toLocaleString("en-US") + tUi("건", "")],
            [tUi("관측 Azure 허브", "Observed hubs"), getDisplayHubs().length + tUi("개 리전", " regions")],
            [tUi("외부 공격 궤적", "External trajectories"), (st.simulationOn ? st.activeArcs.length : st.liveTrajectoryCount) + tUi("건", "")],
            [tUi("클라우드 보안 노출", "Security exposures"), (st.simulationOn ? 0 : st.liveExposureCount) + tUi("건", "")]
          ],
          st.simulationOn
            ? tUi("현재 시뮬레이션 예시(RFC 5737)가 재생 중입니다. 실측 보안 탐지 모드로 돌아가면 PostgreSQL과 구독 보안 경보의 실제 탐지만 표시됩니다.", "Simulation example (RFC 5737) is active. Switch back to Live mode to view real detections only.")
            : tUi("실제 PostgreSQL 온톨로지 보안 탐지, 코드 보안 취약점, 구독 보안 경보에서 수집된 항목만 표시합니다. SRE 안정성·비용 태그는 제외됩니다.", "Displays real security detections from PostgreSQL ontology findings, code security, and subscription shield alerts."),
          null,
          {
            badges: [{ tone: modeTone, label: modeLabel }, { tone: "sec", label: tUi("보안 탐지", "Security") }],
            itemsTitle: tUi("최근 탐지 항목 (상위 8건)", "Recent detections (Top 8)"),
            items: srcList.slice(0, 8).map(function (ev) {
              return { title: ev.vector, tone: ev.tone, badge: tUi(ev.actionKo, ev.actionEn), sub: ev.hubCode + " · " + ev.resource, meta: ev.ts };
            }),
            href: "/operations/vulnerability-risk",
            hrefLabel: tUi("취약점 · 노출 위험 열기 →", "Open Vulnerabilities & Exposure Risk →")
          }
        );
      } else if (kind === "blocked") {
        var t0Audit = (st.auditRecords || []).filter(function (a) { return a.tier === "T0"; });
        var t0Events = srcList.filter(function (e) { return e.tier === "T0"; });
        var items = st.simulationOn
          ? t0Events.map(function (ev) { return { title: ev.vector, tone: "live", badge: "T0 차단", sub: ev.originCode + " → " + ev.resource + " (" + ev.hubCode + ")", meta: ev.ts }; })
          : (t0Audit.length
              ? t0Audit.map(function (a) { return { title: a.action_kind, tone: "live", badge: "T0 · " + (a.mode || "shadow"), sub: (a.actor || "Heimdall") + " · " + (a.target || "-"), meta: String(a.created_at || "").slice(11, 19) }; })
              : t0Events.map(function (ev) { return { title: ev.vector, tone: "live", badge: "T0 관측", sub: ev.hubCode + " · " + ev.resource, meta: ev.ts }; }));
        var isEnforcedMode = st.tierMode === "enforced";
        var t0ShadowCnt = (st.tierBreakdown && typeof st.tierBreakdown.t0_shadow === "number") ? st.tierBreakdown.t0_shadow : st.tierCounts.T0;
        var t0EnfCnt = (st.tierBreakdown && typeof st.tierBreakdown.t0_enforced === "number") ? st.tierBreakdown.t0_enforced : 0;
        openDetailInspector(
          isEnforcedMode
            ? tUi("자동 차단 · 보안 가드 (T0 Enforce)", "Auto-Block & Security Guard (T0 Enforce)")
            : tUi("T0 규칙 평가 · 보안 가드 (Shadow)", "T0 Rule Evaluation & Security Guard (Shadow)"),
          tUi("규칙 기반 결정론적 방어선", "Deterministic rule-based defense"),
          [
            [tUi("T0 자동 처리 비율", "T0 auto-defense ratio"), t0Pct],
            [tUi("Shadow 평가 / 실제 차단", "Shadow eval / Enforced block"), t0ShadowCnt.toLocaleString("en-US") + tUi("건 / ", " / ") + t0EnfCnt.toLocaleString("en-US") + tUi("건", "")],
            [tUi("담당 에이전트", "Owner agents"), "Heimdall · Forseti (OPA Rego)"],
            [tUi("실행 안전 경계", "Safety posture"), isEnforcedMode ? tUi("Enforce 차단 활성", "Enforce mode active") : tUi("Shadow 평가 모드 (임의 차단 없음)", "Shadow eval mode (no silent blocking)")]
          ],
          isEnforcedMode
            ? tUi("검증된 보안 규칙 위반과 엣지 공격은 LLM 호출 없이 T0 규칙 엔진(WAF · NSG · OPA Rego)에서 즉시 평가·차단하고 운영 이력에 기록합니다.", "Verified security threats are handled deterministically at T0 without LLM latency and recorded in the immutable audit ledger.")
            : tUi("현재 T0 규칙 엔진은 Shadow 평가 모드로 동작 중입니다. 실제 방화벽/NSG 자동 차단(Enforce) 건수는 별도 집계되며, Shadow 평가 수치를 실제 차단으로 과장 표시하지 않습니다.", "The T0 rule engine is currently in Shadow evaluation mode. Shadow rule evaluations are reported separately from actual enforced blocks."),
          null,
          {
            badges: [{ tone: modeTone, label: modeLabel }, { tone: "live", label: isEnforcedMode ? tUi("T0 Enforce 차단", "T0 Enforced") : tUi("T0 Shadow 평가", "T0 Shadow Eval") }],
            itemsTitle: tUi("최근 T0 규칙 평가 · 자동 차단 기록", "Recent T0 rule evaluations & blocks"),
            items: items,
            href: "/governance/rules",
            hrefLabel: tUi("운영 규칙 카탈로그 →", "Open Rules Catalog →")
          }
        );
      } else if (kind === "highrisk") {
        var hrItems = srcList.filter(function (e) { return e.tier === "T1" || e.severity === "critical" || e.severity === "high"; });
        openDetailInspector(
          tUi("고위험 침투 · 격리 검토 (T1)", "High-Risk Intrusion & Isolation Review (T1)"),
          tUi("사전 영향 분석 및 격리 초안", "Pre-check blast radius & isolation draft"),
          [
            [tUi("고위험 탐지 건수", "High-risk detections"), (st.simulationOn ? st.tierCounts.T1 : st.highRiskCount) + tUi("건", "")],
            [tUi("T1 분석 누적", "T1 evaluations"), st.tierCounts.T1.toLocaleString("en-US") + tUi("건", "")],
            [tUi("주요 대상 리전", "Primary regions"), getDisplayHubs().filter(function (h) { return Number(h.findingCount || 0) > 0; }).map(function (h) { return h.code + "(" + h.findingCount + ")"; }).join(", ") || "-"],
            [tUi("담당 에이전트", "Owner agents"), "Vidar · Odin"]
          ],
          tUi("높음(High)·치명(Critical) 등급 보안 노출 및 다중 홉 침투 징후는 Vidar가 영향 반경과 격리 초안을 사전 작성하며, 운영 리소스를 임의로 변경하지 않습니다.", "High and critical security exposures are triaged by Vidar with blast-radius isolation drafts and zero unauthorized mutation."),
          null,
          {
            badges: [{ tone: modeTone, label: modeLabel }, { tone: "sre", label: tUi("T1 격리 검토", "T1 Isolation Review") }],
            itemsTitle: tUi("고위험 보안 탐지 목록", "High-risk security detections"),
            items: hrItems.slice(0, 8).map(function (ev) {
              return { title: ev.vector, tone: "sec", badge: (ev.severity || "high").toUpperCase() + " · " + ev.hubCode, sub: ev.resource + " (" + ev.mitre + ")", meta: ev.ts };
            }),
            href: "/operations/vulnerability-risk",
            hrefLabel: tUi("취약점 · 노출 위험에서 검토 →", "Review in Vulnerabilities & Exposure Risk →")
          }
        );
      } else if (kind === "approval") {
        var t2Audit = (st.auditRecords || []).filter(function (a) { return a.tier === "T2"; });
        var t2Events = srcList.filter(function (e) { return e.tier === "T2"; });
        var aItems = st.simulationOn
          ? t2Events.map(function (ev) { return { title: ev.vector, tone: "human", badge: "A3 승인 대기", sub: ev.resource + " (" + ev.hubCode + ")", meta: ev.ts }; })
          : (t2Audit.length
              ? t2Audit.map(function (a) { return { title: a.action_kind, tone: "human", badge: tUi("T2 · 담당자 승인", "T2 · Approval"), sub: (a.actor || "Forseti") + " · " + (a.target || "-"), meta: String(a.created_at || "").slice(11, 19) }; })
              : t2Events.map(function (ev) { return { title: ev.vector, tone: "human", badge: "A3 승인 대기", sub: ev.resource + " (" + ev.hubCode + ")", meta: ev.ts }; }));
        openDetailInspector(
          tUi("담당자 승인 대기 (T2 · A3)", "Human Approval Pending (T2 · A3)"),
          tUi("고위험 변경·격리 승인 게이트", "High-risk containment approval gate"),
          [
            [tUi("승인 요청 누적 (T2)", "Approval requests (T2)"), (st.simulationOn ? st.tierCounts.T2 : st.hilPendingCount).toLocaleString("en-US") + tUi("건", "")],
            [tUi("역할 분리 원칙", "Separation of duties"), tUi("승인자(Var) ≠ 실행자(Thor)", "Approver (Var) != Executor (Thor)")],
            [tUi("주요 승인 조치", "Gated actions"), tUi("IP 대역 차단 · 키 볼트 토큰 회수 · 파드 격리", "IP block · Key Vault revoke · Pod isolation")],
            [tUi("7대 안전장치", "7 safeguards"), tUi("드라이런 · 롤백 · 멱등키 · 2단계 감사", "Dry-run · Rollback · Idempotency · 2-phase audit")]
          ],
          tUi("고위험(A3) 방화벽 변경, 자격 증명 회수, 워크로드 격리 조치는 침묵으로 승인되지 않으며 반드시 담당자 승인 대기함에서 명시적 승인을 거쳐 실행됩니다.", "High-risk (A3) containment actions never execute on silence and require explicit human approval."),
          null,
          {
            badges: [{ tone: modeTone, label: modeLabel }, { tone: "human", label: tUi("담당자 승인 필요", "Human Approval") }],
            itemsTitle: tUi("최근 T2 · 승인 요청 이력", "Recent T2 & approval requests"),
            items: aItems,
            href: "/operations/hil-queue",
            hrefLabel: tUi("승인 대기함 열기 →", "Open Approval Queue →")
          }
        );
      }
    }

    function openEventDetail(ev) {
      st.selectedEventId = ev.id;
      syncFullUi();
      var originText = ev.srcIp
        ? ((ev.originCountry ? (ev.originCountry + " ") : "") + "(" + ev.srcIp + ")")
        : tUi("내부 보안 노출 관측 (외부 공격 IP 없음)", "Internal security exposure scan (no external attacker IP)");
      var mitreLabel = (function (m) {
        var s = String(m || "");
        if (/T1552/.test(s)) return tUi("T1552 · 자격 증명 및 키 볼트 보호", s);
        if (/T1190/.test(s)) return tUi("T1190 · 외부 공개 노출 보호", s);
        if (/T1078/.test(s)) return tUi("T1078 · 클라우드 ID · 권한 경계", s);
        if (/T1562/.test(s)) return tUi("T1562.008 · 클라우드 로그 · 관측성", s);
        if (/T1499/.test(s)) return tUi("T1499 · 가용성 · 복원력 보호", s);
        if (/T1486/.test(s)) return tUi("T1486 · 악성코드 · 컨테이너 방어", s);
        if (/T1528/.test(s)) return tUi("T1528 · 자격 증명 · 토큰 방어", s);
        if (/T1498/.test(s)) return tUi("T1498 · 네트워크 가용성 방어", s);
        return s;
      })(ev.mitre);
      var drawerTsLabel = (function (ts) {
        var s = String(ts || "").trim();
        var isEn = document.documentElement.lang && document.documentElement.lang.toLowerCase().indexOf("en") === 0;
        if (isEn) return s + " UTC";
        var m = s.match(/^(\d{2}):(\d{2}):(\d{2})$/);
        if (m) {
          var kstH = (Number(m[1]) + 9) % 24;
          return String(kstH).padStart(2, "0") + ":" + m[2] + ":" + m[3] + " KST";
        }
        return s + " KST";
      })(ev.ts);
      openDetailInspector(
        ev.vector,
        drawerTsLabel + " · " + mitreLabel,
        [
          [tUi("데이터 출처 구분", "Data provenance"), ev.synthetic ? tUi("시뮬레이션 표본 (RFC 5737)", "Synthetic sample (RFC 5737)") : tUi("실제 운영 관측 (" + (ev.sourceTable || "postgres") + ")", "Live operational telemetry (" + (ev.sourceTable || "postgres") + ")")],
          [tUi("관측 형태", "Telemetry kind"), ev.telemetryKind === "live_trajectory" ? tUi("실시간 외부 궤적", "Live external trajectory") : tUi("클라우드 보안 노출 표면", "Cloud security exposure surface")],
          [tUi("공격 유형", "Category"), ev.cat.toUpperCase()],
          [tUi("출발지", "Origin"), originText],
          [tUi("대상 클라우드 · 리전", "Target CSP · Region"), (ev.hubProvider ? ("[" + ev.hubProvider + "] ") : "") + ev.hubName + " (" + ev.hubCode + ")"],
          [tUi("대상 구독 · 리소스", "Scope · Resource"), ((window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") ? window.fdaiV1Humanize.shortSubscription(ev.subscription) : ev.subscription) + " · " + ev.resource],
          [tUi("담당 에이전트 · 조치", "Agent · Tier"), ev.agent + " · " + tUi(ev.actionKo, ev.actionEn)]
        ],
        ev.synthetic
          ? tUi("시뮬레이션 예시(RFC 5737) 이벤트입니다. 실제 클라우드 리소스나 방화벽 규칙을 변경하지 않습니다.", "Synthetic example event (RFC 5737). No cloud resource or firewall rule is modified.")
          : (ev.observation || tUi("실제 운영 DB에서 탐지된 보안 이벤트입니다. 고위험 격리·차단 조치는 담당자 승인 대기함(A3)을 거쳐 실행됩니다.", "Live telemetry threat event. High-risk containment routes through human approval (A3).")),
        { lon: ev.dstLon, lat: ev.dstLat },
        {
          badges: [
            { tone: ev.synthetic ? "human" : "live", label: ev.synthetic ? tUi("시뮬레이션 예시", "Simulation") : tUi("실측 탐지", "Live") },
            { tone: ev.tone || "sec", label: ev.tier + " · " + ev.cat.toUpperCase() }
          ],
          techRows: [
            [tUi("이벤트 ID", "Event ID"), ev.id],
            [tUi("규칙 · 탐지 유형", "Rule / Vector"), ev.vector],
            [tUi("MITRE 분류", "MITRE"), mitreLabel],
            [tUi("위치 조회 엔진", "GeoIP Engine"), ev.geoPrecision ? tUi("오프라인 내장 (" + ev.geoPrecision + ")", "Offline Pure-Rust (" + ev.geoPrecision + ")") : tUi("내부 상태 점검 (외부 IP 없음)", "None (Internal Posture)")],
            [tUi("대상 범위", "Target Scope"), ((window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") ? window.fdaiV1Humanize.shortSubscription(ev.subscription) : ev.subscription) + " / " + ev.resource]
          ],
          href: "/operations/vulnerability-risk",
          hrefLabel: tUi("취약점 · 노출 위험 열기 →", "Open Vulnerabilities & Exposure Risk →")
        }
      );
    }

    /* Selection-safe UI text helper: never replaces identical text or active selection ranges */
    function isUserSelectingText() {
      if (st.pointerDownInText) return true;
      var sel = window.getSelection ? window.getSelection() : null;
      if (!sel || sel.isCollapsed || !sel.rangeCount) return false;
      var anchor = sel.anchorNode;
      return Boolean(anchor && rootEl.contains(anchor));
    }

    function setText(sel, val) {
      var str = String(val == null ? "" : val);
      rootEl.querySelectorAll(sel).forEach(function (el) {
        if (el.textContent !== str) el.textContent = str;
      });
    }

    function openHubInspector(h) {
      var hProv = h.provider || "Cloud";
      var hubEvs = (st.simulationOn ? st.recentFeed : st.liveEvents).filter(function (ev) { return ev.hubCode === h.code; });
      openDetailInspector(
        hProv + " · " + h.name,
        h.code + " · " + h.sub,
        [
          [tUi("관제 리소스 수", "Observed resources"), typeof h.resourceCount === "number" ? (h.resourceCount.toLocaleString() + tUi("개", "")) : h.resources.join(", ")],
          [tUi("탐지 보안 항목", "Security detections"), (h.findingCount != null ? h.findingCount : hubEvs.length) + tUi("건", "")],
          [tUi("자동 방어 상태", "Defense posture"), (h.findingCount > 0 ? tUi("보안 노출 검토 필요", "Exposure review needed") : tUi("보안 기준 충족", "Security baseline met"))],
          [tUi("리전 좌표", "Coordinates"), h.lat.toFixed(2) + "°N, " + h.lon.toFixed(2) + "°E"]
        ],
        tUi("해당 클라우드·국가 리전에 관측된 보안 노출 및 침투 탐지 항목을 표시합니다.", "Displays real security exposures and intrusion detections observed in this cloud or country region."),
        { lon: h.lon, lat: h.lat },
        {
          badges: [{ tone: h.findingCount > 0 ? "sec" : "live", label: h.code + (h.findingCount > 0 ? (" · 탐지 " + h.findingCount) : " · 정상") }],
          itemsTitle: tUi("이 리전의 보안 탐지 항목", "Detections in this region"),
          items: hubEvs.slice(0, 8).map(function (ev) { return { title: ev.vector, tone: ev.tone, badge: tUi(ev.actionKo, ev.actionEn), sub: ev.resource, meta: ev.ts }; }),
          emptyText: tUi("이 리전에 활성 보안 탐지 항목이 없습니다.", "No active security detections in this region."),
          href: "/operations/vulnerability-risk",
          hrefLabel: tUi("취약점 · 노출 위험 열기 →", "Open Vulnerabilities & Exposure Risk →")
        }
      );
    }

    function drawSpark(sel, vals, colorVar) {
      var svg = rootEl.querySelector(sel);
      if (!svg || !vals || vals.length < 2) return;
      var min = Math.min.apply(null, vals);
      var max = Math.max.apply(null, vals);
      var span = Math.max(max - min, 0.01);
      var pts = vals.map(function (v, i) {
        var x = 4 + (i / (vals.length - 1)) * 172;
        var y = 24 - ((v - min) / span) * 18;
        return x.toFixed(1) + "," + y.toFixed(1);
      });
      svg.innerHTML = '<path d="M' + pts[0] + ' L' + pts.join(" L") + ' L176,27 L4,27 Z" fill="var(' + escHtml(colorVar) + ')" fill-opacity="0.14"/><polyline fill="none" stroke="var(' + escHtml(colorVar) + ')" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" points="' + pts.join(" ") + '"/>';
    }

    function syncOverlayState() {
      var overlay = rootEl.querySelector("[data-tm-live-overlay]");
      if (!overlay) return;
      if (st.simulationOn) {
        overlay.hidden = true;
        return;
      }
      if (!st.liveMeasured) {
        overlay.hidden = false;
        setText("[data-tm-overlay-title]", tUi("실측 위협 스트림 대기 중 (미측정)", "Awaiting Live Threat Telemetry (Not Measured)"));
        setText("[data-tm-overlay-desc]", st.liveStatusNote || tUi(
          "구독 보안 경보 API에 연결되면 실제 공격 경로·탐지 이벤트가 지도에 자동 표시됩니다. Live 모드에서는 미수집 상태를 0이나 가짜 공격으로 채우지 않습니다.",
          "Live attack trajectories appear once the security alert stream is connected. Live mode never fabricates synthetic attacks or zero-substitutes uncollected state."
        ));
      } else if (st.liveEvents.length === 0) {
        overlay.hidden = false;
        setText("[data-tm-overlay-title]", tUi("현재 활성 침투 탐지 0건 · 보안 기준 충족", "0 Active Intrusion Detections · Security Baseline Met"));
        setText("[data-tm-overlay-desc]", tUi(
          "실측 보안 경보 원장이 정상 연결되어 있으며 현재 진행 중인 외부 침투 경보가 없습니다. 시각화를 확인하려면 우측 '시뮬레이션 미리보기'를 켤 수 있습니다.",
          "Connected to the live security ledger with 0 active intrusion alerts. Toggle Simulation Preview to inspect trajectory rendering."
        ));
      } else {
        overlay.hidden = true;
      }
    }

    function syncFullUi() {
      var activeArcCount = st.activeArcs.filter(function (e) { return e.telemetryKind !== "exposure_surface"; }).length;
      var activeExpCount = st.simulationOn ? 0 : st.liveExposureCount;
      var pillLabel = (!st.simulationOn && activeArcCount === 0 && activeExpCount > 0)
        ? tUi("보안 노출 " + activeExpCount + "건", "Exposures " + activeExpCount)
        : tUi("활성 궤적 " + activeArcCount, "Active arcs " + activeArcCount);
      setText("[data-tm-active-pill]", pillLabel);
      setText("[data-tm-proj-badge]", (st.projMode === "flat" ? tUi("2D 평면", "2D Flat") : tUi("3D 지구본", "3D Globe")) + " · " + st.zoom.toFixed(1) + "x");
      var clockText = (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.localClock === "function" && (!document.documentElement.lang || document.documentElement.lang.toLowerCase().indexOf("en") !== 0))
        ? (window.fdaiV1Humanize.localClock(new Date()) + " KST")
        : (formatUtcTime(new Date()) + " UTC");
      setText("[data-tm-clock]", clockText);
      setText("[data-tm-fps]", st.engine + " · " + st.fps + " FPS · " + st.evPerSec.toFixed(1) + " ev/s");

      var enabledCats = Object.keys(st.filters).filter(function (k) { return st.filters[k]; }).length;
      var dispHubs = getDisplayHubs();
      var dispOrigins = getDisplayOriginNodes().filter(function (o) { return !o.isRef; });
      var filterTxt = dispOrigins.length > 0
        ? tUi("표시 중: " + enabledCats + "종 · 허브 " + dispHubs.length + "개 · 발원국 " + dispOrigins.length + "개국", "Showing: " + enabledCats + " types · " + dispHubs.length + " hubs · " + dispOrigins.length + " origin countries")
        : tUi("표시 중: " + enabledCats + "종 · 관제 허브 " + dispHubs.length + "개", "Showing: " + enabledCats + " types · " + dispHubs.length + " hubs");
      setText("[data-tm-filter-summary]", filterTxt);

      ["exploit", "malware", "phishing", "ddos"].forEach(function (ck) {
        setText('[data-tm-cat-count="' + ck + '"]', String(st.catCounts[ck] || 0));
      });

      var hubFoot = rootEl.querySelector("[data-tm-hubs-footer]");
      if (hubFoot && dispHubs.length > 0) {
        setText("[data-tm-hubs-count]", tUi(dispHubs.length + "개 허브 · 클릭 시 지도 포커스", dispHubs.length + " hubs · Click to focus"));
        var hubsSig = dispHubs.map(function (h) { return (h.provider || "") + ":" + h.code + ":" + (h.findingCount || 0) + ":" + (h.resourceCount || 0); }).join("|");
        if (hubsSig !== st.lastHubsSig) {
          st.lastHubsSig = hubsSig;
          hubFoot.innerHTML = dispHubs.map(function (h) {
            var prov = h.provider || "Global";
            var fCnt = Number(h.findingCount || 0);
            var statCls = fCnt > 0 ? "tm-hub-stat has-findings" : "tm-hub-stat";
            var statTxt = fCnt > 0 ? tUi("탐지 " + fCnt, fCnt + " hits") : (h.resourceCount > 0 ? (h.resourceCount.toLocaleString() + tUi(" 자산", " res")) : tUi("정상", "OK"));
            return '<div class="tm-hub-chip" role="button" tabindex="0" data-tm-hub-code="' + escHtml(h.code) + '" data-no-float-open="true">' +
              '<span class="tm-hub-prov">' + escHtml(prov) + '</span>' +
              '<span class="tm-hub-name">' + escHtml(h.name) + '</span>' +
              '<span class="tm-hub-code">' + escHtml(h.code) + '</span>' +
              '<span class="' + statCls + '"><span class="tm-hub-stat-dot" aria-hidden="true"></span>' + escHtml(statTxt) + '</span>' +
              '</div>';
          }).join("");
        }
      }

      if (st.specimen) return;

      syncOverlayState();

      var isLiveUnmeasured = !st.simulationOn && !st.liveMeasured;
      var totalTier = st.tierCounts.T0 + st.tierCounts.T1 + st.tierCounts.T2;

      if (isLiveUnmeasured) {
        setText("[data-tm-kpi-total]", tUi("미측정", "Not measured"));
        setText("[data-tm-kpi-rate]", tUi("수집 대기", "Waiting"));
        setText("[data-tm-kpi-blocked]", tUi("미측정", "Not measured"));
        setText("[data-tm-kpi-highrisk]", tUi("미측정", "Not measured"));
        setText("[data-tm-kpi-approval]", tUi("미측정", "Not measured"));
        setText("[data-tm-kpi-t0-foot]", tUi("실측 연결 대기", "Awaiting telemetry"));
        var sp0 = rootEl.querySelector("[data-tm-spark-total]");
        if (sp0) sp0.innerHTML = '<line x1="4" y1="22" x2="176" y2="22" stroke="var(--cs-hairline)" stroke-width="1.5" stroke-dasharray="3 3"/>';
      } else {
        setText("[data-tm-kpi-total]", st.totalAttacks.toLocaleString("en-US") + (st.simulationOn ? "" : tUi("건", "")));
        setText("[data-tm-kpi-rate]", st.simulationOn
          ? Math.round(st.evPerSec * 60) + tUi("건/분", "/min")
          : (st.liveTrajectoryCount > 0
              ? tUi("외부 궤적 " + st.liveTrajectoryCount + "건", "Trajectories " + st.liveTrajectoryCount)
              : tUi("실측 보안 노출 " + st.liveExposureCount + "건", "Live exposures " + st.liveExposureCount)));
        var hasEvents = totalTier > 0;
        var t0Pct = hasEvents ? (st.tierCounts.T0 / totalTier) * 100 : 0;
        var t1Pct = hasEvents ? (st.tierCounts.T1 / totalTier) * 100 : 0;
        var t2Pct = hasEvents ? (st.tierCounts.T2 / totalTier) * 100 : 0;
        setText("[data-tm-kpi-blocked]", hasEvents ? (t0Pct.toFixed(1) + "%") : "-");
        setText("[data-tm-kpi-highrisk]", (st.simulationOn ? st.tierCounts.T1 : st.highRiskCount) + tUi("건", ""));
        setText("[data-tm-kpi-approval]", (st.simulationOn ? st.tierCounts.T2 : st.hilPendingCount) + tUi("건", ""));
        var isEnf = st.simulationOn || st.tierMode === "enforced";
        setText("[data-tm-kpi-t0-title]", isEnf ? tUi("자동 차단 · 보안 가드", "Auto-Block & Guard") : tUi("T0 규칙 평가 · 보안 가드", "T0 Rule Eval & Guard"));
        setText("[data-tm-kpi-t0-badge]", isEnf ? tUi("보안 기준 충족", "Baseline Met") : tUi("Shadow 평가", "Shadow Eval"));
        var t0FootText = isEnf
          ? tUi("T0 자동 차단 " + st.tierCounts.T0.toLocaleString() + " / 전체 " + totalTier.toLocaleString() + "건", "T0 blocked " + st.tierCounts.T0.toLocaleString() + " / " + totalTier.toLocaleString())
          : tUi("Shadow 평가 " + st.tierCounts.T0.toLocaleString() + " / 전체 " + totalTier.toLocaleString() + "건", "Shadow eval " + st.tierCounts.T0.toLocaleString() + " / " + totalTier.toLocaleString());
        setText("[data-tm-kpi-t0-foot]", t0FootText);

        var covHost = rootEl.querySelector("[data-tm-cov-pills]");
        if (covHost && Array.isArray(st.surfaceCoverage) && st.surfaceCoverage.length) {
          var obsCnt = st.surfaceCoverage.filter(function (c) { return c.status === "observed"; }).length;
          var geoMode = (st.geoipEngine && st.geoipEngine.custom_csv_loaded)
            ? tUi("오프라인 GeoIP (사내 CSV 적용)", "Offline GeoIP (Custom CSV)")
            : tUi("오프라인 GeoIP (내장 RIR 테이블)", "Offline GeoIP (Embedded RIR)");
          var ruleTotal = (st.ruleCatalogSummary && Number(st.ruleCatalogSummary.total_rules || 0)) || 0;
          var ruleSuffix = ruleTotal > 0 ? tUi(" · 권위 규칙 " + ruleTotal + "종 활성", " · " + ruleTotal + " authoritative rules") : "";
          setText("[data-tm-cov-summary]", tUi(obsCnt + "/" + st.surfaceCoverage.length + " 채널 관측 중" + ruleSuffix + " · " + geoMode, obsCnt + "/" + st.surfaceCoverage.length + " observed" + ruleSuffix + " · " + geoMode));
          if (ruleTotal > 0) setText("[data-tm-rules-btn]", tUi("권위 규칙 " + ruleTotal + "종 보기", "View " + ruleTotal + " Rules"));
          var covSig = st.surfaceCoverage.map(function (c) { return c.id + ":" + c.status + ":" + c.signal_count; }).join("|");
          if (covSig !== st.lastCovSig) {
            st.lastCovSig = covSig;
            covHost.innerHTML = st.surfaceCoverage.map(function (c) {
              var obs = c.status === "observed";
              var lbl = tUi(c.label_ko || c.id, c.label_en || c.id);
              var cntTxt = obs ? (String(c.signal_count || 0) + tUi("건", "")) : tUi("미수집", "Unlinked");
              return '<button type="button" class="tm-cov-pill ' + (obs ? "is-observed" : "is-blind") + '" data-tm-cov-id="' + escHtml(c.id) + '" data-no-float-open="true">' +
                '<span class="tm-cov-dot" aria-hidden="true"></span><span>' + escHtml(lbl) + '</span><span class="tm-cov-pill-cnt">' + escHtml(cntTxt) + "</span></button>";
            }).join("");
          }
        }

        var b0 = rootEl.querySelector("[data-tm-tier-b0]");
        var b1 = rootEl.querySelector("[data-tm-tier-b1]");
        var b2 = rootEl.querySelector("[data-tm-tier-b2]");
        if (b0) b0.style.width = t0Pct.toFixed(1) + "%";
        if (b1) b1.style.width = t1Pct.toFixed(1) + "%";
        if (b2) b2.style.width = t2Pct.toFixed(1) + "%";
        setText("[data-tm-tier-p0]", hasEvents ? (t0Pct.toFixed(1) + "%") : "-");
        setText("[data-tm-tier-p1]", hasEvents ? (t1Pct.toFixed(1) + "%") : "-");
        setText("[data-tm-tier-p2]", hasEvents ? (t2Pct.toFixed(1) + "%") : "-");
        if (st.simulationOn) {
          st.lastSparkLive = false;
          drawSpark("[data-tm-spark-total]", st.sparkTotal, "--sig-sec");
        } else if (!st.lastSparkLive) {
          st.lastSparkLive = true;
          var spLive = rootEl.querySelector("[data-tm-spark-total]");
          if (spLive) spLive.innerHTML = '<line x1="4" y1="22" x2="176" y2="22" stroke="var(--sig-live)" stroke-width="1.6" stroke-opacity="0.55"/>';
        }
      }

      /* Live Feed Table (signature-gated + hover-frozen so rows never unmount mid-click) */
      var feedBody = rootEl.querySelector("[data-tm-feed-body]");
      if (feedBody && !st.feedHovering) {
        var visible = st.recentFeed.filter(function (ev) {
          return st.filters[ev.cat];
        });
        setText("[data-tm-feed-count]", tUi("최근 " + visible.length + "건", "Latest " + visible.length));
        var feedSig = (isLiveUnmeasured ? "U" : "M") + "|" + (st.selectedEventId || "") + "|" + visible.map(function (ev) { return ev.id; }).join(",");
        if (feedSig !== st.lastFeedSig) {
          st.lastFeedSig = feedSig;
          if (!visible.length) {
            feedBody.innerHTML = '<tr><td colspan="3" style="text-align:center;color:var(--cs-text-soft);padding:18px 10px">' +
              escHtml(isLiveUnmeasured
                ? tUi("실측 경보 수집 대기 중입니다 (미측정).", "Waiting for live security alerts (not measured).")
                : tUi("표시할 실시간 공격 탐지 이벤트가 없습니다.", "No live threat detection events to display.")) +
              "</td></tr>";
          } else {
            feedBody.innerHTML = visible.map(function (ev) {
              var cls = ev.id === st.selectedEventId ? " class=\"is-selected\"" : "";
              var routeText = ev.telemetryKind === "live_trajectory" && ev.originCode
                ? (ev.originCode + " → " + ev.resource + " (" + ev.hubCode + ")")
                : (ev.hubCode + " · " + ev.resource + " (" + (ev.sourceTable || "ontology") + ")");
              return "<tr data-tm-ev-id=\"" + escHtml(ev.id) + "\" data-no-float-open=\"true\" tabindex=\"0\"" + cls + ">" +
                "<td class=\"ops-mono\" style=\"white-space:nowrap;color:var(--cs-text-soft)\">" + escHtml(ev.ts) + "</td>" +
                "<td><span class=\"tm-feed-target\" title=\"" + escHtml(ev.vector) + "\">" + escHtml(ev.vector) + "</span><span class=\"tm-feed-sub\" title=\"" + escHtml(routeText) + "\">" + escHtml(routeText) + "</span></td>" +
                "<td style=\"white-space:nowrap\"><span class=\"cs-badge tone-" + escHtml(ev.tone) + "\"><span class=\"cs-dot\"></span>" + escHtml(tUi(ev.actionKo, ev.actionEn)) + "</span></td>" +
                "</tr>";
            }).join("");
          }
        }
      }

      /* Rankings (signature-gated) */
      var rankHost = rootEl.querySelector("[data-tm-rank-list]");
      if (rankHost) {
        var entries = [];
        var barColor = "var(--sig-sec)";
        if (st.rankTab === "origins") {
          entries = Array.from(st.originCounts.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv, idx) {
            var node = ORIGIN_NODES.find(function (n) { return n.code === kv[0]; });
            return { badge: node ? kv[0] : ("S" + (idx + 1)), label: node ? node.country : kv[0], val: kv[1] };
          });
        } else if (st.rankTab === "targets") {
          barColor = "var(--sig-live)";
          entries = Array.from(st.targetCounts.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv) {
            var hub = dispHubs.find(function (h) { return h.name === kv[0]; }) || AZURE_HUBS.find(function (h) { return h.name === kv[0]; });
            return { badge: hub ? hub.code : "AZ", label: kv[0], val: kv[1] };
          });
        } else {
          barColor = "var(--sig-sre)";
          entries = Array.from(st.vectorCounts.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv, idx) {
            return { badge: "0" + (idx + 1), label: kv[0], val: kv[1] };
          });
        }
        var rankSig = st.rankTab + "|" + entries.map(function (e) { return e.label + ":" + e.val; }).join(",");
        if (rankSig !== st.lastRankSig) {
          st.lastRankSig = rankSig;
          if (!entries.length) {
            rankHost.innerHTML = '<div class="ops-muted">' + escHtml(tUi("집계된 탐지 분포 데이터가 아직 없습니다.", "No aggregated threat distribution yet.")) + "</div>";
          } else {
            var maxVal = Math.max.apply(null, entries.map(function (e) { return e.val; }).concat([1]));
            var sumVal = entries.reduce(function (a, b) { return a + b.val; }, 0) || 1;
            rankHost.innerHTML = entries.map(function (e) {
              var pct = Math.round((e.val / maxVal) * 100);
              var share = ((e.val / sumVal) * 100).toFixed(1);
              return '<div class="tm-rank-row"><span class="tm-rank-name"><span class="tm-rank-code">' + escHtml(e.badge) + "</span><span>" + escHtml(e.label) + '</span></span><span class="tm-rank-val">' + Number(e.val).toLocaleString() + " (" + share + '%)</span><div class="tm-bar-track"><div class="tm-bar-fill" style="width:' + pct + "%;background:" + barColor + '"></div></div></div>';
            }).join("");
          }
        }
      }

      /* Audit Table (signature-gated + hover-frozen) */
      var auditBody = rootEl.querySelector("[data-tm-audit-body]");
      if (auditBody && !st.feedHovering) {
        setText("[data-tm-audit-count]", tUi(st.auditHistory.length + "건 기록됨", st.auditHistory.length + " recorded"));
        var auditSig = st.auditHistory.map(function (ev) { return ev.id; }).join(",");
        if (auditSig !== st.lastAuditSig) {
          st.lastAuditSig = auditSig;
          if (!st.auditHistory.length) {
            auditBody.innerHTML = '<tr><td colspan="7" style="text-align:center;color:var(--cs-text-soft);padding:14px">' +
              escHtml(tUi("기록된 실시간 차단·격리 이력이 없습니다.", "No live containment or block records yet.")) + "</td></tr>";
          } else {
            auditBody.innerHTML = st.auditHistory.map(function (ev) {
              var tierTone = ev.tier === "T0" ? "live" : ev.tier === "T1" ? "sre" : "human";
              var srcLabel = ev.srcIp ? (ev.originCode ? (ev.srcIp + " (" + ev.originCode + ")") : ev.srcIp) : tUi("내부 노출 관측 (IP 없음)", "Exposure scan (no ext IP)");
              return "<tr data-tm-ev-id=\"" + escHtml(ev.id) + "\" data-no-float-open=\"true\" tabindex=\"0\">" +
                "<td class=\"ops-mono\">" + escHtml(ev.ts) + "</td>" +
                "<td><span class=\"cs-badge tone-" + escHtml(ev.tone) + "\"><span class=\"cs-dot\"></span>" + escHtml(ev.cat.toUpperCase()) + "</span></td>" +
                "<td><strong>" + escHtml(ev.vector) + "</strong><span class=\"tm-feed-sub\">" + escHtml(ev.mitre) + "</span></td>" +
                "<td class=\"ops-mono\">" + escHtml(srcLabel) + "</td>" +
                "<td><strong>" + escHtml(ev.resource) + "</strong><span class=\"tm-feed-sub\" title=\"" + escHtml(ev.subscription || "") + "\">" + escHtml(((window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") ? window.fdaiV1Humanize.shortSubscription(ev.subscription) : ev.subscription) + " · " + ev.hubName) + "</span></td>" +
                "<td>" + escHtml(ev.agent) + "</td>" +
                "<td><span class=\"cs-badge tone-" + tierTone + "\"><span class=\"cs-dot\"></span>" + escHtml(tUi(ev.actionKo, ev.actionEn)) + "</span></td>" +
                "</tr>";
            }).join("");
          }
        }
      }
    }

    /* Live Hydration from dedicated GET /api/v1/operations/threat-map */
    function mapBackendEvent(item, idx) {
      var cat = CAT_TONE[item.category] ? item.category : "exploit";
      var tsRaw = String(item.detected_at || "");
      var tsShort = tsRaw.length >= 19 ? tsRaw.slice(11, 19) : formatUtcTime(new Date());
      var hasTrajectory = item.telemetry_kind === "live_trajectory" && typeof item.origin_lon === "number" && typeof item.origin_lat === "number";
      return {
        id: String(item.id || ("LIVE-" + String(idx + 1).padStart(4, "0"))),
        ts: tsShort,
        duration: 2400,
        cat: cat,
        tone: CAT_TONE[cat],
        vector: String(item.vector || item.rule_id || "Security Finding"),
        mitre: String(item.mitre || "Cloud Security Exposure"),
        observation: String(item.observation || ""),
        sourceTable: String(item.source_table || "ontology_finding"),
        agent: String(item.agent || "Vidar"),
        tier: String(item.tier || "T1"),
        actionKo: String(item.action_ko || "T1 격리 검토"),
        actionEn: String(item.action_en || "T1 Review Draft"),
        telemetryKind: hasTrajectory ? "live_trajectory" : "exposure_surface",
        originCode: item.origin_code || null,
        originCountry: item.origin_country || null,
        originNetworkClass: item.origin_network_class || null,
        geoPrecision: item.geo_precision || null,
        srcLon: hasTrajectory ? item.origin_lon : null,
        srcLat: hasTrajectory ? item.origin_lat : null,
        srcIp: item.origin_ip || null,
        hubCode: String(item.hub_code || "GLB"),
        hubName: String(item.hub_name || "Global / Control Plane"),
        hubProvider: String(item.hub_provider || ""),
        subscription: String(item.subscription || "subscription"),
        resource: String(item.resource || "azure-resource"),
        dstLon: typeof item.dst_lon === "number" ? item.dst_lon : 0.0,
        dstLat: typeof item.dst_lat === "number" ? item.dst_lat : 22.0,
        peakAlt: 0.48,
        synthetic: false,
        weight: 1
      };
    }

    function hydrateLiveData() {
      if (st.specimen || st.simulationOn) return;
      var qs = (st.subFilter && st.subFilter !== "all")
        ? ("?subscription=" + encodeURIComponent(st.subFilter))
        : "";
      fetch("/api/v1/operations/threat-map" + qs, { headers: { Accept: "application/json" } })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; })
        .then(function (resp) {
          if (st.simulationOn) return;
          var body = (resp && resp.data && typeof resp.data === "object") ? resp.data : resp;
          var measured = Boolean(resp && resp.measurement_status === "measured") || Boolean(body && body.measurement_status === "measured");
          st.liveMeasured = measured;
          if (!measured || !body) {
            st.liveStatusNote = (resp && resp.reason) ? String(resp.reason) : "";
            st.observedHubs = [];
            st.liveEvents = [];
            resetCounters();
            syncFullUi();
            return;
          }

          var rawHubs = Array.isArray(body.observed_hubs) ? body.observed_hubs : [];
          st.observedHubs = rawHubs.map(function (h) {
            return {
              id: String(h.region || h.code || "global"),
              code: String(h.code || "GLB"),
              provider: String(h.provider || "Global"),
              countryCode: String(h.country_code || "GLB"),
              name: String(h.name || h.region || "Cloud Region"),
              sub: Array.isArray(h.subscriptions) && h.subscriptions.length ? h.subscriptions.join(", ") : "all",
              lon: typeof h.lon === "number" ? h.lon : 0,
              lat: typeof h.lat === "number" ? h.lat : 22,
              resourceCount: Number(h.resource_count || 0),
              findingCount: Number(h.finding_count || 0),
              resources: Array.isArray(h.resources) && h.resources.length ? h.resources : [String(h.resource_count || 0) + " resources"]
            };
          });
          st.observedOrigins = Array.isArray(body.observed_origins) ? body.observed_origins : [];

          var rawEvents = Array.isArray(body.events) ? body.events : [];
          st.liveEvents = rawEvents.map(mapBackendEvent);
          resetCounters();

          var sum = body.summary || {};
          st.totalAttacks = Number(sum.total_detections != null ? sum.total_detections : st.liveEvents.length);
          st.liveTrajectoryCount = Number(sum.live_trajectories || 0);
          st.liveExposureCount = Number(sum.exposure_surface != null ? sum.exposure_surface : st.liveEvents.length);
          st.highRiskCount = Number(sum.high_risk_count || 0);
          st.hilPendingCount = Number(sum.hil_pending_count || 0);
          if (sum.tier_counts) {
            st.tierCounts.T0 = Number(sum.tier_counts.T0 || 0);
            st.tierCounts.T1 = Number(sum.tier_counts.T1 || 0);
            st.tierCounts.T2 = Number(sum.tier_counts.T2 || 0);
          }
          if (sum.category_counts) {
            st.catCounts.exploit = Number(sum.category_counts.exploit || 0);
            st.catCounts.malware = Number(sum.category_counts.malware || 0);
            st.catCounts.phishing = Number(sum.category_counts.phishing || 0);
            st.catCounts.ddos = Number(sum.category_counts.ddos || 0);
          }
          st.tierMode = String(sum.tier_mode || "shadow_evaluation");
          st.tierBreakdown = sum.tier_breakdown || null;
          st.surfaceCoverage = Array.isArray(body.surface_coverage) ? body.surface_coverage : [];
          st.geoipEngine = body.geoip_engine || null;
          st.ruleCatalogSummary = body.threat_signature_catalog || null;
          st.auditRecords = Array.isArray(body.audit_history) ? body.audit_history : [];

          var rankings = body.rankings || {};
          (rankings.origins || []).forEach(function (x) { st.originCounts.set(String(x.label), Number(x.count || 0)); });
          (rankings.targets || []).forEach(function (x) { st.targetCounts.set(String(x.label), Number(x.count || 0)); });
          (rankings.vectors || []).forEach(function (x) { st.vectorCounts.set(String(x.label), Number(x.count || 0)); });

          var now = performance.now();
          st.liveEvents.forEach(cacheEvent);
          st.recentFeed = st.liveEvents.slice(0, 18);
          st.auditHistory = st.liveEvents.slice(0, 12);
          st.liveEvents.forEach(function (ev, i) {
            if (ev.telemetryKind === "live_trajectory") {
              st.activeArcs.push(Object.assign({}, ev, { createdAt: now - i * 180, impacted: false }));
            }
          });
          syncFullUi();
        });
    }

    function renderFrame(now, palette) {
      if (renderer) {
        var gl = renderer.gl;
        var progs = renderer.programs;
        var bufs = renderer.buffers;
        gl.clearColor(palette.bg[0], palette.bg[1], palette.bg[2], 1.0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        var aspect = st.stageW / Math.max(st.stageH, 1);

        // 1. Graticule
        gl.useProgram(progs.grid);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uMorph"), st.morph);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uZoom"), st.zoom);
        gl.uniform2f(gl.getUniformLocation(progs.grid, "uPan"), st.panX, st.panY);
        gl.uniform2f(gl.getUniformLocation(progs.grid, "uRot"), st.rotLon, st.rotLat);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uAspect"), aspect);
        gl.uniform4fv(gl.getUniformLocation(progs.grid, "uColor"), palette.grid);
        gl.bindBuffer(gl.ARRAY_BUFFER, bufs.grid);
        var gLoc = gl.getAttribLocation(progs.grid, "aLonLat");
        gl.enableVertexAttribArray(gLoc);
        gl.vertexAttribPointer(gLoc, 2, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.LINES, 0, GRATICULE_VERTS.length / 2);

        // 2. Continent Dots
        gl.useProgram(progs.dots);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uMorph"), st.morph);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uZoom"), st.zoom);
        gl.uniform2f(gl.getUniformLocation(progs.dots, "uPan"), st.panX, st.panY);
        gl.uniform2f(gl.getUniformLocation(progs.dots, "uRot"), st.rotLon, st.rotLat);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uAspect"), aspect);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uDpr"), st.dpr);
        gl.uniform4fv(gl.getUniformLocation(progs.dots, "uInnerColor"), palette.landInner);
        gl.uniform4fv(gl.getUniformLocation(progs.dots, "uCoastColor"), palette.landCoast);
        gl.bindBuffer(gl.ARRAY_BUFFER, bufs.dots);
        var dLoc = gl.getAttribLocation(progs.dots, "aDot");
        gl.enableVertexAttribArray(dLoc);
        gl.vertexAttribPointer(dLoc, 3, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.POINTS, 0, WORLD_DOTS.length / 3);

        // 3. Ribbons & Sprites
        var ribbonFloats = [];
        var spriteFloats = [];
        var pxToNdcX = 2.0 / st.stageW;
        var pxToNdcY = 2.0 / st.stageH;

        for (var i = 0; i < st.activeArcs.length; i++) {
          var ev = st.activeArcs[i];
          if (!st.filters[ev.cat]) continue;
          if (st.subFilter !== "all" && ev.subscription !== st.subFilter) continue;
          var progress = (now - ev.createdAt) / ev.duration;
          if (progress > 1.38) continue;
          var headT = Math.min(progress, 1.0);
          var tailT = Math.max(0.0, progress - 0.38);
          if (headT <= tailT) continue;
          var col = palette.cat[ev.cat] || palette.cat.exploit;
          var isSel = ev.id === st.selectedEventId;
          var baseHalfW = isSel ? 4.8 : 3.2;
          var steps = 20;
          var prevPt = null;
          for (var s = 0; s <= steps; s++) {
            var frac = s / steps;
            var t = tailT + (headT - tailT) * frac;
            var pt = sampleArc(ev, t);
            var nPt = s < steps ? sampleArc(ev, tailT + (headT - tailT) * ((s + 1) / steps)) : pt;
            var dx = s < steps ? (nPt.px - pt.px) : (pt.px - (prevPt ? prevPt.px : pt.px - 1));
            var dy = s < steps ? (nPt.py - pt.py) : (pt.py - (prevPt ? prevPt.py : pt.py));
            var len = Math.hypot(dx, dy) || 1;
            var nx = -dy / len, ny = dx / len;
            var taper = Math.pow(frac, 0.7);
            var hw = baseHalfW * (0.35 + 0.65 * taper);
            var df = pt.depth < -0.05 ? 0.16 : 1.0;
            var alpha = taper * (progress > 1.0 ? Math.max(0, 1.0 - (progress - 1.0) / 0.38) : 0.94) * df;
            var ox = nx * hw * pxToNdcX;
            var oy = -ny * hw * pxToNdcY;
            if (s === 0 && ribbonFloats.length > 0) {
              var li = ribbonFloats.length - 7;
              ribbonFloats.push(ribbonFloats[li], ribbonFloats[li+1], 0, 0, 0, 0, 0, pt.ndcX + ox, pt.ndcY + oy, 0, 0, 0, 0, 0);
            }
            ribbonFloats.push(
              pt.ndcX + ox, pt.ndcY + oy, col[0], col[1], col[2], alpha, 1.0,
              pt.ndcX - ox, pt.ndcY - oy, col[0], col[1], col[2], alpha, -1.0
            );
            prevPt = pt;
          }
          if (progress <= 1.02) {
            var hp = sampleArc(ev, headT);
            spriteFloats.push(hp.ndcX, hp.ndcY, isSel ? 18.0 : 12.5, col[0], col[1], col[2], 0.96 * (hp.depth < -0.05 ? 0.16 : 1.0), 0.0);
          }
          if (progress >= 1.0 && !ev.impacted) {
            ev.impacted = true;
            st.impacts.push({ lon: ev.dstLon, lat: ev.dstLat, cat: ev.cat, start: now, duration: 920 });
            if (st.impacts.length > 32) st.impacts.shift();
          }
        }

        if (ribbonFloats.length > 0) {
          gl.useProgram(progs.ribbon);
          gl.bindBuffer(gl.ARRAY_BUFFER, bufs.ribbon);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(ribbonFloats), gl.DYNAMIC_DRAW);
          var rStride = 7 * 4;
          var rPos = gl.getAttribLocation(progs.ribbon, "aPos");
          var rCol = gl.getAttribLocation(progs.ribbon, "aColor");
          var rSide = gl.getAttribLocation(progs.ribbon, "aSide");
          gl.enableVertexAttribArray(rPos);
          gl.vertexAttribPointer(rPos, 2, gl.FLOAT, false, rStride, 0);
          gl.enableVertexAttribArray(rCol);
          gl.vertexAttribPointer(rCol, 4, gl.FLOAT, false, rStride, 8);
          gl.enableVertexAttribArray(rSide);
          gl.vertexAttribPointer(rSide, 1, gl.FLOAT, false, rStride, 24);
          gl.drawArrays(gl.TRIANGLE_STRIP, 0, ribbonFloats.length / 7);
        }

        for (var j = st.impacts.length - 1; j >= 0; j--) {
          var imp = st.impacts[j];
          var ip = (now - imp.start) / imp.duration;
          if (ip >= 1.0) { st.impacts.splice(j, 1); continue; }
          var ipt = projectGeo(imp.lon, imp.lat, 0);
          var ic = palette.cat[imp.cat] || palette.cat.exploit;
          spriteFloats.push(ipt.ndcX, ipt.ndcY, 12.0 + ip * 42.0, ic[0], ic[1], ic[2], (1.0 - ip) * 0.85 * (ipt.depth < -0.05 ? 0.15 : 1.0), 1.0);
        }

        var pulse = 0.5 + 0.5 * Math.sin(now * 0.004);
        var activeHubs = getDisplayHubs();
        for (var h = 0; h < activeHubs.length; h++) {
          var hub = activeHubs[h];
          var hpt = projectGeo(hub.lon, hub.lat, 0);
          var hasFindings = !st.simulationOn && Number(hub.findingCount || 0) > 0;
          var hc = hasFindings ? palette.cat.exploit : palette.cat.ddos;
          spriteFloats.push(hpt.ndcX, hpt.ndcY, (hasFindings ? 17.0 : 14.5) + pulse * 3.5, hc[0], hc[1], hc[2], 0.94 * (hpt.depth < -0.05 ? 0.2 : 1.0), 2.0);
          if (hasFindings && !prefersReducedMotion) {
            var ringPhase = ((now * 0.00055) + h * 0.27) % 1.0;
            spriteFloats.push(hpt.ndcX, hpt.ndcY, 18.0 + ringPhase * 42.0, hc[0], hc[1], hc[2], (1.0 - ringPhase) * 0.72 * (hpt.depth < -0.05 ? 0.15 : 1.0), 1.0);
          }
        }

        var activeOriginNodes = getDisplayOriginNodes();
        for (var oi = 0; oi < activeOriginNodes.length; oi++) {
          var orig = activeOriginNodes[oi];
          var opt = projectGeo(orig.lon, orig.lat, 0);
          var oc = orig.isRef ? palette.cat.phishing : palette.cat.exploit;
          var alphaO = orig.isRef ? 0.62 : 0.92;
          spriteFloats.push(opt.ndcX, opt.ndcY, (orig.isRef ? 10.5 : 14.0) + pulse * 2.4, oc[0], oc[1], oc[2], alphaO * (opt.depth < -0.05 ? 0.15 : 1.0), 2.0);
        }

        if (spriteFloats.length > 0) {
          gl.useProgram(progs.sprite);
          gl.uniform1f(gl.getUniformLocation(progs.sprite, "uDpr"), st.dpr);
          gl.bindBuffer(gl.ARRAY_BUFFER, bufs.sprite);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(spriteFloats), gl.DYNAMIC_DRAW);
          var sStride = 8 * 4;
          var sPos = gl.getAttribLocation(progs.sprite, "aPos");
          var sSz = gl.getAttribLocation(progs.sprite, "aSize");
          var sCol = gl.getAttribLocation(progs.sprite, "aColor");
          var sKind = gl.getAttribLocation(progs.sprite, "aKind");
          gl.enableVertexAttribArray(sPos);
          gl.vertexAttribPointer(sPos, 2, gl.FLOAT, false, sStride, 0);
          gl.enableVertexAttribArray(sSz);
          gl.vertexAttribPointer(sSz, 1, gl.FLOAT, false, sStride, 8);
          gl.enableVertexAttribArray(sCol);
          gl.vertexAttribPointer(sCol, 4, gl.FLOAT, false, sStride, 12);
          gl.enableVertexAttribArray(sKind);
          gl.vertexAttribPointer(sKind, 1, gl.FLOAT, false, sStride, 28);
          gl.drawArrays(gl.POINTS, 0, spriteFloats.length / 8);
        }
      } else if (fallback2d) {
        var ctx = fallback2d;
        ctx.save();
        ctx.setTransform(st.dpr, 0, 0, st.dpr, 0, 0);
        ctx.fillStyle = palette.bgCss;
        ctx.fillRect(0, 0, st.stageW, st.stageH);
        for (var di = 0; di < WORLD_DOTS.length; di += 3) {
          var dp = projectGeo(WORLD_DOTS[di], WORLD_DOTS[di + 1], 0);
          if (dp.depth < -0.1) continue;
          ctx.fillStyle = WORLD_DOTS[di + 2] > 0.5 ? (palette.isDark ? "rgba(117,153,191,0.9)" : "rgba(92,115,143,0.9)") : (palette.isDark ? "rgba(71,99,132,0.75)" : "rgba(153,173,196,0.75)");
          ctx.fillRect(dp.px - 1, dp.py - 1, 2.2, 2.2);
        }
        st.activeArcs.forEach(function (ev) {
          if (!st.filters[ev.cat]) return;
          var p = (now - ev.createdAt) / ev.duration;
          if (p > 1.35) return;
          ctx.strokeStyle = palette.cssCat[ev.cat];
          ctx.lineWidth = 2;
          ctx.beginPath();
          var hT = Math.min(p, 1.0), tT = Math.max(0, p - 0.36);
          for (var s = 0; s <= 16; s++) {
            var pt = sampleArc(ev, tT + (hT - tT) * (s / 16));
            if (s === 0) ctx.moveTo(pt.px, pt.py); else ctx.lineTo(pt.px, pt.py);
          }
          ctx.stroke();
        });
        ctx.restore();
      }

      /* 2D HUD Overlay: Globe rim + Azure Hub Labels */
      hudCtx.save();
      hudCtx.setTransform(st.dpr, 0, 0, st.dpr, 0, 0);
      hudCtx.clearRect(0, 0, st.stageW, st.stageH);
      if (st.morph > 0.05) {
        var r = 0.78 * st.zoom * (st.stageH * 0.5);
        hudCtx.beginPath();
        hudCtx.arc(st.stageW * 0.5, st.stageH * 0.5, r, 0, Math.PI * 2);
        hudCtx.strokeStyle = palette.isDark ? "rgba(45,212,191," + (0.24 * st.morph).toFixed(3) + ")" : "rgba(15,118,110," + (0.20 * st.morph).toFixed(3) + ")";
        hudCtx.lineWidth = 1.25;
        hudCtx.stroke();
      }
      hudCtx.font = "600 11.5px 'Segoe UI', 'Noto Sans KR', sans-serif";
      hudCtx.textBaseline = "middle";
      var placedBoxes = [];
      getDisplayHubs().forEach(function (hub) {
        var pt = projectGeo(hub.lon, hub.lat, 0);
        if (pt.depth < 0.05) return;
        var hasFindings = !st.simulationOn && Number(hub.findingCount || 0) > 0;
        var label = hasFindings ? (hub.code + " · " + hub.findingCount) : hub.code;
        var w = hudCtx.measureText(label).width + 12;
        var x = pt.px + (hub.dx || 10);
        var y = pt.py + (hub.dy || -10);
        for (var pi = 0; pi < placedBoxes.length; pi++) {
          var b = placedBoxes[pi];
          if (x < b.x + b.w + 4 && x + w + 4 > b.x && Math.abs(y - b.y) < 20) {
            y = b.y + 21;
          }
        }
        placedBoxes.push({ x: x, y: y, w: w });
        hudCtx.fillStyle = palette.isDark ? "rgba(17,23,32,0.88)" : "rgba(255,255,255,0.92)";
        hudCtx.strokeStyle = hasFindings
          ? (palette.isDark ? "rgba(217,98,117,0.68)" : "rgba(166,52,70,0.58)")
          : (palette.isDark ? "rgba(45,212,191,0.42)" : "rgba(15,118,110,0.36)");
        hudCtx.lineWidth = 1;
        hudCtx.beginPath();
        if (hudCtx.roundRect) hudCtx.roundRect(x, y - 9, w, 18, 3); else hudCtx.rect(x, y - 9, w, 18);
        hudCtx.fill();
        hudCtx.stroke();
        hudCtx.fillStyle = palette.text;
        hudCtx.fillText(label, x + 6, y + 0.5);
      });
      getDisplayOriginNodes().forEach(function (orig) {
        var opt2 = projectGeo(orig.lon, orig.lat, 0);
        if (opt2.depth < 0.05) return;
        var koName = COUNTRY_KO_LABELS[orig.code] || orig.country || orig.code;
        var oLabel = orig.isRef
          ? (orig.code + " · " + tUi(koName, orig.country || orig.code))
          : (orig.code + " · " + tUi(koName, orig.country || orig.code) + (orig.count > 0 ? (" (" + orig.count + ")") : ""));
        var ow = hudCtx.measureText(oLabel).width + 12;
        var ox = opt2.px + 10;
        var oy = opt2.py - 10;
        for (var pi2 = 0; pi2 < placedBoxes.length; pi2++) {
          var b2 = placedBoxes[pi2];
          if (ox < b2.x + b2.w + 4 && ox + ow + 4 > b2.x && Math.abs(oy - b2.y) < 20) {
            oy = b2.y + 21;
          }
        }
        placedBoxes.push({ x: ox, y: oy, w: ow });
        hudCtx.fillStyle = palette.isDark ? "rgba(17,23,32,0.86)" : "rgba(255,255,255,0.92)";
        hudCtx.strokeStyle = orig.isRef
          ? (palette.isDark ? "rgba(148,163,184,0.45)" : "rgba(100,116,139,0.45)")
          : (palette.isDark ? "rgba(245,158,11,0.72)" : "rgba(180,83,9,0.62)");
        hudCtx.lineWidth = 1;
        hudCtx.beginPath();
        if (hudCtx.roundRect) hudCtx.roundRect(ox, oy - 9, ow, 18, 3); else hudCtx.rect(ox, oy - 9, ow, 18);
        hudCtx.fill();
        hudCtx.stroke();
        hudCtx.fillStyle = orig.isRef ? (palette.isDark ? "#cbd5e1" : "#475569") : palette.text;
        hudCtx.fillText(oLabel, ox + 6, oy + 0.5);
      });
      hudCtx.restore();
    }

    function hitTest(clientX, clientY) {
      var rect = stageEl.getBoundingClientRect();
      var mx = clientX - rect.left, my = clientY - rect.top;
      var hubs = getDisplayHubs();
      for (var h = 0; h < hubs.length; h++) {
        var hub = hubs[h];
        var pt = projectGeo(hub.lon, hub.lat, 0);
        if (pt.depth < 0) continue;
        if (Math.hypot(pt.px - mx, pt.py - my) < 18) return { kind: "hub", hub: hub, px: pt.px, py: pt.py };
      }
      var origins = getDisplayOriginNodes();
      for (var o = 0; o < origins.length; o++) {
        var orig = origins[o];
        var opt3 = projectGeo(orig.lon, orig.lat, 0);
        if (opt3.depth < 0) continue;
        if (Math.hypot(opt3.px - mx, opt3.py - my) < 18) return { kind: "origin", origin: orig, px: opt3.px, py: opt3.py };
      }
      var now = performance.now();
      for (var i = st.activeArcs.length - 1; i >= 0; i--) {
        var ev = st.activeArcs[i];
        if (!st.filters[ev.cat]) continue;
        var prog = Math.min(1.0, (now - ev.createdAt) / ev.duration);
        for (var s = 0; s <= 5; s++) {
          var pt2 = sampleArc(ev, Math.max(0, prog - s * 0.06));
          if (pt2.depth < 0) continue;
          if (Math.hypot(pt2.px - mx, pt2.py - my) < 14) return { kind: "event", ev: ev, px: pt2.px, py: pt2.py };
        }
      }
      return null;
    }

    function showTooltip(hit, mx, my) {
      if (!tooltipEl) return;
      if (!hit) { tooltipEl.hidden = true; return; }
      if (hit.kind === "hub") {
        var hub = hit.hub;
        var provLabel = hub.provider || "Cloud";
        var extraRow = (typeof hub.resourceCount === "number" && hub.resourceCount > 0)
          ? ("<span>" + escHtml(tUi("리소스 · 탐지", "Resources · Findings")) + "</span><strong>" + Number(hub.resourceCount).toLocaleString() + " / " + Number(hub.findingCount || 0) + "</strong>")
          : ("<span>" + escHtml(tUi("관제 리소스", "Resources")) + "</span><strong>" + escHtml(hub.resources.join(", ")) + "</strong>");
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(provLabel + " · " + hub.name) + '</span><span class="cs-badge ' + (Number(hub.findingCount || 0) > 0 ? "tone-sec" : "tone-live") + '"><span class="cs-dot"></span>' + escHtml(hub.code) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("구독/범위", "Scope")) + "</span><strong>" + escHtml(hub.sub) + "</strong>" + extraRow + "</div>";
      } else if (hit.kind === "origin") {
        var orig = hit.origin;
        var koN = COUNTRY_KO_LABELS[orig.code] || orig.country || orig.code;
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(tUi(koN + " (" + orig.code + ")", (orig.country || orig.code) + " (" + orig.code + ")")) + '</span><span class="cs-badge ' + (orig.isRef ? "tone-neutral" : "tone-sec") + '"><span class="cs-dot"></span>' + escHtml(orig.isRef ? tUi("기준 국가", "Reference") : tUi("공격 발원", "Origin")) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("탐지 건수", "Detections")) + "</span><strong>" + Number(orig.count || 0) + tUi("건", "") + "</strong><span>" + escHtml(tUi("좌표", "Coords")) + "</span><strong>" + orig.lat.toFixed(1) + "°, " + orig.lon.toFixed(1) + "°</strong></div>";
      } else {
        var ev = hit.ev;
        var origTip = ev.srcIp ? ((ev.originCountry ? (ev.originCountry + " ") : "") + "(" + ev.srcIp + ")") : tUi("내부 보안 노출", "Internal exposure");
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(ev.vector) + '</span><span class="cs-badge tone-' + escHtml(ev.tone) + '"><span class="cs-dot"></span>' + escHtml(ev.tier) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("출발지", "Origin")) + "</span><strong>" + escHtml(origTip) + "</strong><span>" + escHtml(tUi("대상", "Target")) + "</span><strong>" + escHtml(ev.resource + " · " + ev.hubCode) + "</strong></div>";
      }
      tooltipEl.style.left = Math.min(st.stageW - 270, Math.max(12, mx + 14)) + "px";
      tooltipEl.style.top = Math.min(st.stageH - 120, Math.max(12, my + 14)) + "px";
      tooltipEl.hidden = false;
    }

    /* Pointer & Wheel Controls */
    stageEl.addEventListener("pointerdown", function (e) {
      if (e.target.closest("button")) return;
      st.isDragging = true;
      st.dragMoved = false;
      st.dragX = e.clientX;
      st.dragY = e.clientY;
      stageEl.classList.add("is-dragging");
      try { stageEl.setPointerCapture(e.pointerId); } catch (_err) {}
    });
    stageEl.addEventListener("pointermove", function (e) {
      var rect = stageEl.getBoundingClientRect();
      var mx = e.clientX - rect.left, my = e.clientY - rect.top;
      if (st.isDragging) {
        var dx = e.clientX - st.dragX, dy = e.clientY - st.dragY;
        if (Math.hypot(dx, dy) > 3) st.dragMoved = true;
        st.dragX = e.clientX; st.dragY = e.clientY;
        if (st.projMode === "globe") {
          st.rotLon = (st.rotLon + dx * 0.35) % 360;
          st.rotLat = Math.max(-65, Math.min(65, st.rotLat + dy * 0.25));
        } else {
          st.panX = Math.max(-1.2, Math.min(1.2, st.panX + (dx / st.stageW) * 2.0));
          st.panY = Math.max(-0.9, Math.min(0.9, st.panY - (dy / st.stageH) * 2.0));
        }
        if (tooltipEl) tooltipEl.hidden = true;
        return;
      }
      showTooltip(hitTest(e.clientX, e.clientY), mx, my);
    });
    stageEl.addEventListener("pointerup", function (e) {
      if (!st.isDragging) return;
      st.isDragging = false;
      stageEl.classList.remove("is-dragging");
      if (!st.dragMoved) {
        var hit = hitTest(e.clientX, e.clientY);
        if (hit && hit.kind === "event") openEventDetail(hit.ev);
        else if (hit && hit.kind === "origin") {
          var o = hit.origin;
          var koNameO = COUNTRY_KO_LABELS[o.code] || o.country || o.code;
          var origEvs = (st.simulationOn ? st.recentFeed : st.liveEvents).filter(function (ev) { return ev.originCode === o.code; });
          openDetailInspector(
            tUi(koNameO + " (" + o.code + ") 발원 탐지", (o.country || o.code) + " (" + o.code + ") Origin"),
            o.isRef ? tUi("글로벌 주요 기준 국가 (현재 공격 없음)", "Global reference country (0 active)") : tUi("오프라인 GeoIP 발원 국가 분석", "Offline GeoIP origin analysis"),
            [
              [tUi("국가 코드 · 명칭", "Country"), o.code + " · " + tUi(koNameO, o.country || o.code)],
              [tUi("탐지된 발원 공격", "Observed attacks"), origEvs.length + tUi("건", "")],
              [tUi("GeoIP 엔진", "GeoIP engine"), tUi("Pure-Rust 오프라인 (외부 호출 0)", "Pure-Rust offline (0 external calls)")],
              [tUi("좌표", "Coordinates"), o.lat.toFixed(2) + "°N, " + o.lon.toFixed(2) + "°E"]
            ],
            tUi("폐쇄망 오프라인 GeoIP 리졸버로 식별된 발원 국가(중국·러시아 포함 전 세계 ISO 국가 및 멀티 CSP)의 실시간 침투·DDoS 이벤트를 표시합니다.", "Displays live intrusion and DDoS events attributed to this origin country via FDAI's offline Pure-Rust GeoIP resolver."),
            { lon: o.lon, lat: o.lat },
            {
              badges: [{ tone: origEvs.length > 0 ? "sec" : "neutral", label: o.code + " · " + origEvs.length + tUi("건", "") }],
              itemsTitle: tUi("이 국가 발원 보안 탐지 항목", "Detections from this origin"),
              items: origEvs.slice(0, 8).map(function (ev) {
                return { title: ev.vector, tone: ev.tone, badge: tUi(ev.actionKo, ev.actionEn), sub: (ev.srcIp || o.code) + " → " + ev.hubCode + " · " + ev.resource, meta: ev.ts };
              }),
              emptyText: tUi("현재 이 국가에서 발원한 활성 공격이 관측되지 않았습니다.", "No active attacks currently observed from this country.")
            }
          );
        } else if (hit && hit.kind === "hub") {
          openHubInspector(hit.hub);
        }
      }
    });
    stageEl.addEventListener("pointerleave", function () { if (tooltipEl) tooltipEl.hidden = true; });
    stageEl.addEventListener("wheel", function (e) {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      st.zoom = Math.max(0.8, Math.min(3.2, st.zoom * (e.deltaY < 0 ? 1.12 : 0.89)));
      syncFullUi();
    }, { passive: false });

    /* Scoped Controls Wiring */
    rootEl.querySelectorAll("[data-tm-proj]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        rootEl.querySelectorAll("[data-tm-proj]").forEach(function (b) {
          b.classList.remove("is-active");
          b.setAttribute("aria-selected", "false");
        });
        btn.classList.add("is-active");
        btn.setAttribute("aria-selected", "true");
        st.projMode = btn.getAttribute("data-tm-proj");
        st.targetMorph = st.projMode === "globe" ? 1.0 : 0.0;
        var rotBtn = rootEl.querySelector("[data-tm-rotate]");
        if (rotBtn) rotBtn.hidden = st.projMode !== "globe";
        st.panX = 0; st.panY = 0;
        syncFullUi();
      });
    });

    var rotBtn = rootEl.querySelector("[data-tm-rotate]");
    if (rotBtn) rotBtn.addEventListener("click", function () {
      st.autoRotate = !st.autoRotate;
      rotBtn.setAttribute("aria-pressed", String(st.autoRotate));
    });

    rootEl.querySelectorAll("[data-tm-cat]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        var cat = btn.getAttribute("data-tm-cat");
        st.filters[cat] = !st.filters[cat];
        btn.setAttribute("aria-pressed", String(st.filters[cat]));
        syncFullUi();
      });
    });

    rootEl.querySelectorAll("[data-tm-rank-tab]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        rootEl.querySelectorAll("[data-tm-rank-tab]").forEach(function (b) {
          b.classList.remove("is-active");
          b.setAttribute("aria-selected", "false");
        });
        btn.classList.add("is-active");
        btn.setAttribute("aria-selected", "true");
        st.rankTab = btn.getAttribute("data-tm-rank-tab");
        syncFullUi();
      });
    });

    var zIn = rootEl.querySelector("[data-tm-zoom-in]");
    var zOut = rootEl.querySelector("[data-tm-zoom-out]");
    var zReset = rootEl.querySelector("[data-tm-zoom-reset]");
    if (zIn) zIn.addEventListener("click", function () { st.zoom = Math.min(3.2, st.zoom * 1.2); syncFullUi(); });
    if (zOut) zOut.addEventListener("click", function () { st.zoom = Math.max(0.8, st.zoom / 1.2); syncFullUi(); });
    if (zReset) zReset.addEventListener("click", function () { st.zoom = 1.0; st.panX = 0; st.panY = 0; st.rotLon = -108; st.rotLat = 18; syncFullUi(); });

    var geoRefBtn = rootEl.querySelector("[data-tm-geo-ref]");
    if (geoRefBtn) geoRefBtn.addEventListener("click", function () {
      st.showGlobalRefCountries = !st.showGlobalRefCountries;
      geoRefBtn.setAttribute("aria-pressed", String(st.showGlobalRefCountries));
      geoRefBtn.textContent = st.showGlobalRefCountries ? tUi("주요 국가 숨기기", "Hide Countries") : tUi("주요 국가 표시", "Show Countries");
      syncFullUi();
    });

    var pauseBtn = rootEl.querySelector("[data-tm-pause]");
    if (pauseBtn) pauseBtn.addEventListener("click", function () {
      st.paused = !st.paused;
      pauseBtn.setAttribute("aria-pressed", String(st.paused));
      pauseBtn.textContent = st.paused ? tUi("재개", "Resume") : tUi("일시정지", "Pause");
    });

    var burstBtn = rootEl.querySelector("[data-tm-burst]");
    if (burstBtn) burstBtn.addEventListener("click", function () {
      st.burstMode = !st.burstMode;
      burstBtn.setAttribute("aria-pressed", String(st.burstMode));
      if (st.burstMode && !st.simulationOn) setSimulationMode(true);
    });

    function setSimulationMode(enable) {
      st.simulationOn = Boolean(enable);
      var simBtn = rootEl.querySelector("[data-tm-sim-toggle]");
      if (simBtn) {
        simBtn.setAttribute("aria-pressed", String(st.simulationOn));
        simBtn.textContent = st.simulationOn ? tUi("실측 탐지만 보기 (Live)", "Live Detections Only") : tUi("시뮬레이션 예시 보기", "Show Simulation Example");
      }
      var bBtn = rootEl.querySelector("[data-tm-burst]");
      var pBtn = rootEl.querySelector("[data-tm-pause]");
      if (bBtn) bBtn.hidden = !st.simulationOn;
      if (pBtn) pBtn.hidden = !st.simulationOn;
      var modeBadge = rootEl.querySelector("[data-tm-mode-badge]");
      if (modeBadge) {
        modeBadge.className = "cs-badge " + (st.simulationOn ? "tone-human" : "tone-live");
        modeBadge.innerHTML = '<span class="cs-dot"></span>' + escHtml(st.simulationOn ? tUi("시뮬레이션 예시 (RFC 5737)", "Simulation Example (RFC 5737)") : tUi("실측 보안 탐지 (Live)", "Live Security Detections"));
      }
      var mapBadge = rootEl.querySelector("[data-tm-map-badge]");
      if (mapBadge) {
        mapBadge.className = "cs-badge " + (st.simulationOn ? "tone-human" : "tone-live");
        mapBadge.innerHTML = '<span class="cs-dot"></span>' + escHtml(st.simulationOn ? tUi("SIMULATION 예시", "SIMULATION") : tUi("LIVE 실측", "LIVE"));
      }
      setText("[data-tm-map-desc]", st.simulationOn
        ? tUi("시뮬레이션 예시(RFC 5737): 글로벌 공격원으로부터 Azure 리전으로 유입되는 궤적과 자동 차단을 체험 중입니다.", "Simulation example (RFC 5737): interactive global attack trajectory preview.")
        : tUi("실제 관측된 Azure 리전 보안 노출과 침투 탐지를 WebGL2 지도로 추적합니다.", "Tracks real observed Azure region security exposures and intrusion detections on a WebGL2 map."));
      setText("[data-tm-mode-hint]", st.simulationOn
        ? tUi("시뮬레이션 예시 재생 중입니다. 실제 리소스·데이터를 변경하지 않습니다.", "Playing simulation example. No real resources or records are modified.")
        : tUi("실제 탐지된 보안 위협·노출만 표시합니다. 시뮬레이션 예시로 공격 궤적을 체험할 수 있습니다.", "Shows real security detections only. Use Simulation Example to preview attack arcs."));
      resetCounters();
      if (st.simulationOn) {
        var now = performance.now();
        for (var i = 0; i < 12; i++) spawnSyntheticAttack(now - i * 160);
        syncFullUi();
      } else {
        hydrateLiveData();
        syncFullUi();
      }
    }

    rootEl.querySelectorAll("[data-tm-kpi-btn]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        openKpiSidebar(btn.getAttribute("data-tm-kpi-btn"));
      });
    });

    var simBtn = rootEl.querySelector("[data-tm-sim-toggle]");
    if (simBtn) simBtn.addEventListener("click", function () { setSimulationMode(!st.simulationOn); });
    var overlaySimBtn = rootEl.querySelector("[data-tm-overlay-sim]");
    if (overlaySimBtn) overlaySimBtn.addEventListener("click", function () { setSimulationMode(true); });

    var subSel = document.getElementById("opsGlobalSubFilter");
    if (subSel && !st.specimen) {
      subSel.addEventListener("change", function () {
        st.subFilter = subSel.value || "all";
        if (!st.simulationOn) hydrateLiveData();
        else syncFullUi();
      });
    }

    var rulesBtn = rootEl.querySelector("[data-tm-rules-btn]");
    if (rulesBtn) {
      rulesBtn.addEventListener("click", function () {
        fetch("/api/v1/operations/threat-map/rules", { headers: { Accept: "application/json" } })
          .then(function (r) { return r.ok ? r.json() : null; })
          .catch(function () { return null; })
          .then(function (resp) {
            var sum = (resp && resp.summary) || st.ruleCatalogSummary || {};
            var rules = (resp && Array.isArray(resp.rules)) ? resp.rules : [];
            var fwObj = sum.by_framework || {};
            var fwRows = Object.keys(fwObj).map(function (k) { return [k, String(fwObj[k]) + tUi("개 규칙", " rules")]; });
            openDetailInspector(
              tUi("권위 있는 위협 탐지 규칙 카탈로그 (" + (sum.total_rules || rules.length) + "종)", "Authoritative Threat Signature Catalog (" + (sum.total_rules || rules.length) + " Rules)"),
              tUi("외부 의존성 0 · 100% Pure-Rust 폐쇄망 내장 엔진", "Zero external deps · 100% Pure-Rust Air-Gapped Engine"),
              [
                [tUi("전체 권위 규칙 수", "Total rules"), String(sum.total_rules || rules.length) + tUi("종", "")],
                [tUi("커버리지 표면", "Covered surfaces"), "8 (" + tUi("WAF/KEV · IAM · K8s · EDR · DDoS · AI/MCP · 온톨로지 · 코드보안", "WAF/KEV · IAM · K8s · EDR · DDoS · AI/MCP · Posture · CodeSec") + ")"],
                [tUi("오탐 교정", "FP calibration"), tUi("양성 100% 발화 + 정상 트래픽 오탐 0% 검증", "100% positive trigger + 0% FP benign verified")],
                [tUi("실행 에이전트", "Accountable agents"), "Heimdall (T0) · Vidar (T1) · Forseti (T2)"]
              ],
              tUi("MITRE ATT&CK v18 Cloud/Enterprise, OWASP Top 10 (2025) & CRS 4.x, OWASP API Top 10, CISA KEV, Microsoft K8s Threat Matrix, Sigma EDR, OWASP LLM Top 10 (2025) 및 MITRE ATLAS 표준 패턴을 단일 Pure-Rust 엔진으로 통합해 Core Control Plane과 Console 전체에서 동일하게 실행합니다.", "Unifies MITRE ATT&CK v18, OWASP Top 10/CRS/API/LLM 2025, CISA KEV, Microsoft K8s Threat Matrix, Sigma EDR, and MITRE ATLAS in one Pure-Rust engine shared across Core Control Plane and Console."),
              null,
              {
                badges: [
                  { tone: "live", label: tUi("폐쇄망 내장 " + (sum.total_rules || rules.length) + "종", (sum.total_rules || rules.length) + " Air-Gapped Rules") },
                  { tone: "sec", label: "MITRE · OWASP · CISA KEV · ATLAS" }
                ],
                itemsTitle: tUi("대표 권위 탐지 규칙 샘플 (상위 8종 · 전체 /api/v1/operations/threat-map/rules)", "Representative Rules (Top 8 · Full API available)"),
                items: rules.slice(0, 8).map(function (r) {
                  return {
                    title: r.rule_id + " · " + r.title,
                    tone: r.severity === "critical" ? "sec" : (r.severity === "high" ? "sre" : "neutral"),
                    badge: r.tier + " · " + String(r.severity || "high").toUpperCase(),
                    sub: r.framework + " (" + r.standard_ref + ")",
                    meta: r.owner_agent || "Heimdall"
                  };
                }),
                techRows: fwRows
              }
            );
          });
      });
    }

    var refreshBtn = rootEl.querySelector("[data-tm-refresh]");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", function () {
        if (!st.simulationOn) hydrateLiveData();
        else syncFullUi();
      });
    }

    var exportBtn = rootEl.querySelector("[data-tm-export]");
    if (exportBtn) {
      exportBtn.addEventListener("click", function () {
        var payload = {
          generated_at_utc: new Date().toISOString(),
          mode: st.simulationOn ? "simulation_preview" : "live_measured",
          execution_authority: false,
          engine: st.engine,
          projection: st.projMode,
          subscription_scope: st.subFilter,
          total_detections: st.totalAttacks,
          tier_counts: st.tierCounts,
          observed_hubs: getDisplayHubs(),
          recent_events: st.recentFeed.slice(0, 18)
        };
        var blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
        var url = URL.createObjectURL(blob);
        var a = document.createElement("a");
        a.href = url;
        a.download = "fdai-threat-map-snapshot.json";
        a.click();
        URL.revokeObjectURL(url);
      });
    }

    window.addEventListener("fdai:live-pulse", function () {
      if (st.specimen || st.simulationOn || st.paused) return;
      var nowMs = Date.now();
      if (nowMs - st.lastPulseRefreshMs < 5000) return;
      st.lastPulseRefreshMs = nowMs;
      hydrateLiveData();
    });

    var feedWrapEl = rootEl.querySelector(".tm-feed-wrap");
    if (feedWrapEl) {
      feedWrapEl.addEventListener("mouseenter", function () { st.feedHovering = true; });
      feedWrapEl.addEventListener("mouseleave", function () { st.feedHovering = false; syncFullUi(); });
      feedWrapEl.addEventListener("pointerdown", function () { st.feedHovering = true; });
    }

    function selectRowEvent(tr) {
      if (!tr) return;
      var id = tr.getAttribute("data-tm-ev-id");
      if (!id) return;
      var ev = st.eventCache.get(id)
        || st.recentFeed.find(function (x) { return x.id === id; })
        || st.liveEvents.find(function (x) { return x.id === id; })
        || st.auditHistory.find(function (x) { return x.id === id; });
      if (!ev) return;
      rootEl.querySelectorAll("tr[data-tm-ev-id].is-selected").forEach(function (r) { r.classList.remove("is-selected"); });
      tr.classList.add("is-selected");
      openEventDetail(ev);
    }

    rootEl.addEventListener("pointerdown", function (e) {
      if (!e.target.closest("[data-tm-stage]")) st.pointerDownInText = true;
    });
    window.addEventListener("pointerup", function () {
      if (st.pointerDownInText) st.pointerDownInText = false;
    });

    rootEl.addEventListener("click", function (e) {
      var selTxt = window.getSelection ? String(window.getSelection()).trim() : "";
      if (selTxt.length > 0) return;
      var hubChip = e.target.closest("[data-tm-hub-code]");
      if (hubChip) {
        e.stopPropagation();
        var hc = hubChip.getAttribute("data-tm-hub-code");
        var hubObj = getDisplayHubs().find(function (x) { return x.code === hc; });
        if (hubObj) openHubInspector(hubObj);
        return;
      }
      var covBtn = e.target.closest("button[data-tm-cov-id]");
      if (covBtn) {
        e.stopPropagation();
        var cid = covBtn.getAttribute("data-tm-cov-id");
        var cov = (st.surfaceCoverage || []).find(function (c) { return c.id === cid; });
        if (cov) {
          var obs = cov.status === "observed";
          openDetailInspector(
            tUi(cov.label_ko || cov.id, cov.label_en || cov.id),
            obs ? tUi("폐쇄망 실시간 관측 활성", "Air-gapped live observation active") : tUi("아직 수집되지 않은 항목", "Telemetry channel not yet linked"),
            [
              [tUi("관측 상태", "Status"), obs ? tUi("관측 중 (Observed)", "Observed") : tUi("아직 수집되지 않은 항목 (미수집)", "Not yet collected")],
              [tUi("수집 신호 수", "Signals"), String(cov.signal_count || 0) + tUi("건", "")],
              [tUi("외부 의존성", "External deps"), tUi("0개 (100% Pure-Rust 폐쇄망 동작)", "0 (100% Pure-Rust Air-Gapped)")],
              [tUi("로컬 Ingest API", "Local Ingest API"), "POST " + (cov.ingest_endpoint || "/api/v1/operations/threat-map/ingest")]
            ],
            tUi(cov.detail_ko || "", cov.detail_en || "") + "\n\n" + tUi("폐쇄망 환경에서는 사내 방화벽·WAF·NetFlow·SIEM·EDR 로그를 로컬 Ingest API로 전송하면 외부 인터넷이나 상용 GeoIP DB 없이 즉시 탐지 및 WebGL 궤적 시각화가 동작합니다. 사내 정밀 IP 대역은 FDAI_OFFLINE_GEOIP_PATH CSV 파일로 확장할 수 있습니다.", "In air-gapped environments, forward local firewall/WAF/NetFlow/SIEM/EDR logs to the local Ingest API for instant zero-dependency detection and WebGL trajectory rendering. Extend internal CIDR mappings via FDAI_OFFLINE_GEOIP_PATH CSV."),
            null,
            {
              badges: [
                { tone: obs ? "live" : "neutral", label: obs ? tUi("관측 중", "Observed") : tUi("아직 수집되지 않은 항목", "Unlinked") },
                { tone: "sec", label: tUi("폐쇄망 Pure-Rust", "Air-Gapped Rust") }
              ],
              techRows: [
                ["Surface ID", cov.id],
                ["Ingest Endpoint", "POST /api/v1/operations/threat-map/ingest"],
                ["Offline GeoIP Env", "FDAI_OFFLINE_GEOIP_PATH (CIDR,CC,Name,RIR,Lon,Lat)"]
              ]
            }
          );
        }
        return;
      }
      var tr = e.target.closest("tr[data-tm-ev-id]");
      if (!tr) return;
      e.stopPropagation();
      selectRowEvent(tr);
    });

    rootEl.addEventListener("keydown", function (e) {
      if (e.key !== "Enter" && e.key !== " ") return;
      var hubChip = e.target.closest && e.target.closest("[data-tm-hub-code]");
      if (hubChip) {
        e.preventDefault();
        e.stopPropagation();
        var hubObj = getDisplayHubs().find(function (x) { return x.code === hubChip.getAttribute("data-tm-hub-code"); });
        if (hubObj) openHubInspector(hubObj);
        return;
      }
      var tr = e.target.closest && e.target.closest("tr[data-tm-ev-id]");
      if (!tr) return;
      e.preventDefault();
      e.stopPropagation();
      selectRowEvent(tr);
    });

    /* Visibility & Resize Observers */
    if (typeof ResizeObserver !== "undefined") {
      new ResizeObserver(resizeCanvases).observe(stageEl);
    }
    window.addEventListener("resize", resizeCanvases);
    window.addEventListener("fdai:panel-change", function (ev) {
      if (!st.specimen && ev && ev.detail && ev.detail.panelId === "threat-map") {
        setTimeout(function () {
          resizeCanvases();
          if (!st.simulationOn) hydrateLiveData();
          syncFullUi();
        }, 40);
      }
    });
    window.addEventListener("fdai:data-mode-change", function () {
      if (st.specimen) return;
      setSimulationMode(!isConsoleLiveMode());
    });

    /* Animation Loop (Auto-pauses when hidden or panel inactive) */
    var lastFrame = performance.now();
    var lastSpawn = 0;
    var lastUiTick = 0;
    var framesInSec = 0;
    var fpsStamp = performance.now();

    function isVisibleOnScreen() {
      if (document.hidden) return false;
      var panel = rootEl.closest(".panel-view");
      if (panel && panel.hidden) return false;
      var rect = stageEl.getBoundingClientRect();
      return rect.width > 10 && rect.height > 10;
    }

    function tick(now) {
      requestAnimationFrame(tick);
      if (!isVisibleOnScreen()) {
        lastFrame = now;
        return;
      }
      var dt = Math.min(0.05, (now - lastFrame) / 1000);
      lastFrame = now;

      st.morph += (st.targetMorph - st.morph) * Math.min(1, dt * 7.5);
      if (Math.abs(st.targetMorph - st.morph) < 0.002) st.morph = st.targetMorph;

      if (st.projMode === "globe" && st.autoRotate && !st.paused && !st.isDragging && !prefersReducedMotion) {
        st.rotLon = (st.rotLon + dt * 9.5) % 360;
      }

      var spawnMs = st.burstMode ? 120 : (prefersReducedMotion ? 900 : 360);
      if (!st.paused && now - lastSpawn >= spawnMs) {
        lastSpawn = now;
        if (st.simulationOn) {
          spawnSyntheticAttack(now);
          if (st.burstMode) spawnSyntheticAttack(now);
        } else if (st.liveEvents.length > 0) {
          var liveTrajs = st.liveEvents.filter(function (e) { return e.telemetryKind === "live_trajectory"; });
          if (liveTrajs.length > 0) {
            var liveEv = liveTrajs[Math.floor(Math.random() * liveTrajs.length)];
            st.activeArcs.push(Object.assign({}, liveEv, { createdAt: now, impacted: false }));
            if (st.activeArcs.length > 32) st.activeArcs.shift();
          }
        }
      }

      st.activeArcs = st.activeArcs.filter(function (ev) { return (now - ev.createdAt) / ev.duration <= 1.38; });
      renderFrame(now, readThemePalette());

      framesInSec += 1;
      if (now - fpsStamp >= 1000) {
        st.fps = Math.min(60, Math.round((framesInSec * 1000) / (now - fpsStamp)));
        st.evPerSec = st.paused ? 0 : (st.simulationOn ? (st.burstMode ? 14.4 : 3.1) : (st.liveEvents.length ? 0.8 : 0));
        framesInSec = 0;
        fpsStamp = now;
      }
      if (now - lastUiTick >= 700) {
        lastUiTick = now;
        if (st.simulationOn) {
          st.sparkTotal.shift();
          st.sparkTotal.push(Math.max(4, Math.round(st.evPerSec * 12 + (Math.random() * 6 - 3))));
        }
        if (!isUserSelectingText()) syncFullUi();
      }
    }

    resizeCanvases();
    if (st.simulationOn) {
      var bootNow = performance.now();
      for (var bi = 0; bi < (st.specimen ? 10 : 12); bi++) spawnSyntheticAttack(bootNow - bi * 170);
    } else {
      hydrateLiveData();
    }
    syncFullUi();
    requestAnimationFrame(tick);

    return {
      refresh: function () { resizeCanvases(); if (!st.simulationOn) hydrateLiveData(); syncFullUi(); },
      setSimulationMode: setSimulationMode
    };
  }

  var mountedInstances = [];

  function autoMountAll() {
    var catRoot = document.getElementById("catThreatMapCard");
    if (catRoot) {
      var inst1 = mountThreatMap(catRoot, { specimen: true });
      if (inst1) mountedInstances.push(inst1);
    }
    var opsRoot = document.getElementById("opsThreatMapRoot");
    if (opsRoot) {
      var inst2 = mountThreatMap(opsRoot, { specimen: false });
      if (inst2) mountedInstances.push(inst2);
    }
  }

  function refreshAll() {
    mountedInstances.forEach(function (inst) {
      if (inst && typeof inst.refresh === "function") inst.refresh();
    });
  }

  window.fdaiThreatMapEngine = { mount: mountThreatMap, autoMountAll: autoMountAll, refreshAll: refreshAll };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", autoMountAll);
  } else {
    autoMountAll();
  }
})();
