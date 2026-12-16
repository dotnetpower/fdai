    /* ---------------- ENTRA ID SIGN-IN & DIRECTORY AUDIT MONITOR (SRP MODULE) ---------------- */
    (() => {
      const CATEGORY_LABELS = {
        password_spray: ["패스워드 스프레이", "Password Spray"],
        impossible_travel: ["불가능한 이동", "Impossible Travel"],
        mfa_fatigue: ["MFA 피로 공격", "MFA Fatigue"],
        revoked_sp_secret: ["폐기·만료 SP 시크릿", "Revoked/Expired SP Secret"],
        legacy_auth: ["레거시 인증 프로토콜", "Legacy Auth Protocol"],
        ca_block_burst: ["조건부 액세스 차단 급증", "CA Block Burst"],
        high_risk_signin: ["고위험 로그인", "High-Risk Sign-In"],
        privileged_role_change: ["특권 역할 변경", "Privileged Role Change"],
        app_credential_change: ["앱·SP 자격 증명 변경", "App/SP Credential Change"],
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

      const state = {
        mode: "live",
        plane: "all",
        severity: "all",
        window: "7d",
        loading: false,
        snapshot: null,
      };

      function tr(ko, en) {
        return typeof tUi === "function" ? tUi(ko, en) : ko;
      }

      function isEnLocale() {
        return Boolean(
          window.fdaiV4I18n &&
            typeof window.fdaiV4I18n.isEn === "function" &&
            window.fdaiV4I18n.isEn()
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
            label: tr("권한·앱 시크릿 변경", "Role & App Secret Changes"),
            value: unmeasured ? "-" : String(privAndSpTotal),
            sub: unmeasured
              ? tr("미측정 상태", "Not measured")
              : `${tr("역할", "Roles")} ${Number(sum.privileged_role_changes || 0)} · ${tr("시크릿", "Secrets")} ${Number(sum.app_credential_changes || 0) + Number(sum.revoked_sp_secret_hits || 0)}`,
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
        rows.forEach((r) => {
          const total = Number(r.total_events || 0);
          const highRisk = Number(r.high_risk_events || 0);
          const auditChg = Number(r.audit_changes || 0);
          const pct = Math.max(6, Math.round((total / maxTotal) * 100));
          const isSpike = Boolean(r.spike_flag);
          const barColor = isSpike
            ? "var(--sig-sec, #e11d48)"
            : highRisk > 0
              ? "var(--sig-human, #d97706)"
              : "var(--sig-live, #10b981)";

          const rowEl = domEl(
            "div",
            {
              style: "display:grid;grid-template-columns:86px 1fr auto;align-items:center;gap:10px;padding:5px 0;",
            },
            domEl("span", { className: "ops-mono ops-muted", style: "font-size:12px;", text: String(r.date || "-") }),
            domEl(
              "div",
              {
                style: "height:8px;border-radius:999px;background:var(--cs-border, rgba(148,163,184,0.18));overflow:hidden;",
              },
              domEl("div", {
                style: `height:100%;width:${pct}%;border-radius:999px;background:${barColor};`,
              })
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

      function renderSignalsTable(data) {
        const tbody = document.getElementById("entraLogSignalsBody");
        if (!tbody) return;
        const rows = Array.isArray(data.recent_signals) ? data.recent_signals : [];
        const frag = document.createDocumentFragment();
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
          return;
        }

        rows.forEach((sig) => {
          const sev = severityMeta(sig.severity);
          const actorText = sig.ip_hmac && sig.ip_hmac !== "ip_unknown"
            ? `${sig.actor_hmac || "-"} · ${sig.ip_hmac}`
            : String(sig.actor_hmac || "-");
          const catText = sig.mitre_technique
            ? `${categoryLabel(sig.category)} (${sig.mitre_technique})`
            : categoryLabel(sig.category);

          const trEl = domEl(
            "tr",
            null,
            domEl("td", { className: "ops-mono ops-muted", text: fmtTimestamp(sig.timestamp_utc) }),
            domEl("td", null, mkBadge(sig.plane === "entra_audit" ? "human" : "neutral", planeLabel(sig.plane), false)),
            domEl("td", { text: catText }),
            domEl("td", null, mkBadge(sev.tone, sev.label, true)),
            domEl("td", { className: "ops-mono", text: actorText }),
            domEl("td", { text: pickBilingual(sig.summary_ko, sig.summary_en) }),
            domEl("td", { className: "ops-muted", text: pickBilingual(sig.recommended_action_ko, sig.recommended_action_en) })
          );
          frag.appendChild(trEl);
        });
        tbody.replaceChildren(frag);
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
          actors.forEach((a) => {
            const planes = Array.isArray(a.planes) ? a.planes.map(planeLabel).join(" · ") : "-";
            actorBox.appendChild(
              domEl(
                "div",
                {
                  style: "display:flex;align-items:center;justify-content:space-between;gap:8px;padding:6px 0;border-top:1px solid var(--cs-border, rgba(148,163,184,0.14));",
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
          spList.forEach((sp) => {
            const sev = severityMeta(sp.severity);
            const errSuffix = sp.error_code != null ? ` (${sp.error_code})` : "";
            spBox.appendChild(
              domEl(
                "div",
                {
                  style: "padding:7px 0;border-top:1px solid var(--cs-border, rgba(148,163,184,0.14));",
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
                  text: pickBilingual(sp.recommendation_ko, sp.recommendation_en),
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
          const res = await fetch(`/api/v4/operations/entra-logs?${params.toString()}`, {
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
          const res = await fetch("/api/v4/operations/entra-logs/refresh", {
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
            fetchEntraLogs();
          });
        } else {
          el.addEventListener("click", (ev) => {
            const btn = ev.target && ev.target.closest ? ev.target.closest(`[${attrName}]`) : null;
            if (!btn) return;
            state[stateKey] = String(btn.getAttribute(attrName) || "all");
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
