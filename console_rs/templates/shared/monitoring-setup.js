// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // ---- settings that mandatory monitoring needs ----
    // The rules screen edits them, and the screen for the state of the monitoring shows which are missing.
    // The causes of the readiness report that belong to one setting become one row.
    const WORK_CAUSE = /^empty_(cicd_principals_allowlist|allowed_key_callers|allowed_observer_principals|allowed_rbac_callers)$/;
    // FDAI sees only the operations of the chosen resource groups. The checks run, so this stops nothing.
    const PART_SEEN = "activity_log_direct_read_scoped";
    const SETUPS = [
      { id: "activity", icon: "log", owns: (c) => /^(telemetry_silence_azureactivity|activity_log_(coverage_gap|direct_read_(scoped|partial|failed)))$/.test(c.code), title: ["구독 활동 로그 받기", "Receive the activity log of subscriptions"],
        why: (open) => {
          const n = new Set(open.filter((c) => c.code !== PART_SEEN).flatMap((c) => c.controls)).size;
          return n ? [`활동 로그를 연결하면 관제 ${n}개가 판단을 시작합니다. 추가 요금은 없습니다.`, `Connect the activity log and ${n.toLocaleString()} ${n === 1 ? "check starts" : "checks start"} to judge. There is no extra cost.`]
            : ["지금은 고른 리소스 그룹의 작업만 봅니다. 연결하면 구독 전체에 준 역할과 정책 변경까지 봅니다. 추가 요금은 없습니다.", "Only the operations of the chosen resource groups are seen now. Connect it to also see role grants and policy changes on the whole subscription. There is no extra cost."];
        } },
      { id: "entra", icon: "door", owns: (c) => /^telemetry_silence_(auditlogs|signinlogs|aad)/.test(c.code), title: ["로그인 · 관리자 기록 받기", "Receive sign-in and admin logs"], why: ["로그인 이상과 관리자 역할 부여 등을 지금 보지 못합니다.", "Unusual sign-ins and admin role grants are not seen now."], cost: ["기록 양만큼 저장 요금이 나오고, 로그인 기록은 Entra ID P1이 필요합니다.", "Storage is charged by the amount of logs, and sign-in logs need Entra ID P1."] },
      { id: "resources", icon: "log", owns: (c) => /^telemetry_silence_(appservice|azurediagnostics|azkv)/.test(c.code), title: ["앱 · Key Vault · AI 서비스 기록 받기", "Receive app, Key Vault and AI service logs"], why: ["앱 배포와 심야 급증, 비밀 조회 이상을 보는 데 필요합니다.", "Needed to see app deployments, night-time spikes and unusual secret reads."], cost: ["기록 양만큼 저장 요금이 나옵니다.", "Storage is charged by the amount of logs."] },
      { id: "work", icon: "ops", owns: (c) => WORK_CAUSE.test(c.code), title: ["정상 작업 등록하기", "Register normal work"], why: ["등록하지 않으면 평소 배포와 키 조회도 이상으로 알립니다.", "Without it, normal deployments and key reads are reported too."] },
      { id: "flow", icon: "log", optional: true, owns: (c) => c.code === "egress_paths_unwatched", title: ["네트워크 흐름 기록 받기", "Receive network flow logs"], why: ["허용하지 않은 인터넷 통신을 찾는 데 필요합니다. 통신량만큼 요금이 나와 선택 사항입니다.", "Needed to find internet traffic that is not allowed. It is charged by traffic, so it is optional."] },
      { id: "budget", icon: "cost", optional: true, owns: () => false, title: ["구독 예산 알림 받기", "Receive budget alerts of subscriptions"], why: ["한 달 비용이 예산을 넘을 것 같으면 Azure가 메일로 알립니다. 요금은 없습니다.", "Azure sends an e-mail when the cost of a month is likely to pass the budget. It is free."] },
      { id: "policy", icon: "ops", optional: true, owns: () => false, title: ["Azure Policy로 위험한 설정 찾기", "Find risky settings with Azure Policy"], why: ["공개된 저장소나 키로 접근하는 AI 서비스 같은 위험한 설정을 찾습니다. 보여 주기만 하고 막지 않습니다. 요금은 없습니다.", "Finds risky settings such as public storage or AI services that accept keys. It only reports and blocks nothing. It is free."] },
      // Settings of the monitoring itself. `group` names the part of the store that holds them.
      { id: "egress", icon: "door", group: true, kinds: ["egress_address"], owns: (c) => c.code === "empty_allowed_egress_allowlist", title: ["허용할 외부 주소 정하기", "Choose the allowed internet addresses"], gap: ["허용할 외부 주소를 아직 정하지 않음", "No allowed internet address yet"], why: ["정하지 않으면 평소 쓰는 외부 주소와의 통신도 모두 알립니다.", "Without it, traffic with addresses you normally use is reported too."] },
      { id: "ai", icon: "ops", group: true, kinds: ["ai_model", "ai_sku", "ai_subscription", "ai_region"], owns: (c) => /^empty_approved_(ai_scope|aoai_models)$/.test(c.code), title: ["승인한 AI 모델과 지역 정하기", "Choose the approved AI models and regions"], gap: ["승인한 AI 모델이나 지역을 아직 정하지 않음", "No approved AI models or regions yet"], why: ["정하지 않으면 승인한 AI 배포와 그렇지 않은 배포를 가려내지 못합니다.", "Without it, approved AI deployments cannot be told from others."] },
      { id: "emergency", icon: "door", group: true, kinds: ["emergency_account"], owns: (c) => c.code === "empty_break_glass_accounts", title: ["비상 계정 등록하기", "Register emergency accounts"], gap: ["비상 계정을 아직 등록하지 않음", "No emergency account registered yet"], why: ["비상 계정으로 로그인해도 긴급으로 알리지 않습니다.", "A sign-in with an emergency account is not reported as critical."] },
      { id: "apps", icon: "ops", group: true, kinds: ["slot_name", "web_job", "key_vault_caller"], owns: (c) => c.code === "empty_approved_webjobs", title: ["평소 쓰는 슬롯과 WebJob 정하기", "Choose the usual slots and WebJobs"], gap: ["평소 쓰는 WebJob을 아직 정하지 않음", "No usual WebJobs yet"], why: ["앱에 새로 생긴 슬롯과 WebJob 중 평소 쓰는 것을 구분합니다.", "Tells the slots and WebJobs you normally use from new ones."] },
      { id: "limits", icon: "ops", group: true, kinds: ["egress_volume_mb", "mass_delete", "secret_reads", "log_retention_days", "work_hours", "work_weekdays_only"], owns: () => false, title: ["알리는 기준과 업무 시간 바꾸기", "Change the limits and working hours"], gap: ["", ""], why: ["대량 삭제, 외부로 나간 양, 업무 시간처럼 알리는 기준을 바꿉니다.", "Changes when it alerts, such as mass deletion, data leaving, and working hours."] },
    ];
    const setupOf = (id) => SETUPS.find((s) => s.id === id);
    /** Whether the Console turned these logs on. The first records can still be on their way. */
    const setupLogsOn = (plan) => ["applied", "undo_started"].includes(plan?.last?.phase);
    /**
     * Rows for the settings: `todo` is still needed, `extra` costs money and is a choice, `done` was made here and can be undone.
     * `data` holds the answers about each setting by its id, `settings` for the monitoring itself. `say(ko, en)` picks the language.
     */
    function monitoringSetupRows(causes, data, say) {
      const pick = (pair) => say(pair[0], pair[1]), read = Boolean(data?.read);
      const todo = [], extra = [], done = [];
      for (const s of SETUPS) {
        if (s.group) {
          const open = causes.filter(s.owns), count = (data?.settings?.saved || []).filter((x) => s.kinds.includes(x.kind)).length, made = Boolean(count || data?.settings?.reviewed?.[s.id]);
          const state = count ? (s.id === "limits" ? say(`바꾼 값 ${count}개`, `${count} changed`) : say(`등록 ${count}개`, `${count} registered`)) : made ? say("확인함", "Reviewed") : open.length ? say("설정 필요", "Needs setup") : say("선택 사항", "Optional");
          (made ? done : open.some((c) => !c.note) ? todo : extra).push({ id: `setup:${s.id}`, pane: "setup", setup: s.id, raw: { causes: open }, made, title: pick(s.title), why: made ? "" : pick(s.why), icon: "", pic: s.icon, state, k: `${state}|${read}|${Boolean(data?.live)}` });
          continue;
        }
        const open = causes.filter(s.owns), work = data?.work, count = work?.registered.length || 0;
        const made = s.id === "work" ? Boolean(work?.reviewed_at_ms || count) : setupLogsOn(data?.[s.id]);
        const state = s.id === "work" ? (count ? say(`등록 ${count}개`, `${count} registered`) : made ? say("확인함", "Reviewed") : say("설정 필요", "Needs setup"))
          : !made ? (s.optional ? say("선택 사항", "Optional") : say("꺼짐", "Off")) : open.length ? say("첫 기록 대기", "Waiting for logs") : say("켜짐", "On");
        const part = s.id === "activity" && open.length > 0 && open.every((c) => c.code === PART_SEEN), why = typeof s.why === "function" ? s.why(open) : s.why;
        const o = { id: `setup:${s.id}`, pane: "setup", setup: s.id, raw: { causes: open }, made, title: pick(s.title), why: made ? "" : pick(why), icon: "", pic: s.icon, state: part && !made ? say("일부만 보임", "Partly seen") : state, k: `${state}|${read}|${Boolean(data?.live)}` };
        if (made) done.push(o); else if (part) extra.push(o); else if (s.optional) { if (open.length || (data?.[s.id]?.target_total && (["budget", "policy"].includes(s.id) || data[s.id].workspaces.length))) extra.push(o); } else if (open.length) todo.push(o);
      }
      return { todo, extra, done };
    }
