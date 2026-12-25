    /* ---------------- ENTRA ID SIGN-IN & DIRECTORY AUDIT MONITOR (SRP MODULE) ---------------- */
    (() => {
      const CATEGORY_LABELS = {
        password_spray: ["패스워드 스프레이", "Password Spray"],
        impossible_travel: ["불가능한 이동", "Impossible Travel"],
        mfa_fatigue: ["MFA 피로 공격", "MFA Fatigue"],
        revoked_sp_secret: ["만료·폐기된 앱 암호 사용", "Expired or revoked app secret"],
        legacy_auth: ["레거시 인증 프로토콜", "Legacy Auth Protocol"],
        ca_block_burst: ["조건부 액세스 차단 급증", "CA Block Burst"],
        high_risk_signin: ["고위험 로그인", "High-Risk Sign-In"],
        privileged_role_change: ["관리자 역할 변경", "Administrator role change"],
        app_credential_change: ["앱 암호·인증서 변경", "App secret or certificate change"],
        ca_policy_change: ["조건부 액세스 정책 변경", "CA Policy Change"],
        consent_grant_change: ["OAuth 앱 동의 부여", "OAuth Consent Grant"],
        mfa_auth_method_change: ["MFA·인증 수단 변경", "MFA/Auth Method Change"],
        signin_anomaly: ["로그인 이상 징후", "Sign-In Anomaly"],
      };

      const REASON_LABELS = {
        graph_token_unavailable: [
          "Microsoft Graph 읽기 토큰을 획득하지 못해 실측 로그를 수집하지 못했습니다.",
          "Microsoft Graph read token is unavailable; live logs have not been collected.",
        ],
        graph_permission_denied: [
          "Microsoft Graph 읽기 권한(AuditLog.Read.All, Directory.Read.All)이 부족하여 접근이 거부되었습니다.",
          "Access denied: missing Microsoft Graph AuditLog.Read.All or Directory.Read.All permission.",
        ],
        no_live_snapshot_yet: [
          "아직 실측 스냅샷이 수집되지 않았습니다. '지금 새로고침'으로 수집하거나 샘플 보기로 구조를 확인하세요.",
          "No live snapshot collected yet. Trigger a refresh or switch to sample view to inspect the layout.",
        ],
      };

      const ENTRA_PAGE_SIZE = 8;
      const state = {
        mode: "live",
        plane: "all",
        severity: "all",
        window: "7d",
        page: 1,
        loading: false,
        snapshot: null,
      };

      function tr(ko, en) {
        return opsTx(ko, en);
      }

      function isEnLocale() {
        return Boolean(
          window.fdaiV1I18n &&
            typeof window.fdaiV1I18n.isEn === "function" &&
            window.fdaiV1I18n.isEn()
        );
      }

      function pickBilingual(ko, en) {
        return isEnLocale() ? String(en || ko || "") : String(ko || en || "");
      }

      function fmtTimestamp(iso) {
        if (!iso) return "-";
        if (typeof opsFormatTime === "function") {
          return opsFormatTime(iso);
        }
        return String(iso).replace("T", " ").replace("Z", " UTC");
      }

      function categoryLabel(cat) {
        const pair = CATEGORY_LABELS[String(cat || "")];
        if (pair) return tr(pair[0], pair[1]);
        return String(cat || "-").replace(/_/g, " ");
      }

      function planeLabel(plane) {
        if (plane === "entra_audit") return tr("디렉터리 감사", "Directory Audit");
        if (plane === "entra_signin") return tr("로그인 로그", "Sign-In Log");
        return String(plane || "-");
      }

      function severityMeta(sev) {
        const s = String(sev || "medium").toLowerCase();
        if (s === "critical") return { tone: "sec", label: tr("치명", "Critical") };
        if (s === "high") return { tone: "human", label: tr("높음", "High") };
        return { tone: "neutral", label: tr("중간", "Medium") };
      }

      function statusMeta(measurementState) {
        switch (String(measurementState || "not-measured")) {
          case "measured":
            return { tone: "live", label: tr("실측 수집 중", "Live Measured") };
          case "partial":
            return { tone: "human", label: tr("부분 실측", "Partially Measured") };
          case "sample":
            return { tone: "neutral", label: tr("샘플 보기 (가명화)", "Sample View (Zero-PII)") };
          default:
            return { tone: "neutral", label: tr("미측정 (정상 대체 차단)", "Not Measured") };
        }
      }

      function surfaceSummaryText(surfaces) {
        const s = surfaces || {};
        const items = [
          [tr("로그인", "Sign-Ins"), s.entra_graph_signins],
          [tr("감사", "Audits"), s.entra_graph_directory_audits],
          ["LA", s.log_analytics_entra],
        ];
        let active = 0;
        items.forEach(([, v]) => {
          if (v && (v.status === "measured" || v.status === "sample")) active += 1;
        });
        return `${active}/3 ${tr("원천 활성", "surfaces active")}`;
      }

      function renderStatusHeader(data) {
        const badgeWrap = document.getElementById("entraLogStatusBadge");
        const updatedEl = document.getElementById("entraLogUpdatedAt");
        const meta = statusMeta(data.measurement_state);
        if (badgeWrap) {
          badgeWrap.replaceChildren(mkBadge(meta.tone, meta.label, true));
        }
        if (updatedEl) {
          const ts = data.collected_at_utc ? fmtTimestamp(data.collected_at_utc) : "-";
          const pollSecs = Number(data.poll_interval_secs || 900);
          const pollMin = Math.max(1, Math.round(pollSecs / 60));
          updatedEl.textContent = `${tr("최근 갱신", "Updated")}: ${ts} · ${tr("주기", "Poll")} ${pollMin}m · Zero-PII`;
        }
      }

      function renderKpiGrid(data) {
        const grid = document.getElementById("entraLogKpiGrid");
        if (!grid) return;
        const sum = data.summary || {};
        const unmeasured = data.measurement_state === "not-measured";
        const evaluatedTotal = Number(sum.signins_evaluated || 0) + Number(sum.audit_events_evaluated || 0);
        const highRiskTotal = Number(sum.critical_signals || 0) + Number(sum.high_signals || 0);
        const privAndSpTotal =
          Number(sum.privileged_role_changes || 0) +
          Number(sum.app_credential_changes || 0) +
          Number(sum.revoked_sp_secret_hits || 0) +
          Number(sum.ca_policy_changes || 0);

        const cards = [
          {
            label: tr("평가 로그인·감사 수", "Evaluated Sign-Ins & Audits"),
            value: unmeasured ? "-" : String(evaluatedTotal),
            sub: unmeasured
              ? tr("수집 대기 중", "Awaiting live collection")
              : `${tr("로그인", "Sign-Ins")} ${Number(sum.signins_evaluated || 0)} · ${tr("감사", "Audits")} ${Number(sum.audit_events_evaluated || 0)}`,
            tone: unmeasured ? "neutral" : "live",
          },
          {
            label: tr("고위험 이상 신호", "High-Risk Anomaly Signals"),
            value: unmeasured ? "-" : String(highRiskTotal),
            sub: unmeasured
              ? tr("미측정 상태", "Not measured")
              : `${tr("치명", "Critical")} ${Number(sum.critical_signals || 0)} · ${tr("높음", "High")} ${Number(sum.high_signals || 0)}`,
            tone: !unmeasured && highRiskTotal > 0 ? "sec" : "neutral",
          },
          {
            label: tr("권한·시크릿·CA 정책 변경", "Role, Secret & CA Changes"),
            value: unmeasured ? "-" : String(privAndSpTotal),
            sub: unmeasured
              ? tr("미측정 상태", "Not measured")
              : `${tr("역할", "Roles")} ${Number(sum.privileged_role_changes || 0)} · ${tr("시크릿", "Secrets")} ${Number(sum.app_credential_changes || 0) + Number(sum.revoked_sp_secret_hits || 0)} · ${tr("CA 정책", "CA")} ${Number(sum.ca_policy_changes || 0)}`,
            tone: !unmeasured && privAndSpTotal > 0 ? "human" : "neutral",
          },
          {
            label: tr("관측 원천 상태", "Source Surface Status"),
            value: surfaceSummaryText(data.source_surfaces),
            sub: data.is_sample
              ? tr("샘플 데이터셋 (Zero-PII)", "Sample dataset (Zero-PII)")
              : tr("읽기 전용 수집 (실행 권한 없음)", "Read-only collection (No exec authority)"),
            tone: data.measurement_state === "measured" ? "live" : "neutral",
          },
        ];

        const frag = document.createDocumentFragment();
        cards.forEach((c) => {
          const card = domEl(
            "div",
            {
              className: "ops-kpi-card",
              style: "border:1px solid var(--cs-border, rgba(148,163,184,0.22));border-radius:10px;padding:12px 14px;background:var(--cs-surface, transparent);",
            },
            domEl(
              "div",
              {
                style: "display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:6px;",
              },
              domEl("span", { className: "ops-muted", style: "font-size:12px;", text: c.label }),
              mkBadge(c.tone, c.tone === "sec" ? tr("주의", "Alert") : c.tone === "human" ? tr("검토", "Review") : c.tone === "live" ? tr("활성", "Active") : tr("대기", "Idle"), true)
            ),
            domEl("div", { style: "font-size:20px;font-weight:700;line-height:1.25;", text: c.value }),
            domEl("div", { className: "ops-muted", style: "font-size:12px;margin-top:4px;", text: c.sub })
          );
          frag.appendChild(card);
        });
        grid.replaceChildren(frag);
      }

      function openEntraDrawer(opts, triggerEl) {
        if (typeof window.fdaiOpenFloatingDrawer !== "function") return;
        window.fdaiOpenFloatingDrawer(
          Object.assign(
            {
              userGesture: true,
              triggerEl: triggerEl || null,
              source_domain: "operations",
              source_panel: "vulnerability-risk",
              footerLinks: [
                {
                  href: "/evidence/reports?report_id=security-posture-live",
                  label: tr("보안 보고서 열기", "Open Security Report"),
                },
              ],
            },
            opts
          )
        );
      }

      function updateEntraTabBadge(data, dedupCount) {
        const badge = document.getElementById("vrViewBadgeEntra");
        if (!badge) return;
        if (data.measurement_state === "not-measured") {
          badge.textContent = tr("미측정", "N/A");
        } else {
          badge.textContent = typeof opsFormatNumber === "function" ? opsFormatNumber(dedupCount) : String(dedupCount);
        }
      }

      function renderDailyBars(data) {
        const wrap = document.getElementById("entraLogDailyBars");
        if (!wrap) return;
        const rows = Array.isArray(data.daily_summary) ? data.daily_summary : [];
        if (rows.length === 0) {
          wrap.replaceChildren(
            domEl("div", {
              className: "ops-muted",
              style: "font-size:12px;padding:10px 12px;border:1px solid var(--cs-border, rgba(148,163,184,0.22));border-radius:8px;",
              text: tr("일별 추이 데이터가 아직 수집되지 않았습니다.", "Daily trend data is not available yet."),
            })
          );
          return;
        }

        const maxTotal = Math.max(1, ...rows.map((r) => Number(r.total_events || 0)));
        const frag = document.createDocumentFragment();
        frag.appendChild(
          domEl(
            "div",
            { className: "entra-trend-legend" },
            domEl(
              "span",
              { className: "entra-trend-legend-item" },
              domEl("span", { className: "entra-trend-swatch", style: "background:rgba(148,163,184,0.45);" }),
              document.createTextNode(tr("전체 이벤트량", "Total events"))
            ),
            domEl(
              "span",
              { className: "entra-trend-legend-item" },
              domEl("span", { className: "entra-trend-swatch", style: "background:var(--sig-human, #d97706);" }),
              document.createTextNode(tr("위험·감사 이상 비중", "Risk/Audit anomalies"))
            ),
            domEl(
              "span",
              { className: "entra-trend-legend-item" },
              domEl("span", { className: "entra-trend-swatch", style: "background:var(--sig-sec, #e11d48);" }),
              document.createTextNode(tr("급증 구간", "Spike"))
            )
          )
        );
        rows.forEach((r, dayIdx) => {
          const total = Number(r.total_events || 0);
          const highRisk = Number(r.high_risk_events || 0);
          const auditChg = Number(r.audit_changes || 0);
          const anomalySum = highRisk + auditChg;
          const totalPct = total > 0 ? Math.max(6, Math.round((total / maxTotal) * 100)) : 0;
          const anomalyPct = anomalySum > 0 ? Math.min(totalPct, Math.max(8, Math.round((anomalySum / maxTotal) * 100))) : 0;
          const isSpike = Boolean(r.spike_flag);
          const anomalyColor = isSpike
            ? "var(--sig-sec, #e11d48)"
            : highRisk > 0 || auditChg > 0
              ? "var(--sig-human, #d97706)"
              : "transparent";

          const openDayDetail = (el) => {
            wrap.querySelectorAll("[data-entra-day-idx]").forEach((n) => n.classList.toggle("is-selected", n === el));
            const dayStr = String(r.date || "-");
            const daySignals = (Array.isArray(data.recent_signals) ? data.recent_signals : []).filter((s) =>
              String(s.timestamp_utc || "").startsWith(dayStr)
            );
            openEntraDrawer(
              {
                title: tr(`${dayStr} 로그인 · 감사 요약`, `Sign-in and audit summary for ${dayStr}`),
                subtitle: tr("Entra ID 하루 집계", "Entra ID daily total"),
                badgeText: isSpike ? tr("평소보다 급증", "Spike") : highRisk > 0 ? tr("위험 로그인 있음", "Risky sign-ins") : tr("정상 범위", "Normal"),
                badgeTone: isSpike ? "sec" : highRisk > 0 ? "human" : "live",
                body: [
                  highRisk > 0
                    ? tr(`위험한 로그인 ${highRisk}건을 확인했습니다.`, `${highRisk} risky ${highRisk === 1 ? "sign-in was" : "sign-ins were"} found.`)
                    : tr("위험한 로그인은 없습니다.", "No risky sign-ins were found."),
                  isSpike ? tr("이날은 기록이 평소보다 크게 늘었습니다.", "Activity was much higher than usual on this day.") : "",
                ].filter(Boolean).join(" "),
                facts: [
                  [tr("전체 기록", "All events"), tr(`${total}건`, String(total))],
                  [tr("위험한 로그인", "Risky sign-ins"), tr(`${highRisk}건`, String(highRisk))],
                  [tr("디렉터리 설정 변경", "Directory changes"), tr(`${auditChg}건`, String(auditChg))],
                  daySignals.length ? [tr("목록에 있는 신호", "Signals in the list"), tr(`${daySignals.length}건`, String(daySignals.length))] : null,
                ].filter(Boolean),
                askChatPrompt: `${dayStr} Entra ID 로그인·감사 이벤트(전체 ${total}건, 위험 ${highRisk}건, 감사 ${auditChg}건${isSpike ? ", 급증" : ""})의 원인과 점검 우선순위를 분석해 줘.`,
              },
              el
            );
          };

          const rowEl = domEl(
            "div",
            {
              style: "display:grid;grid-template-columns:86px 1fr auto;align-items:center;gap:10px;padding:5px 0;",
              attrs: { "data-entra-day-idx": String(dayIdx), tabindex: "0", role: "button" },
              on: {
                click: (ev) => openDayDetail(ev.currentTarget),
                keydown: (ev) => {
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    openDayDetail(ev.currentTarget);
                  }
                },
              },
            },
            domEl("span", { className: "ops-mono ops-muted", style: "font-size:12px;", text: String(r.date || "-") }),
            domEl(
              "div",
              {
                style: "position:relative;height:8px;border-radius:999px;background:var(--cs-border, rgba(148,163,184,0.16));overflow:hidden;",
                attrs: {
                  "data-ut-tip": `${r.date || "-"} · ${tr("전체", "Total")} ${total}건 · ${tr("위험", "Risk")} ${highRisk}건 · ${tr("감사 변경", "Audit")} ${auditChg}건`,
                },
              },
              domEl("div", {
                style: `position:absolute;inset:0 auto 0 0;width:${totalPct}%;border-radius:999px;background:rgba(148,163,184,0.42);`,
              }),
              anomalyPct > 0
                ? domEl("div", {
                    style: `position:absolute;inset:0 auto 0 0;width:${anomalyPct}%;border-radius:999px;background:${anomalyColor};`,
                  })
                : null
            ),
            domEl(
              "div",
              { style: "display:flex;align-items:center;gap:6px;font-size:12px;" },
              domEl("span", {
                className: "ops-mono",
                text: `${total} (${tr("위험", "risk")} ${highRisk} · ${tr("감사", "audit")} ${auditChg})`,
              }),
              isSpike ? mkBadge("sec", tr("급증", "Spike"), true) : null
            )
          );
          frag.appendChild(rowEl);
        });
        wrap.replaceChildren(frag);
      }

      function shortHmacToken(raw) {
        const s = String(raw || "-").trim();
        if (s.length <= 16) return s;
        return `${s.slice(0, 14)}…`;
      }

      function renderSignalsTable(data) {
        const tbody = document.getElementById("entraLogSignalsBody");
        const pagerHost = document.getElementById("entraLogTablePager");
        if (!tbody) return;
        const rawRows = Array.isArray(data.recent_signals) ? data.recent_signals : [];
        const dedupMap = new Map();
        const rows = [];
        rawRows.forEach((sig) => {
          const key = [
            sig.timestamp_utc || "",
            sig.plane || "",
            sig.category || "",
            sig.severity || "",
            sig.actor_hmac || "",
            sig.ip_hmac || "",
            sig.summary_ko || sig.summary_en || "",
          ].join("|");
          const existing = dedupMap.get(key);
          if (existing) {
            existing._dupCount += 1;
          } else {
            const entry = Object.assign({}, sig, { _dupCount: 1 });
            dedupMap.set(key, entry);
            rows.push(entry);
          }
        });
        const frag = document.createDocumentFragment();
        updateEntraTabBadge(data, rows.length);
        if (rows.length === 0) {
          const emptyMsg =
            data.measurement_state === "not-measured"
              ? tr("실측 데이터가 아직 수집되지 않았습니다. 상단 안내를 확인하거나 샘플 보기를 선택하세요.", "Live telemetry is not yet collected. Review the setup guidance or switch to Sample view.")
              : tr("선택한 평면·심각도 필터에 해당하는 이상 신호가 없습니다.", "No signals match the active plane and severity filters.");
          frag.appendChild(
            domEl(
              "tr",
              null,
              domEl("td", {
                className: "ops-muted",
                attrs: { colspan: "7" },
                text: emptyMsg,
              })
            )
          );
          tbody.replaceChildren(frag);
          if (pagerHost) pagerHost.replaceChildren();
          return;
        }

        const totalPages = Math.max(1, Math.ceil(rows.length / ENTRA_PAGE_SIZE));
        if (state.page > totalPages) state.page = totalPages;
        if (state.page < 1) state.page = 1;
        const startIdx = (state.page - 1) * ENTRA_PAGE_SIZE;
        const pageRows = rows.slice(startIdx, startIdx + ENTRA_PAGE_SIZE);

        pageRows.forEach((sig, localIdx) => {
          const sev = severityMeta(sig.severity);
          const actorFull = String(sig.actor_hmac || "-");
          const hasIp = Boolean(sig.ip_hmac && sig.ip_hmac !== "ip_unknown");
          const ipFull = hasIp ? String(sig.ip_hmac) : "";
          const actorCell = domEl(
            "div",
            {
              className: "entra-actor-stack ops-mono",
              attrs: { "data-ut-tip": hasIp ? `${actorFull} · ${ipFull}` : actorFull },
            },
            domEl("span", { className: "entra-actor-token", text: shortHmacToken(actorFull) }),
            hasIp ? domEl("span", { className: "entra-actor-token ops-muted", text: shortHmacToken(ipFull) }) : null
          );
          const catText = sig.mitre_technique
            ? `${categoryLabel(sig.category)} (${sig.mitre_technique})`
            : categoryLabel(sig.category);
          const catCell = sig._dupCount > 1
            ? domEl(
                "div",
                { style: "display:flex;align-items:center;gap:6px;flex-wrap:wrap;" },
                domEl("span", { text: catText }),
                mkBadge("neutral", `×${sig._dupCount}`, false)
              )
            : catText;
          const summaryTxt = pickBilingual(sig.summary_ko, sig.summary_en);
          const actionTxt = pickBilingual(sig.recommended_action_ko, sig.recommended_action_en);
          const tsDisplay = fmtTimestamp(sig.timestamp_utc);

          const openSigDetail = (el) => {
            tbody.querySelectorAll("tr[data-entra-sig-idx]").forEach((r) => {
              const on = r === el;
              r.classList.toggle("row-active", on);
              r.setAttribute("aria-selected", String(on));
            });
            const facts = [
              actionTxt ? [tr("지금 할 일", "What to do now"), actionTxt] : null,
              [tr("확인한 시각", "Detected at"), tsDisplay],
              [tr("기록 종류", "Log type"), planeLabel(sig.plane)],
              sig._dupCount > 1 ? [tr("같은 신호", "Same signal"), tr(`${sig._dupCount}건을 하나로 표시`, `${sig._dupCount} shown as one`)] : null,
            ].filter(Boolean);
            openEntraDrawer(
              {
                title: categoryLabel(sig.category),
                subtitle: `${planeLabel(sig.plane)} · ${tsDisplay}`,
                badgeText: sev.label,
                badgeTone: sev.tone,
                body: summaryTxt || tr("상세 분석 요약이 기록되지 않았습니다.", "No analysis summary recorded."),
                facts,
                techFacts: [
                  sig.mitre_technique ? [tr("공격 기법 (MITRE ATT&CK)", "Attack technique (MITRE ATT&CK)"), sig.mitre_technique] : null,
                  [tr("사용자 (가명 처리)", "User (pseudonym)"), actorFull],
                  hasIp ? [tr("접속 IP (가명 처리)", "Source IP (pseudonym)"), ipFull] : null,
                ].filter(Boolean),
                askChatPrompt: `[Entra ID · ${catText}] ${tsDisplay}에 탐지된 ${planeLabel(sig.plane)} 이상 신호(${summaryTxt})의 보안 영향과 권장 대응 절차를 설명해 줘.`,
              },
              el
            );
          };

          const trEl = domEl(
            "tr",
            {
              attrs: { "data-entra-sig-idx": String(startIdx + localIdx), tabindex: "0", "aria-selected": "false" },
              on: {
                click: (ev) => openSigDetail(ev.currentTarget),
                keydown: (ev) => {
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    openSigDetail(ev.currentTarget);
                  }
                },
              },
            },
            domEl("td", { className: "ops-mono ops-muted", text: tsDisplay }),
            domEl("td", null, mkBadge(sig.plane === "entra_audit" ? "human" : "neutral", planeLabel(sig.plane), false)),
            domEl("td", null, typeof catCell === "string" ? document.createTextNode(catCell) : catCell),
            domEl("td", null, mkBadge(sev.tone, sev.label, true)),
            domEl("td", null, actorCell),
            domEl("td", { text: summaryTxt }),
            domEl("td", { className: "ops-muted", text: actionTxt })
          );
          frag.appendChild(trEl);
        });
        tbody.replaceChildren(frag);
        if (pagerHost) {
          if (rows.length > ENTRA_PAGE_SIZE && typeof buildTablePager === "function") {
            pagerHost.replaceChildren(
              buildTablePager(rows.length, ENTRA_PAGE_SIZE, state.page, (nextPage) => {
                state.page = nextPage;
                renderSignalsTable(data);
              })
            );
          } else {
            pagerHost.replaceChildren();
          }
        }
      }

      function renderActorsAndSpList(data) {
        const wrap = document.getElementById("entraLogActorsList");
        if (!wrap) return;
        const actors = Array.isArray(data.top_pseudonymized_actors) ? data.top_pseudonymized_actors : [];
        const spList = Array.isArray(data.sp_secret_tracking) ? data.sp_secret_tracking : [];
        const frag = document.createDocumentFragment();

        if (actors.length === 0 && spList.length === 0) {
          wrap.replaceChildren(
            domEl("div", {
              className: "ops-muted",
              style: "font-size:12px;padding:10px 12px;border:1px solid var(--cs-border, rgba(148,163,184,0.22));border-radius:8px;",
              text: tr("집계된 가명화 액터 및 서비스 주체 시크릿 이력이 없습니다.", "No pseudonymized actors or service principal secret events recorded."),
            })
          );
          return;
        }

        if (actors.length > 0) {
          const actorBox = domEl(
            "div",
            {
              style: "border:1px solid var(--cs-border, rgba(148,163,184,0.22));border-radius:10px;padding:12px;margin-bottom:10px;",
            },
            domEl("div", {
              style: "font-size:12.5px;font-weight:600;margin-bottom:8px;",
              text: tr("상위 가명화 액터 (HMAC-SHA256)", "Top Pseudonymized Actors (HMAC-SHA256)"),
            })
          );
          actors.forEach((a, actorIdx) => {
            const planes = Array.isArray(a.planes) ? a.planes.map(planeLabel).join(" · ") : "-";
            const openActorDetail = (el) => {
              const actorId = String(a.actor_hmac || "-");
              const relSigs = (Array.isArray(data.recent_signals) ? data.recent_signals : []).filter((s) => s.actor_hmac === actorId);
              openEntraDrawer(
                {
                  title: tr(`이상 신호가 있는 사용자 ${shortHmacToken(actorId)}`, `User ${shortHmacToken(actorId)} with unusual activity`),
                  subtitle: tr("개인정보 보호를 위해 이름 대신 가명으로 표시합니다", "Shown under a pseudonym to protect personal data"),
                  badgeText: tr(`신호 ${Number(a.hit_count || 0)}건`, `${Number(a.hit_count || 0)} ${Number(a.hit_count) === 1 ? "signal" : "signals"}`),
                  badgeTone: Number(a.hit_count || 0) >= 3 ? "sec" : "human",
                  body: tr(
                    `이 사용자에게서 이상 신호 ${Number(a.hit_count || 0)}건을 확인했습니다. 가장 많은 유형은 '${categoryLabel(a.top_category)}'입니다.`,
                    `${Number(a.hit_count || 0)} unusual ${Number(a.hit_count) === 1 ? "signal was" : "signals were"} found for this user. The most common type is "${categoryLabel(a.top_category)}".`
                  ),
                  facts: [
                    [tr("기록 종류", "Log type"), planes],
                    [tr("목록에 있는 신호", "Signals in the list"), tr(`${relSigs.length}건`, String(relSigs.length))],
                  ],
                  techFacts: [[tr("사용자 (가명 처리)", "User (pseudonym)"), actorId]],
                  askChatPrompt: `Entra ID 가명화 액터 ${actorId} (${planes}, 주요 유형: ${categoryLabel(a.top_category)}, ${Number(a.hit_count || 0)}건)의 이상 행위 패턴과 점검 방법을 알려 줘.`,
                },
                el
              );
            };
            actorBox.appendChild(
              domEl(
                "div",
                {
                  style: "display:flex;align-items:center;justify-content:space-between;gap:8px;padding:6px 6px;border-radius:6px;border-top:1px solid var(--cs-border, rgba(148,163,184,0.14));",
                  attrs: { "data-entra-actor-idx": String(actorIdx), tabindex: "0", role: "button" },
                  on: {
                    click: (ev) => openActorDetail(ev.currentTarget),
                    keydown: (ev) => {
                      if (ev.key === "Enter" || ev.key === " ") {
                        ev.preventDefault();
                        openActorDetail(ev.currentTarget);
                      }
                    },
                  },
                },
                domEl(
                  "div",
                  null,
                  domEl("div", { className: "ops-mono", style: "font-size:12px;", text: String(a.actor_hmac || "-") }),
                  domEl("div", { className: "ops-muted", style: "font-size:12px;", text: `${planes} · ${categoryLabel(a.top_category)}` })
                ),
                mkBadge(Number(a.hit_count || 0) >= 3 ? "sec" : "human", `${Number(a.hit_count || 0)} ${tr("건", "hits")}`, true)
              )
            );
          });
          frag.appendChild(actorBox);
        }

        if (spList.length > 0) {
          const spBox = domEl(
            "div",
            {
              style: "border:1px solid var(--cs-border, rgba(148,163,184,0.22));border-radius:10px;padding:12px;",
            },
            domEl("div", {
              style: "font-size:12.5px;font-weight:600;margin-bottom:8px;",
              text: tr("서비스 주체 시크릿·자격 증명 추적", "Service Principal Secret & Credential Tracking"),
            })
          );
          spList.forEach((sp, spIdx) => {
            const sev = severityMeta(sp.severity);
            const errSuffix = sp.error_code != null ? ` (${sp.error_code})` : "";
            const recTxt = pickBilingual(sp.recommendation_ko, sp.recommendation_en);
            const openSpDetail = (el) => {
              openEntraDrawer(
                {
                  title: tr(`앱 ${sp.app_pseudonym || "-"}의 암호 · 인증서 신호`, `Secret or certificate signal for app ${sp.app_pseudonym || "-"}`),
                  subtitle: tr("Entra ID 앱 자격 증명", "Entra ID app credentials"),
                  badgeText: sev.label,
                  badgeTone: sev.tone,
                  body: tr(
                    `이 앱의 암호나 인증서와 관련된 기록이 ${Number(sp.count || 0)}건 있습니다.`,
                    `There ${Number(sp.count) === 1 ? "is 1 record" : `are ${Number(sp.count || 0)} records`} about the secret or certificate of this app.`
                  ),
                  facts: [
                    [tr("지금 할 일", "What to do now"), recTxt || tr("암호와 인증서의 만료일과 최근 변경을 확인하세요.", "Check when the secret and certificate expire and what changed recently.")],
                    [tr("기록된 이벤트", "Recorded event"), String(sp.event_type || "-")],
                    sp.error_code != null ? [tr("오류 코드", "Error code"), String(sp.error_code)] : null,
                  ].filter(Boolean),
                  askChatPrompt: `서비스 주체(${sp.app_pseudonym || "-"})의 ${sp.event_type || "-"}${errSuffix} 이벤트(${Number(sp.count || 0)}건) 원인과 시크릿 로테이션 대응 절차를 안내해 줘.`,
                },
                el
              );
            };
            spBox.appendChild(
              domEl(
                "div",
                {
                  style: "padding:7px 6px;border-radius:6px;border-top:1px solid var(--cs-border, rgba(148,163,184,0.14));",
                  attrs: { "data-entra-sp-idx": String(spIdx), tabindex: "0", role: "button" },
                  on: {
                    click: (ev) => openSpDetail(ev.currentTarget),
                    keydown: (ev) => {
                      if (ev.key === "Enter" || ev.key === " ") {
                        ev.preventDefault();
                        openSpDetail(ev.currentTarget);
                      }
                    },
                  },
                },
                domEl(
                  "div",
                  { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;" },
                  domEl("span", { className: "ops-mono", style: "font-size:12px;", text: `${sp.app_pseudonym || "-"} · ${sp.event_type || "-"}${errSuffix}` }),
                  mkBadge(sev.tone, `${sev.label} · ${Number(sp.count || 0)}`, true)
                ),
                domEl("div", {
                  className: "ops-muted",
                  style: "font-size:12px;margin-top:3px;",
                  text: recTxt,
                })
              )
            );
          });
          frag.appendChild(spBox);
        }

        wrap.replaceChildren(frag);
      }

      function renderGuidanceBox(data) {
        const box = document.getElementById("entraLogGuidanceBox");
        if (!box) return;
        const isNotMeasured = data.measurement_state === "not-measured";
        box.hidden = !isNotMeasured;
        if (!isNotMeasured) {
          box.replaceChildren();
          return;
        }
        const reasonPair = REASON_LABELS[String(data.reason || "")];
        const reasonText = reasonPair
          ? tr(reasonPair[0], reasonPair[1])
          : `${tr("수집 불가 사유", "Reason")}: ${String(data.reason || "not-measured")}`;
        const guide = data.setup_guidance || {};
        const guideText = pickBilingual(guide.ko, guide.en);
        const perms = Array.isArray(guide.required_permissions)
          ? guide.required_permissions
          : ["AuditLog.Read.All", "Directory.Read.All"];

        const permRow = domEl("div", { style: "display:flex;flex-wrap:wrap;gap:6px;margin-top:8px;" });
        perms.forEach((p) => {
          permRow.appendChild(mkBadge("neutral", String(p), false));
        });

        box.replaceChildren(
          domEl(
            "div",
            {
              style: "border:1px solid var(--cs-border, rgba(148,163,184,0.28));border-radius:10px;padding:12px 14px;",
            },
            domEl(
              "div",
              { style: "display:flex;align-items:center;gap:8px;margin-bottom:6px;" },
              mkBadge("human", tr("실측 권한 설정 필요", "Read-Only Permission Required"), true),
              domEl("span", { style: "font-size:12.5px;font-weight:600;", text: reasonText })
            ),
            domEl("div", { className: "ops-muted", style: "font-size:12px;line-height:1.5;", text: guideText }),
            permRow
          )
        );
      }

      function renderAll(data) {
        if (!data) return;
        renderStatusHeader(data);
        renderKpiGrid(data);
        renderDailyBars(data);
        renderSignalsTable(data);
        renderActorsAndSpList(data);
        renderGuidanceBox(data);
      }

      async function fetchEntraLogs() {
        const section = document.getElementById("entraLogMonitorSection");
        if (!section) return;
        state.loading = true;
        const params = new URLSearchParams({
          window: state.window,
          mode: state.mode,
          plane: state.plane,
          severity: state.severity,
        });
        try {
          const res = await fetch(`/api/v1/operations/entra-logs?${params.toString()}`, {
            credentials: "same-origin",
          });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          state.snapshot = data;
          renderAll(data);
        } catch (_err) {
          const badgeWrap = document.getElementById("entraLogStatusBadge");
          if (badgeWrap) {
            badgeWrap.replaceChildren(
              mkBadge("neutral", tr("Entra 로그 API 응답 없음", "Entra Log API Unavailable"), true)
            );
          }
        } finally {
          state.loading = false;
        }
      }

      async function triggerLiveRefresh() {
        const btn = document.getElementById("entraLogRefreshBtn");
        if (btn) btn.disabled = true;
        try {
          const res = await fetch("/api/v1/operations/entra-logs/refresh", {
            method: "POST",
            credentials: "same-origin",
            headers: { "content-type": "application/json" },
          });
          if (res.status === 401 || res.status === 403) {
            if (typeof showToast === "function") {
              showToast(
                tr(
                  "실시간 새로고침에는 인증된 운영자 세션 권한이 필요합니다.",
                  "Live refresh requires an authenticated operator session."
                )
              );
            }
            return;
          }
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          state.mode = "live";
          syncModeToggleUi();
          if (data.refresh_status === "cooldown_active" && typeof showToast === "function") {
            const rem = Number(data.cooldown_remaining_secs || 30);
            showToast(
              tr(
                `새로고침 재요청 대기 중입니다 (${rem}초 후 가능).`,
                `Refresh cooldown active (${rem}s remaining).`
              )
            );
          }
          await fetchEntraLogs();
        } catch (_err) {
          if (typeof showToast === "function") {
            showToast(tr("실시간 Entra 로그 새로고침에 실패했습니다.", "Live Entra log refresh failed."));
          }
        } finally {
          if (btn) btn.disabled = false;
        }
      }

      function syncModeToggleUi() {
        const el = document.getElementById("entraLogModeToggle");
        if (!el) return;
        if (el.tagName === "INPUT" && el.type === "checkbox") {
          el.checked = state.mode === "sample";
        } else if (el.tagName === "SELECT") {
          el.value = state.mode;
        } else if (el.tagName === "BUTTON") {
          el.textContent =
            state.mode === "sample"
              ? tr("실측 보기 전환", "Switch to Live")
              : tr("샘플 보기", "Sample View");
          el.setAttribute("aria-pressed", state.mode === "sample" ? "true" : "false");
        } else {
          el.querySelectorAll("[data-entra-mode]").forEach((btn) => {
            btn.classList.toggle("is-active", btn.getAttribute("data-entra-mode") === state.mode);
          });
        }
      }

      function wireFilterControl(elId, attrName, stateKey) {
        const el = document.getElementById(elId);
        if (!el || el.dataset.bound === "1") return;
        el.dataset.bound = "1";
        if (el.tagName === "SELECT") {
          el.addEventListener("change", () => {
            state[stateKey] = String(el.value || "all");
            state.page = 1;
            fetchEntraLogs();
          });
        } else {
          el.addEventListener("click", (ev) => {
            const btn = ev.target && ev.target.closest ? ev.target.closest(`[${attrName}]`) : null;
            if (!btn) return;
            state[stateKey] = String(btn.getAttribute(attrName) || "all");
            state.page = 1;
            el.querySelectorAll(`[${attrName}]`).forEach((node) => {
              node.classList.toggle("is-active", node === btn);
            });
            fetchEntraLogs();
          });
        }
      }

      function wireEntraLogControls() {
        const section = document.getElementById("entraLogMonitorSection");
        if (!section || section.dataset.bound === "1") return;
        section.dataset.bound = "1";

        wireFilterControl("entraLogPlaneFilter", "data-entra-plane", "plane");
        wireFilterControl("entraLogSeverityFilter", "data-entra-severity", "severity");

        const refreshBtn = document.getElementById("entraLogRefreshBtn");
        if (refreshBtn && refreshBtn.dataset.bound !== "1") {
          refreshBtn.dataset.bound = "1";
          refreshBtn.addEventListener("click", () => {
            triggerLiveRefresh();
          });
        }

        const modeToggle = document.getElementById("entraLogModeToggle");
        if (modeToggle && modeToggle.dataset.bound !== "1") {
          modeToggle.dataset.bound = "1";
          if (modeToggle.tagName === "INPUT" && modeToggle.type === "checkbox") {
            modeToggle.addEventListener("change", () => {
              state.mode = modeToggle.checked ? "sample" : "live";
              fetchEntraLogs();
            });
          } else if (modeToggle.tagName === "SELECT") {
            modeToggle.addEventListener("change", () => {
              state.mode = String(modeToggle.value || "live");
              fetchEntraLogs();
            });
          } else if (modeToggle.tagName === "BUTTON") {
            modeToggle.addEventListener("click", () => {
              state.mode = state.mode === "sample" ? "live" : "sample";
              syncModeToggleUi();
              fetchEntraLogs();
            });
          } else {
            modeToggle.addEventListener("click", (ev) => {
              const btn = ev.target && ev.target.closest ? ev.target.closest("[data-entra-mode]") : null;
              if (!btn) return;
              state.mode = String(btn.getAttribute("data-entra-mode") || "live");
              syncModeToggleUi();
              fetchEntraLogs();
            });
          }
          syncModeToggleUi();
        }

        const reportBtn = document.getElementById("entraLogOpenSecurityReportBtn");
        if (reportBtn && reportBtn.dataset.bound !== "1") {
          reportBtn.dataset.bound = "1";
          reportBtn.addEventListener("click", (ev) => {
            if (reportBtn.tagName !== "A") {
              ev.preventDefault();
              window.location.assign("/evidence/reports?report_id=security-posture-live");
            }
          });
        }
      }

      wireEntraLogControls();
      fetchEntraLogs();
    })();
