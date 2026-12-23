    /* ---------------- MANDATORY 35-CONTROL POLICY READINESS PANEL (SRP MODULE) ---------------- */
    (() => {
      let m35Cache = null;
      let m35Filter = "all";

      function tr(ko, en) {
        return typeof tUi === "function" ? tUi(ko, en) : ko;
      }

      function isEnglish() {
        return typeof currentLang === "function" && currentLang() === "en";
      }

      function stateBadgeMeta(state) {
        switch (String(state || "unobserved")) {
          case "active":
            return ["live", tr("정상 동작", "Active")];
          case "active_with_caveats":
            return ["sre", tr("조건부 동작", "Active w/ Caveats")];
          case "warming_up":
            return ["sre", tr("기준선 워밍업", "Warming Up")];
          case "needs_policy_configuration":
            return ["sre", tr("정책 설정 필요", "Needs Config")];
          case "degraded_telemetry_silence":
            return ["crit", tr("24h 수집 침묵", "Telemetry Silence")];
          case "disabled_by_policy":
            return ["crit", tr("정책 비활성", "Disabled by Policy")];
          default:
            return ["neutral", tr("미관측 (정상 대체 차단)", "Unobserved")];
        }
      }

      function evalStatusLabel(st) {
        switch (String(st || "unobserved")) {
          case "violated":
            return tr("위반 탐지", "Violated");
          case "compliant":
            return tr("준수(실측)", "Compliant");
          case "abstained":
            return tr("보류(Abstained)", "Abstained");
          default:
            return tr("미관측", "Unobserved");
        }
      }

      function renderAdvisories() {
        const listEl = document.getElementById("mandatory35AdvisoriesList");
        if (!listEl || !m35Cache) return;
        const advisories = Array.isArray(m35Cache.advisories) ? m35Cache.advisories : [];
        const frag = document.createDocumentFragment();
        if (advisories.length === 0) {
          frag.appendChild(
            domEl("div", {
              className: "ops-muted",
              text: tr("현재 감지된 정책·환경 비동작 권고가 없습니다.", "No policy or environment readiness advisories detected."),
            })
          );
          listEl.replaceChildren(frag);
          return;
        }
        const en = isEnglish();
        advisories.forEach((adv) => {
          const sev = String(adv.severity || "info");
          const tone = sev === "blocker" ? "crit" : sev === "warning" ? "sre" : "neutral";
          const sevLabel = sev === "blocker"
            ? tr("차단(Blocker)", "Blocker")
            : sev === "warning"
              ? tr("주의(Warning)", "Warning")
              : tr("선행조건(Info)", "Prerequisite");
          const affected = Array.isArray(adv.affected_controls) ? adv.affected_controls : [];
          const affectedPreview = affected.length > 6
            ? `${affected.slice(0, 6).join(", ")} +${affected.length - 6}`
            : affected.join(", ");
          const summary = en ? (adv.summary_en || adv.summary_ko || "") : (adv.summary_ko || adv.summary_en || "");
          const remediation = en ? (adv.remediation_en || adv.remediation_ko || "") : (adv.remediation_ko || adv.remediation_en || "");

          const row = domEl(
            "div",
            {
              className: "ops-advisory-item",
              style: "padding:10px 12px;border:1px solid var(--border-subtle,rgba(148,163,184,0.22));border-radius:8px;display:flex;flex-direction:column;gap:4px",
            },
            domEl(
              "div",
              { style: "display:flex;align-items:center;gap:8px;flex-wrap:wrap" },
              mkBadge(tone, sevLabel, true),
              domEl("span", { className: "ops-mono", style: "font-size:12px;font-weight:600", text: String(adv.policy_key || adv.code || "-") }),
              affectedPreview
                ? domEl("span", { className: "ops-muted ops-mono", style: "font-size:11px", text: `[${affectedPreview}]` })
                : null
            ),
            domEl("div", { style: "font-size:13px", text: summary }),
            domEl("div", {
              className: "ops-muted",
              style: "font-size:12px",
              text: `${tr("조치", "Action")}: ${remediation}`,
            })
          );
          frag.appendChild(row);
        });
        listEl.replaceChildren(frag);
      }

      function renderControls() {
        const tbody = document.getElementById("mandatory35ControlsBody");
        if (!tbody || !m35Cache) return;
        const controls = Array.isArray(m35Cache.controls) ? m35Cache.controls : [];
        const filtered = controls.filter((c) => {
          if (m35Filter === "all") return true;
          return String(c.operational_state || "unobserved") === m35Filter;
        });
        const frag = document.createDocumentFragment();
        if (filtered.length === 0) {
          frag.appendChild(
            domEl(
              "tr",
              null,
              domEl("td", {
                colSpan: 5,
                className: "ops-muted",
                text: tr("선택한 필터에 해당하는 필수 관제 통제가 없습니다.", "No mandatory controls match the selected filter."),
              })
            )
          );
          tbody.replaceChildren(frag);
          return;
        }
        const en = isEnglish();
        filtered.forEach((c) => {
          const [tone, label] = stateBadgeMeta(c.operational_state);
          const advCodes = Array.isArray(c.advisory_codes) ? c.advisory_codes : [];
          const prereqs = en
            ? (Array.isArray(c.external_prerequisites_en) ? c.external_prerequisites_en : [])
            : (Array.isArray(c.external_prerequisites_ko) ? c.external_prerequisites_ko : []);
          const trEl = domEl(
            "tr",
            null,
            domEl("td", { className: "ops-mono", text: String(c.control_id || "-") }),
            domEl("td", null, mkBadge(tone, label, true)),
            domEl("td", { className: "ops-muted", text: evalStatusLabel(c.evaluation_status) }),
            domEl("td", {
              className: "ops-mono ops-muted",
              style: "font-size:11px",
              text: advCodes.length ? advCodes.join(", ") : "-",
            }),
            domEl("td", {
              className: "ops-muted",
              style: "font-size:12px",
              text: prereqs.length ? prereqs.join(" · ") : "-",
            })
          );
          frag.appendChild(trEl);
        });
        tbody.replaceChildren(frag);
      }

      function overallStatusMeta(st) {
        switch (String(st || "unobserved")) {
          case "healthy_with_prerequisites_verified":
            return ["live", tr("준비 완료(선행조건 확인 필요)", "Verified (Check Prereqs)")];
          case "disabled_by_policy":
            return ["crit", tr("정책 비활성화", "Disabled by Policy")];
          case "policy_load_failed":
            return ["crit", tr("정책 로드 실패", "Policy Load Failed")];
          case "degraded_telemetry_silence":
            return ["crit", tr("24h 수집 침묵", "Telemetry Silence")];
          case "degraded_persistence":
            return ["sre", tr("영속 저장소 저하", "Persistence Degraded")];
          case "blocked_by_configuration":
            return ["crit", tr("필수 설정 차단(Blocker)", "Blocked by Config")];
          case "needs_configuration":
            return ["sre", tr("정책·허용목록 설정 필요", "Needs Configuration")];
          case "warming_up_or_partial":
            return ["sre", tr("워밍업·부분 관측", "Warming Up / Partial")];
          case "offline_catalog_only":
            return ["neutral", tr("오프라인 카탈로그", "Offline Catalog Only")];
          default:
            return ["neutral", tr("미관측", "Unobserved")];
        }
      }

      function renderSummaryBadges() {
        const badges = document.getElementById("mandatory35SummaryBadges");
        if (!badges || !m35Cache) return;
        const data = m35Cache;
        const live = Boolean(data.live_observer_connected);
        const [stTone, stLabel] = overallStatusMeta(data.overall_status);
        badges.replaceChildren(
          mkBadge(stTone, stLabel, true),
          mkBadge(live ? "live" : "neutral", live ? tr("실시간 옵저버 연결", "Live Observer") : tr("오프라인 카탈로그", "Offline Catalog"), true),
          mkBadge("neutral", `${tr("전체", "Total")} ${data.total_controls_registered ?? 35}`, false),
          mkBadge((data.blocker_count ?? 0) > 0 ? "crit" : "live", `${tr("차단", "Blockers")} ${data.blocker_count ?? 0}`, true),
          mkBadge((data.warning_count ?? 0) > 0 ? "sre" : "live", `${tr("주의", "Warnings")} ${data.warning_count ?? 0}`, true),
          mkBadge("sre", `${tr("설정필요", "Needs Config")} ${data.needs_configuration_count ?? 0}`, false),
          mkBadge("neutral", `${tr("미관측", "Unobserved")} ${data.unobserved_count ?? 0}`, false)
        );
      }

      function wireFilters() {
        const wrap = document.getElementById("mandatory35Filters");
        if (wrap && wrap.dataset.bound !== "1") {
          wrap.dataset.bound = "1";
          wrap.addEventListener("click", (ev) => {
            const btn = ev.target && ev.target.closest ? ev.target.closest("[data-m35-filter]") : null;
            if (!btn) return;
            m35Filter = String(btn.getAttribute("data-m35-filter") || "all");
            wrap.querySelectorAll("[data-m35-filter]").forEach((el) => {
              el.classList.toggle("is-active", el === btn);
            });
            renderControls();
          });
        }
        const refreshBtn = document.getElementById("mandatory35RefreshBtn");
        if (refreshBtn && refreshBtn.dataset.bound !== "1") {
          refreshBtn.dataset.bound = "1";
          refreshBtn.addEventListener("click", () => {
            hydrateMandatory35Readiness();
          });
        }
      }

      function rerenderAll() {
        const refreshBtn = document.getElementById("mandatory35RefreshBtn");
        if (refreshBtn) {
          refreshBtn.textContent = tr("새로고침", "Refresh");
        }
        if (!m35Cache) return;
        renderSummaryBadges();
        renderAdvisories();
        renderControls();
      }

      async function hydrateMandatory35Readiness() {
        const tbody = document.getElementById("mandatory35ControlsBody");
        const badges = document.getElementById("mandatory35SummaryBadges");
        if (!tbody || !badges) return;
        wireFilters();
        try {
          const res = await fetch("/api/v1/operations/mandatory-monitoring-readiness", { credentials: "same-origin" });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          m35Cache = data;
          rerenderAll();
        } catch (_err) {
          badges.replaceChildren(mkBadge("crit", tr("필수 35개 준비도 조회 불가", "Readiness Unavailable"), true));
          tbody.replaceChildren(
            domEl(
              "tr",
              null,
              domEl("td", {
                colSpan: 5,
                className: "ops-muted",
                text: tr(
                  "필수 35개 보안 관제 준비도 API 조회에 실패했습니다. 네트워크 또는 Control Plane 상태를 확인한 뒤 새로고침하세요.",
                  "Failed to load Mandatory 35-Control Readiness API. Verify Control Plane connectivity and refresh."
                ),
              })
            )
          );
        }
      }

      window.addEventListener("fdai:locale-change", rerenderAll);
      window.addEventListener("fdai:panelchange", (ev) => {
        if (!ev || !ev.detail || ev.detail.panelId === "detection-readiness") {
          hydrateMandatory35Readiness();
        }
      });

      hydrateMandatory35Readiness();
    })();
