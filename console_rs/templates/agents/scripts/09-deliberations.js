    // Off-Path Autonomous Pantheon Deliberations & @Mention Thread Workbench (DOM API only)
    const DELIB_CADENCE_META = {
      morning: { ko: "오전 토론", en: "Morning Standup", tone: "live" },
      weekly: { ko: "주간 토론", en: "Weekly Review", tone: "sre" },
      monthly: { ko: "월간 토론", en: "Monthly Strategy", tone: "neutral" },
      situational: { ko: "상황 대응", en: "Situational", tone: "human" },
      calibration: { ko: "예산 실측", en: "Calibration", tone: "neutral" }
    };
    const DELIB_CATEGORY_META = {
      security: { ko: "보안 · 취약점", en: "Security & Hardening" },
      resilience: { ko: "안정성 · 신뢰성", en: "Resilience & Reliability" },
      cost: { ko: "비용 · FinOps", en: "Cost & FinOps" },
      distillation: { ko: "문서 증류", en: "Knowledge Distillation" },
      improvement: { ko: "기능 · 규칙 개선", en: "FDAI Improvement" }
    };
    const DELIB_TURN_KIND_META = {
      opening: { ko: "오프닝 브리핑", en: "Opening Brief" },
      position: { ko: "입장 · 분석", en: "Position & Analysis" },
      proposal: { ko: "분석 · 제안", en: "Analysis & Proposal" },
      analysis: { ko: "근거 분석", en: "Evidence Analysis" },
      mention_request: { ko: "@멘션 요청", en: "@Mention Request" },
      mention_response: { ko: "@멘션 응답", en: "@Mention Response" },
      critique: { ko: "교차 검토 · 반론", en: "Cross-Check & Critique" },
      challenge: { ko: "교차 검토", en: "Cross-Check" },
      summary: { ko: "Bragi 요약", en: "Bragi Summary" }
    };

    function delibIsEn() {
      return !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    }

    function delibPickBi(koVal, enVal) {
      if (delibIsEn()) return enVal || koVal || "";
      return koVal || enVal || "";
    }

    function delibPad2(n) {
      return String(Math.max(0, Number(n) || 0)).padStart(2, "0");
    }

    function delibParseHm(str, defH, defM) {
      const m = /^(\d{1,2}):(\d{2})$/.exec(String(str || "").trim());
      if (!m) return { hour: defH, minute: defM };
      return {
        hour: Math.min(23, Math.max(0, Number(m[1]))),
        minute: Math.min(59, Math.max(0, Number(m[2])))
      };
    }

    function delibFmtUsd(microusd) {
      if (typeof microusd !== "number" || !Number.isFinite(microusd)) return "";
      const usd = microusd / 1_000_000;
      if (usd < 0.001) return `$${usd.toFixed(5)}`;
      if (usd < 0.01) return `$${usd.toFixed(4)}`;
      return `$${usd.toFixed(3)}`;
    }

    function delibShortModel(model) {
      const m = String(model || "").trim();
      if (!m || m === "t0-deterministic-grounded" || m === "deterministic-fallback") {
        return delibT("결정론 규칙", "Deterministic T0");
      }
      if (m === "sample-preview") return delibT("표본 미리보기", "Sample");
      return m.replace(/-202\d-\d{2}-\d{2}$/, "");
    }

    const DELIB_RULE_LABELS = {
      "object-storage.private-endpoint.required": {
        ko: "스토리지 Private Endpoint 미설정",
        en: "Storage Private Endpoint Missing"
      },
      "compute.vm.managed-identity.assigned": {
        ko: "VM 관리 ID(Managed Identity) 미할당",
        en: "VM Managed Identity Unassigned"
      },
      "postgres.ha.zone-redundant": {
        ko: "PostgreSQL 영역 중복 고가용성(HA) 미구성",
        en: "PostgreSQL Zone-Redundant HA Unconfigured"
      },
      "network.nsg.public-ssh-blocked": {
        ko: "NSG 외부 SSH/관리 포트 노출 점검",
        en: "NSG Public Management Port Exposure"
      }
    };

    const DELIB_INTENT_LABELS = {
      rego_defense_coverage: { ko: "보안 규칙 차단 범위 확인", en: "Rule defense coverage check" },
      blast_radius_dependencies: { ko: "변경 영향 범위 확인", en: "Dependency impact check" },
      scale_in_cost_impact: { ko: "스케일인 비용 영향 확인", en: "Scale-in cost impact check" },
      cost_impact_check: { ko: "비용·예약 영향 확인", en: "Cost & RI impact check" },
      rollback_safety_check: { ko: "롤백 안전성 확인", en: "Rollback safety check" },
      runbook_distillation: { ko: "운영 런북 정리 확인", en: "Runbook distillation check" },
      abstain_pattern_review: { ko: "보류 패턴 개선 검토", en: "Abstention pattern review" },
      slo_headroom_check: { ko: "가용성 여력 확인", en: "SLO headroom check" }
    };

    function humanizeDelibMentionIntent(intent) {
      const key = String(intent || "").trim();
      if (!key) return "";
      const hit = DELIB_INTENT_LABELS[key];
      if (hit) return delibT(hit.ko, hit.en);
      return key.replace(/_/g, " ");
    }

    function humanizeDelibEvidenceRef(raw) {
      const s = String(raw || "").trim();
      if (!s) return { title: delibT("운영 관측 항목", "Observed item"), detail: "", raw: s };
      const cleanTarget = (t) => {
        if (typeof formatHumanActivityTarget === "function") return formatHumanActivityTarget(t);
        const m = String(t || "").match(/^([a-z0-9._-]+?)[-_][0-9a-f]{16,}$/i);
        return m ? m[1] : String(t || "");
      };
      const lookupRule = (ruleId) => {
        const hit = DELIB_RULE_LABELS[ruleId];
        if (hit) return delibT(hit.ko, hit.en);
        if (H && typeof H.ruleId === "function") {
          const hr = H.ruleId(ruleId);
          if (hr && hr !== ruleId) return hr;
        }
        return ruleId.replace(/[._-]+/g, " ");
      };

      if (s.startsWith("finding:")) {
        const parts = s.split(":");
        const ruleId = parts[1] || "";
        const target = parts.slice(2).join(":");
        return {
          title: lookupRule(ruleId),
          detail: target ? delibT(`대상: ${cleanTarget(target)}`, `Target: ${cleanTarget(target)}`) : "",
          raw: s
        };
      }
      const invM = /^inventory:resources=(\d+)$/.exec(s);
      if (invM) {
        const cnt = Number(invM[1]);
        return {
          title: delibT("실시간 관측 Azure 리소스", "Observed Azure Resources"),
          detail: delibT(`총 ${delibFmtNum(cnt)}개`, `${delibFmtNum(cnt)} resources`),
          raw: s
        };
      }
      if (s.startsWith("scope:")) {
        return {
          title: delibT("점검 대상 범위", "Inspection Scope"),
          detail: s.slice(6),
          raw: s
        };
      }
      if (s.startsWith("metric:")) {
        return {
          title: delibT("수집 성능 지표", "Telemetry Metric"),
          detail: s.slice(7),
          raw: s
        };
      }
      if (s.startsWith("finops:")) {
        return {
          title: delibT("비용 · 예약 현황", "Cost & RI Data"),
          detail: s.slice(7),
          raw: s
        };
      }
      if (s.startsWith("slo:")) {
        return {
          title: delibT("가용성 목표 기준", "Availability SLO"),
          detail: s.slice(4),
          raw: s
        };
      }
      if (DELIB_RULE_LABELS[s]) {
        return {
          title: lookupRule(s),
          detail: delibT("보안·운영 정책 규칙", "Policy rule"),
          raw: s
        };
      }
      return {
        title: cleanTarget(s),
        detail: delibT("연결된 운영 항목", "Linked operational item"),
        raw: s
      };
    }

    function createDelibEvidenceCardEl(rawRef) {
      const info = humanizeDelibEvidenceRef(rawRef);
      const row = document.createElement("div");
      row.className = "cs-delib-ev-card";
      if (info.raw) row.setAttribute("data-ut-title", info.raw);
      const titleEl = document.createElement("strong");
      titleEl.textContent = info.title;
      row.appendChild(titleEl);
      if (info.detail) {
        const detEl = document.createElement("span");
        detEl.textContent = info.detail;
        row.appendChild(detEl);
      }
      return row;
    }

    function buildFullPromptPlainText(session) {
      if (!session) return "";
      const turns = Array.isArray(session.turns) ? session.turns : [];
      const lines = [
        `# ${delibPickBi(session.title_ko, session.title_en) || session.id}`,
        `Model: ${session.model_used || "t0-deterministic-grounded"} | Input: ${session.prompt_tokens || 0} | Output: ${session.completion_tokens || 0} | Total: ${session.total_tokens || 0}`,
        ""
      ];
      turns.forEach((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        if (!pa && pTok === 0 && cTok === 0) return;
        const disp = (Number(t.turn_index) || 0) + 1;
        const model = (pa && pa.model) || session.model_used || "deterministic";
        lines.push(`=== Turn #${disp} · ${t.speaker_agent} (${t.turn_kind}) | Model: ${model} | In: ${pTok} / Out: ${cTok} / Total: ${pTok + cTok} ===`);
        if (pa && pa.captured) {
          lines.push("[SYSTEM PROMPT]");
          lines.push(String(pa.system_prompt || ""));
          lines.push("[USER PROMPT]");
          lines.push(String(pa.user_prompt || ""));
        } else {
          lines.push("[INPUT FACTS SNAPSHOT (legacy turn before verbatim prompt capture)]");
          lines.push(JSON.stringify(t.fact_snapshot || {}, null, 2));
        }
        lines.push("");
      });
      return lines.join("\n");
    }

    function renderDelibPromptInspector(session, focusTurnIdx) {
      const metaEl = document.getElementById("delibPromptMeta");
      const listEl = document.getElementById("delibPromptList");
      delibClearEl(metaEl);
      delibClearEl(listEl);
      if (!session || !listEl) {
        if (listEl) {
          const empty = document.createElement("div");
          empty.className = "delib-help-note";
          empty.textContent = delibT("먼저 좌측에서 토론 세션을 선택해 주세요.", "Select a deliberation session first.");
          listEl.appendChild(empty);
        }
        return;
      }

      const turns = Array.isArray(session.turns) ? session.turns : [];
      if (metaEl) {
        const mPill = document.createElement("span");
        mPill.className = "cs-delib-model-pill";
        mPill.textContent = session.model_used || delibT("결정론 규칙", "Deterministic");
        metaEl.appendChild(mPill);

        const tokSpan = document.createElement("span");
        tokSpan.textContent = delibT(
          `입력 ${delibFmtNum(session.prompt_tokens || 0)} · 출력 ${delibFmtNum(session.completion_tokens || 0)} · 합계 ${delibFmtNum(session.total_tokens || 0)} 토큰`,
          `Input ${delibFmtNum(session.prompt_tokens || 0)} · Output ${delibFmtNum(session.completion_tokens || 0)} · Total ${delibFmtNum(session.total_tokens || 0)} tok`
        );
        metaEl.appendChild(tokSpan);
      }

      const promptTurns = turns.filter((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        return !!(pa || (Number(t.prompt_tokens) || 0) > 0 || (Number(t.completion_tokens) || 0) > 0);
      });

      if (promptTurns.length === 0) {
        const empty = document.createElement("div");
        empty.className = "delib-help-note";
        empty.textContent = delibT(
          "이 토론은 LLM을 호출하지 않고 결정론 규칙(0 토큰)으로만 완료되었습니다.",
          "This deliberation completed via deterministic rules (0 LLM tokens)."
        );
        listEl.appendChild(empty);
        return;
      }

      promptTurns.forEach((t) => {
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        const disp = (Number(t.turn_index) || 0) + 1;
        const isFocus = focusTurnIdx != null && Number(t.turn_index) === Number(focusTurnIdx);

        const card = document.createElement("article");
        card.className = `delib-prompt-card${isFocus ? " is-focus-turn" : ""}`;
        card.id = `delibPromptCard-${t.turn_index}`;

        const head = document.createElement("div");
        head.className = "delib-prompt-card-head";

        const left = document.createElement("div");
        left.className = "cs-delib-tok-pills";
        const sp = document.createElement("strong");
        sp.style.color = "var(--cs-text)";
        sp.textContent = `#${disp} · ${t.speaker_agent} (${delibTurnKindLabel(t.turn_kind)})`;
        left.appendChild(sp);

        const mp = document.createElement("span");
        mp.className = "cs-delib-model-pill";
        mp.textContent = delibShortModel((pa && pa.model) || session.model_used);
        left.appendChild(mp);

        const tk = document.createElement("span");
        tk.textContent = delibT(
          `입력 ${delibFmtNum(pTok)} · 출력 ${delibFmtNum(cTok)} · 합계 ${delibFmtNum(pTok + cTok)}`,
          `In ${delibFmtNum(pTok)} · Out ${delibFmtNum(cTok)} · Total ${delibFmtNum(pTok + cTok)}`
        );
        left.appendChild(tk);
        head.appendChild(left);

        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.className = "cs-btn cs-btn-sm";
        copyBtn.textContent = delibT("복사", "Copy");
        copyBtn.addEventListener("click", () => {
          const textToCopy = pa && pa.captured
            ? `[SYSTEM]\n${pa.system_prompt || ""}\n\n[USER]\n${pa.user_prompt || ""}`
            : JSON.stringify(t.fact_snapshot || {}, null, 2);
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(textToCopy).catch(() => {});
          }
          showLocalToast(delibT(`#${disp} 프롬프트가 복사되었습니다.`, `Copied prompt for turn #${disp}.`));
        });
        head.appendChild(copyBtn);
        card.appendChild(head);

        if (pa && pa.captured) {
          const sysLbl = document.createElement("p");
          sysLbl.className = "delib-prompt-label";
          sysLbl.textContent = delibT("System 프롬프트 (역할·안전 규칙)", "System Prompt (Role & Safety Rules)");
          card.appendChild(sysLbl);

          const sysPre = document.createElement("pre");
          sysPre.className = "delib-prompt-pre";
          sysPre.textContent = String(pa.system_prompt || "");
          card.appendChild(sysPre);

          const usrLbl = document.createElement("p");
          usrLbl.className = "delib-prompt-label";
          usrLbl.textContent = delibT("User 프롬프트 (실측 데이터·토론 초안)", "User Prompt (Measured Facts & Draft)");
          card.appendChild(usrLbl);

          const usrPre = document.createElement("pre");
          usrPre.className = "delib-prompt-pre";
          usrPre.textContent = String(pa.user_prompt || "");
          card.appendChild(usrPre);
        } else {
          const note = document.createElement("p");
          note.className = "delib-help-note";
          note.textContent = delibT(
            "프롬프트 원문 저장 기능 이전 기록입니다. 이 턴에 전달된 실측 입력 데이터(fact_snapshot) 원문을 표시합니다. 새 토론을 1회 실행하면 System·User 전체 프롬프트 원문이 자동 저장됩니다.",
            "Recorded prior to verbatim prompt capture. Showing the exact measured input facts snapshot; new deliberations automatically capture full System & User prompts."
          );
          card.appendChild(note);

          const factPre = document.createElement("pre");
          factPre.className = "delib-prompt-pre";
          factPre.textContent = JSON.stringify(t.fact_snapshot || {}, null, 2);
          card.appendChild(factPre);
        }

        listEl.appendChild(card);
      });

      if (focusTurnIdx != null) {
        setTimeout(() => {
          const el = document.getElementById(`delibPromptCard-${focusTurnIdx}`);
          if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
        }, 60);
      }
    }

    function delibT(ko, en) {
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
        return window.fdaiV4I18n.t(ko, en);
      }
      return ko;
    }

    function delibFmtNum(n) {
      if (typeof n !== "number" || !Number.isFinite(n)) return "—";
      return n.toLocaleString();
    }

    function delibCadLabel(cad) {
      const m = DELIB_CADENCE_META[cad];
      return m ? delibT(m.ko, m.en) : String(cad || "—");
    }

    function delibCatLabel(cat) {
      const m = DELIB_CATEGORY_META[cat];
      return m ? delibT(m.ko, m.en) : String(cat || "—");
    }

    function delibTurnKindLabel(kind) {
      const m = DELIB_TURN_KIND_META[kind];
      return m ? delibT(m.ko, m.en) : String(kind || "");
    }

    function normalizeDelibTargetRoute(raw) {
      const s = String(raw || "").trim();
      if (!s || !s.startsWith("/") || s.startsWith("//") || s.includes("#tab=")) return "";
      if (s === "/governance/approvals" || s.startsWith("/governance/approvals?")) {
        return s.replace("/governance/approvals", "/operations/hil-queue");
      }
      if (s === "/agents/deliberations" || s.startsWith("/agents/deliberations?")) {
        return "/agents/agent-activity?view=deliberations";
      }
      return s;
    }

    function delibBuildSampleData() {
      const nowIso = new Date().toISOString();
      const s1 = {
        id: "sample-delib-cost-01",
        title_ko: "[주간 토론] 스케일인 후보 및 PostgreSQL HA 비용·신뢰성 균형 검토 (Sample)",
        title_en: "[Weekly Review] Scale-in Candidates & PostgreSQL HA Cost-Reliability Tradeoff (Sample)",
        cadence: "weekly",
        category: "cost",
        trigger_kind: "sample",
        status: "completed",
        consensus_state: "aligned",
        model_used: "sample-preview",
        moderator_agent: "Odin",
        participants: ["Odin", "Freyr", "Njord", "Heimdall", "Bragi"],
        mentioned_agents: ["Njord"],
        summary_ko: "Freyr가 유휴 워크로드 스케일인 후보를 검토하던 중 Odin 중재로 @Njord에게 월간 비용 절감 추정치와 예약 인스턴스 영향을 조회하고, Heimdall과 HA 여력을 교차 확인했습니다. 모든 권고는 읽기 전용 초안이며 운영자 승인 전 자동 실행되지 않습니다.",
        summary_en: "While reviewing scale-in candidates, Freyr requested monthly cost and RI impact via Odin-mediated @Njord mention and cross-checked HA headroom with Heimdall. All recommendations remain read-only drafts.",
        evidence_refs: ["inventory:aks-nodepool", "metric:cpu-p95-7d", "slo:availability-99.9"],
        artifacts: [
          {
            kind: "approval_draft",
            title_ko: "용량 적정화 사전 검증 초안 (Var 검토)",
            title_en: "Capacity Right-Sizing Preflight Draft (Var Review)",
            detail_ko: "읽기 전용 분석 초안입니다. 운영자 명시 승인 전 실행되지 않습니다.",
            detail_en: "Read-only draft derived from deliberation. Never executes without human approval.",
            target_agent: "Var",
            target_route: "/operations/hil-queue",
            read_only_draft: true
          }
        ],
        prompt_tokens: 0,
        completion_tokens: 0,
        total_tokens: 0,
        cost_microusd: 0,
        mention_count: 1,
        round_count: 3,
        duration_ms: 42,
        created_at: nowIso,
        completed_at: nowIso,
        turns: [
          {
            turn_index: 0,
            round_no: 1,
            speaker_agent: "Odin",
            turn_kind: "opening",
            reply_to_turn: null,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "주간 토론을 개시합니다. 읽기 전용 오프패스 경계 내에서 스케일인 후보와 비용·안정성 균형을 검토합니다. 모든 @멘션은 Odin 중재를 통해 1-hop 사실 조회로 제한합니다.",
            body_en: "Opening Weekly Review under strict read-only off-path boundaries. All @mentions are Odin-mediated 1-hop fact queries.",
            evidence_refs: ["scope:sample-subscription"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 1,
            round_no: 2,
            speaker_agent: "Freyr",
            turn_kind: "mention_request",
            reply_to_turn: 0,
            mentioned_agent: "Njord",
            mention_intent: "scale_in_cost_impact",
            body_ko: "최근 7일간 저사용 워커 노드 2대가 스케일인 후보로 식별되었습니다. @Njord 에게 현재 SKU 기준 예상 월간 절감액과 예약 인스턴스(RI) 영향을 사실 조회 요청합니다.",
            body_en: "Two low-utilization worker nodes surfaced over 7 days. Requesting @Njord for SKU-grounded monthly savings and RI impact.",
            evidence_refs: ["metric:cpu-p95-7d", "inventory:aks-nodepool"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 2,
            round_no: 2,
            speaker_agent: "Njord",
            turn_kind: "mention_response",
            reply_to_turn: 1,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "[Odin 중재 @Njord 응답] 해당 노드풀은 종량제(Pay-As-You-Go) 비중이 65%로 1대 축소 시 약 14~18% 절감이 예상되며 RI 약정 침해는 없습니다. 단, 최종 축소 전 Heimdall의 피크 슬롯 여력 확인이 선행되어야 합니다.",
            body_en: "[Odin-mediated @Njord response] Node pool is 65% PAYG; scaling down 1 node yields ~14-18% savings with no RI penalty. Confirm peak headroom with Heimdall first.",
            evidence_refs: ["finops:payg-ratio", "finops:ri-coverage"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 3,
            round_no: 3,
            speaker_agent: "Heimdall",
            turn_kind: "critique",
            reply_to_turn: 2,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "피크 트래픽(평일 09:00~11:00) 기준 최소 가용성 2노드 유지가 필요합니다. 1노드 축소는 야간 배치 외 시간대 드라이런 및 롤백 조건 확정 후 Var 승인을 거쳐 진행할 것을 권고합니다.",
            body_en: "Peak weekday window (09:00-11:00) requires >=2 active nodes. Recommend dry-run + rollback criteria and Var approval before any change.",
            evidence_refs: ["slo:availability-99.9"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          },
          {
            turn_index: 4,
            round_no: 3,
            speaker_agent: "Bragi",
            turn_kind: "summary",
            reply_to_turn: 3,
            mentioned_agent: "",
            mention_intent: "",
            body_ko: "Freyr가 유휴 워크로드 스케일인 후보를 검토하던 중 Odin 중재로 @Njord에게 월간 비용 절감 추정치와 예약 인스턴스 영향을 조회하고, Heimdall과 HA 여력을 교차 확인했습니다.",
            body_en: "While reviewing scale-in candidates, Freyr queried @Njord via Odin mediation and cross-checked HA headroom with Heimdall.",
            evidence_refs: ["delib-draft://cost/scale-in-review"],
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: nowIso
          }
        ]
      };
      return { sessions: [s1], details: { [s1.id]: s1 } };
    }

    function delibClearEl(el) {
      if (!el) return;
      while (el.firstChild) el.removeChild(el.firstChild);
    }

    function delibMakeBadge(text, tone) {
      const sp = document.createElement("span");
      sp.className = `cs-badge tone-${tone || "neutral"}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      sp.appendChild(dot);
      sp.appendChild(document.createTextNode(text));
      return sp;
    }

    function renderDelibPolicyAndBudget() {
      const pill = document.getElementById("delibBudgetPill");
      const usage = delibState.usage;
      const policy = delibState.policy;
      const budget = policy && policy.budget ? policy.budget : null;
      const presets = delibState.presets || (delibState.calibration && delibState.calibration.presets) || null;

      if (pill) {
        delibClearEl(pill);
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        pill.appendChild(dot);
        if (!isLiveModeNow()) {
          pill.className = "cs-badge tone-human";
          pill.appendChild(document.createTextNode(delibT("Sample 미리보기", "Sample Preview")));
        } else if (usage && budget) {
          const cap = Number(budget.monthly_token_cap) || 0;
          const used = Number(usage.monthly_tokens) || 0;
          const pct = cap > 0 ? Math.min(100, Math.round((used / cap) * 100)) : 0;
          pill.className = pct >= 85 ? "cs-badge tone-human" : "cs-badge tone-live";
          pill.appendChild(document.createTextNode(
            delibT(
              `월간 예산 ${delibFmtNum(used)} / ${delibFmtNum(cap)} (${pct}%)`,
              `Monthly Budget ${delibFmtNum(used)} / ${delibFmtNum(cap)} (${pct}%)`
            )
          ));
        } else {
          pill.className = "cs-badge tone-neutral";
          pill.appendChild(document.createTextNode(delibT("토큰 예산 미측정", "Budget Not Measured")));
        }
      }

      if (policy && !delibState.policyDirty) {
        const setChk = (id, v) => { const el = document.getElementById(id); if (el) el.checked = !!v; };
        const setVal = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.value = String(v); };
        setChk("delibPolEnabled", policy.enabled);
        setChk("delibPolMentionsEn", !policy.mentions || policy.mentions.enabled !== false);
        if (policy.cadences) {
          if (policy.cadences.morning) {
            const m = policy.cadences.morning;
            setChk("delibCadMorningEn", m.enabled);
            setVal("delibCadMorningTime", `${delibPad2(m.hour ?? 9)}:${delibPad2(m.minute ?? 0)}`);
          }
          if (policy.cadences.weekly) {
            const w = policy.cadences.weekly;
            setChk("delibCadWeeklyEn", w.enabled);
            setVal("delibCadWeeklyDay", (w.weekday === 0 ? 7 : w.weekday) ?? 1);
            setVal("delibCadWeeklyTime", `${delibPad2(w.hour ?? 10)}:${delibPad2(w.minute ?? 0)}`);
          }
          if (policy.cadences.monthly) {
            const mo = policy.cadences.monthly;
            setChk("delibCadMonthlyEn", mo.enabled);
            setVal("delibCadMonthlyDay", mo.day ?? 1);
            setVal("delibCadMonthlyTime", `${delibPad2(mo.hour ?? 10)}:${delibPad2(mo.minute ?? 0)}`);
          }
          if (policy.cadences.situational) {
            const s = policy.cadences.situational;
            setChk("delibCadSitEn", s.enabled);
            setVal("delibCadSitWait", s.unanswered_wait_minutes ?? 15);
            setVal("delibCadSitCooldown", s.cooldown_minutes ?? 60);
          }
        }
        const catMap = policy.categories || {};
        document.querySelectorAll("[data-delib-cat]").forEach((cb) => {
          const k = cb.getAttribute("data-delib-cat");
          cb.checked = catMap[k] !== false;
        });
        setVal("delibPolFocusNote", policy.custom_focus_note || "");
        if (budget) {
          setVal("delibDailyLimitInput", budget.daily_token_cap);
          setVal("delibMonthlyLimitInput", budget.monthly_token_cap);
          setVal("delibReservePctInput", budget.emergency_reserve_pct);
          delibState.selectedPreset = budget.preset || "recommended";
          delibState.selectedSessionCap = Number(budget.session_token_cap) || 6000;
        }
        if (policy.mentions && policy.mentions.max_mentions_per_session != null) {
          delibState.selectedMaxMentions = Number(policy.mentions.max_mentions_per_session) || 4;
        }
        if (policy.escalation) {
          setChk("delibEscEnabled", policy.escalation.enabled !== false);
          setChk("delibEscMixed", policy.escalation.prefer_mixed_model_critic !== false);
          setChk("delibEscConflict", policy.escalation.escalate_on_conflict !== false);
          if (policy.escalation.max_escalation_budget_pct != null) {
            setVal("delibEscMaxPct", policy.escalation.max_escalation_budget_pct);
          }
        }
      }

      const roiBlock = document.getElementById("delibRoiBlock");
      const roiStrip = document.getElementById("delibRoiStrip");
      if (roiBlock && roiStrip) {
        const roi = delibState.roi;
        if (roi && Number(roi.operational_sessions || 0) > 0) {
          roiBlock.hidden = false;
          delibClearEl(roiStrip);
          const rateTxt = roi.adoption_rate_pct != null ? `${roi.adoption_rate_pct}%` : delibT("미평가", "N/A");
          const cards = [
            {
              l: delibT("초안 채택률", "Adoption"),
              v: `${rateTxt} (${Number(roi.adopted_count || 0)}/${Number(roi.adopted_count || 0) + Number(roi.dismissed_count || 0)})`
            },
            {
              l: delibT("상위·혼합 검증", "Mixed/Esc"),
              v: delibT(`${Number(roi.escalated_or_mixed_sessions || 0)}건`, `${Number(roi.escalated_or_mixed_sessions || 0)}`)
            },
            {
              l: delibT("이견 탐지", "Conflicts"),
              v: delibT(`${Number(roi.conflicts_detected || 0)}건`, `${Number(roi.conflicts_detected || 0)}`)
            }
          ];
          cards.forEach((c) => {
            const box = document.createElement("div");
            box.className = "delib-roi-card";
            const sp = document.createElement("span");
            sp.textContent = c.l;
            const st = document.createElement("strong");
            st.textContent = c.v;
            box.appendChild(sp);
            box.appendChild(st);
            roiStrip.appendChild(box);
          });
        } else {
          roiBlock.hidden = true;
        }
      }

      if (usage && budget) {
        const dTxt = document.getElementById("delibDailyUsageText");
        const mTxt = document.getElementById("delibMonthlyUsageText");
        const dBar = document.getElementById("delibDailyBarFill");
        const mBar = document.getElementById("delibMonthlyBarFill");
        const dCap = Number(budget.daily_token_cap) || 0;
        const mCap = Number(budget.monthly_token_cap) || 0;
        const dUsed = Number(usage.daily_tokens) || 0;
        const mUsed = Number(usage.monthly_tokens) || 0;
        const dPct = dCap > 0 ? Math.min(100, Math.round((dUsed / dCap) * 100)) : 0;
        const mPct = mCap > 0 ? Math.min(100, Math.round((mUsed / mCap) * 100)) : 0;
        if (dTxt) dTxt.textContent = `${delibFmtNum(dUsed)} / ${delibFmtNum(dCap)} (${dPct}%)`;
        if (mTxt) mTxt.textContent = `${delibFmtNum(mUsed)} / ${delibFmtNum(mCap)} (${mPct}%)`;
        if (dBar) dBar.style.width = `${dPct}%`;
        if (mBar) mBar.style.width = `${mPct}%`;
      }

      if (presets) {
        const setText = (id, t) => { const el = document.getElementById(id); if (el) el.textContent = t; };
        const fmtPreset = (p) => {
          const usd = p.est_monthly_cost_microusd != null ? ` · ~${delibFmtUsd(p.est_monthly_cost_microusd)}/mo` : "";
          return delibT(
            `일 ${delibFmtNum(p.daily_token_cap)} · 월 ${delibFmtNum(p.monthly_token_cap)}${usd}`,
            `${delibFmtNum(p.daily_token_cap)}/d · ${delibFmtNum(p.monthly_token_cap)}/mo${usd}`
          );
        };
        if (presets.minimum) setText("delibPresetMinVal", fmtPreset(presets.minimum));
        if (presets.recommended) setText("delibPresetRecVal", fmtPreset(presets.recommended));
        if (presets.maximum) setText("delibPresetMaxVal", fmtPreset(presets.maximum));
      }

      const calMeta = document.getElementById("delibCalibMeta");
      const calWrap = document.getElementById("delibCalibSamplesWrap");
      const calBody = document.getElementById("delibCalibSamplesBody");
      if (calMeta && delibState.calibration) {
        const c = delibState.calibration;
        const modeTxt = c.live_llm_used
          ? delibT(`실제 LLM 실측 (${c.model_used})`, `Live LLM Measured (${c.model_used})`)
          : delibT("기준선 추정치 (LLM 미연결 시)", "Baseline Estimate (LLM offline)");
        const samples = Array.isArray(c.samples) ? c.samples : [];
        const byCad = {};
        samples.forEach((sm) => { byCad[sm.cadence] = sm.total_tokens; });
        calMeta.textContent = delibT(
          `실측 기준: ${modeTxt} · 오전 ${delibFmtNum(byCad.morning)} / 주간 ${delibFmtNum(byCad.weekly)} / 월간 ${delibFmtNum(byCad.monthly)} / 상황 ${delibFmtNum(byCad.situational)} 토큰`,
          `Calibration: ${modeTxt} · Morning ${delibFmtNum(byCad.morning)} / Weekly ${delibFmtNum(byCad.weekly)} / Monthly ${delibFmtNum(byCad.monthly)} / Situational ${delibFmtNum(byCad.situational)} tokens`
        );
        if (calWrap && calBody) {
          delibClearEl(calBody);
          calWrap.hidden = samples.length === 0;
          samples.forEach((sm) => {
            const tr = document.createElement("tr");
            const cells = [
              delibCadLabel(sm.cadence),
              delibCatLabel(sm.category),
              `${delibFmtNum(sm.total_tokens)} (${delibFmtNum(sm.prompt_tokens)}+${delibFmtNum(sm.completion_tokens)})`,
              `@${sm.mention_count ?? 0}`,
              `${((Number(sm.duration_ms) || 0) / 1000).toFixed(2)}s`,
              sm.cost_microusd != null ? `~${delibFmtUsd(sm.cost_microusd)}` : "—"
            ];
            cells.forEach((txt) => {
              const td = document.createElement("td");
              td.textContent = txt;
              tr.appendChild(td);
            });
            calBody.appendChild(tr);
          });
        }
      }

      document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
        const on = btn.getAttribute("data-delib-preset") === delibState.selectedPreset;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }

    function syncDelibFocusClasses() {
      const focus = delibState.focusAgent || "";
      document.querySelectorAll("#delibParticipantsLine .delib-part-btn").forEach((b) => {
        const ag = b.getAttribute("data-delib-focus-agent") || "";
        const on = !!focus && ag === focus;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      document.querySelectorAll("#delibTurnList .cs-delib-turn").forEach((li) => {
        const sp = li.getAttribute("data-speaker") || "";
        li.classList.toggle("is-focused", !!focus && sp === focus);
        li.classList.toggle("is-dimmed", !!focus && sp !== focus);
      });
    }

    function openDelibDrawer(mode, focusTurnIdx, opts) {
      const options = opts || {};
      const bd = document.getElementById("delibDrawerBackdrop");
      const pol = document.getElementById("delibPolicyPanel");
      const run = document.getElementById("delibRunConfirm");
      const prm = document.getElementById("delibPromptInspector");
      const tabPol = document.getElementById("delibDrawerTabPolicy");
      const tabRun = document.getElementById("delibDrawerTabRun");
      const tabPrm = document.getElementById("delibDrawerTabPrompts");
      const title = document.getElementById("delibDrawerTitle");
      const sub = document.getElementById("delibDrawerSub");
      const m = mode === "run" ? "run" : mode === "prompts" ? "prompts" : "policy";
      delibState.drawerMode = m;
      delibState.pendingDtab = "";
      if (!options.skipUrlSync) {
        syncAgentUrlParams({ dtab: m });
      }
      if (pol) pol.hidden = m !== "policy";
      if (run) run.hidden = m !== "run";
      if (prm) prm.hidden = m !== "prompts";
      if (tabPol) { tabPol.classList.toggle("is-active", m === "policy"); tabPol.setAttribute("aria-selected", String(m === "policy")); }
      if (tabRun) { tabRun.classList.toggle("is-active", m === "run"); tabRun.setAttribute("aria-selected", String(m === "run")); }
      if (tabPrm) { tabPrm.classList.toggle("is-active", m === "prompts"); tabPrm.setAttribute("aria-selected", String(m === "prompts")); }
      if (title) {
        title.textContent = m === "run"
          ? delibT("지금 1회 토론 실행", "Run 1 Deliberation Now")
          : m === "prompts"
            ? delibT("전체 LLM 프롬프트 · 토큰 상세", "Full LLM Prompts & Token Audit")
            : delibT("토론 주기 · 토큰 예산 설정", "Deliberation Schedule & Token Budget");
      }
      if (sub) {
        sub.textContent = m === "run"
          ? delibT("읽기 전용 오프패스 토론을 즉시 시작합니다. Azure 리소스는 변경되지 않습니다.", "Start an off-path read-only deliberation now. Zero Azure mutations.")
          : m === "prompts"
            ? delibT("각 에이전트 발언에 사용된 모델, 입력·출력 토큰 수, System·User 프롬프트 원문을 투명하게 확인합니다.", "Inspect the exact model, input/output tokens, and System/User prompts for each turn.")
            : delibT("오프패스 읽기 전용 토론 주기, 허용 주제, 실측 기반 토큰 한도를 관리합니다.", "Configure cadences, allowed categories, and empirically calibrated token caps.");
      }
      if (m === "prompts") {
        const curSess = delibState.detailCache.get(delibState.selectedId) || null;
        renderDelibPromptInspector(curSess, focusTurnIdx);
      }
      if (bd) bd.hidden = false;
      document.getElementById("delibPolicyToggleBtn")?.setAttribute("aria-expanded", String(m === "policy"));
      document.getElementById("delibRunToggleBtn")?.setAttribute("aria-expanded", String(m === "run"));
      if (m === "policy" && isLiveModeNow() && !delibState.policy) {
        fetchDeliberationsOverview(true, { silent: true });
      }
      if (m === "run") document.getElementById("delibRunCadence")?.focus();
      else if (m === "prompts") document.getElementById("delibCopyAllPromptsBtn")?.focus();
      else document.getElementById("delibPolEnabled")?.focus();
    }

    function closeDelibDrawer(opts) {
      const options = opts || {};
      const bd = document.getElementById("delibDrawerBackdrop");
      const prevMode = delibState.drawerMode;
      delibState.drawerMode = "";
      delibState.pendingDtab = "";
      if (!options.skipUrlSync) {
        syncAgentUrlParams({ dtab: null });
      }
      if (bd) bd.hidden = true;
      document.getElementById("delibPolicyToggleBtn")?.setAttribute("aria-expanded", "false");
      document.getElementById("delibRunToggleBtn")?.setAttribute("aria-expanded", "false");
      if (prevMode === "run") document.getElementById("delibRunToggleBtn")?.focus();
      else if (prevMode === "policy") document.getElementById("delibPolicyToggleBtn")?.focus();
    }

    function startDelibRunProgress() {
      const bar = document.getElementById("delibLiveProgress");
      const txt = document.getElementById("delibLiveProgressText");
      if (!bar || !txt) return;
      const steps = [
        delibT("1/4 · Odin이 관측 근거를 수집해 토론을 개회하고 있습니다...", "1/4 · Odin is opening the deliberation with observed telemetry..."),
        delibT("2/4 · 담당 전문 에이전트가 핵심 리스크와 개선안을 분석하고 있습니다...", "2/4 · Lead specialist is analyzing key risks and recommendations..."),
        delibT("3/4 · Odin 중재 하에 관련 에이전트 @멘션 교차 확인을 진행 중입니다...", "3/4 · Running Odin-mediated @mention cross-checks..."),
        delibT("4/4 · 교차 검토 및 Bragi 최종 요약·SHA-256 감사 봉인을 마무리 중입니다...", "4/4 · Finalizing peer critique, Bragi summary, and SHA-256 audit seal...")
      ];
      let idx = 0;
      txt.textContent = steps[0];
      bar.hidden = false;
      if (delibState.runProgressTimer) clearTrackedAgentsInterval(delibState.runProgressTimer);
      delibState.runProgressTimer = trackAgentsInterval(setInterval(() => {
        idx = Math.min(steps.length - 1, idx + 1);
        txt.textContent = steps[idx];
      }, 2800));
    }

    function stopDelibRunProgress() {
      if (delibState.runProgressTimer) {
        clearTrackedAgentsInterval(delibState.runProgressTimer);
        delibState.runProgressTimer = null;
      }
      const bar = document.getElementById("delibLiveProgress");
      if (bar) bar.hidden = true;
    }

    function renderDelibSessionDetail(s, opts) {
      const forceRender = !!(opts && opts.force);
      const badgesEl = document.getElementById("delibDetailBadges");
      const titleEl = document.getElementById("delibDetailTitle");
      const metaEl = document.getElementById("delibDetailMeta");
      const statsEl = document.getElementById("delibDetailStats");
      const sumBox = document.getElementById("delibSummaryBox");
      const artBlock = document.getElementById("delibArtifactsBlock");
      const risksBlock = document.getElementById("delibRisksBlock");
      const sumText = document.getElementById("delibSummaryText");
      const risksEl = document.getElementById("delibRisksList");
      const recsEl = document.getElementById("delibRecsList");
      const artRow = document.getElementById("delibArtifactsRow");
      const partLine = document.getElementById("delibParticipantsLine");
      const roundJumps = document.getElementById("delibRoundJumps");
      const turnList = document.getElementById("delibTurnList");
      const chatViewport = document.getElementById("delibChatViewport");

      if (!s || !s.id) {
        const emptySig = `empty|${delibIsEn() ? "en" : "ko"}`;
        if (!forceRender && delibState.lastDetailSig === emptySig) return;
        delibState.lastDetailSig = emptySig;
        delibState.renderedSessionId = "";
        delibClearEl(badgesEl);
        delibClearEl(statsEl);
        delibClearEl(turnList);
        delibClearEl(partLine);
        delibClearEl(roundJumps);
        if (sumBox) sumBox.hidden = true;
        if (artBlock) artBlock.hidden = true;
        if (risksBlock) risksBlock.hidden = true;
        if (titleEl) titleEl.textContent = delibT(
          "토론 세션을 선택하거나 1회 토론을 실행하세요",
          "Select a deliberation session or run one now"
        );
        if (metaEl) metaEl.textContent = delibT(
          "좌측 목록에서 토론을 선택하면 참여 에이전트 대화방, @멘션 교차 확인, Bragi 요약을 확인할 수 있습니다.",
          "Select a deliberation on the left to open the agent group chat, @mention cross-checks, and Bragi summary."
        );
        return;
      }

      const turns = Array.isArray(s.turns) ? s.turns : [];
      const langKey = delibIsEn() ? "en" : "ko";
      const fbMapForSig = (delibState.roi && delibState.roi.feedback_by_session && delibState.roi.feedback_by_session[s.id]) || {};
      const fbSig = Object.keys(fbMapForSig).sort().map((k) => `${k}:${fbMapForSig[k] && fbMapForSig[k].decision}`).join(",");
      const detailSig = `${s.id}|${turns.length}|${s.transcript_sha256 || ""}|${fbSig}|${langKey}`;
      // Zero-Flicker Guard: never wipe DOM or reset scroll when session content & locale are unchanged!
      if (!forceRender && delibState.lastDetailSig === detailSig) {
        syncDelibFocusClasses();
        return;
      }
      const sessionChanged = delibState.renderedSessionId !== s.id;
      if (sessionChanged) {
        delibState.focusAgent = "";
        delibState.escalateArmedUntil = 0;
      }
      const prevScrollTop = chatViewport ? chatViewport.scrollTop : 0;
      delibState.lastDetailSig = detailSig;
      delibState.renderedSessionId = s.id;

      const isLiveLlm = !!(s.model_used && s.model_used !== "deterministic-fallback" && s.model_used !== "sample-preview");
      delibClearEl(badgesEl);
      if (badgesEl) {
        const cadTone = (DELIB_CADENCE_META[s.cadence] && DELIB_CADENCE_META[s.cadence].tone) || "neutral";
        badgesEl.appendChild(delibMakeBadge(delibCadLabel(s.cadence), cadTone));
        badgesEl.appendChild(delibMakeBadge(delibCatLabel(s.category), "neutral"));
        badgesEl.appendChild(delibMakeBadge(
          isLiveLlm ? `LLM · ${s.model_used}` : delibT("결정론 T0·T1", "Deterministic T0/T1"),
          isLiveLlm ? "live" : "neutral"
        ));
        const lastTurn = turns.length > 0 ? turns[turns.length - 1] : null;
        const isV4Mode = turns.some((t) => t && t.fact_snapshot && t.fact_snapshot.deliberation_mode === "autonomous_research_groupchat_v4");
        const isV3Mode = !isV4Mode && turns.some((t) => t && t.fact_snapshot && t.fact_snapshot.deliberation_mode === "autonomous_research_groupchat_v3");
        if (isV4Mode) {
          badgesEl.appendChild(delibMakeBadge(delibT("인과 · RAG · HOT v4", "Causal · RAG · HOT v4"), "live"));
        } else if (isV3Mode) {
          badgesEl.appendChild(delibMakeBadge(delibT("자율 리서치 그룹챗 v3", "Autonomous Research v3"), "neutral"));
        }
        const parentId = lastTurn && lastTurn.fact_snapshot && lastTurn.fact_snapshot.parent_session_id;
        if (parentId && typeof parentId === "string") {
          const pLink = document.createElement("button");
          pLink.type = "button";
          pLink.className = "delib-round-btn";
          pLink.textContent = delibT("↳ 이전 세션 심화", "↳ Escalated from prior");
          pLink.setAttribute("data-ut-title", parentId);
          pLink.addEventListener("click", () => {
            delibState.selectedId = parentId;
            renderDeliberationsPane();
            loadDeliberationDetail(parentId);
          });
          badgesEl.appendChild(pLink);
        }
      }
      if (titleEl) titleEl.textContent = delibPickBi(s.title_ko, s.title_en) || s.id;
      if (metaEl) {
        const started = s.created_at ? H.timestamp(s.created_at) : "—";
        const mod = s.moderator_agent || "Odin";
        const sha = s.transcript_sha256 ? ` · ${String(s.transcript_sha256).slice(0, 18)}…` : "";
        const timeEl = document.createElement("time");
        if (s.created_at) {
          timeEl.setAttribute("data-fdai-reltime", String(s.created_at));
          timeEl.setAttribute("datetime", String(s.created_at));
          timeEl.title = String(s.created_at);
        }
        timeEl.textContent = started;
        metaEl.replaceChildren(
          document.createTextNode(delibT(`중재: ${mod} · 시각: `, `Moderator: ${mod} · Time: `)),
          timeEl,
          document.createTextNode(sha)
        );
      }
      delibClearEl(statsEl);
      if (statsEl) {
        const modelRow = document.createElement("div");
        modelRow.className = "delib-tok-meta-row";
        const mp = document.createElement("span");
        mp.className = "cs-delib-model-pill";
        mp.textContent = s.model_used || delibT("결정론 규칙", "Deterministic T0");
        modelRow.appendChild(mp);
        const durTag = document.createElement("span");
        durTag.className = "ag-tj-kind-tag";
        const secStr = `${((Number(s.duration_ms) || 0) / 1000).toFixed(2)}s`;
        const costPart = s.cost_microusd > 0 ? ` · ~${delibFmtUsd(s.cost_microusd)}` : "";
        durTag.textContent = `${secStr}${costPart}`;
        modelRow.appendChild(durTag);
        statsEl.appendChild(modelRow);

        const kpiGrid = document.createElement("div");
        kpiGrid.className = "delib-tok-kpis";
        [
          { lbl: delibT("입력 토큰", "Input"), val: delibFmtNum(s.prompt_tokens || 0) },
          { lbl: delibT("출력 토큰", "Output"), val: delibFmtNum(s.completion_tokens || 0) },
          { lbl: delibT("합계 토큰", "Total"), val: delibFmtNum(s.total_tokens || 0) }
        ].forEach((k) => {
          const box = document.createElement("div");
          box.className = "delib-tok-kpi";
          const sp = document.createElement("span");
          sp.textContent = k.lbl;
          const st = document.createElement("strong");
          st.textContent = k.val;
          box.appendChild(sp);
          box.appendChild(st);
          kpiGrid.appendChild(box);
        });
        statsEl.appendChild(kpiGrid);

        const subRow = document.createElement("div");
        subRow.className = "delib-tok-meta-row";
        [
          delibT(`발언 ${turns.length || s.round_count || 0}턴`, `${turns.length || s.round_count || 0} turns`),
          delibT(`@멘션 ${s.mention_count || 0}회`, `${s.mention_count || 0} @mentions`)
        ].forEach((txt) => {
          const chip = document.createElement("span");
          chip.className = "ag-tj-kind-tag";
          chip.textContent = txt;
          subRow.appendChild(chip);
        });
        statsEl.appendChild(subRow);
      }

      if (sumBox) {
        sumBox.hidden = false;
        const summaryStr = delibPickBi(s.summary_ko, s.summary_en) || delibT("요약 없음", "No summary");
        if (sumText) sumText.textContent = summaryStr;
      }

      const hotBlock = document.getElementById("delibHotBlock");
      const hotCard = document.getElementById("delibHotCard");
      if (hotBlock && hotCard) {
        const hotTurn = [...turns].reverse().find((t) => t && t.fact_snapshot && t.fact_snapshot.hot_meta);
        const hm = hotTurn && hotTurn.fact_snapshot.hot_meta;
        if (hm) {
          hotBlock.hidden = false;
          delibClearEl(hotCard);
          const convPct = `${Math.round((Number(hm.recurrent_convergence) || 0) * 100)}%`;
          // RT-DELIB-91: Prefer freshly settled live ROI Brier EMA over historical turn snapshot
          const liveBrierVal = (delibState.roi && delibState.roi.hot_rolling_brier_ema != null)
            ? Number(delibState.roi.hot_rolling_brier_ema).toFixed(4)
            : (hotTurn.fact_snapshot.hot_rolling_brier_ema != null
              ? Number(hotTurn.fact_snapshot.hot_rolling_brier_ema).toFixed(4)
              : "—");
          const dgCnt = Number(hotTurn.fact_snapshot.hot_downgrades_count || 0);
          const digestShort = hm.receipt_digest ? String(hm.receipt_digest).slice(0, 12) : "—";
          const items = [
            { l: delibT("HOT 수렴도 (H2)", "HOT Convergence"), v: `${convPct} · ${hm.awareness_ignited ? delibT("점화됨", "Ignited") : delibT("보류", "Unignited")}` },
            { l: delibT("좀비 습관 거부권", "Zombie Veto"), v: hm.hot_zombie_habit_veto ? delibT("발동 · 패러다임 전환", "Veto · Paradigm Shift") : delibT("정상", "Clear") },
            { l: delibT("과신 감산 강등", "Overclaim Guard"), v: delibT(`${dgCnt}건`, `${dgCnt}`) },
            { l: delibT("외부 Brier 오차", "External Brier"), v: `${liveBrierVal} · #${digestShort}` }
          ];
          items.forEach((it) => {
            const box = document.createElement("div");
            box.className = "delib-hot-card";
            const sp = document.createElement("span");
            sp.textContent = it.l;
            const st = document.createElement("strong");
            st.textContent = it.v;
            if (hm.receipt_digest) st.setAttribute("data-ut-title", `HOT receipt_digest: ${hm.receipt_digest}`);
            box.appendChild(sp);
            box.appendChild(st);
            hotCard.appendChild(box);
          });
        } else {
          hotBlock.hidden = true;
        }
      }
      const evList = Array.isArray(s.evidence_refs) ? s.evidence_refs : [];
      if (risksBlock) risksBlock.hidden = false;
      delibClearEl(risksEl);
      if (risksEl) {
        if (evList.length === 0) {
          const emptyEv = document.createElement("div");
          emptyEv.className = "delib-help-note";
          emptyEv.textContent = delibT("참고한 점검 항목 없음", "No referenced items");
          risksEl.appendChild(emptyEv);
        } else {
          evList.forEach((ev) => {
            risksEl.appendChild(createDelibEvidenceCardEl(ev));
          });
        }
      }
      const artList = Array.isArray(s.artifacts) ? s.artifacts : [];
      const fbMap = (delibState.roi && delibState.roi.feedback_by_session && delibState.roi.feedback_by_session[s.id]) || {};
      if (artBlock) artBlock.hidden = false;
      delibClearEl(recsEl);
      if (recsEl) {
        recsEl.hidden = artList.length > 0;
        if (artList.length === 0) {
          const li = document.createElement("li");
          li.textContent = delibT("읽기 전용 관찰 유지 (자동 변경 없음)", "Maintain read-only observation (zero auto-mutation)");
          recsEl.appendChild(li);
        }
      }
      delibClearEl(artRow);
      if (artRow) {
        artRow.hidden = artList.length === 0;
        artList.forEach((a, idx) => {
          const title = delibPickBi(a.title_ko, a.title_en) || a.kind || "Draft";
          const desc = delibPickBi(a.detail_ko, a.detail_en) || "";
          const md = String(a.content_md || "").trim();
          const curDec = fbMap[String(idx)] && fbMap[String(idx)].decision ? fbMap[String(idx)].decision : "";

          const card = document.createElement("div");
          card.className = "delib-art-card";

          const headRow = document.createElement("div");
          headRow.className = "delib-art-head";
          const tSpan = document.createElement("span");
          tSpan.className = "delib-art-title";
          tSpan.textContent = title;
          headRow.appendChild(tSpan);
          const agTag = document.createElement("span");
          agTag.className = "ag-tj-kind-tag";
          agTag.textContent = a.target_agent || delibT("검토", "Review");
          headRow.appendChild(agTag);
          card.appendChild(headRow);

          if (desc) {
            const p = document.createElement("p");
            p.className = "delib-art-desc";
            p.textContent = desc;
            card.appendChild(p);
          }

          if (md) {
            const det = document.createElement("details");
            det.className = "cs-delib-ev-details";
            const sum = document.createElement("summary");
            sum.textContent = delibT("실행 가능한 초안 보기 (Rego · 런북 · 체크리스트) ▾", "View executable draft (Rego · Runbook · Checklist) ▾");
            det.appendChild(sum);
            const pre = document.createElement("pre");
            pre.className = "delib-art-md";
            pre.textContent = md;
            det.appendChild(pre);
            card.appendChild(det);
          }

          const actBar = document.createElement("div");
          actBar.className = "delib-art-actions";

          if (isLiveModeNow()) {
            const makeFbBtn = (decision, koLbl, enLbl) => {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.className = `cs-btn cs-btn-sm${curDec === decision ? " is-selected" : ""}`;
              btn.textContent = curDec === decision ? `✓ ${delibT(koLbl, enLbl)}` : delibT(koLbl, enLbl);
              btn.addEventListener("click", async () => {
                btn.disabled = true;
                try {
                  const res = await fetch(`/api/v4/agents/deliberations/${encodeURIComponent(s.id)}/feedback`, {
                    method: "POST",
                    headers: { "Content-Type": "application/json", Accept: "application/json" },
                    body: JSON.stringify({ artifact_index: idx, decision })
                  });
                  const resp = await res.json().catch(() => ({}));
                  if (res.ok && resp.data && resp.data.ok) {
                    if (resp.data.roi) delibState.roi = resp.data.roi;
                    delibState.lastDetailSig = "";
                    renderDelibPolicyAndBudget();
                    renderDelibSessionDetail(s, { force: true });
                    showLocalToast(delibT(
                      decision === "adopted" ? "초안을 채택으로 기록했습니다 (ROI 반영)" : "초안을 기각으로 기록했습니다",
                      decision === "adopted" ? "Draft marked as Adopted (ROI updated)" : "Draft marked as Dismissed"
                    ));
                  } else {
                    const errCode = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
                    showLocalToast(delibT(`피드백 저장 실패: ${errCode}`, `Failed to save feedback: ${errCode}`));
                  }
                } catch (_) {
                  showLocalToast(delibT("피드백 저장 실패: 네트워크 연결을 확인하세요", "Failed to save feedback: network error"));
                } finally {
                  btn.disabled = false;
                }
              });
              return btn;
            };
            actBar.appendChild(makeFbBtn("adopted", "채택", "Adopt"));
            actBar.appendChild(makeFbBtn("dismissed", "기각", "Dismiss"));
          }

          if (md) {
            const copyBtn = document.createElement("button");
            copyBtn.type = "button";
            copyBtn.className = "cs-btn cs-btn-sm";
            copyBtn.textContent = delibT("초안 복사", "Copy Draft");
            copyBtn.addEventListener("click", async () => {
              try {
                await navigator.clipboard.writeText(md);
                showLocalToast(delibT("실행 초안을 클립보드에 복사했습니다.", "Copied executable draft to clipboard."));
              } catch (_) {
                showLocalToast(delibT("클립보드 복사 권한을 확인해 주세요.", "Clipboard copy unavailable."));
              }
            });
            actBar.appendChild(copyBtn);
          }

          const safeRoute = normalizeDelibTargetRoute(a.target_route);
          if (safeRoute) {
            const link = document.createElement("a");
            link.className = "cs-btn cs-btn-sm";
            link.href = safeRoute;
            link.textContent = delibT(`${a.target_agent || "검토"} 화면 →`, `Open ${a.target_agent || "Review"} →`);
            actBar.appendChild(link);
          }

          card.appendChild(actBar);
          artRow.appendChild(card);
        });
      }

      if (partLine) {
        delibClearEl(partLine);
        const parts = Array.isArray(s.participants) ? s.participants : [];
        parts.forEach((pName) => {
          const ag = AGENT_MAP[pName];
          const pBtn = document.createElement("button");
          pBtn.type = "button";
          pBtn.className = "delib-part-btn";
          pBtn.setAttribute("data-delib-focus-agent", pName);
          pBtn.setAttribute("aria-pressed", "false");
          pBtn.setAttribute(
            "data-ut-title",
            delibT(`${pName} 발언만 강조 (다시 클릭 시 해제)`, `Highlight ${pName} messages (click again to clear)`)
          );
          if (ag && ag.id) {
            const img = document.createElement("img");
            img.src = `/agent-icons/${ag.id}.svg`;
            img.alt = "";
            img.width = 14;
            img.height = 14;
            pBtn.appendChild(img);
          }
          pBtn.appendChild(document.createTextNode(pName));
          pBtn.addEventListener("click", () => {
            delibState.focusAgent = delibState.focusAgent === pName ? "" : pName;
            syncDelibFocusClasses();
          });
          partLine.appendChild(pBtn);
        });
      }

      delibClearEl(roundJumps);
      const uniqueRounds = [...new Set(turns.map((t) => Number(t.round_no) || 1))].sort((a, b) => a - b);
      if (roundJumps) {
        uniqueRounds.forEach((rNo) => {
          const rb = document.createElement("button");
          rb.type = "button";
          rb.className = "delib-round-btn";
          rb.textContent = rNo === 1
            ? delibT("R1 현황", "R1 Brief")
            : rNo === 2
              ? delibT("R2 @멘션", "R2 @Mentions")
              : rNo === 3
                ? delibT("R3 검토·요약", "R3 Critique")
                : rNo === 4
                  ? delibT("R4 중재·요약", "R4 Arbitration")
                  : `R${rNo}`;
          rb.addEventListener("click", () => {
            const sep = document.getElementById(`delibRoundSep-${rNo}`);
            if (sep) sep.scrollIntoView({ behavior: "smooth", block: "start" });
          });
          roundJumps.appendChild(rb);
        });
      }

      delibClearEl(turnList);
      if (!turnList) return;

      const turnByIdx = new Map();
      const responderByAgent = new Map();
      turns.forEach((t) => {
        turnByIdx.set(Number(t.turn_index), t);
        if (t.turn_kind === "mention_response" && t.speaker_agent) {
          responderByAgent.set(`${t.speaker_agent}:${t.reply_to_turn ?? ""}`, t.turn_index);
          if (!responderByAgent.has(t.speaker_agent)) {
            responderByAgent.set(t.speaker_agent, t.turn_index);
          }
        }
      });

      const jumpToTurn = (targetIdx) => {
        if (targetIdx == null) return;
        const targetEl = document.getElementById(`delibTurnIdx-${targetIdx}`);
        if (!targetEl) return;
        targetEl.scrollIntoView({ behavior: "smooth", block: "center" });
        targetEl.classList.add("is-flash");
        setTimeout(() => targetEl.classList.remove("is-flash"), 1400);
      };

      const appendTextWithInlineCode = (container, seg) => {
        const parts = String(seg || "").split(/(`[^`]+`)/g);
        parts.forEach((p) => {
          if (!p) return;
          if (p.length >= 3 && p.startsWith("`") && p.endsWith("`")) {
            const codeEl = document.createElement("code");
            codeEl.className = "cs-inline-code";
            codeEl.textContent = p.slice(1, -1);
            container.appendChild(codeEl);
          } else {
            container.appendChild(document.createTextNode(p));
          }
        });
      };

      const appendProseWithMentions = (container, text, currentTurn) => {
        const str = String(text || "");
        const re = /@(Odin|Thor|Forseti|Huginn|Heimdall|Vidar|Var|Bragi|Saga|Mimir|Muninn|Norns|Njord|Freyr|Loki)\b/g;
        let last = 0;
        let m;
        while ((m = re.exec(str)) !== null) {
          if (m.index > last) {
            appendTextWithInlineCode(container, str.slice(last, m.index));
          }
          const agName = m[1];
          const isResp = currentTurn.turn_kind === "mention_response";
          const targetIdx = isResp
            ? (currentTurn.reply_to_turn != null ? currentTurn.reply_to_turn : null)
            : (responderByAgent.get(`${agName}:${currentTurn.turn_index}`) ?? responderByAgent.get(agName));
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "cs-mention-chip";
          btn.textContent = `@${agName}`;
          btn.setAttribute(
            "data-ut-title",
            targetIdx != null
              ? delibT(`${agName} 발언 #${Number(targetIdx) + 1}로 이동`, `Jump to ${agName} turn #${Number(targetIdx) + 1}`)
              : delibT(`${agName} 멘션`, `Mention ${agName}`)
          );
          if (targetIdx != null) {
            btn.addEventListener("click", () => jumpToTurn(targetIdx));
          }
          container.appendChild(btn);
          last = m.index + m[0].length;
        }
        if (last < str.length) {
          appendTextWithInlineCode(container, str.slice(last));
        }
      };

      const roundLabel = (rNo) => {
        if (rNo === 1) return delibT("Round 1 · 개회 및 현황 분석", "Round 1 · Opening & Assessment");
        if (rNo === 2) return delibT("Round 2 · @멘션 교차 확인", "Round 2 · @Mention Cross-Check");
        if (rNo === 3) return delibT("Round 3 · 이종 모델 교차 비평 및 검토", "Round 3 · Mixed-Model Peer Critique");
        if (rNo === 4) return delibT("Round 4 · Odin 이견 중재 판정 및 Bragi 최종 요약", "Round 4 · Odin Conflict Arbitration & Bragi Summary");
        return delibT(`Round ${rNo} · 심층 토론`, `Round ${rNo} · Deep Discussion`);
      };

      let lastRound = -1;
      turns.forEach((t) => {
        const rNo = Number(t.round_no) || 1;
        if (rNo !== lastRound) {
          lastRound = rNo;
          const sep = document.createElement("li");
          sep.className = "cs-delib-round-sep";
          sep.id = `delibRoundSep-${rNo}`;
          sep.setAttribute("role", "separator");
          sep.textContent = roundLabel(rNo);
          turnList.appendChild(sep);
        }

        const displayNo = (Number(t.turn_index) || 0) + 1;
        const isOperatorTurn = !!(t && t.fact_snapshot && t.fact_snapshot.operator_intervention);
        const kindCls = isOperatorTurn
          ? " is-operator-msg"
          : t.turn_kind === "opening"
            ? " is-opening"
            : t.turn_kind === "mention_response"
              ? " is-mention-reply"
              : t.turn_kind === "summary"
                ? " is-summary"
                : "";
        const li = document.createElement("li");
        li.className = `cs-delib-turn delib-turn-item${kindCls}`;
        li.id = `delibTurnIdx-${t.turn_index}`;
        li.tabIndex = 0;
        li.setAttribute("role", "listitem");
        li.setAttribute("aria-label", delibT(`${t.speaker_agent || "에이전트"} 발언 #${displayNo}`, `${t.speaker_agent || "Agent"} turn #${displayNo}`));
        li.setAttribute("data-turn-idx", String(t.turn_index));
        li.setAttribute("data-speaker", t.speaker_agent || "");

        const avatarWrap = document.createElement("span");
        avatarWrap.className = "cs-delib-avatar";
        const agInfo = AGENT_MAP[t.speaker_agent];
        if (agInfo && agInfo.id) {
          const img = document.createElement("img");
          img.src = `/agent-icons/${agInfo.id}.svg`;
          img.alt = t.speaker_agent || "";
          img.width = 20;
          img.height = 20;
          avatarWrap.appendChild(img);
        } else {
          avatarWrap.textContent = String(t.speaker_agent || "A").slice(0, 1);
        }
        li.appendChild(avatarWrap);

        // Elevated neutral message bubble (zero colored left/top accent rails)
        const bubble = document.createElement("div");
        bubble.className = "cs-delib-bubble";

        const head = document.createElement("div");
        head.className = "cs-delib-turn-head";

        const speaker = document.createElement("span");
        speaker.className = "cs-delib-turn-speaker";
        speaker.textContent = isOperatorTurn
          ? delibT("운영자 · Var 중재", "Operator · Var Mediated")
          : (t.speaker_agent || "Agent");
        head.appendChild(speaker);

        if (!isOperatorTurn && agInfo && agInfo.shortRole) {
          const role = document.createElement("span");
          role.className = "cs-delib-turn-meta";
          role.textContent = agInfo.shortRole;
          head.appendChild(role);
        }

        const kindTag = document.createElement("span");
        kindTag.className = "ag-tj-kind-tag";
        const isArbTurn = !!(t && t.fact_snapshot && t.fact_snapshot.conflict_arbitration);
        kindTag.textContent = isOperatorTurn
          ? delibT("실시간 개입", "Live Intervention")
          : isArbTurn
            ? delibT("Odin 이견 중재", "Conflict Arbitration")
            : delibTurnKindLabel(t.turn_kind);
        head.appendChild(kindTag);

        const floorBids = t && t.fact_snapshot && Array.isArray(t.fact_snapshot.floor_bids) ? t.fact_snapshot.floor_bids : [];
        if (floorBids.length > 0) {
          const bidSummary = floorBids.slice(0, 3).map((b) => `${b.agent} ${Math.round((Number(b.urgency) || 0) * 100)}%`).join(" · ");
          const bidPill = document.createElement("span");
          bidPill.className = "cs-delib-bid-pill";
          bidPill.textContent = delibT(`✋ 자율 입찰 (${bidSummary})`, `✋ Floor Bid (${bidSummary})`);
          const winReason = delibPickBi(
            t.fact_snapshot.winning_bid_reason_ko || (floorBids[0] && floorBids[0].reason_ko),
            t.fact_snapshot.winning_bid_reason_en || (floorBids[0] && floorBids[0].reason_en)
          );
          if (winReason) bidPill.setAttribute("data-ut-title", winReason);
          head.appendChild(bidPill);
        }

        const paHead = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        if (paHead && paHead.stance) {
          const stMap = {
            support: delibT("동의", "Support"),
            challenge: delibT("이견 제기", "Challenge"),
            qualify: delibT("조건부", "Qualified"),
            abstain: delibT("판단 보류", "Abstain")
          };
          const stChip = document.createElement("span");
          stChip.className = `cs-delib-stance-chip${paHead.stance === "challenge" ? " is-challenge" : ""}`;
          const confPct = typeof paHead.confidence === "number" ? ` ${Math.round(paHead.confidence * 100)}%` : "";
          stChip.textContent = `${stMap[paHead.stance] || paHead.stance}${confPct}`;
          head.appendChild(stChip);
        }
        if (paHead && paHead.escalated) {
          const escChip = document.createElement("span");
          escChip.className = "cs-delib-esc-chip";
          escChip.textContent = delibT("⬆ 상위·교차 모델", "⬆ Escalated");
          if (paHead.escalation_reason) {
            escChip.setAttribute("data-ut-title", String(paHead.escalation_reason));
          }
          head.appendChild(escChip);
        }

        const hotBind = t && t.fact_snapshot && t.fact_snapshot.hot_turn_binding;
        if (hotBind) {
          const hChip = document.createElement("span");
          const dg = !!hotBind.subtractive_downgraded;
          hChip.className = `cs-delib-hot-chip${dg ? " is-downgraded" : ""}`;
          hChip.textContent = dg
            ? delibT(`HOT 과신 강등 (Δ${Math.round((Number(hotBind.drift_linf) || 0) * 100)}%)`, `HOT Downgraded (Δ${Math.round((Number(hotBind.drift_linf) || 0) * 100)}%)`)
            : delibT(`HOT H2 ${Math.round((Number(hotBind.h2_convergence) || 0) * 100)}%`, `HOT H2 ${Math.round((Number(hotBind.h2_convergence) || 0) * 100)}%`);
          hChip.setAttribute(
            "data-ut-title",
            delibT(
              `S1=${Math.round((Number(hotBind.s1_confidence) || 0) * 100)}% · H2=${Math.round((Number(hotBind.h2_convergence) || 0) * 100)}% · 감산 전용 검증`,
              `S1=${Math.round((Number(hotBind.s1_confidence) || 0) * 100)}% · H2=${Math.round((Number(hotBind.h2_convergence) || 0) * 100)}% · Subtractive-only guard`
            )
          );
          head.appendChild(hChip);
        }

        const timeMeta = document.createElement("span");
        timeMeta.className = "cs-delib-turn-meta";
        timeMeta.style.marginLeft = "auto";
        const clock = t.created_at ? H.localClock(t.created_at) : "";
        timeMeta.appendChild(document.createTextNode(`#${displayNo}`));
        if (clock) {
          timeMeta.appendChild(document.createTextNode(" · "));
          const turnTime = document.createElement("time");
          if (t.created_at) {
            turnTime.setAttribute("data-fdai-reltime", String(t.created_at));
            turnTime.setAttribute("datetime", String(t.created_at));
            turnTime.title = String(t.created_at);
          }
          turnTime.textContent = clock;
          timeMeta.appendChild(turnTime);
        }
        head.appendChild(timeMeta);
        bubble.appendChild(head);

        if (t.reply_to_turn != null) {
          const parentTurn = turnByIdx.get(Number(t.reply_to_turn));
          if (parentTurn) {
            const pText = delibPickBi(parentTurn.body_ko, parentTurn.body_en)
              .replace(/`([^`\n]+)`/g, "$1")
              .replace(/\s+/g, " ")
              .trim();
            const excerpt = pText.length > 68 ? `${pText.slice(0, 68)}…` : pText;
            const qBtn = document.createElement("button");
            qBtn.type = "button";
            qBtn.className = "cs-delib-reply-quote";
            qBtn.textContent = `↳ ${parentTurn.speaker_agent} #${Number(parentTurn.turn_index) + 1} · ${excerpt}`;
            qBtn.setAttribute(
              "data-ut-title",
              delibT(`${parentTurn.speaker_agent}의 #${Number(parentTurn.turn_index) + 1} 발언으로 이동`, `Jump to ${parentTurn.speaker_agent} message #${Number(parentTurn.turn_index) + 1}`)
            );
            qBtn.addEventListener("click", () => jumpToTurn(parentTurn.turn_index));
            bubble.appendChild(qBtn);
          }
        }

        const body = document.createElement("p");
        body.className = "cs-delib-turn-body";
        const prose = delibPickBi(t.body_ko, t.body_en);
        appendProseWithMentions(body, prose, t);
        bubble.appendChild(body);
        if (prose.length > 320) {
          body.classList.add("is-clamped");
          const expBtn = document.createElement("button");
          expBtn.type = "button";
          expBtn.className = "cs-btn cs-btn-sm cs-delib-expand-btn";
          expBtn.setAttribute("aria-expanded", "false");
          expBtn.textContent = delibT("전문 펼치기", "Expand full message");
          expBtn.addEventListener("click", () => {
            const expanded = !body.classList.contains("is-clamped");
            body.classList.toggle("is-clamped", expanded);
            expBtn.setAttribute("aria-expanded", String(!expanded));
            expBtn.textContent = expanded ? delibT("전문 펼치기", "Expand full message") : delibT("접기", "Collapse");
          });
          bubble.appendChild(expBtn);
        }

        const mentionedTarget = String(t.mentioned_agent || "").trim();
        if (mentionedTarget && !prose.includes(`@${mentionedTarget}`)) {
          const isResp = t.turn_kind === "mention_response";
          const mRow = document.createElement("div");
          mRow.className = "delib-turn-mentions";
          const lbl = document.createElement("span");
          lbl.className = "cs-delib-turn-meta";
          lbl.textContent = isResp
            ? delibT("Odin 중재 응답 대상:", "Odin-mediated reply to:")
            : delibT("Odin 중재 멘션 조회:", "Odin-mediated mention:");
          mRow.appendChild(lbl);
          const targetIdx = isResp
            ? (t.reply_to_turn != null ? t.reply_to_turn : null)
            : (responderByAgent.get(`${mentionedTarget}:${t.turn_index}`) ?? responderByAgent.get(mentionedTarget));
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "cs-mention-chip";
          const intentHuman = humanizeDelibMentionIntent(t.mention_intent);
          const intentHint = intentHuman ? ` · ${intentHuman}` : "";
          chip.textContent = targetIdx != null ? `@${mentionedTarget} → #${Number(targetIdx) + 1}${intentHint}` : `@${mentionedTarget}${intentHint}`;
          chip.setAttribute(
            "data-ut-title",
            isResp
              ? delibT(`${mentionedTarget} 요청 턴으로 이동`, `Jump to ${mentionedTarget} request turn`)
              : delibT(`${mentionedTarget} 응답 턴으로 이동`, `Jump to ${mentionedTarget} response turn`)
          );
          chip.addEventListener("click", () => jumpToTurn(targetIdx));
          mRow.appendChild(chip);
          bubble.appendChild(mRow);
        }

        if (t.turn_kind === "summary" && artList.length > 0) {
          const sumActs = document.createElement("div");
          sumActs.className = "delib-turn-mentions";
          artList.forEach((a) => {
            const safeRoute = normalizeDelibTargetRoute(a.target_route);
            if (safeRoute) {
              const lk = document.createElement("a");
              lk.className = "cs-btn cs-btn-sm";
              lk.href = safeRoute;
              lk.textContent = delibT(
                `${delibPickBi(a.title_ko, a.title_en)} (${a.target_agent || "검토"} →)`,
                `${delibPickBi(a.title_ko, a.title_en)} (${a.target_agent || "Review"} →)`
              );
              sumActs.appendChild(lk);
            }
          });
          if (sumActs.childElementCount > 0) bubble.appendChild(sumActs);
        }

        // Per-Turn Footer: Model & Exact Numeric Tokens + Prompt Inspector Trigger + Humanized Reference Data
        const pTok = Number(t.prompt_tokens) || 0;
        const cTok = Number(t.completion_tokens) || 0;
        const totTok = pTok + cTok;
        const pa = t && t.fact_snapshot && t.fact_snapshot.prompt_audit;
        const turnModel = (pa && pa.model) || (totTok > 0 ? s.model_used : "");

        const foot = document.createElement("div");
        foot.className = "cs-delib-turn-foot";

        const tokWrap = document.createElement("span");
        tokWrap.className = "cs-delib-tok-pills";
        const modelChip = document.createElement("span");
        modelChip.className = "cs-delib-model-pill";
        modelChip.textContent = totTok > 0
          ? delibShortModel(turnModel)
          : delibT("결정론 규칙", "Deterministic T0");
        if (turnModel && totTok > 0) modelChip.setAttribute("data-ut-title", turnModel);
        tokWrap.appendChild(modelChip);

        const tokNum = document.createElement("span");
        tokNum.textContent = totTok > 0
          ? delibT(
              `입력 ${delibFmtNum(pTok)} · 출력 ${delibFmtNum(cTok)} · 합계 ${delibFmtNum(totTok)}`,
              `In ${delibFmtNum(pTok)} · Out ${delibFmtNum(cTok)} · Total ${delibFmtNum(totTok)}`
            )
          : delibT("0 토큰", "0 tok");
        tokWrap.appendChild(tokNum);
        foot.appendChild(tokWrap);

        const rightBtns = document.createElement("span");
        rightBtns.className = "cs-delib-tok-pills";
        if (totTok > 0 || (pa && pa.captured)) {
          const pBtn = document.createElement("button");
          pBtn.type = "button";
          pBtn.className = "cs-btn cs-btn-sm";
          pBtn.textContent = delibT("프롬프트 보기", "View Prompt");
          pBtn.addEventListener("click", () => openDelibDrawer("prompts", t.turn_index));
          rightBtns.appendChild(pBtn);
        }
        foot.appendChild(rightBtns);
        bubble.appendChild(foot);

        const delibResearchToolIcon = (toolName) => {
          if (toolName === "query_causal_impact_do" || toolName === "query_counterfactual_blast_radius") {
            return delibT("⚖️ 온톨로지 인과 추론", "⚖️ Causal Inference");
          }
          if (toolName === "query_governance_doc_rag") {
            return delibT("📄 거버넌스 문서 RAG", "📄 Governance Doc RAG");
          }
          return delibT("🔍 DB 실측 조회", "🔍 Live DB Research");
        };

        const rTrace = t && t.fact_snapshot && Array.isArray(t.fact_snapshot.research_trace) ? t.fact_snapshot.research_trace : [];
        if (rTrace.length > 0) {
          const rDet = document.createElement("details");
          rDet.className = "cs-delib-research-details";
          const totalRows = rTrace.reduce((acc, x) => acc + (Number(x.row_count) || 0), 0);
          const totalMs = rTrace.reduce((acc, x) => acc + (Number(x.elapsed_ms) || 0), 0);
          const hasCausal = rTrace.some((x) => x.tool === "query_causal_impact_do" || x.tool === "query_counterfactual_blast_radius");
          const hasRag = rTrace.some((x) => x.tool === "query_governance_doc_rag");
          const prefixIcon = hasCausal ? "⚖️" : hasRag ? "📄" : "🔍";
          const rSum = document.createElement("summary");
          rSum.textContent = delibT(
            `${prefixIcon} 읽기 전용 리서치 조회 ${rTrace.length}건 (${totalRows}건 발견 · ${totalMs}ms) ▾`,
            `${prefixIcon} Read-only research queries (${rTrace.length} tools · ${totalRows} rows · ${totalMs}ms) ▾`
          );
          rDet.appendChild(rSum);
          const rUl = document.createElement("ul");
          rUl.className = "cs-delib-research-list";
          rTrace.forEach((rt) => {
            const rLi = document.createElement("li");
            rLi.className = "cs-delib-research-item";
            const headLine = document.createElement("strong");
            const kindPrefix = delibResearchToolIcon(rt.tool);
            headLine.textContent = `${kindPrefix} · ${delibPickBi(rt.summary_ko, rt.summary_en) || `${rt.tool} (${rt.row_count})`}`;
            rLi.appendChild(headLine);
            if (Array.isArray(rt.samples) && rt.samples.length > 0) {
              const sUl = document.createElement("ul");
              sUl.className = "cs-delib-research-samples";
              rt.samples.slice(0, 6).forEach((sm) => {
                const sLi = document.createElement("li");
                const rawStr = String(sm);
                const docMatch = rawStr.match(/^<untrusted_governance_doc[^>]*doc_id="([^"]*)"[^>]*authority_tier="([^"]*)"[^>]*>([\s\S]*)<\/untrusted_governance_doc>$/);
                sLi.textContent = docMatch
                  ? `📄 [${docMatch[1]} · ${docMatch[2]}] ${docMatch[3]}`
                  : rawStr;
                sUl.appendChild(sLi);
              });
              rLi.appendChild(sUl);
            }
            rUl.appendChild(rLi);
          });
          rDet.appendChild(rUl);
          bubble.appendChild(rDet);
        }

        const evRefs = Array.isArray(t.evidence_refs) ? t.evidence_refs : [];
        if (evRefs.length > 0) {
          const det = document.createElement("details");
          det.className = "cs-delib-ev-details";
          const sum = document.createElement("summary");
          sum.textContent = delibT(`참고한 실제 데이터 ${evRefs.length}건 ▾`, `Referenced data (${evRefs.length}) ▾`);
          det.appendChild(sum);
          const evCards = document.createElement("div");
          evCards.className = "cs-delib-ev-card-list";
          evRefs.forEach((ev) => {
            evCards.appendChild(createDelibEvidenceCardEl(ev));
          });
          det.appendChild(evCards);
          bubble.appendChild(det);
        }

        li.appendChild(bubble);
        turnList.appendChild(li);
      });

      syncDelibFocusClasses();
      if (chatViewport) {
        chatViewport.scrollTop = sessionChanged ? 0 : prevScrollTop;
      }
    }

    function renderDeliberationsPane(opts) {
      const forceRender = !!(opts && opts.force);
      const listEl = document.getElementById("delibSessionList");
      const cntEl = document.getElementById("delibCountLabel");
      renderDelibPolicyAndBudget();

      document.querySelectorAll("[data-delib-cad-filter]").forEach((btn) => {
        const on = btn.getAttribute("data-delib-cad-filter") === delibState.cadFilter;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });

      const calibChk = document.getElementById("delibShowCalibToggle");
      if (calibChk) calibChk.checked = !!delibState.showCalibration;

      let sessions = delibState.sessions;
      if (!isLiveModeNow()) {
        const sample = delibBuildSampleData();
        sessions = sample.sessions;
        Object.keys(sample.details).forEach((k) => delibState.detailCache.set(k, sample.details[k]));
      }

      const q = (delibState.searchQ || "").trim().toLowerCase();
      const filtered = sessions.filter((s) => {
        if (!delibState.showCalibration && s.cadence === "calibration") return false;
        if (delibState.cadFilter !== "all" && s.cadence !== delibState.cadFilter) return false;
        if (!q) return true;
        const hay = `${s.title_ko || ""} ${s.title_en || ""} ${(s.participants || []).join(" ")} ${(s.mentioned_agents || []).join(" ")} ${s.category || ""}`.toLowerCase();
        return hay.includes(q);
      });

      if (cntEl) {
        cntEl.textContent = delibT(`${filtered.length}건`, `${filtered.length} sessions`);
      }

      if (filtered.length > 0 && (!delibState.selectedId || !filtered.some((s) => s.id === delibState.selectedId))) {
        delibState.selectedId = filtered[0].id;
      }

      const langKey = delibIsEn() ? "en" : "ko";
      const listSig = `${filtered.map((s) => `${s.id}:${s.total_tokens}:${s.mention_count}`).join(",")}|${delibState.selectedId}|${delibState.cadFilter}|${delibState.showCalibration}|${q}|${langKey}|${isLiveModeNow() ? "live" : "sample"}|${delibState.loading}`;

      if (listEl && (forceRender || delibState.lastListSig !== listSig)) {
        delibState.lastListSig = listSig;
        const prevListScroll = listEl.scrollTop;
        delibClearEl(listEl);
        if (filtered.length === 0) {
          const empty = document.createElement("div");
          empty.setAttribute("role", "status");
          empty.setAttribute("aria-live", "polite");
          empty.style.padding = "18px 14px";
          empty.style.fontSize = "12px";
          empty.style.color = "var(--cs-text-soft)";
          empty.textContent = delibState.loading
            ? delibT("토론 이력을 불러오는 중입니다...", "Loading deliberation history...")
            : delibT(
                "표시할 토론이 없습니다. 필터를 조정하거나 상단 '지금 1회 토론 실행'을 눌러 보세요.",
                "No matching deliberations. Adjust filters or click 'Run 1 Deliberation Now'."
              );
          listEl.appendChild(empty);
          renderDelibSessionDetail(null, { force: forceRender });
          return;
        }

        filtered.forEach((s) => {
          const isActive = s.id === delibState.selectedId;
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `delib-sess-item${isActive ? " is-active" : ""}`;
          btn.setAttribute("data-delib-id", s.id);
          if (isActive) btn.setAttribute("aria-current", "true");

          const topRow = document.createElement("div");
          topRow.className = "delib-sess-top";
          const cadTone = (DELIB_CADENCE_META[s.cadence] && DELIB_CADENCE_META[s.cadence].tone) || "neutral";
          topRow.appendChild(delibMakeBadge(delibCadLabel(s.cadence), cadTone));
          const when = document.createElement("time");
          if (s.created_at) {
            when.setAttribute("data-fdai-reltime", String(s.created_at));
            when.setAttribute("datetime", String(s.created_at));
            when.title = String(s.created_at);
          }
          when.textContent = s.created_at ? H.localClock(s.created_at) : "";
          topRow.appendChild(when);
          btn.appendChild(topRow);

          const title = document.createElement("strong");
          title.className = "delib-sess-title";
          title.textContent = delibPickBi(s.title_ko, s.title_en) || s.id;
          btn.appendChild(title);

          const meta = document.createElement("div");
          meta.className = "delib-sess-meta";
          const catSpan = document.createElement("span");
          catSpan.className = "ag-tj-kind-tag";
          catSpan.textContent = delibCatLabel(s.category);
          meta.appendChild(catSpan);

          const statsSpan = document.createElement("span");
          statsSpan.textContent = `@${s.mention_count || 0} · ${delibFmtNum(s.total_tokens || 0)} tok`;
          meta.appendChild(statsSpan);
          if (s.consensus_state === "conflicting") {
            const sig = document.createElement("span");
            sig.className = "delib-session-signal is-conflict";
            sig.textContent = delibT("이견 중재", "Conflict");
            meta.appendChild(sig);
          } else if (String(s.model_used || "").includes("mixed")) {
            const sig = document.createElement("span");
            sig.className = "delib-session-signal";
            sig.textContent = delibT("혼합 검증", "Mixed");
            meta.appendChild(sig);
          }
          btn.appendChild(meta);

          btn.addEventListener("click", () => {
            if (delibState.selectedId === s.id) return;
            delibState.selectedId = s.id;
            syncDelibUrl(s.id, { push: true });
            renderDeliberationsPane();
            loadDeliberationDetail(s.id);
          });
          listEl.appendChild(btn);
        });
        listEl.scrollTop = prevListScroll;
      }

      if (delibState.selectedId) {
        const cached = delibState.detailCache.get(delibState.selectedId);
        if (cached) {
          renderDelibSessionDetail(cached, { force: forceRender });
        } else if (isLiveModeNow()) {
          loadDeliberationDetail(delibState.selectedId);
        }
      }
      if (isLiveModeNow() && actState.view === "deliberations") {
        ensureDelibSseStream();
      } else {
        closeDelibSseStream();
      }
      syncDelibInterveneComposerState();
      if (forceRender) {
        applyDomainI18nSync(document.getElementById("actPaneDeliberations"));
      }
    }

    function delibCacheSet(id, sess) {
      if (!id || !sess) return;
      if (delibState.detailCache.size >= 32 && !delibState.detailCache.has(id)) {
        const oldest = delibState.detailCache.keys().next().value;
        if (oldest != null) delibState.detailCache.delete(oldest);
      }
      delibState.detailCache.set(id, sess);
    }

    async function loadDeliberationDetail(sessionId) {
      if (!sessionId) return;
      if (!isLiveModeNow()) {
        const sample = delibBuildSampleData();
        if (sample.details[sessionId]) {
          renderDelibSessionDetail(sample.details[sessionId]);
        }
        return;
      }
      if (delibState.detailCache.has(sessionId)) {
        renderDelibSessionDetail(delibState.detailCache.get(sessionId));
        return;
      }
      if (delibDetailAbortCtrl && typeof delibDetailAbortCtrl.abort === "function") {
        try { delibDetailAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      delibDetailAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const mySeq = ++delibState.detailReqSeq;
      try {
        const fetchOpts = { headers: { Accept: "application/json" } };
        if (delibDetailAbortCtrl) fetchOpts.signal = delibDetailAbortCtrl.signal;
        const res = await fetch(`/api/v4/agents/deliberations/${encodeURIComponent(sessionId)}`, fetchOpts);
        if (!res.ok || mySeq !== delibState.detailReqSeq) return;
        const env = await res.json();
        const sess = env && env.data && env.data.session;
        if (sess && sess.id && mySeq === delibState.detailReqSeq) {
          delibCacheSet(sessionId, sess);
          if (delibState.selectedId === sessionId) {
            renderDelibSessionDetail(sess);
            if (delibState.drawerMode === "prompts") {
              renderDelibPromptInspector(sess);
            }
          }
        }
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    async function fetchDeliberationsOverview(force, opts) {
      const silent = !!(opts && opts.silent);
      if (!isLiveModeNow()) {
        renderDeliberationsPane();
        return;
      }
      if (delibState.loading && !force) return;
      delibState.loading = true;
      const wbBusyEl = document.getElementById("delibWorkbench");
      if (wbBusyEl) wbBusyEl.setAttribute("aria-busy", "true");
      // Only show initial loading message before first load - never flicker during background refreshes!
      if (!silent && !delibState.loaded) {
        renderDeliberationsPane();
      }
      try {
        const prevIds = new Set(delibState.sessions.map((s) => s.id));
        const res = await fetch("/api/v4/agents/deliberations?limit=40", {
          headers: { Accept: "application/json" }
        });
        if (res.ok) {
          const env = await res.json();
          const data = env && env.data;
          if (data) {
            const nextSessions = Array.isArray(data.items) ? data.items : [];
            const newlyArrived = delibState.loaded
              ? nextSessions.filter((s) => !prevIds.has(s.id) && (delibState.showCalibration || s.cadence !== "calibration"))
              : [];
            delibState.sessions = nextSessions;
            if (data.policy) delibState.policy = data.policy;
            if (data.usage) delibState.usage = data.usage;
            if (data.roi) delibState.roi = data.roi;
            if (data.calibration) {
              delibState.calibration = data.calibration;
              if (data.calibration.presets) delibState.presets = data.calibration.presets;
            }
            delibState.loaded = true;
            if (silent && newlyArrived.length > 0 && delibState.selectedId && delibState.selectedId !== newlyArrived[0].id) {
              delibState.pendingNewCount += newlyArrived.length;
              const notice = document.getElementById("delibNewNoticeBtn");
              if (notice) {
                notice.hidden = false;
                notice.textContent = delibT(
                  `새 토론 ${delibState.pendingNewCount}건 도착 · 최신 토론 보기`,
                  `${delibState.pendingNewCount} new deliberation(s) arrived · View latest`
                );
              }
            }
          }
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("agents", _e);
      } finally {
        delibState.loading = false;
        const wbBusyDone = document.getElementById("delibWorkbench");
        if (wbBusyDone) wbBusyDone.setAttribute("aria-busy", "false");
        renderDeliberationsPane();
        if (delibState.pendingDtab && actState.view === "deliberations") {
          const dt = delibState.pendingDtab;
          delibState.pendingDtab = "";
          openDelibDrawer(dt, null, { skipUrlSync: true });
        }
      }
    }

    function collectDelibPolicyForm() {
      const getChk = (id) => { const el = document.getElementById(id); return !!(el && el.checked); };
      const getStr = (id, def) => { const el = document.getElementById(id); return el ? String(el.value || def) : def; };
      const getNum = (id, def) => { const el = document.getElementById(id); const n = Number(el && el.value); return Number.isFinite(n) ? Math.round(n) : def; };
      const mHm = delibParseHm(getStr("delibCadMorningTime", "09:00"), 9, 0);
      const wHm = delibParseHm(getStr("delibCadWeeklyTime", "10:00"), 10, 0);
      const moHm = delibParseHm(getStr("delibCadMonthlyTime", "10:00"), 10, 0);
      const prev = delibState.policy || {};
      const prevSit = (prev.cadences && prev.cadences.situational) || {};
      const prevBudget = prev.budget || {};
      const prevMentions = prev.mentions || {};
      const cats = { security: true, resilience: true, cost: true, distillation: true, improvement: true };
      document.querySelectorAll("[data-delib-cat]").forEach((cb) => {
        const k = cb.getAttribute("data-delib-cat");
        if (k) cats[k] = !!cb.checked;
      });
      return {
        enabled: getChk("delibPolEnabled"),
        timezone_offset_minutes: prev.timezone_offset_minutes ?? 540,
        scope_filter: prev.scope_filter || "all",
        custom_focus_note: getStr("delibPolFocusNote", "").trim(),
        cadences: {
          morning: { enabled: getChk("delibCadMorningEn"), hour: mHm.hour, minute: mHm.minute },
          weekly: { enabled: getChk("delibCadWeeklyEn"), weekday: getNum("delibCadWeeklyDay", 1), hour: wHm.hour, minute: wHm.minute },
          monthly: { enabled: getChk("delibCadMonthlyEn"), day: getNum("delibCadMonthlyDay", 1), hour: moHm.hour, minute: moHm.minute },
          situational: {
            enabled: getChk("delibCadSitEn"),
            on_unanswered_security_or_incident: prevSit.on_unanswered_security_or_incident ?? true,
            unanswered_wait_minutes: getNum("delibCadSitWait", 15),
            on_new_high_exposure: prevSit.on_new_high_exposure ?? true,
            on_hil_expiring: prevSit.on_hil_expiring ?? true,
            cooldown_minutes: getNum("delibCadSitCooldown", 60),
            max_per_day: prevSit.max_per_day ?? 6
          }
        },
        categories: cats,
        budget: {
          preset: delibState.selectedPreset || "recommended",
          daily_token_cap: getNum("delibDailyLimitInput", 18000),
          monthly_token_cap: getNum("delibMonthlyLimitInput", 195000),
          session_token_cap: delibState.selectedSessionCap || prevBudget.session_token_cap || 6000,
          emergency_reserve_pct: getNum("delibReservePctInput", 20)
        },
        mentions: {
          enabled: getChk("delibPolMentionsEn"),
          max_mentions_per_session: delibState.selectedMaxMentions || prevMentions.max_mentions_per_session || 4,
          max_mention_depth: prevMentions.max_mention_depth ?? 1
        },
        escalation: {
          enabled: getChk("delibEscEnabled"),
          escalate_on_weekly_monthly_situational: (prev.escalation && prev.escalation.escalate_on_weekly_monthly_situational) !== false,
          escalate_on_conflict: getChk("delibEscConflict"),
          prefer_mixed_model_critic: getChk("delibEscMixed"),
          max_escalation_budget_pct: getNum("delibEscMaxPct", 35)
        },
        updated_at: prev.updated_at || ""
      };
    }

    // Bind Deliberation Panel UI controls
    document.querySelectorAll("[data-delib-cad-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        delibState.cadFilter = btn.getAttribute("data-delib-cad-filter") || "all";
        syncAgentUrlParams({ cad: delibState.cadFilter });
        renderDeliberationsPane();
      });
    });

    document.getElementById("delibShowCalibToggle")?.addEventListener("change", (ev) => {
      delibState.showCalibration = !!ev.currentTarget.checked;
      syncAgentUrlParams({ calib: delibState.showCalibration ? "1" : null });
      renderDeliberationsPane();
    });

    const debouncedDelibSearchSync = debounce(() => {
      syncAgentUrlParams({ dq: delibState.searchQ.trim() });
    }, 220);
    document.getElementById("delibSearchInput")?.addEventListener("input", (ev) => {
      delibState.searchQ = String(ev.currentTarget.value || "");
      debouncedDelibSearchSync();
      renderDeliberationsPane();
    });

    const toggleBriefRail = (nextOpen) => {
      const wb = document.getElementById("delibWorkbench");
      const btn = document.getElementById("delibBriefToggleBtn");
      const isNarrow = window.innerWidth <= 1180;
      const currentlyOpen = wb
        ? (isNarrow ? wb.classList.contains("is-brief-force-open") : !wb.classList.contains("is-brief-collapsed"))
        : !!delibState.briefOpen;
      delibState.briefOpen = typeof nextOpen === "boolean" ? nextOpen : !currentlyOpen;
      if (wb) {
        wb.classList.toggle("is-brief-collapsed", !isNarrow && !delibState.briefOpen);
        wb.classList.toggle("is-brief-force-open", isNarrow && delibState.briefOpen);
      }
      if (btn) btn.setAttribute("aria-expanded", String(delibState.briefOpen));
    };
    document.getElementById("delibBriefToggleBtn")?.addEventListener("click", () => toggleBriefRail());
    document.getElementById("delibBriefCloseBtn")?.addEventListener("click", () => toggleBriefRail(false));

    document.getElementById("delibNewNoticeBtn")?.addEventListener("click", (ev) => {
      ev.currentTarget.hidden = true;
      delibState.pendingNewCount = 0;
      const firstVis = delibState.sessions.find((s) => delibState.showCalibration || s.cadence !== "calibration");
      if (firstVis) {
        delibState.selectedId = firstVis.id;
        renderDeliberationsPane();
        loadDeliberationDetail(firstVis.id);
      }
    });

    document.getElementById("delibPolicyToggleBtn")?.addEventListener("click", () => openDelibDrawer("policy"));
    document.getElementById("delibRunToggleBtn")?.addEventListener("click", () => openDelibDrawer("run"));
    document.getElementById("delibAllPromptsBtn")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibBriefPromptBtn")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibDrawerTabPolicy")?.addEventListener("click", () => openDelibDrawer("policy"));
    document.getElementById("delibDrawerTabRun")?.addEventListener("click", () => openDelibDrawer("run"));
    document.getElementById("delibDrawerTabPrompts")?.addEventListener("click", () => openDelibDrawer("prompts"));
    document.getElementById("delibCopyAllPromptsBtn")?.addEventListener("click", () => {
      const curSess = delibState.detailCache.get(delibState.selectedId);
      const txt = buildFullPromptPlainText(curSess);
      if (!txt) return;
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(txt).catch(() => {});
      }
      showLocalToast(delibT("전체 프롬프트가 클립보드에 복사되었습니다.", "Copied full session prompts to clipboard."));
    });
    document.getElementById("delibDrawerCloseBtn")?.addEventListener("click", () => closeDelibDrawer());
    document.getElementById("delibRunCancelBtn")?.addEventListener("click", () => closeDelibDrawer());
    document.getElementById("delibDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeDelibDrawer();
    });

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        const bd = document.getElementById("delibDrawerBackdrop");
        if (bd && !bd.hidden) {
          e.preventDefault();
          closeDelibDrawer();
          return;
        }
        const wb = document.getElementById("delibWorkbench");
        if (wb && wb.classList.contains("is-brief-force-open")) {
          e.preventDefault();
          toggleBriefRail(false);
        }
        return;
      }
      if (["ArrowDown", "ArrowUp", "Home", "End", "PageDown", "PageUp"].includes(e.key) || (/^[1-9]$/.test(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey)) {
        const active = document.activeElement;
        const curItem = active instanceof Element ? active.closest("#delibTurnList [data-turn-idx]") : null;
        if (!curItem) return;
        const items = [...document.querySelectorAll("#delibTurnList [data-turn-idx]")];
        if (items.length < 2) return;
        const idx = items.indexOf(curItem);
        if (idx < 0) return;
        e.preventDefault();
        let nextIdx = idx;
        if (e.key === "Home") nextIdx = 0;
        else if (e.key === "End") nextIdx = items.length - 1;
        else if (e.key === "PageDown") nextIdx = Math.min(items.length - 1, idx + 3);
        else if (e.key === "PageUp") nextIdx = Math.max(0, idx - 3);
        else if (/^[1-9]$/.test(e.key)) nextIdx = Math.min(items.length - 1, Number(e.key) - 1);
        else nextIdx = (idx + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
        const target = items[nextIdx];
        if (target instanceof HTMLElement) {
          target.focus();
          const liveEl = document.getElementById("delibStatusLiveRegion");
          if (liveEl) liveEl.textContent = target.getAttribute("aria-label") || "";
          try { target.scrollIntoView({ block: "nearest", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        }
      }
    });

    document.getElementById("delibToggleAllMsgsBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      const expandAll = btn.getAttribute("aria-pressed") !== "true";
      const bodies = [...document.querySelectorAll("#delibTurnList .cs-delib-turn-body")];
      const btns = [...document.querySelectorAll("#delibTurnList .cs-delib-expand-btn")];
      bodies.forEach((b) => {
        if (b.nextElementSibling && b.nextElementSibling.classList.contains("cs-delib-expand-btn")) {
          b.classList.toggle("is-clamped", !expandAll);
        }
      });
      btns.forEach((b) => {
        b.setAttribute("aria-expanded", String(expandAll));
        b.textContent = expandAll ? delibT("접기", "Collapse") : delibT("전문 펼치기", "Expand full message");
      });
      btn.setAttribute("aria-pressed", String(expandAll));
      btn.textContent = expandAll ? delibT("전체 접기", "Collapse All") : delibT("전체 펼치기", "Expand All");
      const liveEl = document.getElementById("delibStatusLiveRegion");
      if (liveEl) {
        liveEl.textContent = expandAll
          ? delibT(`긴 토론 메시지 ${btns.length}건을 모두 펼쳤습니다.`, `Expanded ${btns.length} long deliberation messages.`)
          : delibT(`긴 토론 메시지 ${btns.length}건을 모두 접었습니다.`, `Collapsed ${btns.length} long deliberation messages.`);
      }
    });
    document.getElementById("delibCopyMdBtn")?.addEventListener("click", (ev) => {
      const s = delibState.detailCache.get(delibState.selectedId);
      if (!s) {
        showLocalToast(delibT("복사할 심의 세션이 선택되지 않았습니다.", "No deliberation session selected."));
        return;
      }
      const title = delibPickBi(s.title_ko, s.title_en) || s.id;
      const summary = delibPickBi(s.summary_ko, s.summary_en) || "—";
      const turns = Array.isArray(s.turns) ? s.turns : [];
      const lines = [
        `## ${title}`,
        `- 세션 ID: \`${s.id}\``,
        `- 요약: ${summary}`,
        "",
        "### 심의 타임라인",
        ...turns.map((t, i) => `${i + 1}. **${t.speaker_agent || "Agent"}**: ${delibPickBi(t.body_ko, t.body_en).replace(/\s+/g, " ").trim()}`)
      ];
      copyText(lines.join("\n"), delibT("심의 타임라인 마크다운 요약", "Deliberation markdown summary"), ev.currentTarget);
      pushAgentsActivity("deliberations.copy_markdown", s.id);
    });
    document.getElementById("delibScratchpadBtn")?.addEventListener("click", (ev) => {
      const s = delibState.detailCache.get(delibState.selectedId);
      if (!s) {
        showLocalToast(delibT("스냅샷을 추가할 심의 세션이 선택되지 않았습니다.", "No deliberation session selected."));
        return;
      }
      const title = delibPickBi(s.title_ko, s.title_en) || s.id;
      const summary = delibPickBi(s.summary_ko, s.summary_en) || "—";
      const turns = Array.isArray(s.turns) ? s.turns : [];
      const body = [
        `- 세션 ID: \`${s.id}\``,
        `- 참여 발언: ${fmtAgentsNum(turns.length)}건`,
        `- 요약: ${summary}`
      ].join("\n");
      appendAgentsScratchpad(`심의 요약: ${title}`, body, ev.currentTarget);
    });
    document.getElementById("delibChecklistBtn")?.addEventListener("click", (ev) => {
      const s = delibState.detailCache.get(delibState.selectedId);
      if (!s) {
        showLocalToast(delibT("체크리스트에 추가할 심의 세션이 선택되지 않았습니다.", "No deliberation session selected."));
        return;
      }
      const title = delibPickBi(s.title_ko, s.title_en) || s.id;
      const summary = delibPickBi(s.summary_ko, s.summary_en) || "—";
      addAgentsChecklistItem(
        `[협업 심의] ${title} 후속 조치`,
        `세션 ID: ${s.id} · 요약: ${summary}`,
        ev.currentTarget
      );
    });

    document.getElementById("delibAskChatBtn")?.addEventListener("click", () => {
      const s = delibState.detailCache.get(delibState.selectedId);
      const title = s ? delibPickBi(s.title_ko, s.title_en) : "";
      const summary = s ? delibPickBi(s.summary_ko, s.summary_en) : "";
      const prompt = s
        ? delibT(
            `에이전트 토론 "${title}"의 Bragi 요약과 권고 사항을 바탕으로 우선 조치가 필요한 항목을 자세히 설명해 주세요.\n요약: ${summary}`,
            `Based on the agent deliberation "${title}", explain the top priority actions.\nSummary: ${summary}`
          )
        : "";
      if (window.FdaiChat && typeof window.FdaiChat.openWithPrompt === "function") {
        window.FdaiChat.openWithPrompt(prompt);
        return;
      }
      const chatTrigger = document.querySelector("[data-open-chat-context]");
      if (chatTrigger) chatTrigger.click();
      if (prompt) {
        setTimeout(() => {
          const inp = document.querySelector("#fdaiChatSidebar textarea, #fdaiChatSidebar input[type='text']");
          if (inp) {
            inp.value = prompt;
            inp.dispatchEvent(new Event("input", { bubbles: true }));
            inp.focus();
          }
        }, 120);
      }
    });

    document.getElementById("delibPolicyPanel")?.addEventListener("input", () => {
      delibState.policyDirty = true;
    });
    document.getElementById("delibPolicyPanel")?.addEventListener("change", () => {
      delibState.policyDirty = true;
    });

    document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const key = btn.getAttribute("data-delib-preset") || "recommended";
        delibState.selectedPreset = key;
        delibState.policyDirty = true;
        const p = delibState.presets && delibState.presets[key];
        if (p) {
          const dIn = document.getElementById("delibDailyLimitInput");
          const mIn = document.getElementById("delibMonthlyLimitInput");
          const rIn = document.getElementById("delibReservePctInput");
          if (dIn) dIn.value = String(p.daily_token_cap);
          if (mIn) mIn.value = String(p.monthly_token_cap);
          if (rIn) rIn.value = String(p.emergency_reserve_pct);
          if (p.session_token_cap != null) delibState.selectedSessionCap = Number(p.session_token_cap);
          if (p.max_mentions != null) delibState.selectedMaxMentions = Number(p.max_mentions);
        }
        renderDelibPolicyAndBudget();
      });
    });

    // Silent background refresh when live pulse ticks (zero flicker, chat/overlay/input/visibility-guarded, 20s debounce)
    window.addEventListener("fdai:live-pulse", () => {
      if (document.hidden || !isLiveModeNow() || actState.view !== "deliberations") return;
      if (isInteractiveOverlayOrInputBusy()) return;
      const now = Date.now();
      if (now - delibState.lastPulseRefreshAt < 20000) return;
      delibState.lastPulseRefreshAt = now;
      fetchDeliberationsOverview(false, { silent: true });
    });

    function closeDelibSseStream() {
      if (delibState.streamEs) {
        try { delibState.streamEs.close(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        delibState.streamEs = null;
      }
    }

    function syncDelibInterveneComposerState() {
      const input = document.getElementById("delibInterveneInput");
      const btn = document.getElementById("delibInterveneBtn");
      const live = isLiveModeNow();
      const canSend = live && Boolean(delibState.selectedId) && !delibState.intervening;
      if (input) {
        input.disabled = !live || !delibState.selectedId;
        input.placeholder = live
          ? delibT(
              "토론에 직접 참여하거나 @Njord · @Muninn · @Vidar 등으로 특정 에이전트에게 리서치 질문하세요...",
              "Join the roundtable or @Njord / @Muninn / @Vidar to ask a live researched question..."
            )
          : delibT(
              "Sample 모드에서는 읽기 전용 표본만 표시됩니다 (Live 모드에서 실시간 참여 가능)",
              "Sample mode is read-only (switch to Live mode for real-time intervention)"
            );
      }
      if (btn) btn.disabled = !canSend;
    }

    window.addEventListener("pagehide", () => {
      stopDelibRunProgress();
      closeDelibSseStream();
    });
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) closeDelibSseStream();
      else if (isLiveModeNow() && actState.view === "deliberations") ensureDelibSseStream();
    });
    document.querySelectorAll("[data-act-view]").forEach((b) => {
      b.addEventListener("click", () => {
        if (b.getAttribute("data-act-view") !== "deliberations") closeDelibSseStream();
      });
    });

    function ensureDelibSseStream() {
      if (!isLiveModeNow() || typeof EventSource !== "function") return;
      if (delibState.streamEs && delibState.streamEs.readyState !== 2) return;
      try {
        const es = new EventSource("/api/v4/agents/deliberations/stream");
        delibState.streamEs = es;
        es.addEventListener("deliberation-update", (ev) => {
          let msg = null;
          try { msg = JSON.parse(ev.data || "{}"); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); return; }
          if (!msg || !msg.session_id) return;
          const prog = document.getElementById("delibLiveProgress");
          const progTxt = document.getElementById("delibLiveProgressText");
          if (msg.event_kind === "deliberation_started" || msg.event_kind === "deliberation_bidding" || msg.event_kind === "deliberation_research") {
            if (prog) prog.hidden = false;
            if (progTxt) progTxt.textContent = delibPickBi(msg.detail_ko, msg.detail_en) || delibT("자율 리서치 토론 진행 중...", "Running autonomous research deliberation...");
          } else if (msg.event_kind === "deliberation_turn" && msg.turn) {
            if (prog && msg.status === "running") {
              prog.hidden = false;
              if (progTxt) progTxt.textContent = delibPickBi(msg.detail_ko, msg.detail_en) || "";
            }
            let cached = delibState.detailCache.get(msg.session_id);
            if (!cached) {
              cached = {
                id: msg.session_id,
                cadence: msg.cadence || "manual",
                category: msg.category || "security",
                title_ko: msg.title_ko || msg.session_id,
                title_en: msg.title_en || msg.session_id,
                summary_ko: "",
                summary_en: "",
                status: msg.status || "running",
                total_tokens: msg.total_tokens || 0,
                participants: [],
                artifacts: [],
                evidence_refs: [],
                turns: []
              };
              delibCacheSet(msg.session_id, cached);
            }
            const tIdx = Number(msg.turn.turn_index);
            const existingPos = (cached.turns || []).findIndex((x) => Number(x.turn_index) === tIdx);
            if (existingPos >= 0) cached.turns[existingPos] = msg.turn;
            else cached.turns.push(msg.turn);
            if (msg.turn.speaker_agent && !cached.participants.includes(msg.turn.speaker_agent)) {
              cached.participants.push(msg.turn.speaker_agent);
            }
            cached.total_tokens = Math.max(Number(cached.total_tokens) || 0, Number(msg.total_tokens) || 0);
            if (actState.view === "deliberations" && (delibState.selectedId === msg.session_id || delibState.running || delibState.escalating)) {
              delibState.selectedId = msg.session_id;
              delibState.lastDetailSig = "";
              renderDelibSessionDetail(cached, { force: true });
              const vp = document.getElementById("delibChatViewport");
              if (vp) vp.scrollTop = vp.scrollHeight;
            }
          } else if (msg.event_kind === "deliberation_completed") {
            if (prog) prog.hidden = true;
            // RT-DELIB-86: Invalidate streamed partial cache so final hot_meta & artifacts load immediately!
            delibState.detailCache.delete(msg.session_id);
            delibState.lastDetailSig = "";
            fetchDeliberationsOverview(false, { silent: false });
            if (delibState.selectedId === msg.session_id && isLiveModeNow()) {
              loadDeliberationDetail(msg.session_id);
            }
          }
        });
        es.onerror = () => {
          try { es.close(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
          if (delibState.streamEs === es) delibState.streamEs = null;
        };
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    document.getElementById("delibInterveneForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const input = document.getElementById("delibInterveneInput");
      const btn = document.getElementById("delibInterveneBtn");
      const curId = delibState.selectedId;
      const msgText = input ? String(input.value || "").trim() : "";
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 토론에 직접 참여할 수 있습니다.", "Switch to Live mode to intervene in a roundtable."));
        return;
      }
      if (!curId || !msgText || delibState.intervening) return;
      delibState.intervening = true;
      if (btn) btn.disabled = true;
      const prog = document.getElementById("delibLiveProgress");
      const progTxt = document.getElementById("delibLiveProgressText");
      if (prog) prog.hidden = false;
      if (progTxt) progTxt.textContent = delibT(
        "운영자 개입을 Var가 중재하여 담당 에이전트가 실시간 리서치 후 응답을 작성 중입니다...",
        "Var is mediating your question: specialist agent is researching live data to reply..."
      );
      try {
        const res = await fetch(`/api/v4/agents/deliberations/${encodeURIComponent(curId)}/intervene`, {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ message: msgText })
        });
        const resp = await res.json().catch(() => ({}));
        if (res.ok && resp.data && resp.data.ok) {
          if (input) input.value = "";
          delibState.detailCache.delete(curId);
          delibState.lastDetailSig = "";
          await loadDeliberationDetail(curId);
          const vp = document.getElementById("delibChatViewport");
          if (vp) vp.scrollTop = vp.scrollHeight;
          showLocalToast(delibT(
            `${resp.data.target_agent || "에이전트"}가 리서치 후 토론에 응답했습니다.`,
            `${resp.data.target_agent || "Agent"} researched and replied to your question.`
          ));
        } else {
          const errCode = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
          showLocalToast(delibT(`토론 개입 실패: ${errCode}`, `Intervention failed: ${errCode}`));
        }
      } catch (_) {
        showLocalToast(delibT("토론 개입 실패: 코어 서비스 연결을 확인하세요.", "Intervention failed: core unreachable."));
      } finally {
        delibState.intervening = false;
        if (btn) btn.disabled = false;
        if (prog) prog.hidden = true;
      }
    });

    document.getElementById("delibScrollTopBtn")?.addEventListener("click", () => {
      const vp = document.getElementById("delibChatViewport");
      if (vp) vp.scrollTo({ top: 0, behavior: "smooth" });
    });
    document.getElementById("delibScrollBottomBtn")?.addEventListener("click", () => {
      const vp = document.getElementById("delibChatViewport");
      if (vp) vp.scrollTo({ top: vp.scrollHeight, behavior: "smooth" });
    });

    const markDelibPolicyDirty = () => {
      delibState.policyDirty = true;
    };
    ["delibEscEnabled", "delibEscMixed", "delibEscConflict", "delibEscMaxPct", "delibPolEnabled", "delibPolMentionsEn"].forEach((id) => {
      const el = document.getElementById(id);
      if (el) {
        el.addEventListener("change", markDelibPolicyDirty);
        el.addEventListener("input", markDelibPolicyDirty);
      }
    });

    document.getElementById("delibEscalateBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const cur = delibState.detailCache.get(delibState.selectedId) || delibState.sessions.find((x) => x.id === delibState.selectedId);
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 상위 모델 심화 재토론을 실행할 수 있습니다.", "Switch to Live mode to escalate deliberation."));
        return;
      }
      if (!cur || !cur.id || delibState.escalating) return;
      const nowMs = Date.now();
      if (!delibState.escalateArmedUntil || nowMs > delibState.escalateArmedUntil) {
        delibState.escalateArmedUntil = nowMs + 8000;
        const resetLabel = btn.textContent;
        btn.textContent = delibT("확인 · 다시 클릭 시 상위 모델 재토론 실행", "Confirm · Click again to run Frontier debate");
        setTimeout(() => {
          if (!delibState.escalating && Date.now() >= delibState.escalateArmedUntil) {
            delibState.escalateArmedUntil = 0;
            btn.textContent = delibT("⬆ 상위 모델로 심화 재토론", "⬆ Escalate to Frontier Model") || resetLabel;
          }
        }, 8100);
        return;
      }
      delibState.escalateArmedUntil = 0;
      delibState.escalating = true;
      btn.disabled = true;
      const origTxt = delibT("⬆ 상위 모델로 심화 재토론", "⬆ Escalate to Frontier Model");
      btn.textContent = delibT("⬆ 상위 모델 심화 토론 중...", "⬆ Running escalated debate...");
      const prog = document.getElementById("delibLiveProgress");
      const progTxt = document.getElementById("delibLiveProgressText");
      if (prog) prog.hidden = false;
      if (progTxt) progTxt.textContent = delibT(
        "상위·이종 모델 교차 검증으로 심화 재토론을 진행하고 있습니다...",
        "Running Frontier & Mixed-Model escalated deliberation..."
      );
      try {
        const res = await fetch("/api/v4/agents/deliberations/run", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({
            cadence: cur.cadence === "calibration" ? "weekly" : (cur.cadence || "weekly"),
            category: cur.category || "auto",
            custom_topic: `Escalated deep re-deliberation of ${cur.id}`,
            force_tier: "tier2_frontier",
            parent_session_id: cur.id
          })
        });
        const resp = await res.json().catch(() => ({}));
        const created = resp && (resp.session || (resp.data && resp.data.session));
        if (res.ok && created && created.id) {
          delibState.detailCache.set(created.id, created);
          delibState.selectedId = created.id;
          delibState.lastDetailSig = "";
          await fetchDeliberationsOverview(false, { silent: false });
          renderDelibSessionDetail(created, { force: true });
          showLocalToast(delibT("상위 모델 심화 재토론이 완료되었습니다.", "Escalated deliberation completed."));
        } else {
          const err = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
          showLocalToast(delibT(`심화 재토론 실패: ${err}`, `Escalation failed: ${err}`));
        }
      } catch (_) {
        showLocalToast(delibT("코어 서비스 연결 실패", "Core service unreachable"));
      } finally {
        delibState.escalating = false;
        btn.disabled = false;
        btn.textContent = origTxt;
        if (prog) prog.hidden = true;
      }
    });

    ["delibDailyLimitInput", "delibMonthlyLimitInput", "delibReservePctInput"].forEach((id) => {
      document.getElementById(id)?.addEventListener("input", () => {
        delibState.selectedPreset = "custom";
        document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
          const on = btn.getAttribute("data-delib-preset") === "custom";
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
      });
    });

    document.getElementById("delibSavePolicyBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const statusEl = document.getElementById("delibPolicyStatus");
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Sample 모드에서는 정책을 저장할 수 없습니다.", "Cannot save policy in Sample mode."));
        return;
      }
      if (delibState.saving) return;
      delibState.saving = true;
      btn.disabled = true;
      if (statusEl) statusEl.textContent = delibT("저장 중...", "Saving...");
      try {
        const payload = collectDelibPolicyForm();
        const res = await fetch("/api/v4/agents/deliberations/policy", {
          method: "PUT",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(payload)
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok) {
          delibState.policyDirty = false;
          if (data.policy) delibState.policy = data.policy;
          if (statusEl) statusEl.textContent = delibT("저장 완료 · 감사 로그 기록됨", "Saved · Audit logged");
          renderDelibPolicyAndBudget();
          showLocalToast(delibT("토론 주기·예산 정책이 저장되었습니다.", "Deliberation policy saved."));
        } else {
          const errMsg = (data && data.error) || `HTTP ${res.status}`;
          if (statusEl) statusEl.textContent = delibT(`저장 실패: ${errMsg}`, `Save failed: ${errMsg}`);
        }
      } catch (_) {
        if (statusEl) statusEl.textContent = delibT("코어 서비스 연결 실패", "Core service unreachable");
      } finally {
        delibState.saving = false;
        btn.disabled = false;
      }
    });

    document.getElementById("delibCalibrateBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const statusEl = document.getElementById("delibPolicyStatus");
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 현재 모델 실측을 실행할 수 있습니다.", "Switch to Live mode to calibrate."));
        return;
      }
      if (delibState.calibrating) return;
      delibState.calibrating = true;
      btn.disabled = true;
      const origLabel = btn.textContent;
      btn.textContent = delibT("4대 주기 실측 중...", "Calibrating 4 cadences...");
      if (statusEl) statusEl.textContent = delibT("실제 토론 4주기 드라이런 측정 중...", "Measuring 4 cadence dry-runs...");
      try {
        const res = await fetch("/api/v4/agents/deliberations/calibrate", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: "{}"
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok && data.calibration) {
          delibState.calibration = data.calibration;
          if (data.calibration.presets) delibState.presets = data.calibration.presets;
          renderDelibPolicyAndBudget();
          if (statusEl) statusEl.textContent = delibT("실측 완료 · 최소/권장/최대 갱신됨", "Calibration complete · Presets updated");
          showLocalToast(delibT("토큰 예산 최소·권장·최대 프리셋이 실측 갱신되었습니다.", "Budget presets calibrated."));
        } else {
          if (statusEl) statusEl.textContent = delibT("실측 실패", "Calibration failed");
        }
      } catch (_) {
        if (statusEl) statusEl.textContent = delibT("코어 서비스 연결 실패", "Core service unreachable");
      } finally {
        delibState.calibrating = false;
        btn.disabled = false;
        btn.textContent = origLabel;
      }
    });

    document.getElementById("delibRunConfirmBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서만 실시간 토론을 실행할 수 있습니다.", "Live mode required to run deliberation."));
        return;
      }
      if (delibState.running) return;
      delibState.running = true;
      btn.disabled = true;
      const origLabel = btn.textContent;
      btn.textContent = delibT("토론 진행 중...", "Deliberating...");
      closeDelibDrawer();
      startDelibRunProgress();
      try {
        const cadence = (document.getElementById("delibRunCadence")?.value) || "morning";
        const catRaw = (document.getElementById("delibRunCategory")?.value) || "auto";
        const hint = (document.getElementById("delibRunHint")?.value || "").trim();
        const body = { cadence, trigger_kind: "manual" };
        if (catRaw !== "auto") body.category = catRaw;
        if (hint) body.custom_topic = hint;
        const res = await fetch("/api/v4/agents/deliberations/run", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body)
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok && data.session) {
          delibCacheSet(data.session.id, data.session);
          delibState.selectedId = data.session.id;
          delibState.pendingNewCount = 0;
          const notice = document.getElementById("delibNewNoticeBtn");
          if (notice) notice.hidden = true;
          await fetchDeliberationsOverview(true, { silent: true });
          renderDelibSessionDetail(data.session, { force: true });
          showLocalToast(delibT("에이전트 토론이 완료되어 기록되었습니다.", "Agent deliberation completed and recorded."));
        } else {
          showLocalToast(delibT(
            `토론 실행 실패: ${(data && data.error) || res.status}`,
            `Deliberation failed: ${(data && data.error) || res.status}`
          ));
        }
      } catch (_) {
        showLocalToast(delibT("코어 서비스에 연결할 수 없습니다.", "Unable to reach core service."));
      } finally {
        stopDelibRunProgress();
        delibState.running = false;
        btn.disabled = false;
        btn.textContent = origLabel;
      }
    });
