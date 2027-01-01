// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- AI MODEL COST ---------------- */
      // <fdai-ov-llm-row>
      /** Identity of one usage row. One model has a row for each tier and each use, so its name alone names several. */
      function ovLlmRowId(m) {
        return `llm:${m.tier || "none"}:${m.model_key || "model"}${m.capability_id ? `:${m.capability_id}` : ""}`;
      }
      /** The usage row that a drawer was opened for, or null. It never falls back to another row. */
      function ovLlmRowOf(models, itemId) {
        return (models || []).find((m) => m && ovLlmRowId(m) === itemId) || null;
      }

      /** Tier of a usage row as it was recorded. A model that the chat picked by itself has no tier. */
      function ovLlmTier(m) {
        const tier = String(m?.tier || "").toUpperCase();
        if (tier === "T0") return { key: "T0", ko: "규칙 처리", en: "Rules only", tone: "live" };
        if (tier === "T1") return { key: "T1", ko: "빠른 판단", en: "Quick check", tone: "neutral" };
        if (tier === "T2") return { key: "T2", ko: "심층 분석", en: "Deep analysis", tone: "human" };
        return { key: "NONE", ko: "자동 선택", en: "Picked by chat", tone: "neutral" };
      }

      /** Calls and tokens of one period. */
      function ovLlmBucket(b) {
        const [t1, t2, none] = [b.t1_tokens, b.t2_tokens, b.untiered_tokens].map((v) => Number(v || 0));
        const [c1, c2, cn] = [b.t1_invocations, b.t2_invocations, b.untiered_invocations].map((v) => Number(v || 0));
        return { t1, t2, none, c1, c2, cn, tokens: t1 + t2 + none, calls: c1 + c2 + cn };
      }

      /**
       * What is known about the cost of some calls: "unknown", "partial" or "known".
       * A call without a price record has an unknown cost. An older server sends 0 for it.
       */
      function ovLlmCostState(cost, priced, calls) {
        if (typeof cost !== "number") return "unknown";
        if (typeof priced !== "number") return cost === 0 && calls > 0 ? "unknown" : "known";
        return priced <= 0 && calls > 0 ? "unknown" : priced < calls ? "partial" : "known";
      }

      /** Dollars without turning a small amount into zero. `exact` is for the detail panel. */
      function ovLlmMoney(value, isEn, exact) {
        if (value === 0) return "$0";
        if (value >= 0.01) return `$${value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
        if (exact) return `$${value.toFixed(8).replace(/0+$/, "")}`;
        return isEn ? "Under $0.01" : "$0.01 미만";
      }

      /** Every hour or day of the period up to now, also the ones without a call. */
      function ovLlmSlots(buckets, range, nowMs) {
        const unit = range === "24h" ? 3600e3 : 86400e3;
        const count = { "24h": 24, "7d": 7 }[range] || 30;
        const shift = 9 * 3600e3; // The server cuts days at midnight in Seoul.
        const floor = (ms) => Math.floor((ms + shift) / unit) * unit - shift;
        const last = floor(nowMs);
        const slots = Array.from({ length: count + 1 }, (_, i) => ({ at: last - (count - i) * unit, t1: 0, t2: 0, none: 0, c1: 0, c2: 0, cn: 0, tokens: 0, calls: 0, cost: null, priced: 0 }));
        (buckets || []).forEach((b) => {
          const at = floor(Date.parse(b.bucket_at));
          const slot = slots.find((s) => s.at === at);
          if (!slot) return;
          Object.entries(ovLlmBucket(b)).forEach(([k, v]) => { slot[k] += v; });
          if (typeof b.cost_usd === "number") slot.cost = (slot.cost || 0) + b.cost_usd;
          slot.priced = typeof b.priced_invocations === "number" ? slot.priced + b.priced_invocations : undefined;
        });
        return slots;
      }
      // </fdai-ov-llm-row>

      const OV_LLM_USES = {
        "chat.intent": ["채팅 질문 이해", "Chat: reading the question"],
        "chat.generation": ["채팅 답변 작성", "Chat: writing the answer"],
        "chat.generation_repair": ["채팅 답변 다시 쓰기", "Chat: rewriting the answer"],
        "chat.number_review": ["채팅 답변의 숫자 확인", "Chat: checking the numbers"],
        "chat.result_change": ["정기 점검 결과 비교", "Regular checks: comparing results"],
        "t1.embedding": ["비슷한 사례 찾기", "Finding similar cases"],
        "t1.narrator": ["상황 설명 작성", "Describing the situation"],
        "t1.judge": ["1차 판단", "First judgment"],
        "t1.classifier": ["이벤트 분류", "Sorting events"],
        "t2.reasoner.primary": ["심층 원인 분석", "Deep cause analysis"],
        "t2.reasoner.secondary": ["보조 원인 분석", "Second cause analysis"],
        "t2.reasoner.verifier": ["분석 결과 검증", "Checking the analysis"],
        "t2.reasoner.fallback": ["대체 모델 분석", "Analysis by a backup model"],
        "t2.reasoner.escalated": ["추가 심층 분석", "Further deep analysis"],
      };
      const OV_LLM_SCOPES = [
        [/^regular_check/, "정기 점검", "Regular checks"],
        [/^background_inv/, "백그라운드 조사", "Background investigations"],
        [/control/, "자동 운영 점검", "Automatic operation"],
        [/chat|deck/, "AI 채팅", "AI chat"],
        [/incident|rca/, "장애 원인 분석", "Incident analysis"],
        [/security|code/, "보안 점검", "Security checks"],
      ];
      const OV_LLM_RANGES = { "24h": ["최근 24시간", "Last 24 hours"], "7d": ["최근 7일", "Last 7 days"], "30d": ["최근 30일", "Last 30 days"] };
      let ovLlmTierPick = "all";

      const ovLlmTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovLlmCount = (n, ko, en) => ovLlmTx(`${fmtNum(n)}${ko}`, `${fmtNum(n)} ${en}`);
      const ovLlmRangeText = () => ovLlmTx(...(OV_LLM_RANGES[activeLlmRange] || OV_LLM_RANGES["30d"]));
      const ovLlmUse = (m) => (m.tier === "T0" ? ovLlmTx("규칙만으로 처리한 이벤트", "Events settled by rules") : ovLlmTx(...(OV_LLM_USES[String(m.capability_id || "").toLowerCase()] || ["기타 용도", "Other use"])));
      const ovLlmIsEn = () => String(document.documentElement.lang || "").startsWith("en");

      function ovLlmCostText(cost, priced, calls, exact) {
        const state = ovLlmCostState(cost, priced, calls);
        if (state === "unknown") return ovLlmTx("가격 미확인", "Price unknown");
        const money = ovLlmMoney(cost, ovLlmIsEn(), exact);
        return state === "partial" ? `${money} · ${ovLlmTx(`${fmtNum(calls - priced)}회 가격 미확인`, `price unknown for ${fmtNum(calls - priced)} calls`)}` : money;
      }

      /** Rows of the table: the events that rules settled, then the models. */
      function ovLlmRows(data) {
        const models = Array.isArray(data?.models) ? data.models : [];
        const rules = typeof data?.t0_invocations === "number"
          ? [{ tier: "T0", model_key: "deterministic-rules", capability_id: "", invocations: data.t0_invocations }] : [];
        return [...rules, ...models];
      }

      function ovLlmOpenRow(m, trigger) {
        const data = liveLlmData || {};
        const period = ovLlmRangeText();
        const tier = ovLlmTier(m);
        const common = { context: { entity_kind: "metric" }, id: ovLlmRowId(m), title: ovLlmUse(m), badge: { text: ovLlmTx(tier.ko, tier.en), tone: tier.tone } };
        if (tier.key === "T0") {
          return window.FdaiParts.drawer.open({
            ...common,
            summary: ovLlmTx(`${period} 동안 이벤트 ${fmtNum(m.invocations)}건을 AI를 부르지 않고 규칙만으로 판정했습니다.`, `${period}: rules settled ${fmtNum(m.invocations)} events without calling an AI model.`),
            facts: [
              [ovLlmTx("처리한 이벤트", "Events settled"), ovLlmCount(m.invocations, "건", "events")],
              [ovLlmTx("AI 없이 처리한 비율", "Share without AI"), fmtPct(data.t0_share_pct)],
              [ovLlmTx("사용 토큰", "Tokens used"), ovLlmTx("없음", "None")],
            ],
            next: { text: ovLlmTx("할 일은 없습니다.", "Nothing needs to be done."), links: [
              { label: ovLlmTx("운영 규칙 열기", "Open the operating rules"), href: "/governance/rules" },
              { label: ovLlmTx("호출 감사 이력 확인", "Check the audit record"), href: "/evidence/audit" },
            ] },
          }, trigger);
        }
        const state = ovLlmCostState(m.cost_total_usd, m.priced_invocations, m.invocations);
        const totalTokens = Number(data.total_tokens) || 0;
        return window.FdaiParts.drawer.open({
          ...common,
          meta: m.model_key,
          summary: [
            ovLlmTx(`${period} 동안 ${fmtNum(m.invocations)}회 호출해 토큰 ${fmtNum(m.total_tokens)}개를 썼습니다.`, `${period}: ${fmtNum(m.invocations)} calls used ${fmtNum(m.total_tokens)} tokens.`),
            state === "unknown" ? ovLlmTx("이 호출에는 가격 기록이 없어 비용을 계산하지 못했습니다.", "These calls have no price record, so their cost is unknown.") : "",
          ],
          facts: [
            [ovLlmTx("호출", "Calls"), ovLlmCount(m.invocations, "회", "calls")],
            [ovLlmTx("입력 / 출력 토큰", "Input / output tokens"), `${fmtNum(m.prompt_tokens)} / ${fmtNum(m.completion_tokens)}`],
            [ovLlmTx("호출당 평균 토큰", "Average tokens per call"), m.invocations > 0 ? fmtNum(Math.round(Number(m.total_tokens || 0) / m.invocations)) : null],
            [ovLlmTx("전체 토큰 중 비중", "Share of all tokens"), totalTokens > 0 ? `${((Number(m.total_tokens || 0) / totalTokens) * 100).toFixed(1)}%` : null],
            [ovLlmTx("추정 비용", "Estimated cost"), ovLlmCostText(m.cost_total_usd, m.priced_invocations, m.invocations, true)],
            [ovLlmTx("마지막 호출", "Last call"), m.last_call_at ? ovHumanize.timestamp(m.last_call_at) : null, ovLlmTx("시각을 받지 못했습니다", "The time was not received")],
          ],
          next: {
            text: ovLlmTx("할 일은 없습니다.", "Nothing needs to be done."),
            links: [
              { label: ovLlmTx("AI 모델 설정 열기", "Open AI model settings"), href: "/settings/models" },
              { label: ovLlmTx("호출 감사 이력 확인", "Check the audit record"), href: "/evidence/audit" },
            ],
          },
          refs: [[ovLlmTx("용도 코드", "Use code"), m.capability_id], [ovLlmTx("모델 배포", "Model deployment"), m.model_key], [ovLlmTx("처리 단계", "Tier"), m.tier]],
        }, trigger);
      }

      const OV_LLM_PARTS = [
        ["t1", "c1", "T1", "--sig-auto"], ["t2", "c2", "T2", "--sig-human"], ["none", "cn", "", "--cs-text-soft"],
      ];
      /** Time of a bar in Seoul: short under the axis, in words elsewhere. */
      function ovLlmSlotLabel(at, short) {
        const hour = activeLlmRange === "24h";
        if (short && !hour) return new Date(at).toLocaleString("en-US", { timeZone: "Asia/Seoul", month: "numeric", day: "numeric" });
        return new Date(at).toLocaleString(ovLlmIsEn() ? "en-US" : "ko-KR", {
          timeZone: "Asia/Seoul",
          ...(short ? {} : { month: ovLlmIsEn() ? "short" : "long", day: "numeric" }),
          ...(hour ? { hour: "2-digit", minute: "2-digit", hourCycle: "h23" } : {}),
        });
      }

      function ovLlmOpenSlot(slot, trigger) {
        const label = ovLlmSlotLabel(slot.at);
        return window.FdaiParts.drawer.open({
          title: ovLlmTx(`${label} AI 사용량`, `AI use, ${label}`),
          summary: slot.calls
            ? ovLlmTx(`AI를 ${fmtNum(slot.calls)}회 호출해 토큰 ${fmtNum(slot.tokens)}개를 썼습니다.`, `${fmtNum(slot.calls)} calls used ${fmtNum(slot.tokens)} tokens.`)
            : ovLlmTx("이 시간에는 AI 호출이 없었습니다.", "There was no AI call in this time."),
          facts: slot.calls ? [
            ...OV_LLM_PARTS.filter(([, c]) => slot[c] > 0).map(([t, c, tier]) => {
              const name = ovLlmTier({ tier });
              return [ovLlmTx(name.ko, name.en), ovLlmTx(`${fmtNum(slot[c])}회 · 토큰 ${fmtNum(slot[t])}개`, `${fmtNum(slot[c])} calls · ${fmtNum(slot[t])} tokens`)];
            }),
            [ovLlmTx("추정 비용", "Estimated cost"), ovLlmCostText(slot.cost, slot.priced, slot.calls, true)],
          ] : [],
          next: null,
        }, trigger);
      }

      function ovLlmDrawChart(data) {
        const host = document.getElementById("ovLlmTrendChart");
        const slots = ovLlmSlots(data.buckets, activeLlmRange, Date.now());
        const top = Math.max(...slots.map((s) => s.tokens));
        if (!top) {
          host.replaceChildren(window.FdaiParts.state("empty", {
            title: ovLlmTx("이 기간에는 AI 호출이 없습니다", "No AI calls in this period"),
            text: data.last_call_iso ? ovLlmTx(`마지막 호출: ${ovHumanize.timestamp(data.last_call_iso)}`, `Last call: ${ovHumanize.timestamp(data.last_call_iso)}`) : "",
          }));
          return;
        }
        const step = slots.length > 8 ? Math.ceil(slots.length / 6) : 1;
        const plot = createEl("div", "ov-llm-plot");
        slots.forEach((s, i) => {
          const label = ovLlmSlotLabel(s.at);
          const what = s.calls ? ovLlmTx(`AI 호출 ${fmtNum(s.calls)}회 · 토큰 ${fmtNum(s.tokens)}개`, `${fmtNum(s.calls)} AI calls · ${fmtNum(s.tokens)} tokens`) : ovLlmTx("AI 호출 없음", "No AI calls");
          const bar = createEl("button", "ov-llm-bar");
          bar.type = "button";
          bar.disabled = !s.calls;
          bar.setAttribute("aria-label", `${label}, ${what}`);
          bar.setAttribute("data-action-surface", "none");
          bar.setAttribute("data-ut-title", label);
          bar.setAttribute("data-ut-val", ovLlmTx(`토큰 ${fmtNum(s.tokens)}개`, `${fmtNum(s.tokens)} tokens`));
          bar.setAttribute("data-ut-body", s.calls ? `${ovLlmTx(`AI 호출 ${fmtNum(s.calls)}회`, `${fmtNum(s.calls)} AI calls`)} · ${ovLlmCostText(s.cost, s.priced, s.calls)}` : what);
          const stack = createEl("span", "ov-llm-stack");
          OV_LLM_PARTS.filter(([t]) => s[t] > 0).forEach(([t, , , color]) => {
            const part = createEl("i");
            part.style.height = `${Math.max(1.5, (s[t] / top) * 100)}%`;
            part.style.background = `var(${color})`;
            stack.prepend(part);
          });
          const fromEnd = slots.length - 1 - i;
          bar.append(stack, createEl("small", "", fromEnd % step === 0 ? ovLlmSlotLabel(s.at, true) : ""));
          bar.addEventListener("click", () => ovLlmOpenSlot(s, bar));
          plot.append(bar);
        });
        const legend = createEl("div", "ov-llm-legend");
        OV_LLM_PARTS.filter(([t]) => slots.some((s) => s[t] > 0)).forEach(([, , tier, color]) => {
          const name = ovLlmTier({ tier });
          const dot = createEl("i");
          dot.style.background = `var(${color})`;
          const item = createEl("span", "", ovLlmTx(name.ko, name.en));
          item.prepend(dot);
          legend.append(item);
        });
        legend.append(createEl("span", "is-end", ovLlmTx(`최고 ${fmtNum(top)}개`, `Highest: ${fmtNum(top)}`)));
        host.replaceChildren(legend, plot);
      }

      const ovLlmTable = ovPagedTable({
        tableId: "tbl-llm-models",
        pickerKey: "overview:llm-models",
        open: (m, tr) => ovLlmOpenRow(m, tr),
        rowAttrs: (m) => ({ "data-llm-tier": ovLlmTier(m).key }),
        columns: [
          {
            key: "model",
            cls: "cell-strong",
            value: (m) => ovLlmUse(m),
            cell: (m) => {
              const isRule = ovLlmTier(m).key === "T0";
              const name = window.FdaiParts.resource({ name: ovLlmUse(m), icon: isRule ? "/azure-icons/monitor.svg" : "/azure-icons/azure-openai.svg" });
              return isRule ? name : [name, createEl("small", "ov-cell-sub", m.model_key || "")];
            },
          },
          { key: "tier", value: (m) => ovLlmTier(m).key, cell: (m) => { const t = ovLlmTier(m); return window.FdaiParts.badge(ovLlmTx(t.ko, t.en), t.tone); } },
          { key: "invocations", cls: "ov-num-cell", value: (m) => Number(m.invocations || 0), cell: (m) => fmtNum(m.invocations) },
          { key: "tokens", cls: "ov-num-cell", value: (m) => Number(m.total_tokens || 0), cell: (m) => (ovLlmTier(m).key === "T0" ? ovLlmTx("없음", "None") : `${fmtNum(m.prompt_tokens)} / ${fmtNum(m.completion_tokens)}`) },
          { key: "cache", cls: "ov-num-cell", value: () => null, cell: (m) => (ovLlmTier(m).key === "T0" ? ovLlmTx("해당 없음", "Does not apply") : ovLlmTx("기록 없음", "No record")) },
          {
            key: "cost",
            cls: "ov-num-cell",
            value: (m) => (ovLlmTier(m).key === "T0" ? 0 : ovLlmCostState(m.cost_total_usd, m.priced_invocations, m.invocations) === "unknown" ? null : m.cost_total_usd),
            cell: (m) => (ovLlmTier(m).key === "T0" ? ovLlmTx("없음", "None") : ovLlmCostText(m.cost_total_usd, m.priced_invocations, m.invocations)),
          },
          {
            key: "copy",
            value: () => null,
            cell: (m) => {
              const btn = createEl("button", "fdai-copy-chip", ovLlmTx("복사", "Copy"));
              btn.type = "button";
              btn.setAttribute("data-action-surface", "copy");
              btn.setAttribute("data-ov-copy-text", `${ovLlmUse(m)} | ${m.model_key} | ${ovLlmCount(m.invocations, "회", "calls")} | ${ovLlmTier(m).key === "T0" ? "$0" : ovLlmCostText(m.cost_total_usd, m.priced_invocations, m.invocations)}`);
              btn.setAttribute("aria-label", ovLlmTx(`${ovLlmUse(m)} 요약 복사`, `Copy summary: ${ovLlmUse(m)}`));
              return btn;
            },
          },
        ],
      });

      function ovLlmDrawTable() {
        if (!liveLlmData || !window.FdaiParts) return;
        const input = document.getElementById("ovLlmSearch");
        const q = String(input?.value || "").trim().toLowerCase();
        const clear = document.getElementById("ovLlmSearchClear");
        if (clear) clear.hidden = !q;
        const found = ovLlmRows(liveLlmData).filter((m) => !q || `${ovLlmUse(m)} ${m.model_key} ${m.capability_id} ${ovLlmTx(ovLlmTier(m).ko, ovLlmTier(m).en)}`.toLowerCase().includes(q));
        const count = (key) => found.filter((m) => ovLlmTier(m).key === key).length;
        const kinds = ["T0", "T1", "T2", "NONE"].filter((key) => key === ovLlmTierPick || ovLlmRows(liveLlmData).some((m) => ovLlmTier(m).key === key));
        document.getElementById("ovLlmTierFilterGroup").replaceChildren(window.FdaiParts.chips({
          label: ovLlmTx("처리 방식", "How it was handled"),
          active: ovLlmTierPick,
          items: [{ key: "all", label: ovLlmTx("전체", "All"), count: found.length }, ...kinds.map((key) => {
            const t = ovLlmTier({ tier: key });
            return { key, label: ovLlmTx(t.ko, t.en), count: count(key) };
          })],
          onChange: (key) => { ovLlmTierPick = key; ovLlmDrawTable(); },
        }));
        const rows = found.filter((m) => ovLlmTierPick === "all" || ovLlmTier(m).key === ovLlmTierPick);
        ovLlmTable.set(rows, q || ovLlmTierPick !== "all" ? ovLlmTx("조건에 맞는 항목이 없습니다.", "Nothing matches.") : ovLlmTx("이 기간에는 AI 호출이 없습니다.", "No AI calls in this period."));
      }

      /** Tells the reader once when the daily cost comes close to a budget that was set. */
      function ovLlmBudget(data) {
        const cap = Number(data.daily_budget_usd) || 0;
        const daily = data.daily_estimated_cost_usd;
        if (cap <= 0) return { text: ovLlmTx("정한 예산 없음", "No budget set") };
        if (typeof daily !== "number") return { text: ovLlmTx("가격 미확인", "Price unknown") };
        const pct = (daily / cap) * 100;
        if (pct >= 85) {
          const sig = `llm:${activeLlmRange}:${pct.toFixed(0)}`;
          if (window.__ovLastLlmBudgetAlertSig !== sig) {
            window.__ovLastLlmBudgetAlertSig = sig;
            const title = ovLlmTx(`AI 하루 예산의 ${pct.toFixed(0)}% 사용`, `${pct.toFixed(0)}% of the daily AI budget used`);
            window.fdaiNotifications?.push?.({ title, body: `${ovLlmMoney(daily, ovLlmIsEn())} / ${ovLlmMoney(cap, ovLlmIsEn())}`, tone: "sec", href: "/overview/llm-cost" });
            window.fdaiPushActivity?.(title, ovLlmMoney(daily, ovLlmIsEn()), "/overview/llm-cost");
          }
        }
        return { text: ovLlmTx(`하루 ${ovLlmMoney(cap, false)} 중 ${pct.toFixed(0)}%`, `${pct.toFixed(0)}% of ${ovLlmMoney(cap, true)} a day`), tone: pct >= 85 ? "sec" : pct >= 65 ? "sre" : "" };
      }

      /** One line with a bar: name, value and share. */
      function ovShareRow({ label, value, pct, color }) {
        const row = createEl("div", "ov-share");
        const rail = createEl("span", "ov-share-rail");
        const fill = createEl("i");
        fill.style.width = pct > 0 ? `${Math.min(100, Math.max(1, pct))}%` : "0";
        fill.style.background = `var(${color})`;
        rail.append(fill);
        row.append(createEl("span", "", label), createEl("strong", "", value), rail);
        return row;
      }
      function ovKvRow(label, value, tone) {
        const row = createEl("div", "ov-share");
        row.append(createEl("span", "", label), createEl("strong", tone ? `is-${tone}` : "", value));
        return row;
      }

      function applyLiveLlmCost(data) {
        liveLlmData = data;
        ovWithParts(() => {
          if (liveLlmData !== data) return;
          const calls = typeof data.model_invocations === "number" ? data.model_invocations
            : ["t1_invocations", "t2_invocations", "untiered_invocations"].reduce((sum, key) => sum + (Number(data[key]) || 0), 0);
          const costState = ovLlmCostState(data.total_cost_usd, data.priced_invocations, calls);
          const first = data.window_start_iso ? ovHumanize.timestamp(data.window_start_iso) : "";
          const last = data.window_end_iso ? ovHumanize.timestamp(data.window_end_iso) : "";
          document.getElementById("ovLlmWindowText").replaceChildren(document.createTextNode(calls && first
            ? ovLlmTx(`기록 ${first === last ? last : `${first} ~ ${last}`}`, `Records ${first === last ? last : `${first} to ${last}`}`) : ""));

          document.getElementById("ovLlmFigures").replaceChildren(...[
            { label: ovLlmTx("AI 호출", "AI calls"), value: calls, unit: ovLlmTx("회", ""), note: ovLlmTx(`토큰 ${fmtNum(data.total_tokens)}개`, `${fmtNum(data.total_tokens)} tokens`) },
            {
              label: ovLlmTx("추정 비용", "Estimated cost"),
              value: !calls ? "$0" : costState === "unknown" ? ovLlmTx("가격 미확인", "Price unknown") : ovLlmMoney(data.total_cost_usd, ovLlmIsEn()),
              note: !calls ? "" : costState === "unknown" ? ovLlmTx("호출에 가격 기록이 없습니다", "The calls have no price record")
                : costState === "partial" ? ovLlmTx(`${fmtNum(calls - data.priced_invocations)}회는 가격 미확인`, `Price unknown for ${fmtNum(calls - data.priced_invocations)} calls`)
                  : ovLlmTx(`하루 평균 ${ovLlmMoney(data.daily_estimated_cost_usd, false)}`, `${ovLlmMoney(data.daily_estimated_cost_usd, true)} a day on average`),
            },
            { label: ovLlmTx("AI 없이 처리", "Handled without AI"), value: data.t0_share_pct, unit: "%", note: typeof data.t0_invocations === "number" ? ovLlmTx(`규칙으로 이벤트 ${fmtNum(data.t0_invocations)}건 판정`, `Rules settled ${fmtNum(data.t0_invocations)} events`) : "" },
            { label: ovLlmTx("캐시 재사용", "Reused from cache"), value: data.prompt_cache_hit_rate, unit: "%", note: ovLlmTx("전체 기간의 입력 토큰 기준", "Of input tokens, all time") },
          ].map(window.FdaiParts.figure));

          document.getElementById("ovLlmTokenTotal").textContent = ovLlmTx(`${ovLlmRangeText()} · 토큰 ${fmtNum(data.total_tokens)}개`, `${ovLlmRangeText()} · ${fmtNum(data.total_tokens)} tokens`);
          ovLlmDrawChart(data);

          document.getElementById("ovLlmTiers").replaceChildren(...[
            ["T0", data.t0_invocations, data.t0_share_pct, "--sig-live"], ["T1", data.t1_invocations, data.t1_share_pct, "--sig-auto"],
            ["T2", data.t2_invocations, data.t2_share_pct, "--sig-human"], ["", data.untiered_invocations, data.untiered_share_pct, "--cs-text-soft"],
          ].filter(([, n]) => typeof n === "number").map(([tier, n, pct, color]) => {
            const t = ovLlmTier({ tier });
            return ovShareRow({ label: ovLlmTx(t.ko, t.en), value: tier === "T0" ? ovLlmCount(n, "건", "events") : ovLlmCount(n, "회", "calls"), pct, color });
          }));

          const scopes = (Array.isArray(data.scopes) ? data.scopes : []).map((s) => {
            const hit = OV_LLM_SCOPES.find(([re]) => re.test(String(s.usage_scope || "").toLowerCase()));
            return ovKvRow(hit ? ovLlmTx(hit[1], hit[2]) : ovLlmTx("기타", "Other"), ovLlmTx(`${fmtNum(s.invocations)}회 · ${ovLlmCostText(s.cost_usd, s.priced_invocations, s.invocations)}`, `${fmtNum(s.invocations)} calls · ${ovLlmCostText(s.cost_usd, s.priced_invocations, s.invocations)}`));
          });
          const budget = ovLlmBudget(data);
          document.getElementById("ovLlmScopes").replaceChildren(
            ...scopes,
            ovKvRow(ovLlmTx("하루 예산", "Daily budget"), budget.text, budget.tone),
            ovKvRow(ovLlmTx("한도 초과로 다른 모델 사용", "Switched model at a limit"), typeof data.fallback_error_count === "number" ? ovLlmCount(data.fallback_error_count, "회", "times") : ovLlmTx("수집하지 않음", "Not collected")),
          );

          ovLlmDrawTable();
          window.FdaiParts.drawer.onLink("llm-cost", (id) => {
            const rows = ovLlmRows(liveLlmData);
            // Other screens link by the name of a use or of a model.
            const low = String(id).toLowerCase();
            const hit = ovLlmRowOf(rows, id) || rows.find((m) => [m.capability_id, m.model_key].some((v) => v && String(v).toLowerCase() === low));
            return hit ? ovLlmOpenRow(hit) : false;
          });
        });
      }

      /** The screen without figures: still loading, or not measured. */
      function resetLlmCost(msg, waiting) {
        liveLlmData = null;
        ovWithParts(() => {
          if (liveLlmData) return;
          const parts = window.FdaiParts;
          document.getElementById("ovLlmWindowText").textContent = "";
          document.getElementById("ovLlmTokenTotal").textContent = "";
          document.getElementById("ovLlmFigures").replaceChildren(...[["AI 호출", "AI calls"], ["추정 비용", "Estimated cost"], ["AI 없이 처리", "Handled without AI"], ["캐시 재사용", "Reused from cache"]].map(([ko, en]) => parts.figure({ label: parts.tx(ko, en) })));
          document.getElementById("ovLlmTrendChart").replaceChildren(waiting ? parts.loading(4)
            : parts.state("unavailable", { text: msg, onRetry: () => hydrateActivePanel("llm-cost", { force: true }) }));
          ["ovLlmTiers", "ovLlmScopes"].forEach((id) => document.getElementById(id).replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured"))));
          document.getElementById("ovLlmTierFilterGroup").replaceChildren();
          ovLlmTable.set([], msg);
        });
      }

      document.getElementById("ovLlmSearch")?.addEventListener("input", ovLlmDrawTable);
      document.getElementById("ovLlmSearchClear")?.addEventListener("click", () => {
        const input = document.getElementById("ovLlmSearch");
        input.value = "";
        ovLlmDrawTable();
        input.focus();
      });
