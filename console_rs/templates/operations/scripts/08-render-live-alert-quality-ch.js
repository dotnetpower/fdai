    function renderLiveAlertQualityChart(reports, analyzerFindings) {
      const titleEl = document.getElementById("aqChartTitle");
      const descEl = document.getElementById("aqChartDesc");
      const hostEl = document.getElementById("aqChartHost");
      if (!hostEl) return;
      if (titleEl) titleEl.textContent = "규칙별 알림 전달 · 발생 현황";
      if (descEl) descEl.textContent = "실제 알림 품질 평가 리포트의 전달 건수·발생 건수 기준입니다. 미수집 시계열 구간은 임의 생성하지 않습니다.";

      const bars = [];
      (reports || []).slice(0, 3).forEach((rep) => {
        const findings = rep?.payload?.assessment?.findings;
        if (Array.isArray(findings)) {
          findings.forEach((f) => {
            const deliv = Number(f.observed_deliveries);
            const eps = Number(f.source_episodes);
            if (Number.isFinite(deliv) || Number.isFinite(eps)) {
              bars.push({
                label: String(f.rule_ref || "rule").replace(/^rule:/, ""),
                fullRule: String(f.rule_ref || "rule"),
                deliveries: Number.isFinite(deliv) ? deliv : 0,
                episodes: Number.isFinite(eps) ? eps : 0,
                reason: f.reason || "measured",
                protected: Boolean(f.protected),
              });
            }
          });
        }
      });

      const nextAqSig = JSON.stringify({
        bars: bars.map((b) => [b.fullRule, b.deliveries, b.episodes, b.protected]),
        af: (analyzerFindings || []).length,
      });
      if (nextAqSig === lastAqChartSig && hostEl.childElementCount > 0) return;
      lastAqChartSig = nextAqSig;

      if (!bars.length) {
        const msg = (analyzerFindings || []).length
          ? `평가 리포트 시계열은 미수집 상태입니다 (활성 분석기 신호 ${analyzerFindings.length}건은 하단 표 참조).`
          : "수집된 알림 품질 평가 리포트가 없습니다 (미측정).";
        hostEl.replaceChildren(mkEmptyBox("실측 알림 품질 그래프 데이터 없음", msg));
        return;
      }

      const SVG_NS = "http://www.w3.org/2000/svg";
      const svgEl = (tag, attrs = {}, text = null) => {
        const node = document.createElementNS(SVG_NS, tag);
        Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, String(v)));
        if (text != null) node.textContent = String(text);
        return node;
      };

      const maxVal = Math.max(10, ...bars.map((b) => Math.max(b.deliveries, b.episodes)));
      const yMax = Math.ceil(maxVal / 10) * 10;
      const svg = svgEl("svg", {
        class: "ops-responsive-svg",
        viewBox: "0 0 640 198",
        preserveAspectRatio: "xMidYMid meet",
        role: "img",
        "aria-label": "규칙별 알림과 원인 사건 차트",
      });
      svg.appendChild(svgEl("text", { x: 44, y: 16, fill: "var(--cs-text-soft)", "font-size": 12 }, "단위: 건 (KST 실측)"));
      svg.appendChild(svgEl("line", { x1: 44, y1: 136, x2: 620, y2: 136, stroke: "var(--cs-hairline)" }));
      svg.appendChild(svgEl("line", { x1: 44, y1: 86, x2: 620, y2: 86, stroke: "var(--cs-hairline)", "stroke-opacity": "0.55" }));
      svg.appendChild(svgEl("line", { x1: 44, y1: 36, x2: 620, y2: 36, stroke: "var(--cs-hairline)", "stroke-opacity": "0.55" }));
      svg.appendChild(svgEl("text", { x: 38, y: 140, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, "0"));
      svg.appendChild(svgEl("text", { x: 38, y: 90, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, String(Math.round(yMax / 2))));
      svg.appendChild(svgEl("text", { x: 38, y: 40, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, String(yMax)));

      const count = Math.min(bars.length, 6);
      const slotW = (620 - 56) / Math.max(1, count);
      bars.slice(0, count).forEach((b, i) => {
        const cx = 56 + slotW * i + slotW / 2;
        const barW = Math.min(40, Math.max(20, Math.floor(slotW * 0.22)));
        const hDeliv = Math.max(2, Math.round((b.deliveries / yMax) * 100));
        const hEps = Math.max(2, Math.round((b.episodes / yMax) * 100));
        const ruleLabelKo = hRule(b.fullRule);
        const reasonKo = hRes(b.reason);
        const triggerRowSync = () => {
          const rows = Array.from(document.querySelectorAll("#aqFindingsTableBody tr"));
          const hit = rows.find((tr) => tr.getAttribute("data-aq-rule") === b.fullRule || (tr.textContent || "").includes(ruleLabelKo));
          if (hit) {
            highlightItemEl(hit);
            hit.click();
          } else {
            openAlertRuleDetail({ rule: b.fullRule, deliveries: b.deliveries, episodes: b.episodes, reasonCode: b.reason, isProtected: b.protected });
          }
        };
        const r1 = svgEl("rect", {
          class: "ops-aq-bar",
          tabindex: 0,
          role: "button",
          "aria-label": `${ruleLabelKo} 관측 전달 ${b.deliveries}건`,
          x: Math.round(cx - barW - 3),
          y: 136 - hDeliv,
          width: barW,
          height: hDeliv,
          rx: 4,
          fill: "var(--sig-auto)",
          "fill-opacity": "0.68",
          "data-aq-bar-rule": b.fullRule,
          "data-ut-title": `${ruleLabelKo} · ■ 알림 전달`,
          "data-ut-val": `${b.deliveries}건`,
          "data-ut-meta": `원인 사건 ${b.episodes}건 · ${reasonKo}`,
          "data-ut-tone": "auto",
        });
        const r2 = svgEl("rect", {
          class: "ops-aq-bar",
          tabindex: 0,
          role: "button",
          "aria-label": `${ruleLabelKo} 원인 사건 ${b.episodes}건`,
          x: Math.round(cx + 3),
          y: 136 - hEps,
          width: barW,
          height: hEps,
          rx: 4,
          fill: b.protected ? "var(--sig-live)" : "var(--sig-human)",
          "data-aq-bar-rule": b.fullRule,
          "data-ut-title": `${ruleLabelKo} · ◆ 원인 사건`,
          "data-ut-val": `${b.episodes}건`,
          "data-ut-meta": `보낸 알림 ${b.deliveries}건 · ${b.protected ? "보호 대상 규칙" : reasonKo}`,
          "data-ut-tone": b.protected ? "live" : "human",
        });
        [r1, r2].forEach((rect) => {
          rect.addEventListener("click", (e) => {
            // The shared chart click would replace the rule details with a generic chart drawer.
            e.stopPropagation();
            triggerRowSync();
          });
          rect.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              triggerRowSync();
            }
          });
          rect.addEventListener("focus", () => {
            if (!window.fdaiTip) return;
            const box = rect.getBoundingClientRect();
            window.fdaiTip.show({
              title: rect.getAttribute("data-ut-title") || "",
              val: rect.getAttribute("data-ut-val") || "",
              meta: rect.getAttribute("data-ut-meta") || "",
              tone: rect.getAttribute("data-ut-tone") || "auto",
              x: box.left + box.width / 2,
              y: box.top,
            });
          });
          rect.addEventListener("blur", () => window.fdaiTip?.hide?.());
          svg.appendChild(rect);
        });
        const splitSvgLines = (txt, maxLine) => {
          const s = String(txt || "").trim();
          if (s.length <= maxLine) return [s];
          const words = s.split(/\s+/);
          const lines = [];
          let cur = "";
          words.forEach((w) => {
            if (!cur) {
              cur = w;
            } else if ((cur + " " + w).length <= maxLine) {
              cur += " " + w;
            } else {
              lines.push(cur);
              cur = w;
            }
          });
          if (cur) lines.push(cur);
          if (lines.length <= 2) return lines;
          return [lines[0], lines.slice(1).join(" ").slice(0, maxLine - 1) + "…"];
        };
        const lblLines = splitSvgLines(ruleLabelKo, count <= 3 ? 16 : 12);
        const lblNode = svgEl("text", { x: Math.round(cx), y: lblLines.length > 1 ? 154 : 162, "text-anchor": "middle", fill: "var(--cs-text-soft)", "font-size": 12 });
        lblLines.forEach((lineTxt, li) => {
          lblNode.appendChild(svgEl("tspan", { x: Math.round(cx), dy: li === 0 ? 0 : 15 }, lineTxt));
        });
        lblNode.appendChild(svgEl("title", {}, ruleLabelKo));
        svg.appendChild(lblNode);
      });
      /* Clean 2-series legend (>= 12px, colorblind-safe symbols, zero overlap) */
      svg.appendChild(svgEl("rect", { x: 374, y: 7, width: 10, height: 10, rx: 2, fill: "var(--sig-auto)", "fill-opacity": "0.68" }));
      svg.appendChild(svgEl("text", { x: 389, y: 16, fill: "var(--cs-text-soft)", "font-size": 12 }, "■ 알림 전달 건수"));
      svg.appendChild(svgEl("rect", { x: 500, y: 7, width: 10, height: 10, rx: 2, fill: "var(--sig-human)" }));
      svg.appendChild(svgEl("text", { x: 515, y: 16, fill: "var(--cs-text-soft)", "font-size": 12 }, "◆ 원인 사건 수"));
      if (bars.length > 6) {
        svg.appendChild(svgEl("text", { x: 620, y: 176, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, `+${bars.length - 6}개 규칙은 하단 표 참조`));
      }
      hostEl.replaceChildren(svg);
      if (typeof window.fdaiReflowChartSvg === "function") window.fdaiReflowChartSvg(svg);
    }

    // <fdai-op-alert-order>
    // Every alert stays listed; work that still needs a person comes first, then by severity.
    function orderOperationalAlerts(alerts) {
      const stateRank = { open: 0, acknowledged: 1, resolved: 2 };
      const sevRank = { critical: 0, high: 1, medium: 2, low: 3 };
      const rank = (map, v, fallback) => map[String(v || fallback).toLowerCase()] ?? 9;
      return (alerts || []).map((al, i) => ({ al, i })).sort((a, b) =>
        rank(stateRank, a.al.state, "open") - rank(stateRank, b.al.state, "open")
        || rank(sevRank, a.al.severity, "high") - rank(sevRank, b.al.severity, "high")
        || a.i - b.i
      ).map((x) => x.al);
    }
    // </fdai-op-alert-order>
    /** Buttons of an open alert: a person says that it is an incident, or that the work was planned. */
    function mountAlertDecision(alertId, title) {
      const host = document.getElementById("fdaiFloatDrawerBody");
      if (!host) return;
      const reason = domEl("textarea", {
        className: "cs-input",
        style: "width:100%;min-height:64px",
        attrs: { maxlength: "500", "aria-label": opsTx("판단한 이유", "Reason"), placeholder: opsTx("판단한 이유를 5자 이상 적어 주세요.", "Give the reason in at least 5 characters.") },
      });
      // Fits both decisions, so a person only has to click. The decision itself is stored next to it.
      reason.value = opsTx("알림 내용을 확인하고 판단했습니다.", "I checked this alert and decided.");
      const decide = async (button, decision, impact) => {
        const why = reason.value.trim();
        if (why.length < 5) {
          showToast(opsTx("판단한 이유를 5자 이상 적어 주세요.", "Give the reason in at least 5 characters."));
          reason.focus();
          return;
        }
        if (!await confirmOpsAction({ button, target: title, impact, reason: why, snapshot: () => reason.value, liveOnly: true })) return;
        button.disabled = true;
        let body = {};
        try {
          const resp = await fetch("/api/v1/operations/alerts/decision", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ alert_id: alertId, decision, reason: why }),
          });
          body = await resp.json().catch(() => ({}));
        } catch (_err) {
          body = { error: "network" };
        }
        if (body.recorded !== true) {
          button.disabled = false;
          showToast(body.error === "db_writes_disabled"
            ? opsTx("이 콘솔은 읽기 전용이라 기록하지 못했습니다. 관리자에게 쓰기 설정을 요청하세요.", "Not recorded, because this Console is read-only. Ask an administrator to allow writes.")
            : opsTx(`기록하지 못했습니다: ${body.error || body.reason || "unknown"}`, `Not recorded: ${body.error || body.reason || "unknown"}`));
          return;
        }
        showToast(decision === "promote"
          ? opsTx("인시던트로 승격했습니다. 몇 분 안에 인시던트 목록에 나타납니다.", "Promoted to an incident. It appears in the incident list within a few minutes.")
          : opsTx("정상 작업으로 기록했습니다.", "Recorded as planned work."));
        window.fdaiCloseFloatingDrawer?.();
        opsPanelFetchedAt.delete("incidents");
        probeActivePanelApi("alert-quality", { force: true });
      };
      const action = (decision, ko, en, impact, accent) => domEl("button", {
        type: "button",
        className: `cs-btn cs-btn-sm${accent ? " cs-btn-accent" : ""}`,
        text: opsTx(ko, en),
        attrs: { "data-alert-decision": decision },
        on: { click: (ev) => decide(ev.currentTarget, decision, impact) },
      });
      const promote = action("promote", "인시던트로 승격", "Promote to incident",
        opsTx("이 알림으로 인시던트를 등록합니다. 클라우드 리소스는 바꾸지 않습니다.", "Opens an incident from this alert. No cloud resource changes."), true);
      const expected = action("expected", "정상 작업으로 확인", "Mark as planned work",
        opsTx("이 알림을 정상 작업으로 기록하고 닫힌 목록으로 옮깁니다. 같은 일이 다시 생기면 새로 알립니다.", "Records this alert as planned work. The same event raises a new alert."), false);
      host.appendChild(domEl("section", { className: "ops-alert-decision", attrs: { "data-alert-decision-box": alertId } },
        domEl("h4", { className: "drawer-block-title", text: opsTx("판단하기", "Decide") }),
        domEl("p", { className: "ops-muted", text: opsTx("이유는 그대로 두거나 고쳐 쓸 수 있습니다.", "Keep the reason as it is, or change it.") }),
        reason,
        domEl("div", { className: "toolbar-inline", style: "margin-top:8px" }, promote, expected)));
    }

    function hydrateAlertQualityPanel(d) {
      opsAlertQualityData = d;
      syncLiveScopeSelects(d?.effective_scope);
      const tbody = document.getElementById("aqFindingsTableBody");
      const reports = Array.isArray(d?.reports) ? d.reports : [];
      const plans = Array.isArray(d?.plans) ? d.plans : [];
      const analyzerFindings = Array.isArray(d?.analyzer_findings) ? d.analyzer_findings : [];
      const firstPlan = plans[0]?.payload?.plan;
      const planEval = firstPlan?.treatment?.evaluation;
      const planThreshold = planEval && planEval.threshold != null ? String(planEval.threshold) : "";
      const planAxis = firstPlan?.treatment?.kind || "evaluation";

      const scopeSet = new Set();
      reports.forEach((r) => {
        const sr = r?.payload?.assessment?.scope_ref;
        if (sr) scopeSet.add(String(sr));
      });
      plans.forEach((p) => {
        const sr = p?.payload?.plan?.scope_ref;
        if (sr) scopeSet.add(String(sr));
      });
      const monEntries = d?.effective_scope?.monitoring?.entries;
      if (Array.isArray(monEntries)) {
        monEntries.forEach((e) => {
          const addr = e.subscription || e.address;
          if (addr) scopeSet.add(`scope:${addr}`);
        });
      }
      const aqScopeSel = document.getElementById("aqScopeSelect");
      if (aqScopeSel) {
        const formatAqScope = (sc) => {
          const clean = String(sc || "").replace(/^scope:/i, "");
          if (clean.toLowerCase() === "azure-monitor-default") return "Azure Monitor 기본 범위 (실측)";
          return `연결 ${hSub(clean)} (실측)`;
        };
        setSelectOptions(
          aqScopeSel,
          Array.from(scopeSet).map((sc) => ({ value: sc, label: formatAqScope(sc) })),
          "등록된 평가 범위 없음 (미측정)"
        );
      }

      const aqSupBadge = document.getElementById("aqSuppressionBadge");
      if (aqSupBadge) {
        const rev = d?.latest_index?.payload?.revision;
        const revStr = rev != null ? `리비전 #${rev} · ` : "";
        const hasAny = reports.length > 0 || plans.length > 0 || analyzerFindings.length > 0;
        aqSupBadge.className = `cs-badge tone-${hasAny ? "live" : "neutral"}`;
        aqSupBadge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(hasAny
            ? `${revStr}평가 리포트 ${reports.length}건 · 개선안 ${plans.length}건 · 분석기 신호 ${analyzerFindings.length}건`
            : "알림 품질 평가 데이터 미측정")
        );
      }

      const aqAckBadge = document.getElementById("aqAckBadge");
      const opAlerts = Array.isArray(d?.operational_alerts) ? d.operational_alerts : [];
      const ackSummary = d?.ack_summary && typeof d.ack_summary === "object" ? d.ack_summary : null;
      let ackSummaryTxt = "확인 응답률 미측정";
      if (aqAckBadge) {
        const assess = reports[0]?.payload?.assessment;
        const ack = assess && typeof assess.acknowledgements === "number" ? assess.acknowledgements : null;
        const conf = assess && typeof assess.confirmed_deliveries === "number" ? assess.confirmed_deliveries : null;
        if (ack !== null && conf !== null && conf > 0) {
          const pct = ((ack / conf) * 100).toFixed(1);
          ackSummaryTxt = `현재 확인 응답률 ${pct}%`;
          aqAckBadge.className = `cs-badge tone-${Number(pct) >= 50 ? "live" : "sre"}`;
          aqAckBadge.replaceChildren(
            domEl("span", { className: "cs-dot" }),
            document.createTextNode(`확인 응답률 ${pct}% (${ack} / ${conf}건 · 실측)`)
          );
        } else if (ackSummary && Number(ackSummary.total) > 0) {
          const handled = Number(ackSummary.handled || 0);
          const total = Number(ackSummary.total || 0);
          const pct = ((handled / total) * 100).toFixed(1);
          ackSummaryTxt = `운영 알림 확인·해결률 ${pct}% (${handled}/${total}건)`;
          aqAckBadge.className = `cs-badge tone-${Number(pct) >= 50 ? "live" : "sre"}`;
          aqAckBadge.replaceChildren(
            domEl("span", { className: "cs-dot" }),
            document.createTextNode(`확인·해결률 ${pct}% (확인 ${ackSummary.acknowledged || 0} · 해결 ${ackSummary.resolved || 0} / ${total}건)`)
          );
        } else {
          aqAckBadge.className = "cs-badge tone-neutral";
          aqAckBadge.replaceChildren(
            domEl("span", { className: "cs-dot" }),
            document.createTextNode("확인 응답률: 미측정")
          );
        }
      }
      const aqGuideDesc = document.getElementById("aqGuideDesc");
      if (aqGuideDesc) {
        aqGuideDesc.textContent = `${ackSummaryTxt} · 반복 소음 알림 규칙을 선택해 안전한 개선 초안을 만들 수 있습니다.`;
      }

      const liveTbody = document.getElementById("aqLiveAlertsTableBody");
      const liveBadge = document.getElementById("aqLiveAlertsCountBadge");
      if (liveBadge) {
        const openCnt = ackSummary ? Number(ackSummary.open || 0) : opAlerts.filter((a) => (a.state || "open") === "open").length;
        const ackCnt = ackSummary ? Number(ackSummary.acknowledged || 0) : opAlerts.filter((a) => a.state === "acknowledged").length;
        liveBadge.className = `cs-badge tone-${openCnt > 0 ? "sre" : "live"}`;
        liveBadge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(`열림 ${openCnt}건 · 확인 ${ackCnt}건 (총 ${opAlerts.length}건)`)
        );
      }
      if (liveTbody) {
        if (!opAlerts.length) {
          liveTbody.replaceChildren(
            domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:16px;color:var(--cs-text-soft)", text: "수집된 실시간 운영 알림이 없습니다 (0건)." }))
          );
        } else {
          const lfrag = document.createDocumentFragment();
          orderOperationalAlerts(opAlerts).forEach((al) => {
            const aid = String(al.alert_id || "");
            const st = String(al.state || "open").toLowerCase();
            const sev = String(al.severity || "high").toLowerCase();
            const stTone = st === "resolved" ? "live" : st === "acknowledged" ? "neutral" : "sre";
            const stLabel = st === "resolved" ? "해결됨" : st === "acknowledged" ? "확인됨 (Ack)" : "열림";
            const sevTone = { critical: "sec", high: "sre" }[sev] || "neutral";
            const actionCell = st === "open"
              ? domEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm",
                  attrs: { "data-aq-ack-id": aid },
                  text: "확인 (Ack)",
                  on: {
                    click: async (ev) => {
                      const btn = ev.currentTarget;
                      if (!btn || btn.disabled) return;
                      btn.disabled = true;
                      btn.textContent = "처리 중...";
                      try {
                        const resp = await fetch("/api/v1/operations/observability-closed-loop/ack", {
                          method: "POST",
                          headers: { "Content-Type": "application/json", Accept: "application/json" },
                          body: JSON.stringify({ alert_id: aid }),
                        });
                        const body = await resp.json().catch(() => ({}));
                        if (resp.ok && body.acknowledged) {
                          showToast(`알림 ${aid} 확인(Ack) 완료`);
                          const refreshed = await fetch("/api/v1/operations/alert-quality", { cache: "no-store" }).then((r) => r.json()).catch(() => null);
                          if (refreshed?.data) hydrateAlertQualityPanel(refreshed.data);
                        } else {
                          btn.disabled = false;
                          btn.textContent = "확인 (Ack)";
                          showToast(`알림 확인 실패: ${body.status || resp.status}`);
                        }
                      } catch (_err) {
                        btn.disabled = false;
                        btn.textContent = "확인 (Ack)";
                        showToast("알림 확인 요청 중 네트워크 오류가 발생했습니다.");
                      }
                    },
                  },
                })
              : domEl("span", { style: "color:var(--cs-text-soft);font-size:12px", text: al.acknowledged_by ? `처리: ${al.acknowledged_by}` : stLabel });
            const humanizeAlertCategory = (rawCat) => {
              const k = String(rawCat || "").trim().toLowerCase();
              const map = {
                resource_health_unavailable: "리소스 상태 불가",
                cloud_security_posture_drift: "보안 태세 이탈",
                metric_stress_critical: "지표 임계 초과(긴급)",
                activity_threat_hit: "활동 로그 위협 탐지",
                service_health_outage: "Azure 서비스 상태 장애",
                "service health outage": "Azure 서비스 상태 장애",
                config_drift: "구성 기준선 이탈",
                availability_degraded: "가용성 저하",
                cost_anomaly: "비용 이상 급증",
                policy_noncompliant: "정책 미준수",
              };
              return map[k] || opsAlertKindKo(k) || (rawCat ? hRes(rawCat) : "-");
            };
            const srcKo = al.source ? (opsAlertSourceKo(al.source) || hRes(al.source)) : "";
            const reading = opsReadAlert(al);
            const catKo = /^fdai\.mon\./i.test(String(al.category || "")) ? "필수 관제 점검" : reading.category || humanizeAlertCategory(al.category);
            const rawAlertTitle = maskSubscriptionIds(al.title || al.observation || aid);
            const alertTitleKo = reading.title?.[0] || opsAlertTitleKo(al.title) || humanizeIncidentText(rawAlertTitle);
            const alertTitleEn = reading.title?.[1] || rawAlertTitle
              .replace(/^(?:\[shadow\]|Azure Policy NonCompliant:)\s*/i, "")
              .replace(/^Forseti T0 OPA Violation:\s*(\S+)$/i, (_, ref) => `Policy violation: ${OPS_RULE_TEXT[ref.toLowerCase()]?.[1] || ref}`);
            const [targetKo, targetEn] = reading.target || ["대상 기록 없음", "No target recorded"];
            const alertAt = al.detected_at || al.updated_at;
            const alertMeta = [
              reading.target ? `대상 ${targetKo}` : targetKo,
              alertAt ? `발생 ${formatEventClockWithDate(alertAt)}` : "발생 시각 미측정",
            ].join(" · ");
            const decided = { promoted: "인시던트로 승격함", expected_work: "정상 작업으로 확인함" }[al.disposition] || "";
            const openAlertDetail = () => {
              const pair = (value) => opsTx(value[0], value[1]);
              const ruleRef = String(al.observation || "").match(/^([a-z0-9-]+(?:\.[a-z0-9-]+)+) - \S+ \((\S+)\)$/i);
              const reason = ruleRef ? opsReasonText(ruleRef[2]) : "";
              const summary = reading.summary || [
                `${targetKo}에서 확인된 문제: ${reason || alertTitleKo}.`,
                `Problem found on ${targetEn}: ${reason || alertTitleEn}${/[.]$/.test(alertTitleEn) && !reason ? "" : "."}`,
              ];
              openDetailDrawer(
                opsTx(alertTitleKo, alertTitleEn),
                [catKo, stLabel].map((text) => opsTx(text, opsEnOf(text))).join(" · "),
                [
                  [opsTx("대상 리소스", "Target resource"), pair([targetKo, targetEn])],
                  [opsTx("발생 시각", "Detected at"), alertAt ? formatEventClockWithDate(alertAt) : opsTx("미측정", "Not measured")],
                  srcKo && srcKo !== catKo ? [opsTx("감지한 곳", "Detected by"), opsTx(srcKo, opsEnOf(srcKo))] : null,
                  ...reading.facts.map(([label, value]) => [pair(label), pair(value)]),
                  al.acknowledged_by ? [opsTx("확인한 사람", "Acknowledged by"), al.acknowledged_by] : null,
                  decided ? [opsTx("사람의 판단", "Decision"), [opsTx(decided, opsEnOf(decided)), al.disposition_reason].filter(Boolean).join(" · ")] : null,
                  st === "resolved" ? null : [opsTx("지금 할 일", "What to do now"), (ruleRef && opsFixStep(ruleRef[2])) || pair(reading.next)],
                ].filter(Boolean),
                pair(summary),
                {
                  itemId: aid,
                  badgeText: hSev(sev),
                  badgeTone: sevTone,
                  rawReason: String(al.category || ""),
                  techFacts: [
                    ["알림 ID", aid],
                    al.resource ? ["리소스 ID", maskSubscriptionIds(al.resource)] : null,
                    reading.operation ? ["작업", reading.operation] : null,
                    ["기록된 제목", rawAlertTitle],
                    al.observation && al.observation !== al.title ? ["기록된 관측 내용", maskSubscriptionIds(al.observation)] : null,
                  ].filter(Boolean),
                  footerLinks: [
                    al.incident_id ? { label: opsTx("연결된 인시던트 열기", "Open the linked incident"), href: buildPanelItemUrl("incidents", al.incident_id) } : null,
                    buildSafeAuditLink("", leafResourceName(al.resource) || targetKo),
                  ].filter(Boolean),
                }
              );
              if (st === "open" && !al.incident_is_open) mountAlertDecision(aid, opsTx(alertTitleKo, alertTitleEn));
            };
            lfrag.appendChild(
              domEl(
                "tr",
                {
                  style: "cursor:pointer",
                  attrs: { "data-alert-id": aid, tabindex: "0", "data-no-float-open": "true" },
                  on: {
                    click: (ev) => {
                      if (ev.target instanceof Element && ev.target.closest("button")) return;
                      openAlertDetail();
                    },
                    keydown: (ev) => {
                      if (ev.target !== ev.currentTarget || (ev.key !== "Enter" && ev.key !== " ")) return;
                      ev.preventDefault();
                      openAlertDetail();
                    },
                  },
                },
                domEl("td", null, domEl("span", { className: `cs-badge tone-${sevTone}` }, domEl("span", { className: "cs-dot" }), document.createTextNode(hSev(sev)))),
                domEl(
                  "td",
                  { className: "cell-strong", attrs: { title: maskSubscriptionIds(al.observation || al.title) } },
                  domEl("div", { text: alertTitleKo, attrs: { "data-i18n-ko": alertTitleKo, "data-i18n-en": alertTitleEn } }),
                  domEl("div", { className: "ops-muted", style: "font-weight:400;font-size:12px;margin-top:2px", text: alertMeta })
                ),
                domEl("td", { text: srcKo && srcKo !== catKo ? `${catKo} · ${srcKo}` : catKo, attrs: { title: `${al.category || "-"} · ${al.source || "-"}` } }),
                domEl("td", null, domEl("span", { className: `cs-badge tone-${stTone}` }, domEl("span", { className: "cs-dot" }), document.createTextNode(stLabel))),
                domEl("td", null, actionCell)
              )
            );
          });
          liveTbody.replaceChildren(lfrag);
        }
      }

      renderLiveAlertQualityChart(reports, analyzerFindings);

      if (!tbody) return;
      const TAG_LABEL_KO = {
        owner: "소유자(owner)",
        cost_center: "비용부서(cost_center)",
        "cost-center": "비용부서(cost_center)",
        env: "환경(env)",
        environment: "환경(environment)",
        service: "서비스(service)",
      };
      const humanizeAqAnalyzerObservation = (rawObs, sigKo, sevKo) => {
        const txt = String(rawObs || "").trim();
        const tagMatch = txt.match(/object-storage\.([a-z0-9_-]+)-tag\.required:\s*([^\s(]+)\s*\(missing_required_tag:([a-z0-9_-]+)\)/i);
        if (tagMatch) {
          const tagKey = tagMatch[3];
          const tagLabel = TAG_LABEL_KO[tagKey.toLowerCase()] || TAG_LABEL_KO[tagMatch[1].toLowerCase()] || `${tagKey}`;
          const targetShort = leafResourceName(tagMatch[2]);
          return `스토리지 ${tagLabel} 태그 누락 · 대상 ${targetShort} (${sevKo})`;
        }
        const missTagMatch = txt.match(/missing_required_tag:([a-z0-9_-]+)/i);
        if (missTagMatch) {
          const tagKey = missTagMatch[1];
          const tagLabel = TAG_LABEL_KO[tagKey.toLowerCase()] || tagKey;
          return `필수 태그 ${tagLabel} 누락 (${sevKo})`;
        }
        const obsKo = humanizeIncidentText(txt || `${sigKo} 임계 초과 감지`);
        return `${obsKo} (${sevKo})`;
      };
      const humanizeAqRec = (rawResRef, rawObs) => {
        const ref = String(rawResRef || "").trim();
        const obs = String(rawObs || "");
        if (/missing_required_tag/i.test(obs)) {
          return "필수 태그 정책 및 알림 주기 점검";
        }
        if (/resource-group|scope[-:\s]/i.test(ref)) {
          return "리소스 그룹 알림 평가 주기 점검";
        }
        const tgtScope = /^\/subscriptions\//i.test(ref) ? leafResourceName(ref) : hShortRes(ref.replace(/^scope-[0-9a-f]+/i, "모니터링 범위"));
        return tgtScope && !/scope[-:\s][0-9a-f]{8,}/i.test(tgtScope)
          ? `${tgtScope} 평가 창 점검`
          : "리소스 그룹 알림 평가 주기 점검";
      };

      const findMatchingPlanForRule = (ruleRef) => {
        const refLow = String(ruleRef || "").toLowerCase();
        const exact = plans.find((p) => {
          const pl = p?.payload?.plan;
          if (!pl) return false;
          const candidates = [pl.target_rule_ref, pl.rule_ref, pl.rule_id, pl.treatment?.rule_ref]
            .map((v) => String(v || "").toLowerCase())
            .filter(Boolean);
          return candidates.some((c) => c === refLow || c.replace(/^rule:/, "") === refLow.replace(/^rule:/, ""));
        });
        if (exact) return exact.payload.plan;
        // Guard against applying an unrelated rule's metric plan (e.g. container.restart onto postgres-storage)
        const metricCompat = plans.find((p) => {
          const pl = p?.payload?.plan;
          const m = String(pl?.treatment?.evaluation?.metric_ref || "").toLowerCase();
          if (!m) return false;
          if ((m.includes("container") || m.includes("restart")) && (refLow.includes("restart") || refLow.includes("container") || refLow.includes("aks"))) return true;
          if ((m.includes("storage") || m.includes("postgres") || m.includes("disk")) && (refLow.includes("storage") || refLow.includes("postgres") || refLow.includes("disk"))) return true;
          if (m.includes("cpu") && refLow.includes("cpu")) return true;
          if (m.includes("memory") && refLow.includes("memory")) return true;
          return false;
        });
        return metricCompat ? metricCompat.payload.plan : null;
      };
      const rows = [];
      reports.slice(0, 3).forEach((rep) => {
        const findings = rep?.payload?.assessment?.findings;
        if (Array.isArray(findings)) {
          findings.forEach((f) => {
            const delivTxt = typeof f.observed_deliveries === "number"
              ? `전달 ${f.observed_deliveries}건 / 에피소드 ${f.source_episodes ?? "-"}`
              : hMode(rep?.payload?.assessment?.coverage || "measured");
            const matchedPlan = findMatchingPlanForRule(f.rule_ref);
            const matchedEval = matchedPlan?.treatment?.evaluation || null;
            const matchedThreshold = matchedEval && matchedEval.threshold != null ? String(matchedEval.threshold) : "";
            const matchedAxis = matchedPlan?.treatment?.kind || "evaluation";
            const winMin = matchedEval && matchedEval.window_seconds ? `${Math.round(matchedEval.window_seconds / 60)}분 창` : "15분 창";
            const fallbackRec = /storage|postgres|disk/i.test(String(f.rule_ref || ""))
              ? "스토리지 임계치 · 평가 창 검토"
              : hRes(f.guidance || "임계치 · 평가 창 검토");
            rows.push({
              kind: "core",
              rule: f.rule_ref || "rule:unknown",
              filterFacts: { severity: f.severity, status: f.status || f.reason, scope: rep?.payload?.assessment?.scope_ref },
              reason: `${hRes(f.reason || "flapping")} · ${hRes(f.guidance || "review-evaluation")}`,
              rawObservation: "",
              rawResourceRef: rep?.payload?.assessment?.scope_ref || "",
              deliveries: Number(f.observed_deliveries ?? NaN),
              episodes: Number(f.source_episodes ?? NaN),
              reasonCode: String(f.reason || ""),
              isProtected: Boolean(f.protected),
              count: delivTxt,
              rec: matchedEval ? `${hMetric(matchedEval.metric_ref)} > ${matchedThreshold || "-"} (${winMin})` : fallbackRec,
              pick: `${f.rule_ref || "rule:unknown"}|${matchedAxis}|${matchedThreshold}`,
            });
          });
        }
      });
      analyzerFindings.forEach((f) => {
        const sigKo = hMetric(f.signal || "signal");
        const sevKo = hSev(f.severity || "high");
        rows.push({
          kind: "signal",
          rule: `analyzer:${f.signal || "signal"}`,
          filterFacts: { severity: f.severity, status: f.status || f.state, scope: f.subscription || f.scope_ref },
          resourceLeaf: leafResourceName(String(f.resource_ref || "").replace(/^resource:/i, "")),
          reason: humanizeAqAnalyzerObservation(f.observation, sigKo, sevKo),
          rawObservation: String(f.observation || ""),
          rawResourceRef: String(f.resource_ref || ""),
          severity: f.severity || "",
          updatedAt: f.updated_at || "",
          count: "분석기 세부 신호",
          rec: humanizeAqRec(f.resource_ref, f.observation),
          pick: `analyzer:${f.signal || "signal"}|evaluation|`,
        });
      });

      const seen = new Set();
      opsAlertQualityRows = rows;
      const allMatched = rows.filter((r) => {
        const k = `${r.rule}|${r.reason}|${r.rawObservation}|${r.rawResourceRef}`;
        if (seen.has(k)) return false;
        seen.add(k);
        return matchesOpsQuery("alert-quality", r);
      });
      const coreMatched = allMatched.filter((r) => r.kind === "core");
      const signalMatched = allMatched.filter((r) => r.kind === "signal");
      // Open on a view that has rows; a view the operator picked stays, even when it is empty.
      if (!aqViewChosen && aqViewMode === "core" && coreMatched.length === 0 && signalMatched.length > 0) {
        aqViewMode = "all";
      }
      syncOpsFilterControls("alert-quality");
      syncAqViewChips(coreMatched.length, signalMatched.length);
      const deduped = aqViewMode === "core"
        ? coreMatched
        : aqViewMode === "signals"
          ? signalMatched
          : allMatched;

      if (!deduped.length) {
        const emptyText = !rows.length
          ? "수집된 알림 품질 진단 항목이 없습니다 (0건)."
          : aqViewMode === "core" && signalMatched.length
            ? `핵심 알림 규칙 진단이 없습니다 (0건). 분석기 세부 신호 ${signalMatched.length}건은 '분석기 세부 신호'에서 볼 수 있습니다.`
            : aqViewMode === "signals" && coreMatched.length
              ? `분석기 세부 신호가 없습니다 (0건). 핵심 알림 규칙 ${coreMatched.length}건은 '핵심 알림 규칙만'에서 볼 수 있습니다.`
              : "현재 보기 조건에 일치하는 알림 품질 항목이 없습니다. 상단 보기 칩이나 상세 필터를 조정하세요.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: emptyText }))
        );
        const sel = document.getElementById("aqRuleSelect");
        if (sel) setSelectOptions(sel, [], "선택 가능한 규칙 없음");
        const vEl = document.getElementById("aqValueInput");
        if (vEl) vEl.value = "";
        updateAqPreview();
        return;
      }

      const frag = document.createDocumentFragment();
      deduped.forEach((r) => {
        frag.appendChild(
          domEl(
            "tr",
            {
              style: "cursor:pointer",
              attrs: { "data-aq-rule": r.rule, tabindex: "0" },
              on: {
                click: (ev) => {
                  if (ev.target instanceof Element && ev.target.closest("button")) return;
                  clearDeepLinkNotFound("alert-quality");
                  if (r.kind === "signal") openAnalyzerSignalDetail(r);
                  else openAlertRuleDetail(r);
                },
                keydown: (ev) => {
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    ev.currentTarget.click();
                  }
                },
              },
            },
            domEl(
              "td",
              { className: "cell-strong" },
              domEl("div", { text: hRule(r.rule) }),
              r.resourceLeaf ? domEl("div", { className: "ops-muted ops-mono", style: "font-weight:400;font-size:12px;margin-top:2px", text: r.resourceLeaf, attrs: { title: maskSubscriptionIds(r.rawResourceRef) } }) : null
            ),
            domEl("td", { text: r.reason }),
            domEl("td", { text: r.count }),
            domEl("td", { text: r.rec }),
            domEl("td", null, domEl("button", { type: "button", className: "cs-btn cs-btn-sm", style: "white-space:nowrap", text: "제안에 반영", attrs: { "data-aq-pick": r.pick, "data-no-float-open": "true" } }))
          )
        );
      });
      tbody.replaceChildren(frag);
      bindAqPickButtons(tbody);
      const sel = document.getElementById("aqRuleSelect");
      if (sel) {
        const uniqueRuleOpts = [];
        const seenRuleVals = new Set();
        const labelCounts = new Map();
        allMatched.forEach((r) => {
          if (seenRuleVals.has(r.rule)) return;
          seenRuleVals.add(r.rule);
          const lbl = hRule(r.rule);
          labelCounts.set(lbl, (labelCounts.get(lbl) || 0) + 1);
          uniqueRuleOpts.push({ value: r.rule, label: lbl });
        });
        const disambiguatedRuleOpts = uniqueRuleOpts.map((o) => {
          if ((labelCounts.get(o.label) || 0) <= 1) return o;
          const v = String(o.value || "");
          const kind = v.startsWith("analyzer:") ? "분석기" : (v.startsWith("rule:") ? "규칙" : v.split(":")[0] || "항목");
          return { value: o.value, label: `[${kind}] ${o.label} · ${v}` };
        });
        setSelectOptions(sel, disambiguatedRuleOpts);
        const vEl = document.getElementById("aqValueInput");
        if (vEl && !vEl.value) vEl.value = planThreshold;
        updateAqPreview();
      }
    }

    function hydrateDetectionReadinessPanel(d) {
      const groups = Array.isArray(d?.coverage_groups) ? d.coverage_groups : [];
      const sources = Array.isArray(d?.observation_sources) ? d.observation_sources : [];
      const cursors = Array.isArray(d?.kubernetes_cursors) ? d.kubernetes_cursors : [];
      if (!groups.length && !sources.length) {
        clearPanelForLive("detection-readiness", "수집된 탐지 커버리지 레코드가 없습니다 (미측정)");
        return;
      }
      const totalRecs = groups.reduce((acc, g) => acc + (Number(g.total) || 0), 0);
      const completeRecs = groups.reduce((acc, g) => acc + (Number(g.complete) || 0), 0);
      const degradedSources = sources.filter((s) => !isLiveSourceHealthy(s)).length;
      const sumEl = document.getElementById("detCoverageSummaryItems");
      if (sumEl) {
        sumEl.replaceChildren(
          mkBadge("live", `탐지 평가 ${totalRecs.toLocaleString()}건 (완료 ${completeRecs.toLocaleString()}건)`, true),
          domEl("span", { className: "ops-coverage-item" }, "쿠버네티스 수집기 ", domEl("strong", { text: `${cursors.length}개` })),
          mkBadge(degradedSources > 0 ? "sre" : "live", `점검 필요 수집기 ${degradedSources}개`, true)
        );
      }
      const nextRows = [];
      const detSrcKoMap = {
        "guest-logs": "게스트 로그",
        "guest_logs": "게스트 로그",
        "guest logs": "게스트 로그",
        "logs": "진단 로그",
        "metrics": "성능 지표 수집기",
        "activity-log": "활동 로그 수집기",
        "azure-activity-log": "Azure 활동 로그",
        "azure-resource-health": "Azure 리소스 상태",
        "resource-health": "리소스 상태 수집기",
        "service-health": "서비스 상태 수집기",
        "network-config": "네트워크 설정 수집기",
        "recovery": "복구 · 백업 수집기",
        "rules": "정책 규칙 평가",
        "cost": "비용 데이터 수집기",
        "inventory": "리소스 목록 수집기",
        "inventory-provider": "리소스 목록 수집기",
        "pg-direct-access": "운영 데이터 저장소",
        "pg_direct_access": "운영 데이터 저장소",
        "airgapped-threat-signature-engine": "오프라인 위협 시그니처 엔진",
        "azure static web app default environment": "Azure Static Web App 기본 환경",
        "azure-static-web-app-default-environment": "Azure Static Web App 기본 환경",
      };
      const detStateKo = (val) => {
        const k = String(val || "").trim().toLowerCase();
        const m = {
          ready: "정상",
          fresh: "최신",
          live: "실시간",
          stale: "지연",
          expired: "만료",
          healthy: "정상",
          complete: "완료",
          partial: "부분 관측",
          partial_session_only: "세션 부분 관측",
          degraded: "지연·성능 저하",
          unreachable: "연결 불가",
          unavailable: "미수집",
        };
        return m[k] || hMode(val || "미측정");
      };
      const detNameKo = (raw) => {
        const k = String(raw || "").trim().toLowerCase();
        if (detSrcKoMap[k]) return detSrcKoMap[k];
        return hRes(raw || "관측 원천");
      };
      groups.forEach((g) => {
        const tot = Number(g.total) || 0;
        const comp = Number(g.complete) || 0;
        const pct = tot > 0 ? Math.round((comp / tot) * 100) : null;
        const hasLim = Boolean(g.limitation);
        const srcKo = detNameKo(g.source_identity || "관측 원천");
        const stKo = hRes(g.state_type || "상태");
        const limKo = hasLim ? hRes(g.limitation) : "";
        nextRows.push({
          rawId: `${g.source_identity || "source"}:${g.state_type || "state"}`,
          kind: "group",
          raw: g,
          name: srcKo,
          stateType: g.state_type === "resource.management_event" ? opsTx("리소스 관리 작업", "Resource management operations") : opsTx(stKo, opsEnOf(stKo)),
          badgeLabel: tot === 0 ? "미측정" : (comp === tot ? "정상" : "일부 누락"),
          rawLimitation: g.limitation || "",
          type: `${srcKo} · ${stKo}`,
          icon: iconForResourceType(g.source_identity),
          pct,
          pctLabel: pct === null ? "미측정" : `${pct}%`,
          count: `완전 ${comp.toLocaleString()} / 총 ${tot.toLocaleString()}건`,
          stateTone: comp === tot && tot > 0 ? "live" : "sre",
          stateLabel: comp > 0 ? (comp === tot ? "완전" : "부분") : "미완료",
          limitationLabel: limKo,
          cells: [
            [comp > 0 ? (comp === tot ? "완전" : "부분") : "미완료", comp === tot && tot > 0 ? "live" : "sre"],
            [`${comp.toLocaleString()} / ${tot.toLocaleString()}건`, comp === tot && tot > 0 ? "live" : "sre"],
            [g.last_recorded_at ? hTime(g.last_recorded_at) : "미측정", g.last_recorded_at ? "live" : "neutral"],
            ["기록 없음", "neutral"],
            [hasLim ? limKo : "없음", hasLim ? "sre" : "live"],
          ],
          detail: `${srcKo}의 ${stKo} 실측 커버리지: 완전 ${comp.toLocaleString()} / 총 ${tot.toLocaleString()}건, 최신 기록 ${hTime(g.last_recorded_at)}${limKo ? ` · 관측 한계: ${limKo}` : ""}.`,
        });
      });
      sources.forEach((s) => {
        const stLower = String(s.status || "").toLowerCase();
        const covLower = String(s.coverage || "").toLowerCase();
        const freshState = String(s.freshness_state || s.freshness || "").toLowerCase();
        const isExpired = freshState === "expired";
        const isStale = freshState === "stale";
        const ok = isLiveSourceHealthy(s);
        const stTone = ok ? "live" : (covLower === "unreachable" || isExpired ? "sec" : "sre");
        const srcKo = detNameKo(s.source_id || s.domain);
        const stKo = isExpired ? "만료됨" : (isStale ? "지연" : detStateKo(s.status));
        const covKo = detStateKo(s.coverage);
        const freshKo = detStateKo(s.freshness_state || s.freshness);
        const reasonCodes = Array.isArray(s.reason_codes) ? s.reason_codes : [];
        const reasonsKo = reasonCodes.map((code) => opsReasonKo(code) || hRes(code)).join(", ");
        const ownerKo = s.owner_agent ? hActor(s.owner_agent) : "기록 없음";
        nextRows.push({
          rawId: s.source_id || s.domain || "",
          kind: "source",
          raw: s,
          name: srcKo,
          coverageLabel: covKo,
          badgeLabel: ok && covLower.startsWith("partial") ? "일부만 관측" : stKo,
          rawLimitation: reasonCodes.join(", "),
          limitationLabel: reasonsKo,
          stateTone: stTone,
          stateLabel: stKo,
          type: `수집 캠페인 · ${srcKo}`,
          icon: iconForResourceType(s.domain),
          pct: null,
          pctLabel: "미측정",
          pctNote: "수집기는 평가율을 보고하지 않습니다. 수집 상태와 범위로 확인하세요.",
          count: covKo,
          cells: [
            [stKo, stTone],
            [covKo, stTone],
            [freshKo, ok ? "live" : (isExpired ? "sec" : "sre")],
            [ownerKo, s.owner_agent ? "live" : "neutral"],
            [reasonsKo || "없음", reasonsKo ? "sre" : "live"],
          ],
          detail: `담당 ${ownerKo} · 상태 ${stKo} · 커버리지 ${covKo} · 신선도 ${freshKo}${typeof s.age_seconds === "number" && s.age_seconds > 0 ? ` (${Math.round(s.age_seconds / 3600)}시간 경과)` : ""} · 사유 ${reasonsKo || "없음"}.`,
        });
      });
      replaceArray(DET_ROWS, nextRows);
      detSel = { row: 0, col: DET_COLS[0] };
      renderDetectionMatrix();
    }

    function hydrateDeliveryPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const breakers = Array.isArray(d?.breakers) ? d.breakers : [];
      const mapped = items.map((it) => {
        const chRaw = String(it.channel_kind || "web");
        const ch = chRaw.charAt(0).toUpperCase() + chRaw.slice(1).toLowerCase();
        const ok = it.state === "delivered" || it.state === "sent";
        let latencyText = "미측정";
        if (typeof it.duration_ms === "number" && Number.isFinite(it.duration_ms) && it.duration_ms >= 0) {
          latencyText = `${Math.round(it.duration_ms)}ms`;
        } else if (it.created_at && it.terminal_at) {
          const cMs = Date.parse(String(it.created_at));
          const tMs = Date.parse(String(it.terminal_at));
          if (Number.isFinite(cMs) && Number.isFinite(tMs) && tMs >= cMs) {
            const diff = tMs - cMs;
            latencyText = diff < 1000 ? `${diff}ms` : `${(diff / 1000).toFixed(1)}초`;
          }
        } else if (!ok) {
          latencyText = "전송 중";
        }
        const convNum = String(it.conversation_id || "").replace(/^conv-local-/i, "#");
        return {
          id: it.delivery_id || "deliv",
          rawConversationId: it.conversation_id || "",
          rawRef: `${it.scope_ref || ""} / ${it.conversation_id || ""}`,
          ch,
          ref: `${hSub(it.scope_ref)} · 대화 ${convNum || "-"}`,
          tone: ok ? "live" : (it.last_error_code ? "sec" : "sre"),
          status: ok ? `전송 완료 (${it.attempt_count || 1}회)` : `${hMode(it.state || "pending")}${it.last_error_code ? " · " + it.last_error_code : ""}`,
          latency: latencyText,
          time: shortWhen(it.created_at),
        };
      });
      replaceArray(DELIV_ROWS, mapped);
      renderDelivery();

      const ratioEl = document.getElementById("delivRatioBars");
      if (ratioEl) {
        if (!mapped.length) {
          ratioEl.replaceChildren(mkEmptyBox("채널별 전송 비율 없음 (0건)", "수집된 아웃바운드 알림 전송 기록이 없습니다."));
        } else {
          const chGroups = new Map();
          mapped.forEach((r) => {
            const g = chGroups.get(r.ch) || { total: 0, ok: 0 };
            g.total += 1;
            if (r.tone === "live") g.ok += 1;
            chGroups.set(r.ch, g);
          });
          const frag = document.createDocumentFragment();
          Array.from(chGroups.entries()).forEach(([ch, g]) => {
            const pct = g.total > 0 ? Math.round((g.ok / g.total) * 1000) / 10 : 0;
            frag.appendChild(
              domEl(
                "div",
                { className: "ops-ratio-row" },
                domEl("strong", { text: `${ch} 채널` }),
                domEl("div", { className: "ops-meter-track" }, domEl("div", { className: `ops-meter-fill ${pct < 95 ? "is-sre" : ""}`, style: `width:${pct}%` })),
                domEl("span", { text: `${pct}% · ${g.total}건` })
              )
            );
          });
          ratioEl.replaceChildren(frag);
        }
      }

      const brkEl = document.getElementById("delivBreakersBody");
      if (brkEl) {
        const dupRisk = items.filter((i) => i.duplicate_risk).length;
        const failed = items.filter((i) => i.last_error_code).length;
        const children = [];
        if (!breakers.length) {
          children.push(mkEmptyBox("등록된 채널 브레이커 없음 (미측정)", "PostgreSQL에 기록된 서킷 브레이커 상태가 없습니다."));
        } else {
          breakers.forEach((b) => {
            const closed = String(b.mode || "").toLowerCase() === "closed";
            children.push(mkKv(`${b.channel_kind ? String(b.channel_kind).toUpperCase() : "채널"} 어댑터 (${b.adapter_id || "-"})`, mkBadge(closed ? "live" : "sre", `${hMode(b.mode || "-")} · ${hMode(b.reason || "healthy")}`, true)));
          });
        }
        children.push(
          mkKv("실측 전송 건수", `${items.length}건`, { mono: true }),
          mkKv("중복 전송 위험", `${dupRisk}건`, { mono: true }),
          mkKv("오류 기록", `${failed}건`, { mono: true })
        );
        brkEl.replaceChildren(...children);
      }
    }

    function hydrateWorkflowAppsPanel(d) {
      const wfs = Array.isArray(d?.workflows) ? d.workflows : [];
      const mapped = wfs.map((w) => {
        const lc = String(w.lifecycle || "shadow").toLowerCase();
        const isEnforce = lc === "enforce" || lc === "active" || lc === "published";
        let col = "대기 · 계획";
        if (isEnforce) col = "검증 완료";
        else if (lc.includes("approval") || lc.includes("pending") || lc.includes("review")) col = "승인 요청 대기";
        else if (lc.includes("run") || lc.includes("progress")) col = "실행 중";
        const rawSlug = w.name || w.definition_id || "자동화 워크플로";
        const humanTitle = humanizeWorkflowSlug(rawSlug);
        return {
          id: w.definition_id || rawSlug,
          rawSlug,
          lifecycle: w.lifecycle || "shadow",
          createdMs: Date.parse(w.created_at || "") || 0,
          version: w.version || "",
          runs: (Array.isArray(d?.processes) ? d.processes : []).filter((x) => x.workflow_ref === w.name),
          col,
          mode: isEnforce ? "enforce" : "shadow",
          tone: isEnforce ? "live" : "neutral",
          status: `${hCleanParens(hMode(w.lifecycle || "shadow"))} · v${w.version || "1.0.0"}`,
          title: humanTitle,
          humanTitle,
          meta: `${w.origin === "upstream" ? "기본 제공" : (w.origin || "사용자")} · ${w.visibility === "global" ? "전체 공개" : (w.visibility || "제한")}`,
          desc: `'${humanTitle}' 자동화 워크플로입니다. 등록 시각 ${hTime(w.created_at)}.`,
        };
      });
      wfPage = 1;
      wfStageFilter = "all";
      replaceArray(WF_CARDS, mapped);
      renderWfKanban();
    }

    function hydrateBlueprintsPanel(d) {
      const bps = Array.isArray(d?.blueprints) ? d.blueprints : [];
      const bpToolKo = (t) => {
        const m = {
          query_inventory: "인벤토리 조회",
          get_resource_state: "리소스 상태 조회",
          get_pod_logs: "파드 로그 조회",
          list_incidents: "장애 이력 조회",
          read_only: "조회 전용",
          "read-only": "조회 전용",
        };
        const k = String(t || "").trim().toLowerCase();
        return m[k] || hAct(t);
      };
      const mapped = bps.map((b) => {
        const stRaw = String(b.state || "draft").toLowerCase();
        const isMat = stRaw === "accepted" || stRaw === "materialized" || Boolean(b.enabled);
        const stKo = stRaw === "accepted" ? "승인 완료" : (stRaw === "materialized" ? "승격 완료" : (stRaw === "draft" ? "초안" : hMode(b.state)));
        const rawTools = Array.isArray(b.required_tools) && b.required_tools.length ? b.required_tools : ["read-only"];
        const toolsKo = rawTools.map(bpToolKo).join(", ");
        const costUsd = typeof b.estimated_cost_microusd === "number" && b.estimated_cost_microusd > 0
          ? `$${(b.estimated_cost_microusd / 1_000_000).toFixed(4)}/회`
          : "미측정 ($0 가정 안 함)";
        const schedKo = b.schedule_expression
          ? hCron(b.schedule_expression)
          : (b.schedule_class ? hMode(b.schedule_class) : "수동 요청 시");
        return {
          id: b.candidate_id || "bp",
          state: isMat ? "materialized" : "draft",
          tone: isMat ? "live" : "sre",
          stateLabel: `${stKo} · 신뢰도 ${b.confidence || "-"}`,
          title: humanizeIncidentText(b.intent || b.candidate_id || "자동화 템플릿"),
          scope: `${hSub(b.resource_scope)} · ${schedKo}`,
          iso: b.shadow_only ? "모의 실행 전용 (격리)" : "샌드박스 거버넌스 격리",
          tools: toolsKo,
          rawTools: rawTools.join(", "),
          cost: costUsd,
          mode: b.shadow_only ? "모의 실행 (Shadow)" : "승인 실행",
        };
      });
      replaceArray(BLUEPRINTS, mapped);
      const sel = document.getElementById("bpStateFilter");
      if (sel && sel.options.length >= 3) {
        const matCnt = mapped.filter((x) => x.state === "materialized").length;
        const draftCnt = mapped.filter((x) => x.state === "draft").length;
        sel.options[0].textContent = `상태: 전체 (${mapped.length})`;
        sel.options[1].textContent = `승격 완료 (${matCnt})`;
        sel.options[2].textContent = `초안 · 모의 실행 (${draftCnt})`;
      }
      renderBlueprints();
    }

    function hydrateProcessesPanel(d) {
      const procs = Array.isArray(d?.processes) ? d.processes : [];
      const events = Array.isArray(d?.process_events) ? d.process_events : [];
      const procStepKo = (s) => {
        const m = {
          design_approval: "설계 승인",
          production_gate: "운영 적용 승인",
          approval: "승인",
          investigate: "원인 조사",
          plan: "계획 수립",
          verify: "효과 검증",
          execute: "격리 실행",
        };
        const k = String(s || "").trim().toLowerCase();
        return m[k] || humanizeWorkflowSlug(s || "대기 중");
      };
      const procEventKindKo = (k) => {
        const m = {
          "step.waiting": "승인 대기",
          "step.started": "단계 시작",
          "step.completed": "단계 완료",
          "step.failed": "단계 실패",
          "process.created": "프로세스 생성",
          "process.completed": "프로세스 완료",
        };
        const low = String(k || "").trim().toLowerCase();
        return m[low] || hAct(k || "기록됨");
      };
      const nextMap = {};
      procs.forEach((p, idx) => {
        const pid = p.process_id || `proc-${idx + 1}`;
        const st = String(p.status || "running").toLowerCase();
        const isDone = st === "succeeded" || st === "completed";
        const isWait = st === "waiting";
        const tone = isDone ? "live" : (isWait ? "human" : "sre");
        const statusLabel = isDone ? "검증 완료" : (isWait ? "승인 대기" : hMode(st));
        const pev = events.filter((e) => e.process_id === pid);
        const wfKo = humanizeWorkflowSlug(p.workflow_ref || "운영 프로세스");
        const stepKo = procStepKo(p.current_step);
        const steps = [
          ["1. 생성", "완료", "live"],
          ["2. 조사", "완료", "live"],
          ["3. 계획", isDone || isWait ? "완료" : "진행 중", isDone || isWait ? "live" : "sre"],
          ["4. 게이트", isDone ? "통과" : stepKo, isDone ? "live" : "human"],
          ["5. 검증", isDone ? "검증됨" : "예정", isDone ? "live" : "neutral"],
        ];
        nextMap[pid] = {
          raw: p,
          events: [...pev]
            .sort((a, b) => String(a.recorded_at || "").localeCompare(String(b.recorded_at || "")))
            .slice(-6)
            .map((e) => ({ ...e, kindLabel: procEventKindKo(e.kind), stepLabel: e.step_id ? procStepKo(e.step_id) : "" })),
          shadow: pev.some((e) => e.payload?.resume?.mode === "shadow"),
          workflowName: wfKo,
          correlationId: p.correlation_id || "",
          title: `${wfKo} #${idx + 1}`,
          humanTitle: `${wfKo} #${idx + 1} (${statusLabel})`,
          chipLabel: `${wfKo} #${idx + 1} (${statusLabel})`,
          status: statusLabel,
          tone,
          steps,
          rounds: `이벤트 ${pev.length}건 기록됨`,
          queriesLabel: "현재 단계",
          queries: stepKo,
          costLabel: "프로세스 리비전",
          cost: `리비전 ${p.revision ?? 0}`,
          candidates: pev.slice(0, 3).map((e) => [
            procEventKindKo(e.kind),
            e.step_id ? procStepKo(e.step_id) : `시도 ${e.attempt || 1}`,
            procEventKindKo(e.kind),
            String(e.kind || "").includes("completed") ? "live" : (String(e.kind || "").includes("waiting") ? "human" : "sre"),
          ]),
          target: p.target_resource_id || "-",
          workflow: `${wfKo} · v${p.workflow_version || "1.0.0"}`,
          rawWorkflow: `${p.workflow_ref || "workflow"}@${p.workflow_version || "1.0.0"}`,
          revision: `리비전 ${p.revision ?? 0} · ${shortWhen(p.updated_at)}`,
        };
      });
      replaceObj(PROCESSES, nextMap);
      if (!nextMap[selectedProcId]) selectedProcId = Object.keys(nextMap)[0] || "";
      renderProcesses();
    }

    function hydrateSchedulerPanel(d) {
      const lanes = [];
      const invRuns = Array.isArray(d?.inventory_runs) ? d.inventory_runs : [];
      if (invRuns.length) {
        lanes.push({
          task: "inventory-snapshot",
          slots: invRuns.slice(0, 6).map((r) => {
            const ok = r.status === "active" || r.status === "superseded";
            const fail = r.status === "failed";
            return {
              raw: r,
              rawTime: String(r.started_at || ""),
              id: String(r.id || "").slice(0, 12),
              t: shortWhen(r.started_at).replace(/^(\d{2}:\d{2}):.*$/, "$1"),
              st: OPS_RUN_STATUS_KO[r.status] || r.status || "상태 기록 없음",
              tone: ok ? "live" : (fail ? "sec" : "sre"),
              ms: `${r.resource_count || 0} 리소스`,
              err: r.failure_code || "-",
            };
          }),
        });
      }
      const anaRuns = Array.isArray(d?.analytics_runs) ? d.analytics_runs : [];
      if (anaRuns.length) {
        lanes.push({
          task: "cost-governance-analytics",
          slots: anaRuns.slice(0, 6).map((r) => {
            const ok = r.status === "succeeded" || r.status === "completed" || r.status === "complete";
            return {
              raw: r,
              rawTime: String(r.started_at || ""),
              id: String(r.run_id || "").slice(0, 12),
              t: shortWhen(r.started_at).replace(/^(\d{2}:\d{2}):.*$/, "$1"),
              st: OPS_RUN_STATUS_KO[r.status] || r.status || "상태 기록 없음",
              tone: ok ? "live" : (r.status === "disabled" ? "neutral" : "sre"),
              ms: `관측 ${r.observation_count || 0}건`,
              err: r.failure_reason || "-",
            };
          }),
        });
      }
      const dispRuns = Array.isArray(d?.dispatch_runs) ? d.dispatch_runs : [];
      if (dispRuns.length) {
        lanes.push({
          task: "scheduled-dispatch",
          slots: dispRuns.slice(0, 6).map((r) => ({
            id: String(r.run_id || "").slice(0, 12),
            t: shortWhen(r.scheduled_for).replace(/^(\d{2}:\d{2}):.*$/, "$1"),
            raw: r,
            rawTime: String(r.scheduled_for || ""),
            st: OPS_RUN_STATUS_KO[r.status] || r.status || "상태 기록 없음",
            tone: r.error_kind || r.status === "failed" ? "sec" : (/^(?:lost|claimed)$/.test(r.status || "") ? "sre" : "live"),
            ms: r.attempt ? `시도 ${r.attempt}` : "-",
            err: r.error_kind || "-",
          })),
        });
      }
      const cveRuns = Array.isArray(d?.cve_sync_runs) ? d.cve_sync_runs : [];
      if (cveRuns.length) {
        const mappedCveSlots = cveRuns.slice(0, 30).map((r, idx) => {
          const stRaw = String(r.status || "synced").toLowerCase();
          const ok = stRaw === "synced";
          const partial = stRaw === "partial";
          const stKo = ok ? "동기화 완료" : (partial ? "부분 동기화" : "실패");
          const errList = Array.isArray(r.errors) ? r.errors.map((e) => String(e || "").trim()).filter(Boolean) : [];
          const errs = errList.length ? errList.join("; ") : "-";
          const durNum = Number(r.duration_ms);
          const durMs = Number.isFinite(durNum) && durNum >= 0 ? Math.round(durNum) : null;
          const mergedTotal = Number(r.merged_total_cves || 0);
          const prevRun = idx + 1 < cveRuns.length ? cveRuns[idx + 1] : null;
          const prevTotal = prevRun ? Number(prevRun.merged_total_cves || 0) : null;
          const deltaCves = prevTotal !== null && Number.isFinite(prevTotal) ? (mergedTotal - prevTotal) : null;
          const fullRunId = String(r.run_id || `cve-sync-${idx}`);
          return {
            id: fullRunId,
            rawId: fullRunId,
            t: shortWhen(r.started_at).replace(/^(\d{2}:\d{2}):.*$/, "$1"),
            rawTime: String(r.started_at || ""),
            st: stKo,
            tone: ok ? "live" : (partial ? "sre" : "sec"),
            ms: durMs !== null ? durMs : "-",
            durationMs: durMs,
            err: errs,
            cveDetail: {
              trigger: String(r.trigger || "scheduled_poll"),
              status_raw: stRaw,
              msrc_delta_count: Number(r.msrc_delta_count || 0),
              cisa_kev_count: Number(r.cisa_kev_count || 0),
              nvidia_gpu_count: Number(r.nvidia_gpu_count || 0),
              cisa_kev_catalog_version: String(r.cisa_kev_catalog_version || ""),
              merged_total_cves: mergedTotal,
              delta_cves: deltaCves,
              source_revision: String(r.source_revision || ""),
              started_at: String(r.started_at || ""),
              completed_at: String(r.completed_at || ""),
              duration_ms: durMs,
              errors: errList,
            },
          };
        });
        lanes.push({
          task: "cve-feed-sync",
          slots: mappedCveSlots.slice(0, 6),
          allSlots: mappedCveSlots,
        });
      }
      const totalSlots = lanes.reduce((acc, l) => acc + l.slots.length, 0);
      const okSlots = lanes.reduce((acc, l) => acc + l.slots.filter((s) => s.tone === "live").length, 0);
      const measuredDurs = lanes
        .flatMap((l) => (l.allSlots || l.slots || []))
        .map((s) => Number(s.durationMs))
        .filter((n) => Number.isFinite(n) && n >= 0)
        .sort((a, b) => a - b);
      let durStatsText = "지연 통계(중앙/p95): 미측정";
      if (measuredDurs.length > 0) {
        const med = measuredDurs[Math.floor(measuredDurs.length / 2)];
        const p95Idx = Math.min(measuredDurs.length - 1, Math.ceil(measuredDurs.length * 0.95) - 1);
        const p95 = measuredDurs[Math.max(0, p95Idx)];
        durStatsText = `실측 소요(표본 ${measuredDurs.length}건): 중앙 ${opsFormatDurationMs(med)} · p95 ${opsFormatDurationMs(p95)}`;
      }
      const srcBadge = document.getElementById("schedSourceBadge");
      if (srcBadge) {
        srcBadge.className = `cs-badge tone-${totalSlots > 0 ? "live" : "neutral"}`;
        srcBadge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode("정기 스케줄러 연결됨")
        );
      }
      const metEl = document.getElementById("schedMetricsSummary");
      if (metEl) {
        metEl.textContent = totalSlots > 0
          ? `실측 실행 ${totalSlots}건 (정상 ${okSlots}건) · ${durStatsText}`
          : "수집된 정기 실행 이력 없음 · 지연 통계: 미측정";
      }
      replaceArray(SCHED_LANES, lanes);
      let matchedSlot = null;
      if (selectedSched && selectedSched.slot) {
        const laneHit = lanes.find((l) => l.task === selectedSched.task);
        if (laneHit) {
          matchedSlot = (laneHit.allSlots || laneHit.slots || []).find((s) => s.id === selectedSched.slot.id) || null;
        }
      }
      if (matchedSlot) {
        selectedSched = { ...selectedSched, slot: matchedSlot };
      } else {
        selectedSched = lanes.length ? { task: lanes[0].task, slot: lanes[0].slots[0] } : { task: "", slot: null };
      }
      const sel = document.getElementById("schedTaskFilter");
      if (sel) {
        setSelectOptions(sel, [
          { value: "all", label: `작업: 전체 (${lanes.length})` },
          ...lanes.map((l) => ({ value: l.task, label: humanizeWorkflowSlug(l.task) })),
        ]);
      }
      renderScheduler();
    }

    function hydrateBgTasksPanel(d) {
      const desc = document.getElementById("bgWorkerSummary");
      if (desc) desc.textContent = "비동기 조사 · 리소스 동기화 진행 이력 기준 (워커 수 미수집 · 조회 전용).";
      const next = [];
      (d?.operator_tasks || []).forEach((t) => {
        const done = t.status === "succeeded" || t.status === "completed";
        const linkedSeq = Number(t.linked_audit_seq);
        next.push({
          id: t.task_id || "task",
          taskSource: "operator_task",
          summary: t.request_summary || t.result_summary || hRes(t.task_kind || "운영 조사 작업"),
          humanSub: `${hRes(t.task_kind || "조회 전용 작업")} · 비동기 심층 조사`,
          agent: t.accountable_agent || "Mimir",
          tone: done ? "live" : "sre",
          status: hMode(t.status || "running"),
          step: hRes(t.task_kind || "조회 전용"),
          time: shortWhen(t.updated_at),
          rawTime: t.updated_at || "",
          linkedAuditSeq: Number.isFinite(linkedSeq) && linkedSeq > 0 ? linkedSeq : null,
          evidenceRefs: Array.isArray(t.evidence_refs) ? t.evidence_refs : [],
        });
      });
      (d?.inventory_progress_runs || []).forEach((r) => {
        const done = r.state === "complete" || r.stage === "complete";
        const stageKo = hMode(r.stage || "complete");
        const stepCount = Number.isFinite(Number(r.steps)) && Number(r.steps) > 0 ? Number(r.steps) : null;
        const linkedSeq = Number(r.linked_audit_seq);
        next.push({
          id: String(r.run_id || ""),
          taskSource: "inventory_progress",
          summary: `${hRunName(r.run_id)} (${stageKo})`,
          humanSub: stepCount != null ? `리소스 동기화 진행 이력 · ${stepCount}단계` : "리소스 동기화 진행 이력",
          agent: "Huginn",
          tone: done ? "live" : "sre",
          status: done ? "완료됨" : hMode(r.state || "진행 중"),
          step: stepCount != null ? `${stepCount}단계 · ${stageKo}` : stageKo,
          time: shortWhen(r.recorded_at),
          rawTime: r.recorded_at || "",
          attemptId: String(r.attempt_id || ""),
          recordDigest: String(r.record_digest || ""),
          payloadSummary: r.payload_summary && typeof r.payload_summary === "object" ? r.payload_summary : null,
          events: Array.isArray(r.events) ? r.events : [],
          latestSnapshot: r.latest_snapshot && typeof r.latest_snapshot === "object" ? r.latest_snapshot : null,
          snapshotMatchKind: String(r.snapshot_match_kind || "none"),
          nearbyInventoryAudit: r.nearby_inventory_audit && typeof r.nearby_inventory_audit === "object" ? r.nearby_inventory_audit : null,
          linkedAuditSeq: Number.isFinite(linkedSeq) && linkedSeq > 0 ? linkedSeq : null,
        });
      });
      replaceArray(BG_TASKS, next);
      renderBgTasks();
    }

    function hydrateContinuationsPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const mapped = items.map((c) => {
        const active = String(c.state || "").toLowerCase() === "active";
        const taskKo = humanizeWorkflowSlug(c.task_id || "후속 점검");
        const sumKo = humanizeIncidentText(c.result_summary || "재검증 예약");
        const fullDigest = String(c.result_digest || "-");
        const shortDigest = fullDigest.length > 12 ? `${fullDigest.slice(0, 10)}…` : fullDigest;
        return {
          id: c.anchor_id || "anchor",
          taskId: c.task_id || "",
          rawDigest: fullDigest,
          task: `${taskKo} · ${sumKo}`,
          humanTask: `${taskKo} · ${sumKo}`,
          scope: `${hSub(c.scope_ref)} · ${hRes(c.mode || "origin_thread")}`,
          state: active ? "active" : "expired",
          tone: active ? "live" : "neutral",
          label: active ? "예약 활성" : hMode(c.state || "만료"),
          exp: c.expires_at ? hTime(c.expires_at) : "-",
          digest: shortDigest,
        };
      });
      replaceArray(CONTINUATIONS, mapped);
      renderContinuations();
    }

    function hydrateProvisionPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const probes = Array.isArray(d?.startup_readiness?.payload?.results) ? d.startup_readiness.payload.results : [];
      const snaps = Array.isArray(d?.snapshots) ? d.snapshots : [];
      const pf = Array.isArray(d?.preflight) ? d.preflight : [];
      const ent = d?.entitlement || null;
      const progRun = d?.latest_progress_run || null;

      const hubBadge = document.getElementById("provHubCardBadge");
      if (hubBadge) {
        hubBadge.className = "cs-badge tone-neutral";
        hubBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("기본 배포 경로 · 실측 참조"));
      }

      if (!probes.length && !snaps.length && !pf.length && !ent) {
        clearPanelForLive("provision", "수집된 배포·준비 프로브 기록이 없습니다 (미측정)");
        return;
      }

      const passedProbes = probes.filter((p) => p.status === "passed" || p.status === "ok").length;
      const totalProbes = probes.length;
      const pct = totalProbes > 0 ? Math.round((passedProbes / totalProbes) * 100) : (snaps.some((s) => s.status === "active") ? 100 : 0);
      const runId = (progRun && progRun.run_id) || (snaps[0] && snaps[0].id) || "";
      const runLabel = runId ? hRunName(runId) : "미측정";
      const scopeEntries = d?.effective_scope?.monitoring?.entries;
      const subLabel = Array.isArray(scopeEntries) && scopeEntries.length
        ? scopeEntries.map((e) => e.subscription || e.address).filter(Boolean).join(", ")
        : "미등록";
      const pfRev = pf[0]?.payload?.revision;

      const provCovEl = document.getElementById("provCoverageItems");
      if (provCovEl) {
        provCovEl.replaceChildren(
          mkBadge("live", "실측 배포·준비 상태 연결됨", true),
          domEl("span", { className: "ops-coverage-item" }, "최근 실행 ", domEl("strong", { text: runLabel })),
          domEl("span", { className: "ops-coverage-item" }, "준비 프로브 ", domEl("strong", { text: totalProbes > 0 ? `${pct}% (${passedProbes} / ${totalProbes})` : "미측정" }))
        );
      }
      const pTrack = document.getElementById("provProgressTrack");
      const pFill = document.getElementById("provProgressFill");
      if (pTrack) pTrack.setAttribute("aria-valuenow", String(pct));
      if (pFill) pFill.style.width = `${pct}%`;

      const provSumEl = document.getElementById("provSummaryPane");
      if (provSumEl) {
        const probeRows = probes.length
          ? probes.slice(0, 4).map((p) => {
              const ok = p.status === "passed" || p.status === "ok";
              return mkKv(humanizeProbeName(p.probe_id), mkStatusInline(ok ? "live" : "sre", ok ? "통과" : hMode(p.status || "점검 필요"), true));
            })
          : [mkKv("활성 스냅샷", mkStatusInline(snaps[0] ? "live" : "neutral", snaps[0] ? hMode(snaps[0].status) : "미측정", true))];
        const snapTxt = snaps[0]
          ? `${snaps[0].resource_count ?? 0}개 리소스 / ${snaps[0].link_count ?? 0}개 관계`
          : "미측정";
        const entLabel = ent?.notice && ent.notice !== "none" ? ent.notice : (ent ? "정상 권한" : "미측정");
        const moreProbesBtn = probes.length > 4
          ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              text: `준비 상태 탭에서 전체 ${totalProbes}건 보기 →`,
              on: {
                click: () => {
                  const tabBtn = document.querySelector('[data-prov-tab="readiness"]');
                  tabBtn?.click();
                },
              },
            })
          : null;
        provSumEl.replaceChildren(
          domEl("div", { className: "card-head" }, domEl("h3", { className: "card-title", text: "배포 요약 · 최근 완료 프로브" })),
          mkSummaryCard(`${runLabel} 기준 배포·준비 상태가 확인되었습니다. 기동 준비 프로브 ${passedProbes} / ${totalProbes}건 통과.`),
          mkKvGrid([
            ["최근 실행", runLabel],
            ["사전 점검 리비전", pfRev != null ? `리비전 ${pfRev}` : "미측정"],
            ["활성 스냅샷", snapTxt],
            ["사용 권한 상태", entLabel],
          ]),
          domEl("div", { className: "cs-subpanel" }, domEl("div", { className: "insp-title", text: `기동 준비 프로브 (${passedProbes} / ${totalProbes})` }), ...probeRows, moreProbesBtn)
        );
      }

      PROV_TAB_ROWS.readiness = probes.map((p) => {
        const ok = p.status === "passed" || p.status === "ok";
        const lat = typeof p.latency_ms === "number" ? `${p.latency_ms.toFixed(1)}ms` : "-";
        return { id: p.probe_id || "probe", label: humanizeProbeName(p.probe_id), mono: false, tone: ok ? "live" : "sre", badge: `${ok ? "통과" : hMode(p.status || "점검 필요")} · ${lat}` };
      });

      const stageRows = [
        {
          id: "stage-1-entitlement",
          label: "1단계 · 라이선스 · 사용 권한 검증",
          detail: "구독·권한 프로젝션 및 실행 범위 경계 확인",
          mono: false,
          tone: ent ? "live" : "neutral",
          badge: ent ? (ent.notice === "none" ? "정상 권한 확인" : ent.notice) : "미측정",
        },
        {
          id: "stage-2-preflight",
          label: "2단계 · 배포 환경 사전 점검",
          detail: "필수 인프라·네트워크·정책 선행 조건 검증",
          mono: false,
          tone: pf.length ? "live" : "neutral",
          badge: pf.length ? `리비전 ${pf[0]?.payload?.revision ?? "-"} · ${shortWhen(pf[0]?.updated_at)}` : "기록 대기",
        },
        {
          id: "stage-3-signature",
          label: "3단계 · Hub 공개키 서명 · 다이제스트 검증",
          detail: "hub.msfdai.com 서명 이미지 검증 · 실패 시 소스 빌드 임의 우회 금지",
          mono: false,
          tone: "neutral",
          badge: "배포 실행 시 검증",
        },
        {
          id: "stage-4-db-migration",
          label: "4단계 · PostgreSQL 원장 스키마 · 기동 프로브",
          detail: "데이터베이스 스키마·운영 이력·시맨틱 카탈로그 기동 준비 확인",
          mono: false,
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : "sre",
          badge: totalProbes > 0 ? `프로브 ${passedProbes} / ${totalProbes} 통과` : "미측정",
        },
        {
          id: "stage-5-inventory",
          label: "5단계 · Azure Resource Graph 인벤토리 스냅샷",
          detail: snaps[0] ? `활성 스냅샷 기준 ${snaps[0].resource_count || 0}개 리소스 · ${snaps[0].link_count || 0}개 관계 적재` : "인벤토리 스냅샷 수집 대기",
          mono: false,
          tone: snaps[0] && (snaps[0].status === "active" || snaps[0].status === "superseded") ? "live" : "neutral",
          badge: snaps[0] ? `${hMode(snaps[0].status || "-")} · ${snaps[0].resource_count || 0}개` : "미수집",
        },
        {
          id: "stage-6-control-plane",
          label: "6단계 · 제어 평면 · 관측 수집기 연결",
          detail: "핵심 제어 루프·관측 에이전트 채널 정상 연결 확인",
          mono: false,
          tone: progRun ? "live" : "neutral",
          badge: progRun ? `${runLabel} 완료` : "실행 기록 대기",
        },
        {
          id: "stage-7-effect-verify",
          label: "7단계 · 독립 효과 검증 · 운영 이력 봉인",
          detail: "2단계 해시 체인 무결성 및 조회 전용 재생 근거 기록",
          mono: false,
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : "neutral",
          badge: totalProbes > 0 && passedProbes === totalProbes ? "감사 체인 정상" : "검증 대기",
        },
      ];
      PROV_TAB_ROWS.stages = stageRows;

      PROV_TAB_ROWS.resources = snaps.slice(0, 5).map((s, idx) => ({
        id: s.id || `res-snap-${idx + 1}`,
        icon: "/azure-icons/subscriptions.svg",
        label: `${hRunName(s.source || "snapshot")} #${idx + 1}`,
        mono: false,
        tone: s.status === "active" ? "live" : "neutral",
        badge: `${s.resource_count || 0}개 리소스 / ${s.link_count || 0}개 관계`,
      }));
      renderProvisionTab();
    }

    function hydrateOnboardingPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const onb = d?.onboarding;
      if (!onb || typeof onb !== "object") {
        clearPanelForLive("onboarding", "온보딩 프로젝션이 아직 수집되지 않았습니다 (미측정)");
        return;
      }
      const missingRes = Array.isArray(onb.missing_resources) ? onb.missing_resources : [];
      const missingRoles = Array.isArray(onb.missing_role_assignments) ? onb.missing_role_assignments : [];
      const scopeEntries = d?.effective_scope?.monitoring?.entries;
      const scopeCount = Array.isArray(scopeEntries) ? scopeEntries.length : 0;
      const subLabel = scopeCount > 0
        ? scopeEntries.map((e) => e.subscription || e.address).filter(Boolean).join(", ")
        : "미등록";
      const stewAgents = d?.stewardship?.map?.agents;
      const stewCount = Array.isArray(stewAgents) ? stewAgents.length : 0;
      const probes = d?.startup_readiness?.payload?.results;
      const passedProbes = Array.isArray(probes) ? probes.filter((p) => p.status === "passed").length : 0;
      const totalProbes = Array.isArray(probes) ? probes.length : 0;

      const presEl = document.getElementById("onbPresentRes");
      if (presEl) presEl.textContent = onb.present_resource_count != null ? `${onb.present_resource_count}개` : "미측정";
      const missResEl = document.getElementById("onbMissingRes");
      if (missResEl) {
        missResEl.textContent = missingRes.length
          ? `${missingRes.length}개 (${missingRes.join(", ")})`
          : "0개 (누락 없음)";
      }
      const missRoleEl = document.getElementById("onbMissingRole");
      if (missRoleEl) missRoleEl.textContent = `${missingRoles.length}건`;
      const subShortLabel = scopeCount > 0
        ? scopeEntries.map((e) => hSub(e.subscription || e.address)).filter(Boolean).join(", ")
        : "미등록";
      const probeModeKo = (m) => {
        const k = String(m || "").trim().toLowerCase();
        if (k === "configured") return "구성됨";
        if (k === "live") return "실시간 확인";
        if (k === "unconfigured") return "미구성";
        return m ? hMode(m) : "미측정";
      };
      const probeDesc = document.getElementById("onbProbeModeDesc");
      if (probeDesc) probeDesc.textContent = `프로브 상태: ${probeModeKo(onb.probe_mode)}`;

      const tupleCard = document.getElementById("onbMissingTupleCard");
      if (tupleCard) {
        if (missingRoles.length) {
          const first = missingRoles[0];
          const roleTxt = typeof first === "string" ? first : (first?.role || JSON.stringify(first));
          tupleCard.replaceChildren(
            domEl("div", { className: "insp-title", text: "누락 RBAC 3-튜플 (주체 · 역할 · 대상)" }),
            mkKv("필요 역할", roleTxt),
            mkKv("대상 범위", subShortLabel)
          );
        } else {
          tupleCard.replaceChildren(
            domEl("div", { className: "insp-title", text: "RBAC · 유효 범위 검증 완료" }),
            mkKv("확인된 역할", onb.present_role_count != null ? `${onb.present_role_count}개 할당 완료` : "미측정"),
            mkKv("프로브 상태", probeModeKo(onb.probe_mode)),
            mkKv("대상 범위", subShortLabel)
          );
        }
      }

      const items = [
        {
          id: "onb-db-1",
          done: Boolean(onb.ready && !onb.blocked),
          title: `온보딩 사전 점검 · ${probeModeKo(onb.probe_mode || "configured")}`,
          detail: onb.ready ? "실측 온보딩 준비 완료 · 차단 항목 없음" : `차단 사유: ${onb.error || "점검 필요"}`,
          link: null,
        },
        {
          id: "onb-db-2",
          done: missingRes.length === 0,
          title: `필수 Azure 리소스 연결 (${onb.present_resource_count ?? 0}개 확인 · 누락 ${missingRes.length}개)`,
          detail: missingRes.length ? `누락 리소스: ${missingRes.join(", ")}` : "모든 필수 운영 리소스 확인 완료",
          link: missingRes.length ? "provision" : null,
        },
        {
          id: "onb-db-3",
          done: missingRoles.length === 0,
          title: `RBAC 역할 할당 (${onb.present_role_count ?? 0}개 확인 · 누락 ${missingRoles.length}개)`,
          detail: missingRoles.length ? `누락 역할: ${missingRoles.join(", ")}` : "읽기·감사·승인 역할 분리 할당 완료",
          link: missingRoles.length ? "iam" : null,
        },
        {
          id: "onb-db-4",
          done: scopeCount > 0,
          title: `모니터링 유효 범위(Scope) 등록 (${scopeCount}개 구독)`,
          detail: scopeCount > 0 ? subShortLabel : "유효 범위 미등록",
          link: null,
        },
        {
          id: "onb-db-5",
          done: stewCount >= 15,
          title: `에이전트 스튜어드십 매핑 (${stewCount} / 15 에이전트)`,
          detail: "판테온 책임 담당자 및 에스컬레이션 경로 확인",
          link: null,
        },
        {
          id: "onb-db-6",
          done: totalProbes > 0 && passedProbes === totalProbes,
          title: `기동 준비 프로브 통과 (${passedProbes} / ${totalProbes})`,
          detail: "운영 이력 기록·해시 체인 및 런타임 준비 상태 실측",
          link: "provision",
        },
      ];
      replaceArray(ONB_ITEMS, items);
      renderOnboarding();
    }

    function hydrateSummaryBadges(d) {
      if (!d || typeof d !== "object") return;
      if (d.effective_scope) syncLiveScopeSelects(d.effective_scope);
      if (d.incidents && typeof d.incidents.open === "number") {
        setHubBadge("hubBadgeIncidents", String(d.incidents.open), `진행 중 ${d.incidents.open}건`);
      }
      if (d.vulnerability_risk && typeof d.vulnerability_risk.actionable_count === "number") {
        setHubBadge("hubBadgeSecurity", String(d.vulnerability_risk.actionable_count), `취약점 · 노출 위험 ${d.vulnerability_risk.actionable_count}건`);
      } else if (d.code_security && typeof d.code_security.critical_high === "number") {
        setHubBadge("hubBadgeSecurity", String(d.code_security.critical_high), `치명·높음 ${d.code_security.critical_high}건`);
      }
      if (d.hil_queue && typeof d.hil_queue.pending_total === "number") {
        hilTotalCountFromDb = d.hil_queue.pending_total;
        setHubBadge("hubBadgeHilQueue", String(d.hil_queue.pending_total), `승인 대기 ${d.hil_queue.pending_total}건`);
      }
    }

