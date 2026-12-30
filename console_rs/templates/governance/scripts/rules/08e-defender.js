// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // ---- Defender for Cloud plans and what they cost ----
    // Core counts the resources and multiplies them by the public list price. One plan in one subscription
    // is turned on in the setup window, after the person has seen its cost.
    const PLAN = {
      AppServices: ["App Service", "App Service", "웹 앱을 노린 공격을 찾습니다.", "Finds attacks on web apps."],
      Arm: ["Resource Manager", "Resource Manager", "의심스러운 Azure 관리 작업을 찾습니다.", "Finds suspicious management operations in Azure."],
      StorageAccounts: ["Storage", "Storage", "저장소의 이상 접근과 악성 파일을 찾습니다.", "Finds unusual access to storage and harmful files."],
      KeyVaults: ["Key Vault", "Key Vault", "비밀과 키의 이상 조회를 찾습니다.", "Finds unusual reads of secrets and keys."],
      AI: ["AI 서비스", "AI services", "AI 모델을 노린 공격을 찾습니다.", "Finds attacks on AI models."],
      VirtualMachines: ["서버", "Servers", "가상 머신의 위협과 취약점을 찾습니다. 꺼진 구독의 비용은 Plan 2로 계산합니다.", "Finds threats and vulnerabilities on virtual machines. Where it is off, the cost is that of Plan 2."],
      CloudPosture: ["보안 상태 관리(CSPM)", "Security posture (CSPM)", "공격 경로와 위험한 설정을 찾습니다.", "Finds attack paths and risky settings."],
      SqlServers: ["Azure SQL", "Azure SQL", "데이터베이스를 노린 공격을 찾습니다.", "Finds attacks on databases."],
      OpenSourceRelationalDatabases: ["PostgreSQL · MySQL", "PostgreSQL and MySQL", "데이터베이스를 노린 공격을 찾습니다.", "Finds attacks on databases."],
      SqlServerVirtualMachines: ["가상 머신의 SQL Server", "SQL Server on machines", "가상 머신에 설치한 SQL Server를 지켜봅니다.", "Watches SQL Server that is installed on machines."],
      Containers: ["컨테이너", "Containers", "AKS와 컨테이너 이미지의 위협을 찾습니다.", "Finds threats in AKS and container images."],
      CosmosDbs: ["Cosmos DB", "Cosmos DB", "데이터베이스를 노린 공격을 찾습니다.", "Finds attacks on databases."],
      Api: ["API", "APIs", "API Management의 API를 지켜봅니다.", "Watches the APIs of API Management."],
    };
    const PER = { million_tokens: ["토큰 100만 개에", "per million tokens"], vcore: ["vCore마다 월", "per vCore a month"], hundred_ru: ["100 RU/s마다 월", "per 100 RU/s a month"], subscription_from: ["구독마다 월 최소", "per subscription a month, at least"], resource: ["리소스 1개에 월", "each a month"], subscription: ["구독마다 월", "per subscription a month"] };
    const usd = (n) => `$${Number(n).toLocaleString("en-US", { minimumFractionDigits: n % 1 ? 2 : 0, maximumFractionDigits: 2 })}`;
    const perUnit = (p) => (p.unit_usd == null ? T("가격을 읽지 못함", "price could not be read") : T(`${tx(PER[p.unit])} ${usd(p.unit_usd)}`, `${usd(p.unit_usd)} ${tx(PER[p.unit])}`));
    const byUse = (p) => !["resource", "subscription"].includes(p.unit);
    /** The last step here for a plan of a subscription. */
    const planStep = (scope, name) => (st.setup?.plans?.targets.find((t) => t.scope === scope)?.records || []).find((r) => r.plan === name);
    /** What Core read, with the changes that people made here since then. */
    const plansRead = () => {
      const report = st.setup?.defender?.report;
      return report ? { ...report, plans: report.plans.map((p) => ({ ...p, subscriptions: p.subscriptions.map((s) => {
        const step = planStep(s.id, p.name), changed = step && step.at_ms > report.read_at_ms && { applied: true, undone: false }[step.phase];
        return typeof changed === "boolean" ? { ...s, on: changed } : s;
      }) })) } : null;
    };
    /** The button of a row, only for an Owner and only where a click can do something. */
    function planButton(p, s) {
      const setup = st.setup?.plans, mine = s.on && planStep(s.id, p.name)?.made;
      if (!setup?.may_change || !setup.bodies.on[p.name] || (s.on && !mine)) return "";
      const label = s.on ? T("되돌리기", "Undo") : T("비용 보고 켜기", "See the cost and turn on");
      return `<button type="button" class="rx-link" data-job="setup-open" data-more="${esc(`&scope=${encodeURIComponent(s.id)}&plan=${encodeURIComponent(p.name)}${s.on ? "&do=undo" : ""}`)}" aria-label="${esc(`${label}: ${tx(PLAN[p.name])}, ${st.setup.defender.names?.[s.id] || s.id}`)}">${label}</button>`;
    }
    /** What a list of subscriptions costs a month. `open` says that some of it is not known. */
    const costOf = (list) => ({ usd: list.reduce((n, s) => n + (s.usd || 0), 0), known: list.some((s) => s.usd != null), open: list.some((s) => s.usd == null) });
    /** The row among the settings of the monitoring. */
    function defenderRow() {
      const plans = plansRead()?.plans.filter((p) => p.needed) || [], off = new Set(plans.flatMap((p) => p.subscriptions.filter((s) => !s.on).map((s) => s.id))).size;
      if (!plans.length) return [];
      const state = off ? T(`구독 ${num(off)}개에서 일부 꺼짐`, `Partly off in ${many(off, "subscription")}`) : T("모두 켜짐", "All on");
      return [{ id: "defender:plans", pane: "defender", raw: {}, title: T("Defender 요금제와 예상 비용", "Defender plans and their cost"), why: T("필수 관제에 필요한 요금제가 켜졌는지와 한 달 비용을 봅니다.", "See whether the plans that monitoring needs are on, and their cost a month."), state, tone: off ? "low" : "ok", k: state }];
    }
    function planPart(p) {
      const words = PLAN[p.name] || [p.name, p.name, "", ""], off = p.subscriptions.filter((s) => !s.on), on = p.subscriptions.filter((s) => s.on), names = st.setup.defender.names || {};
      const cost = (s) => (s.usd != null ? T(`월 ${usd(s.usd)}`, `${usd(s.usd)} a month`) : byUse(p) || s.by_use ? T("쓰는 만큼", "by use") : T("비용 모름", "cost unknown"));
      const line = (s) => {
        const about = [
          s.on ? T("켜짐", "On") : T("꺼짐", "Off"), s.units != null && p.unit === "resource" ? T(`대상 ${num(s.units)}개`, `${num(s.units)} covered`) : "", s.on ? cost(s) : T(`켜면 ${cost(s)}`, `if turned on: ${cost(s)}`),
          s.trial_days ? (s.on ? T(`무료 기간 ${num(s.trial_days)}일 남음`, `${many(s.trial_days, "free day")} left`) : T(`처음 ${num(s.trial_days)}일 무료`, `first ${many(s.trial_days, "day")} free`)) : "",
          s.scans_uploads ? T("올린 파일 검사 요금은 따로 나옴", "scans of uploaded files cost extra") : "",
        ].filter(Boolean).join(" · ");
        return `<li><b>${esc(names[s.id] || s.id)}</b><span${s.on ? "" : ' class="is-warn"'}>${about}</span>${planButton(p, s)}</li>`;
      };
      const more = costOf(off), now = costOf(on);
      const sum = [
        !on.length ? T(`구독 ${num(off.length)}개 모두 꺼짐`, `off in ${off.length === 1 ? "the only subscription" : `all ${num(off.length)} subscriptions`}`) : off.length ? T(`${num(p.subscriptions.length)}개 구독 중 ${num(off.length)}개 꺼짐`, `off in ${num(off.length)} of ${many(p.subscriptions.length, "subscription")}`) : T("모두 켜짐", "on everywhere"),
        byUse(p) ? perUnit(p) : off.length ? (more.known ? T(`모두 켜면 월 +${usd(more.usd)}`, `+${usd(more.usd)} a month for all`) : "") : now.known ? T(`월 ${usd(now.usd)}`, `${usd(now.usd)} a month`) : "",
      ].filter(Boolean).join(" · ");
      return `<details data-keep="plan-${esc(p.name)}"><summary><b>${esc(tx(words))}</b><small>${sum}</small></summary><p>${esc(isEn() ? words[3] : words[2])}${byUse(p) ? "" : ` ${T(`정가는 ${perUnit(p)}입니다.`, `The list price is ${perUnit(p)}.`)}`}</p><ul class="rx-res rx-ways rx-kept">${off.concat(on).map(line).join("")}</ul></details>`;
    }
    BODY.defender = () => {
      if (!st.setup) return loading();
      if (!st.setup.defender) return unread();
      const r = plansRead();
      if (!r) return lead(T("아직 읽은 기록이 없습니다. 관제 서비스가 15분마다 읽습니다.", "Nothing has been read yet. The monitoring service reads the plans every 15 minutes."));
      const needed = r.plans.filter((p) => p.needed), other = r.plans.filter((p) => !p.needed), off = needed.filter((p) => p.subscriptions.some((s) => !s.on));
      const all = r.plans.flatMap((p) => p.subscriptions), now = costOf(all.filter((s) => s.on)), more = costOf(needed.flatMap((p) => p.subscriptions.filter((s) => !s.on)));
      const figure = (label, c) => `<div><dt>${label}</dt><dd>${c.known ? usd(c.usd) : T("계산 못함", "Unknown")}</dd></div>`;
      const names = st.setup.defender.names || {}, unreadSubs = r.unread || [];
      return lead(off.length ? T(`필수 관제에 필요한 요금제 ${num(needed.length)}개 중 ${num(off.length)}개가 일부 구독에서 꺼져 있습니다.`, `${num(off.length)} of the ${many(needed.length, "plan")} that monitoring needs ${off.length === 1 ? "is" : "are"} off in some subscriptions.`) : T("필수 관제에 필요한 요금제가 모두 켜져 있습니다.", "All plans that monitoring needs are on."))
        + `<dl class="rx-cost">${figure(T("지금 켜진 요금제, 한 달", "Plans that are on, a month"), now)}${off.length ? figure(T("필요한 것을 모두 켜면 더 드는 비용", "Extra cost to turn on all needed"), more) : ""}</dl>`
        + `<p class="rx-rest">${T("쓰는 만큼 내는 요금은 합계에 없습니다.", "Charges by use are not in the totals.")}</p>`
        + `<h4>${T("필수 관제에 필요한 요금제", "Plans that monitoring needs")}</h4><div class="rx-plans">${needed.map(planPart).join("")}</div>`
        + (other.length ? `<h4>${T("그 밖의 요금제", "Other plans")}</h4><div class="rx-plans">${other.map(planPart).join("")}</div>` : "")
        + (unreadSubs.length ? part(T(`확인하지 못한 구독 ${num(unreadSubs.length)}개`, `${many(unreadSubs.length, "subscription")} not read`), `${unreadSubs.map((id) => esc(names[id] || id)).join(", ")}. ${T("Azure가 요금제를 알려 주지 않았습니다. 켜졌는지 알 수 없습니다.", "Azure did not tell their plans, so it is unknown whether they are on.")}`) : "")
        + part(T("계산 방법", "How it is calculated"), T("지금 있는 리소스가 한 달(730시간) 내내 켜져 있다고 보고 Azure 정가(미국 달러)를 곱했습니다. 세금, 할인, 무료 기간은 반영하지 않았고 일부 지역은 정가가 더 높습니다. 실제 청구 금액과 다를 수 있습니다.", "The resources that exist now, running all month (730 hours), times the Azure list price in US dollars. Tax, discounts and free days are not taken into account, and a few regions cost more. The real bill can differ."))
        + part(T("확인한 시각", "Read"), `${when(r.read_at_ms)}${r.prices_at_ms ? ` · ${T("가격표", "price list")} ${when(r.prices_at_ms)}` : ` · ${T("가격표를 읽지 못함", "the price list could not be read")}`}`)
        + part(T("바꾸려면", "To change a plan"), st.setup.plans?.may_change
          ? T("요금제를 펼치면 꺼진 구독마다 켜는 버튼이 있습니다. 구독과 요금제를 하나씩 켜고, 비용을 본 뒤 확인을 눌러야 켜집니다. 여기서 켠 요금제만 여기서 되돌릴 수 있습니다. API 요금제는 크기를 골라야 해서 Azure Portal에서 켭니다.", "Open a plan to find a button for each subscription where it is off. One plan in one subscription is turned on at a time, and only after you have seen the cost and confirmed. Only plans that were turned on here can be undone here. The plan for APIs needs a size, so turn it on in the Azure portal.")
          : T("콘솔 소유자만 여기서 요금제를 켤 수 있습니다. Azure Portal의 Defender for Cloud 환경 설정에서도 바꿀 수 있습니다.", "Only a Console Owner can turn on a plan here. Plans can also be changed in the Azure portal, under the environment settings of Defender for Cloud."));
    };
    KIND_NAME.defender = ["보안 요금제", "Security plans"];
