// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // ---- settings that detection needs, made with clicks ----
    // The causes of the readiness report that belong to one setting become one row.
    const WORK_CAUSE = /^empty_(cicd_principals_allowlist|allowed_key_callers|allowed_observer_principals|allowed_rbac_callers)$/;
    // FDAI sees only the operations of the chosen resource groups. The checks run, so this stops nothing.
    const PART_SEEN = "activity_log_direct_read_scoped";
    const SETUPS = [
      { id: "activity", icon: "log", owns: (c) => /^(telemetry_silence_azureactivity|activity_log_(coverage_gap|direct_read_(scoped|partial|failed)))$/.test(c.code), title: ["구독 활동 로그 받기", "Receive the activity log of subscriptions"],
        why: (open) => {
          const n = new Set(open.filter((c) => c.code !== PART_SEEN).flatMap((c) => c.controls)).size;
          return n ? [`활동 로그를 연결하면 관제 ${n}개가 판단을 시작합니다. 추가 요금은 없습니다.`, `Connect the activity log and ${many(n, "check starts", "checks start")} to judge. There is no extra cost.`]
            : ["지금은 고른 리소스 그룹의 작업만 봅니다. 연결하면 구독 전체에 준 역할과 정책 변경까지 봅니다. 추가 요금은 없습니다.", "Only the operations of the chosen resource groups are seen now. Connect it to also see role grants and policy changes on the whole subscription. There is no extra cost."];
        } },
      { id: "entra", icon: "door", owns: (c) => /^telemetry_silence_(auditlogs|signinlogs|aad)/.test(c.code), title: ["로그인 · 관리자 기록 받기", "Receive sign-in and admin logs"], why: ["로그인 이상과 관리자 역할 부여 등을 지금 보지 못합니다.", "Unusual sign-ins and admin role grants are not seen now."] },
      { id: "resources", icon: "log", owns: (c) => /^telemetry_silence_(appservice|azurediagnostics|azkv)/.test(c.code), title: ["앱 · Key Vault · AI 서비스 기록 받기", "Receive app, Key Vault and AI service logs"], why: ["앱 배포와 심야 급증, 비밀 조회 이상을 보는 데 필요합니다.", "Needed to see app deployments, night-time spikes and unusual secret reads."] },
      { id: "work", icon: "ops", owns: (c) => WORK_CAUSE.test(c.code), title: ["정상 작업 등록하기", "Register normal work"], why: ["등록하지 않으면 평소 배포와 키 조회도 이상으로 알립니다.", "Without it, normal deployments and key reads are reported too."] },
      { id: "flow", icon: "log", optional: true, owns: (c) => c.code === "egress_paths_unwatched", title: ["네트워크 흐름 기록 받기", "Receive network flow logs"], why: ["허용하지 않은 인터넷 통신을 찾는 데 필요합니다. 통신량만큼 요금이 나와 선택 사항입니다.", "Needed to find internet traffic that is not allowed. It is charged by traffic, so it is optional."] },
      { id: "budget", icon: "cost", optional: true, owns: () => false, title: ["구독 예산 알림 받기", "Receive budget alerts of subscriptions"], why: ["한 달 비용이 예산을 넘을 것 같으면 Azure가 메일로 알립니다. 요금은 없습니다.", "Azure sends an e-mail when the cost of a month is likely to pass the budget. It is free."] },
      { id: "policy", icon: "ops", optional: true, owns: () => false, title: ["Azure Policy로 위험한 설정 찾기", "Find risky settings with Azure Policy"], why: ["공개된 저장소나 키로 접근하는 AI 서비스 같은 위험한 설정을 찾습니다. 보여 주기만 하고 막지 않습니다. 요금은 없습니다.", "Finds risky settings such as public storage or AI services that accept keys. It only reports and blocks nothing. It is free."] },
      // Settings of the monitoring itself. `group` names the part of the store that holds them.
      { id: "egress", icon: "door", group: true, owns: (c) => c.code === "empty_allowed_egress_allowlist", title: ["허용할 외부 주소 정하기", "Choose the allowed internet addresses"], gap: ["허용할 외부 주소를 아직 정하지 않음", "No allowed internet address yet"], why: ["정하지 않으면 평소 쓰는 외부 주소와의 통신도 모두 알립니다.", "Without it, traffic with addresses you normally use is reported too."] },
      { id: "ai", icon: "ops", group: true, owns: (c) => /^empty_approved_(ai_scope|aoai_models)$/.test(c.code), title: ["승인한 AI 모델과 지역 정하기", "Choose the approved AI models and regions"], gap: ["승인한 AI 모델이나 지역을 아직 정하지 않음", "No approved AI models or regions yet"], why: ["정하지 않으면 승인한 AI 배포와 그렇지 않은 배포를 가려내지 못합니다.", "Without it, approved AI deployments cannot be told from others."] },
      { id: "emergency", icon: "door", group: true, owns: (c) => c.code === "empty_break_glass_accounts", title: ["비상 계정 등록하기", "Register emergency accounts"], gap: ["비상 계정을 아직 등록하지 않음", "No emergency account registered yet"], why: ["비상 계정으로 로그인해도 긴급으로 알리지 않습니다.", "A sign-in with an emergency account is not reported as critical."] },
      { id: "apps", icon: "ops", group: true, owns: (c) => c.code === "empty_approved_webjobs", title: ["평소 쓰는 슬롯과 WebJob 정하기", "Choose the usual slots and WebJobs"], gap: ["평소 쓰는 WebJob을 아직 정하지 않음", "No usual WebJobs yet"], why: ["앱에 새로 생긴 슬롯과 WebJob 중 평소 쓰는 것을 구분합니다.", "Tells the slots and WebJobs you normally use from new ones."] },
      { id: "limits", icon: "ops", group: true, owns: () => false, title: ["알리는 기준과 업무 시간 바꾸기", "Change the limits and working hours"], gap: ["", ""], why: ["대량 삭제, 외부로 나간 양, 업무 시간처럼 알리는 기준을 바꿉니다.", "Changes when it alerts, such as mass deletion, data leaving, and working hours."] },
    ];
    const setupOf = (id) => SETUPS.find((s) => s.id === id);
    const loadSetup = () => load("setup", async () => {
      // The console reuses an answer for a few seconds. The state right after a change must be new.
      const now = `?at=${Date.now()}`;
      const [entra, resources, flow, activity, budget, policy, plans, work, settings, defender] = await Promise.all([
        call(`/api/v1/settings/logs/entra${now}`).catch(() => null), call(`/api/v1/settings/logs/resources${now}`).catch(() => null), call(`/api/v1/settings/logs/flow${now}`).catch(() => null), call(`/api/v1/settings/logs/activity${now}`).catch(() => null), call(`/api/v1/settings/logs/budget${now}`).catch(() => null), call(`/api/v1/settings/logs/policy${now}`).catch(() => null), call(`/api/v1/settings/logs/defender${now}`).catch(() => null), read(`${GOV}normal-work${now}`).catch(() => null), read(`${GOV}monitoring-settings${now}`).catch(() => null), read(`/api/v1/settings/defender-plans${now}`).catch(() => null),
      ]);
      st.setup = { entra, resources, flow, activity, budget, policy, plans, work, settings, defender };
    }, "watch");
    const logsOn = (id) => ["applied", "undo_started"].includes(st.setup?.[id]?.last?.phase);
    /** Rows for the settings: `todo` is still needed, `extra` costs money and is a choice, `done` was made here and can be undone. */
    function setupRows(causes) {
      const todo = [], extra = [], done = [];
      for (const s of SETUPS) {
        if (s.group) {
          const open = causes.filter(s.owns), count = savedOf(groupKinds(s.id)).length, made = Boolean(count || settingsNow()?.reviewed[s.id]);
          const state = count ? (s.id === "limits" ? T(`바꾼 값 ${count}개`, `${count} changed`) : T(`등록 ${count}개`, `${count} registered`)) : made ? T("확인함", "Reviewed") : open.length ? T("설정 필요", "Needs setup") : T("선택 사항", "Optional");
          (made ? done : open.some((c) => !c.note) ? todo : extra).push({ id: `setup:${s.id}`, pane: "setup", setup: s.id, raw: { causes: open }, made, title: tx(s.title), why: made ? "" : tx(s.why), icon: "", pic: s.icon, state, k: `${state}|${Boolean(st.setup)}|${Boolean(st.live)}` });
          continue;
        }
        const open = causes.filter(s.owns), work = st.setup?.work, count = work?.registered.length || 0;
        const made = s.id === "work" ? Boolean(work?.reviewed_at_ms || count) : logsOn(s.id);
        const state = s.id === "work" ? (count ? T(`등록 ${count}개`, `${count} registered`) : made ? T("확인함", "Reviewed") : T("설정 필요", "Needs setup"))
          : !made ? (s.optional ? T("선택 사항", "Optional") : T("꺼짐", "Off")) : open.length ? T("첫 기록 대기", "Waiting for logs") : T("켜짐", "On");
        const part = s.id === "activity" && open.length > 0 && open.every((c) => c.code === PART_SEEN), why = typeof s.why === "function" ? s.why(open) : s.why;
        const o = { id: `setup:${s.id}`, pane: "setup", setup: s.id, raw: { causes: open }, made, title: tx(s.title), why: made ? "" : tx(why), icon: "", pic: s.icon, state: part && !made ? T("일부만 보임", "Partly seen") : state, k: `${state}|${Boolean(st.setup)}|${Boolean(st.live)}` };
        if (made) done.push(o); else if (part) extra.push(o); else if (s.optional) { if (open.length || (st.setup?.[s.id]?.target_total && (["budget", "policy"].includes(s.id) || st.setup[s.id].workspaces.length))) extra.push(o); } else if (open.length) todo.push(o);
      }
      return { todo, extra, done };
    }
    const setupRow = (o) => row(o, o.pic || "ops");
    const affects = (causes) => {
      const ids = [...new Set(causes.flatMap((c) => c.controls))];
      return ids.length ? `<h4>${T(`이 설정이 필요한 관제 ${ids.length}개`, `${many(ids.length, "check needs", "checks need")} this`)}</h4><ul class="rx-res">${ids.map((id) => { const w = st.w.find((x) => x.id === id); return `<li><b>${esc(w ? watchTitle(w) : id)}</b></li>`; }).join("")}</ul>` : "";
    };
    const savedLine = `<p class="rx-said" aria-live="polite"></p>`;

    // ---- ways to the internet ----
    const WAY = {
      direct: ["인터넷으로 바로 나갑니다", "Straight to the internet"], azure_firewall: ["Azure Firewall을 지나 나갑니다", "Through Azure Firewall"],
      appliance: ["다른 회사 방화벽이나 직접 둔 장비를 지나 나갑니다", "Through a firewall of another vendor or a machine of your own"],
      gateway: ["VPN이나 ExpressRoute로 회사 네트워크를 지나 나갑니다", "Through your own network by VPN or ExpressRoute"], unknown_hop: ["FDAI가 확인하지 못한 장비를 지나 나갑니다", "Through a device that FDAI could not identify"],
      learned: ["바로 나가거나, VPN·ExpressRoute로 받은 경로를 따라 나갑니다", "Straight to the internet, or by a route learned from VPN or ExpressRoute"],
    };
    const SEEN = { watched: ["감시 중", "Watched"], waiting: ["첫 기록 대기", "Waiting for records"], blocked_only: ["막은 통신만 보임", "Only blocked traffic seen"], unreadable: ["읽지 못하는 방화벽 로그", "Firewall logs that cannot be read"], unwatched: ["기록 없음", "No records"] };
    const UNREAD = {
      syslog: ["CEF 형식이 아닌 일반 syslog로 들어옵니다. 방화벽에서 CEF 형식으로 보내도록 바꾸세요.", "It arrives as plain syslog. Set the firewall to send the CEF format."],
      no_traffic: ["통신 기록이 없습니다. 방화벽에서 통신 로그와 위협 로그도 보내도록 켜세요.", "It holds no traffic records. Turn on traffic and threat logs on the firewall."],
      unknown_action: ["허용했는지 막았는지 FDAI가 알 수 없는 표현입니다.", "FDAI does not know the word it uses for allowed or blocked."],
    };
    const wayHelp = (p) => p.watch === "watched" || p.watch === "waiting" ? ""
      : !p.apps ? T("이 화면에서 흐름 기록을 켜면 방화벽 제품과 상관없이 보입니다.", "Turn on flow logs on this screen. That works with any firewall.")
      : p.way_out === "azure_firewall" ? T("앱이 쓰는 서브넷은 흐름 기록이 없습니다. Azure Firewall의 네트워크 규칙과 애플리케이션 규칙 로그를 켜세요.", "App subnets have no flow logs. Turn on the network and application rule logs of Azure Firewall.")
      : ["direct", "learned"].includes(p.way_out) ? T("앱이 쓰는 서브넷은 흐름 기록이 없습니다. 방화벽을 지나게 해야 통신을 볼 수 있습니다.", "App subnets have no flow logs. The traffic is only seen when it passes a firewall.")
      : T("앱이 쓰는 서브넷은 흐름 기록이 없습니다. 방화벽이 허용한 통신 로그를 보내세요.", "App subnets have no flow logs. Send the logs of the traffic that the firewall allows.");
    function waysOut() {
      const paths = st.live?.egress_paths || [], unread = st.live?.egress_unread_logs || [];
      const unreadList = unread.length ? `<h4>${T(`읽지 못하는 방화벽 로그 ${num(unread.length)}개`, `${many(unread.length, "firewall log")} that cannot be read`)}</h4><ul class="rx-res rx-ways">${unread.map((u) => `<li><b>${esc(u.source)}</b><span class="is-warn">${tx(UNREAD[u.reason] || UNREAD.unknown_action)}${u.sample && u.reason === "unknown_action" ? ` (${esc(u.sample)})` : ""}</span></li>`).join("")}</ul>` : "";
      if (!paths.length) return unreadList;
      const rank = (p) => (p.watch === "watched" ? 1 : 0), shown = [...paths].sort((a, b) => rank(a) - rank(b)).slice(0, 50);
      const line = (p) => {
        const nets = `${p.subnets.slice(0, 3).join(", ")}${p.subnets.length > 3 ? " …" : ""}`, guard = p.guard_id ? p.guard_id.split("/").pop() : p.hop, help = wayHelp(p);
        return `<li><b>${esc(p.network_id.split("/").pop())}</b><span>${tx(SEEN[p.watch])} · ${esc(nets)}</span><span>${tx(WAY[p.way_out])}${guard ? ` (${esc(guard)})` : ""}</span>${help ? `<span class="is-warn">${help}</span>` : ""}</li>`;
      };
      const other = paths.some((p) => ["appliance", "gateway", "unknown_hop"].includes(p.way_out));
      return unreadList + `<h4>${T(`인터넷으로 나가는 길 ${num(paths.length)}개 중 ${num(paths.filter(rank).length)}개 감시 중`, `${num(paths.filter(rank).length)} of ${many(paths.length, "way")} to the internet watched`)}</h4><ul class="rx-res rx-ways">${shown.map(line).join("")}</ul>`
        + (paths.length > shown.length ? `<p>${T(`나머지 ${num(paths.length - shown.length)}개는 줄였습니다.`, `${num(paths.length - shown.length)} more are not shown.`)}</p>` : "")
        + (other ? part(T("다른 회사 방화벽을 쓴다면", "With a firewall of another vendor"), `${T("흐름 기록만 켜도 어디로 얼마나 나가는지 보입니다. 방화벽이 찾은 위협까지 보려면 위협 로그를 CEF 형식으로 Log Analytics의 CommonSecurityLog 표에 보내세요. 제품은 가리지 않으며, Palo Alto Cloud NGFW는 자체 로그 표를 그대로 읽습니다. 막은 통신만 보내면 허용한 통신은 볼 수 없습니다.", "Flow logs alone show where traffic goes and how much. To see threats that the firewall found, send its threat logs in the CEF format to the CommonSecurityLog table of Log Analytics. Any product works, and the own table of Palo Alto Cloud NGFW is read as it is. If only blocked traffic is sent, allowed traffic is not seen.")} <a href="https://learn.microsoft.com/azure/sentinel/connect-cef-syslog-ama" target="_blank" rel="noopener">${T("보내는 방법", "How to send them")}</a>`) : "");
    }

    // ---- logs ----
    function logsBody(o) {
      const plan = st.setup?.[o.setup], entra = o.setup === "entra", activity = o.setup === "activity", flow = o.setup === "flow", budget = o.setup === "budget", policy = o.setup === "policy", owner = budget || policy;
      if (!st.setup) return loading();
      if (!plan) return unread();
      const last = plan.last, open = (more, text) => [`data-job="setup-open" data-more="${more}"`, text];
      const who = last && o.made ? part(T("켠 사람", "Turned on by"), `${esc(last.actor_name || personName(last, "actor_id"))} · ${when(last.at_ms)}`) : "";
      const blocked = !plan.workspaces.length && !owner ? `<p>${plan.workspace_configured
        ? T("FDAI가 읽는 작업 영역이 리소스 목록에 없습니다. 관제 범위에 그 구독이 있는지 확인하세요.", "The workspace that FDAI reads is not in the resource list. Check that its subscription is monitored.")
        : T("기록을 받을 Log Analytics 작업 영역을 먼저 정해야 합니다.", "A Log Analytics workspace has to be set first.")}</p><p><a class="rx-btn" href="${plan.workspace_configured ? "/settings/scope" : "/settings/environment"}">${plan.workspace_configured ? T("관제 범위 열기", "Open the monitoring scope") : T("환경 설정 열기", "Open the environment settings")}</a></p>` : "";
      const ask = ['data-job="setup-ask"', T("담당자에게 보낼 글 복사", "Copy a request to send")];
      const buttons = blocked ? "" : o.made
        ? actions(open("", budget ? T("금액 보기 · 바꾸기", "See or change the amounts") : T("상태 확인", "Check the state")), open("&do=undo", T("되돌리기", "Undo")))
        : plan.may_change ? actions(open("", policy ? T("찾을 것 고르기", "Choose what to look for") : budget ? T("예산 정하기", "Set the budgets") : T("확인하고 켜기", "Review and turn on")), ask) : `<p>${policy ? T("콘솔 소유자만 정책을 켤 수 있습니다. 아래 글을 소유자에게 보내세요.", "Only a Console Owner can turn on policies. Send the text below to an Owner.") : budget ? T("콘솔 소유자만 예산을 정할 수 있습니다. 아래 글을 소유자에게 보내세요.", "Only a Console Owner can set budgets. Send the text below to an Owner.") : T("콘솔에 로그인한 기여자 이상만 켤 수 있습니다. 아래 글을 담당자에게 보내세요.", "Only a signed-in Contributor or higher can turn this on. Send the text below to the person in charge.")}</p>${actions(ask)}`;
      const noList = flow && ["causes", "notes"].flatMap((k) => st.live?.console_summary[k] || []).some((c) => c.code === "empty_allowed_egress_allowlist");
      return lead(esc(o.made ? (policy ? T("켰습니다. 위반은 운영 규칙 화면에 나타납니다.", "It is on. Violations appear on the operating rules screen.") : budget ? T("예산을 정했습니다. 기준에 이르면 Azure가 메일을 보냅니다.", "The budgets are set. Azure sends an e-mail when a step is reached.") : flow ? T("켰습니다. 기록은 한두 시간 뒤부터 들어옵니다.", "It is on. Records arrive after one to two hours.") : o.raw.causes.length
        ? T("켰습니다. 첫 기록이 들어오면 관제가 저절로 시작됩니다. Entra 기록은 최대 3일까지 걸릴 수 있습니다.", "It is on. Monitoring starts by itself when the first logs arrive. Entra logs can take up to three days.")
        : T("켜져 있고 기록이 들어옵니다.", "It is on and logs arrive.")) : o.why))
        + (noList ? `<p>${T("허용한 인터넷 주소가 아직 없어 나가는 통신을 모두 알립니다.", "No allowed internet address is listed yet, so all outgoing traffic is reported.")} <a href="${linkTo("setup:egress")}">${T("먼저 등록하기", "List them first")}</a></p>` : "")
        + who + blocked + buttons + savedLine + (flow ? waysOut() : "")
        + part(T("바뀌는 것", "What changes"), entra
          ? T("Entra 진단 설정 1개를 새로 만들어 기록을 작업 영역으로 보냅니다. 이미 있는 설정은 그대로 둡니다. 켜기 전에 내용을 먼저 보여 줍니다.", "One new diagnostic setting in Entra sends the logs to the workspace. Existing settings stay. You see the details before anything changes.")
          : policy ? T(`관제 중인 구독 ${num(plan.target_total)}개 중 고른 구독에 Azure 기본 정책을 할당합니다. 위반을 보여 주기만 하고, 배포를 막거나 리소스를 고치지 않습니다. 바뀔 내용을 먼저 보여 줍니다.`, `Policies that are built into Azure are assigned to the subscriptions you pick out of ${num(plan.target_total)}. They only show violations, and never block a deployment or change a resource. You see the changes first.`)
          : budget ? T(`관제 중인 구독 ${num(plan.target_total)}개 중 고른 구독에 예산을 1개씩 만듭니다. 이미 있는 예산은 바꾸지 않고, 예산을 넘어도 리소스를 멈추지 않습니다. 바뀔 내용을 먼저 보여 주고, 확인을 눌러야 적용합니다.`, `Each subscription you pick out of ${num(plan.target_total)} gets one budget. Existing budgets are not changed, and nothing is stopped when a budget is passed. You see the changes first, and they apply only after you confirm.`)
          : activity ? T(`고른 구독마다 진단 설정을 1개씩 만들어 관리 작업 기록만 보냅니다. 관제 중인 구독은 ${num(plan.target_total)}개이고, 여러 개를 한꺼번에 켤 수 있습니다. 이미 다른 작업 영역으로 보내는 구독은 따로 알려 줍니다.`, `Each subscription you pick gets one diagnostic setting that sends only its management operations. ${many(plan.target_total, "subscription")} monitored; you can turn on many at once. Subscriptions that already send the log elsewhere are pointed out.`)
          : flow ? T(`가상 네트워크 ${num(plan.target_total)}개 중 고른 것에만 흐름 기록을 만듭니다. 원본 기록을 7일 동안 둘 저장 계정이 지역마다 1개 생깁니다. 네트워크 통신에는 영향이 없습니다.`, `Flow logs are made only for the networks you pick out of ${num(plan.target_total)}. Each region gets one storage account that keeps the raw records for 7 days. The traffic itself is not affected.`)
          : T(`기록이 꺼진 리소스에 진단 설정을 1개씩 만듭니다. 살펴볼 리소스는 ${num(plan.target_total)}개이고, 다시 시작하지 않습니다.`, `Each resource without logs gets one diagnostic setting. ${many(plan.target_total, "resource")} will be looked at. Nothing restarts.`))
        + part(T("필요한 역할", "Needed role"), policy ? T("구독의 리소스 정책 기여자, 보안 관리자 또는 소유자", "Resource Policy Contributor, Security Admin or Owner on the subscription") : budget ? T("구독의 Cost Management 기여자", "Cost Management Contributor on the subscription") : entra ? T("Entra 보안 관리자와 작업 영역의 Log Analytics 기여자", "Security Administrator in Entra, and Log Analytics Contributor on the workspace") : flow ? T("네트워크가 있는 구독의 기여자와 작업 영역이 있는 리소스 그룹의 기여자", "Contributor on the subscription of the networks and on the resource group of the workspace") : T("구독의 모니터링 기여자와 작업 영역의 Log Analytics 기여자", "Monitoring Contributor on the subscription, and Log Analytics Contributor on the workspace"))
        + part(T("비용", "Cost"), owner ? T("없습니다.", "None.") : activity ? T("없습니다. Azure는 활동 로그를 Log Analytics로 받는 요금을 받지 않습니다.", "None. Azure does not charge for receiving the activity log in Log Analytics.") : flow ? T("정가는 1GB에 수집 0.5달러(구독마다 매달 5GB 무료), 분석 2.3달러 정도이고 저장 요금이 더 나옵니다. 지역마다 다릅니다.", "List prices are about $0.5 per GB collected (5 GB free per subscription each month) and $2.3 per GB analysed, plus storage. They differ by region.") : T("Log Analytics 저장 요금이 기록 양만큼 나옵니다.", "Log Analytics storage is charged by the amount of logs.") + (entra ? ` ${T("로그인 기록은 Entra ID P1, 위험 기록은 P2가 필요합니다. 관리자 기록은 무료 버전에서도 됩니다.", "Sign-in logs need Entra ID P1, risk logs P2. Admin logs work with the free edition.")}` : ""))
        + (activity ? part(T("다른 방법", "Another way"), `${T("구독 전체를 관제 범위로 정하고 FDAI에 읽기 권한을 주면, 로그를 보내지 않아도 FDAI가 Azure에서 직접 읽습니다.", "If the whole subscription is in the monitoring scope and FDAI may read it, FDAI reads the log in Azure directly and nothing has to be sent.")} <a href="/settings/scope">${T("관제 범위 열기", "Open the monitoring scope")}</a>`) : "")
        + affects(flow ? [{ controls: ["fdai.mon.ex-04"] }] : o.raw.causes);
    }

    // ---- normal work ----
    const WORK = {
      deploy: { name: ["배포와 설정 변경", "Deployments and settings"], after: ["등록하면 이 계정의 배포, 설정 변경, 키 조회 알림이 모두 멈춥니다. 자동 배포용 계정만 고르세요.", "This stops the alerts on deployments, settings and key reads of the account. Pick only accounts that deploy automatically."] },
      key_read: { name: ["키와 비밀 조회", "Key and secret reads"], after: ["짧은 시간에 반복해서 조회하거나 새 주소에서 조회하면 계속 알립니다.", "Repeated reads in a short time and reads from a new address are still reported."] },
      role_assignment: { name: ["역할 부여", "Role assignments"], after: ["업무 시간에 준 특권 역할도 알리지 않습니다. 업무 시간 밖이면 계속 알립니다.", "Privileged roles granted in business hours are no longer reported either. Outside business hours they still are."] },
      disk_export: { name: ["디스크 반출", "Disk exports"], after: ["이 계정의 디스크 반출은 더 알리지 않습니다.", "Disk exports of this account are no longer reported."] },
      high_cost_compute: { name: ["비용이 큰 VM 만들기", "Large VM requests"], after: ["이 계정이 만드는 큰 VM은 더 알리지 않습니다.", "Large VMs of this account are no longer reported."] },
    };
    const accountName = (id) => window.fdaiV1Humanize?.account?.(id) || id;
    function workBody() {
      const w = st.setup?.work;
      if (!st.setup) return loading();
      if (!w) return unread();
      const kinds = Object.keys(WORK).filter((k) => w.suggestions.some((s) => s.kind === k));
      const line = (s) => {
        const about = [T(`알림 ${num(s.alerts)}건`, many(s.alerts, "alert")), T(`마지막 ${ago(s.last_ms)}`, `last ${ago(s.last_ms)}`), s.operation, String(s.resource || "").split("/").pop()].filter(Boolean).map(esc).join(" · ");
        const hint = s.new_account ? T("최근 처음 보인 계정입니다. 정상인지 먼저 확인하세요.", "This account appeared recently. Check first that it is expected.") : s.sensitive && s.kind !== "key_read" ? T("키를 꺼내거나 접근 권한을 바꾼 적이 있습니다. 정상인지 먼저 확인하세요.", "It took a key or changed access. Check first that it is expected.") : s.person ? T("사람 계정입니다. 직접 확인하고 고르세요.", "A person. Check before you pick it.") : "";
        return `<label class="rx-choice rx-work"><input type="checkbox" name="work" value="${esc(`${s.kind} ${s.principal}`)}"${s.likely_normal && w.may_change ? " checked" : ""}${w.may_change ? "" : " disabled"}><span><b>${esc(accountName(s.principal))}</b><small>${about}</small>${hint ? `<small class="is-warn">${hint}</small>` : ""}</span></label>`;
      };
      const offer = w.suggestions.length
        ? `<form data-send="work">${kinds.map((k) => `<h4>${tx(WORK[k].name)}</h4><p>${tx(WORK[k].after)}</p>${w.suggestions.filter((s) => s.kind === k).map(line).join("")}`).join("")}
          ${w.may_change ? `<div class="rx-act"><button type="submit" class="rx-btn is-main">${T("고른 작업 등록", "Register the selected work")}</button><button type="button" class="rx-btn" data-job="work-none">${T("등록할 작업 없음", "Nothing to register")}</button>${savedLine}</div>` : ""}</form>`
        : `<p>${T(`최근 ${w.look_back_days}일 동안 등록할 만한 작업이 없었습니다.`, `Nothing to register in the last ${w.look_back_days} days.`)}</p>${w.may_change && !w.reviewed_at_ms ? actions(['data-job="work-none"', T("확인했습니다", "Reviewed")]) + savedLine : ""}`;
      const kept = w.registered.length ? `<h4>${T("등록한 작업", "Registered work")}</h4><ul class="rx-res rx-kept">${w.registered.map((r) => `<li><b>${esc(accountName(r.principal))}</b><span>${tx(WORK[r.kind]?.name)} · ${esc(r.actor_name || accountName(r.actor_id || ""))} · ${when(r.at_ms)}</span>${w.may_change ? `<button type="button" class="rx-link" data-job="work-undo" data-kind="${esc(r.kind)}" data-principal="${esc(r.principal)}">${T("되돌리기", "Undo")}</button>` : ""}</li>`).join("")}</ul>` : "";
      return lead(T("평소에 하던 작업을 등록하면 그 작업은 알리지 않고, 나머지는 계속 지켜봅니다.", "Registered work is no longer reported. Everything else is still watched."))
        + (w.may_change ? "" : `<p>${T("콘솔 소유자만 등록할 수 있습니다. 소유자에게 이 화면의 링크를 보내세요.", "Only a Console Owner can register work. Send the link of this screen to an Owner.")}</p>`)
        + kept + offer + `<p class="rx-foot">${T("등록은 1분 안에 적용됩니다. 이미 보낸 알림은 그대로 남습니다.", "A registration applies within a minute. Alerts that were sent already stay.")}</p>`;
    }
    async function saveWork(items, registered) {
      const saved = await call(`${GOV}normal-work`, "POST", { items, registered });
      if (saved.persisted !== true) throw new ApiError(503, "not_saved");
      forget("setup");
      await loadSetup();
      again();
      return saved.changed;
    }
    BODY.setup = (o) => (setupOf(o.setup).group ? settingsBody(o) : o.setup === "work" ? workBody() : logsBody(o));
    KIND_NAME.setup = ["설정", "Setup"];

    // The window for the logs says when it is done.
    // The state holds it, because a browser may drop a channel that nothing refers to.
    if (window.BroadcastChannel) {
      st.channel = new BroadcastChannel("fdai-log-setup");
      st.channel.onmessage = async () => { forget("setup"); await loadSetup(); if (st.tab === "watch") again(); };
    }
